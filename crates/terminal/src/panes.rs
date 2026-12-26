//! One tab's split tree: where each pane sits, and which one takes the keyboard
//! when a pane closes (roadmap M8.117).
#![allow(dead_code)] // until the window uses it

/// A pane's number, unique within its tab.
pub type Pane = u32;

/// Where a new pane goes when a pane is split.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Beside the old pane, to its right.
    Right,
    /// Under the old pane.
    Down,
}

/// A side of a pane, for moving the keyboard between panes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    /// The pane to the left.
    Left,
    /// The pane to the right.
    Right,
    /// The pane above.
    Up,
    /// The pane below.
    Down,
}

/// A rectangle in the window's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

/// The layout of one tab: a pane, or a split of two smaller trees.
#[derive(Debug, Clone, PartialEq)]
pub enum Tree {
    /// One pane.
    Pane(Pane),
    /// Two trees side by side or one above the other.
    Split(Box<Split>),
}

/// One split: the first tree takes `share` of the room, the second the rest.
#[derive(Debug, Clone, PartialEq)]
pub struct Split {
    /// Whether the two trees sit side by side or one above the other.
    pub way: Way,
    /// The first tree's part of the room, above 0 and below 1. Only a
    /// person's drag is held to 0.1 to 0.9.
    pub share: f32,
    /// The left or upper tree.
    pub first: Tree,
    /// The right or lower tree.
    pub second: Tree,
}

/// What closing a pane did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Closed {
    /// The pane is not in this tree; nothing changed.
    NotHere,
    /// It was the only pane; the tree is left as it was.
    Last,
    /// The pane closed; this pane takes the keyboard.
    Next(Pane),
}

impl Tree {
    /// Splits `at` in two, sharing it by half, with `new` in the second
    /// half. False when `at` is not here or `new` already is.
    pub fn split(&mut self, at: Pane, way: Way, new: Pane) -> bool {
        if self.panes().contains(&new) {
            return false;
        }
        self.cut_at(at, way, new)
    }

    /// Closes `pane`: its sibling takes its place. The keyboard goes to the
    /// sibling's first pane when the closed one was first, else to its last
    /// pane, the one nearest the closed pane.
    pub fn close(&mut self, pane: Pane) -> Closed {
        match self {
            Tree::Pane(only) => {
                if *only == pane {
                    Closed::Last
                } else {
                    Closed::NotHere
                }
            }
            Tree::Split(split) => {
                if split.first.is_pane(pane) {
                    let kept = std::mem::replace(&mut split.second, Tree::Pane(pane));
                    let next = kept.first_pane();
                    *self = kept;
                    Closed::Next(next)
                } else if split.second.is_pane(pane) {
                    let kept = std::mem::replace(&mut split.first, Tree::Pane(pane));
                    let next = kept.last_pane();
                    *self = kept;
                    Closed::Next(next)
                } else {
                    match split.first.close(pane) {
                        Closed::NotHere => split.second.close(pane),
                        done => done,
                    }
                }
            }
        }
    }

    /// Every pane, in reading order: the first tree, then the second.
    pub fn panes(&self) -> Vec<Pane> {
        let mut out = Vec::new();
        self.collect(&mut out);
        out
    }

    /// The rectangle of every pane inside `all`, with `gap` between halves.
    pub fn areas(&self, all: Area, gap: f32) -> Vec<(Pane, Area)> {
        let mut out = Vec::new();
        self.walk(all, gap, &mut out);
        out
    }

    /// The pane next to `from` on `side`: the one whose edge touches that
    /// side and that overlaps it most. Corners do not count.
    pub fn beside(&self, from: Pane, side: Side) -> Option<Pane> {
        let panes = self.areas(
            Area {
                x: 0.0,
                y: 0.0,
                w: 1000.0,
                h: 1000.0,
            },
            0.0,
        );
        let here = panes.iter().find(|(pane, _)| *pane == from)?.1;
        let mut best: Option<(Pane, f32)> = None;
        for &(pane, other) in &panes {
            if pane == from {
                continue;
            }
            let (touch, overlap) = match side {
                Side::Right => (
                    other.x - (here.x + here.w),
                    span_overlap((here.y, here.y + here.h), (other.y, other.y + other.h)),
                ),
                Side::Left => (
                    (other.x + other.w) - here.x,
                    span_overlap((here.y, here.y + here.h), (other.y, other.y + other.h)),
                ),
                Side::Down => (
                    other.y - (here.y + here.h),
                    span_overlap((here.x, here.x + here.w), (other.x, other.x + other.w)),
                ),
                Side::Up => (
                    (other.y + other.h) - here.y,
                    span_overlap((here.x, here.x + here.w), (other.x, other.x + other.w)),
                ),
            };
            if touch.abs() > 0.5 || overlap <= 0.5 {
                continue;
            }
            // Strictly longer wins, so the first in reading order keeps a tie.
            if best.is_none_or(|(_, longest)| overlap > longest) {
                best = Some((pane, overlap));
            }
        }
        best.map(|(pane, _)| pane)
    }

    /// The next pane in reading order, wrapping round; None when `from` is
    /// not here or is alone.
    pub fn next(&self, from: Pane, forward: bool) -> Option<Pane> {
        let panes = self.panes();
        if panes.len() < 2 {
            return None;
        }
        let at = panes.iter().position(|pane| *pane == from)?;
        let len = panes.len();
        let index = if forward {
            (at + 1) % len
        } else {
            (at + len - 1) % len
        };
        Some(panes[index])
    }

    /// Gives every pane in a row or column of one way the same room.
    pub fn even(&mut self) {
        if let Tree::Split(split) = self {
            let first = split.first.run(split.way) as f32;
            let second = split.second.run(split.way) as f32;
            split.share = first / (first + second);
            split.first.even();
            split.second.even();
        }
    }

    /// Swaps the places of two panes. False when either is missing or both
    /// are the same pane.
    pub fn swap(&mut self, a: Pane, b: Pane) -> bool {
        let panes = self.panes();
        if a == b || !panes.contains(&a) || !panes.contains(&b) {
            return false;
        }
        self.exchange(a, b);
        true
    }

    /// Replaces `at` by a split holding `at` and `new`. False when `at` is
    /// not in this tree.
    fn cut_at(&mut self, at: Pane, way: Way, new: Pane) -> bool {
        if let Tree::Pane(pane) = *self {
            if pane != at {
                return false;
            }
            *self = Tree::Split(Box::new(Split {
                way,
                share: 0.5,
                first: Tree::Pane(at),
                second: Tree::Pane(new),
            }));
            return true;
        }
        match self {
            Tree::Split(split) => {
                split.first.cut_at(at, way, new) || split.second.cut_at(at, way, new)
            }
            Tree::Pane(_) => false,
        }
    }

    /// Adds every pane to `out`, in reading order.
    fn collect(&self, out: &mut Vec<Pane>) {
        match self {
            Tree::Pane(pane) => out.push(*pane),
            Tree::Split(split) => {
                split.first.collect(out);
                split.second.collect(out);
            }
        }
    }

    /// Whether this tree is exactly the pane `pane`.
    fn is_pane(&self, pane: Pane) -> bool {
        matches!(self, Tree::Pane(here) if *here == pane)
    }

    /// The first pane in reading order.
    fn first_pane(&self) -> Pane {
        match self {
            Tree::Pane(pane) => *pane,
            Tree::Split(split) => split.first.first_pane(),
        }
    }

    /// The last pane in reading order.
    fn last_pane(&self) -> Pane {
        match self {
            Tree::Pane(pane) => *pane,
            Tree::Split(split) => split.second.last_pane(),
        }
    }

    /// How many panes lie along `way` in this run of splits of that way; a
    /// split of the other way counts as one.
    fn run(&self, way: Way) -> usize {
        match self {
            Tree::Split(split) if split.way == way => split.first.run(way) + split.second.run(way),
            _ => 1,
        }
    }

    /// Puts `a` where `b` was and `b` where `a` was.
    fn exchange(&mut self, a: Pane, b: Pane) {
        match self {
            Tree::Pane(pane) => {
                if *pane == a {
                    *pane = b;
                } else if *pane == b {
                    *pane = a;
                }
            }
            Tree::Split(split) => {
                split.first.exchange(a, b);
                split.second.exchange(a, b);
            }
        }
    }

    /// Adds each pane's rectangle inside `area` to `out`.
    fn walk(&self, area: Area, gap: f32, out: &mut Vec<(Pane, Area)>) {
        match self {
            Tree::Pane(pane) => out.push((*pane, area)),
            Tree::Split(split) => {
                let (first, second) = split.cut(area, gap);
                split.first.walk(first, gap, out);
                split.second.walk(second, gap, out);
            }
        }
    }
}

impl Split {
    /// The two rectangles this split makes inside `area`. The gap sits
    /// between them, so the two halves plus the gap fill the room.
    fn cut(&self, area: Area, gap: f32) -> (Area, Area) {
        match self.way {
            Way::Right => {
                let one = (self.share * (area.w + gap) - gap).max(0.0);
                let two = ((1.0 - self.share) * (area.w + gap) - gap).max(0.0);
                (
                    Area { w: one, ..area },
                    Area {
                        x: area.x + one + gap,
                        w: two,
                        ..area
                    },
                )
            }
            Way::Down => {
                let one = (self.share * (area.h + gap) - gap).max(0.0);
                let two = ((1.0 - self.share) * (area.h + gap) - gap).max(0.0);
                (
                    Area { h: one, ..area },
                    Area {
                        y: area.y + one + gap,
                        h: two,
                        ..area
                    },
                )
            }
        }
    }
}

/// How far two spans (start, end) overlap; zero or below when they do not.
fn span_overlap(a: (f32, f32), b: (f32, f32)) -> f32 {
    a.1.min(b.1) - a.0.max(b.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: Area = Area {
        x: 0.0,
        y: 0.0,
        w: 1000.0,
        h: 1000.0,
    };

    /// Pane 1 on the left, with pane 2 split down beside it, and pane 3 to
    /// the right of pane 2 (the sketch's shape).
    fn sketch() -> Tree {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(2, Way::Down, 3));
        tree
    }

    fn area_of(tree: &Tree, all: Area, gap: f32, pane: Pane) -> Area {
        tree.areas(all, gap)
            .into_iter()
            .find(|(p, _)| *p == pane)
            .map(|(_, area)| area)
            .expect("the pane is in the tree")
    }

    fn close_to(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn split_shares_the_pane_by_half() {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        match &tree {
            Tree::Split(split) => {
                assert_eq!(split.way, Way::Right);
                assert_eq!(split.share, 0.5);
                assert_eq!(split.first, Tree::Pane(1));
                assert_eq!(split.second, Tree::Pane(2));
            }
            Tree::Pane(_) => panic!("the pane was not split"),
        }
    }

    #[test]
    fn split_refuses_a_missing_pane_or_an_existing_new_one() {
        let mut tree = Tree::Pane(1);
        assert!(!tree.split(9, Way::Down, 2));
        assert!(!tree.split(1, Way::Down, 1));
        assert_eq!(tree, Tree::Pane(1));
        assert!(tree.split(1, Way::Down, 2));
        assert!(!tree.split(2, Way::Right, 1));
        assert_eq!(tree.panes(), vec![1, 2]);
    }

    #[test]
    fn panes_are_in_reading_order() {
        assert_eq!(sketch().panes(), vec![1, 2, 3]);
    }

    #[test]
    fn close_gives_the_sibling_its_place() {
        let mut tree = sketch();
        assert_eq!(tree.close(3), Closed::Next(2));
        assert_eq!(tree.panes(), vec![1, 2]);
        assert_eq!(tree.close(1), Closed::Next(2));
        assert_eq!(tree, Tree::Pane(2));
    }

    #[test]
    fn close_hands_the_keyboard_to_the_sibling_first_pane_when_first_closed() {
        let mut tree = sketch();
        assert_eq!(tree.close(1), Closed::Next(2));
    }

    #[test]
    fn close_hands_the_keyboard_to_the_nearest_pane_when_second_closed() {
        // Closing pane 3 (the second of the lower split) leaves pane 2, its
        // sibling, which takes the keyboard.
        let mut tree = sketch();
        assert_eq!(tree.close(3), Closed::Next(2));
        assert_eq!(tree.panes(), vec![1, 2]);

        // Pane 4 is the second of the innermost split; its sibling 3 is the
        // nearest pane, and it takes the keyboard.
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(2, Way::Down, 3));
        assert!(tree.split(3, Way::Right, 4));
        assert_eq!(tree.close(4), Closed::Next(3));
    }

    #[test]
    fn close_keeps_a_sibling_split_as_it_is() {
        // Pane 1 sits left of a split of 2 over 3. Closing 1 leaves that
        // split whole, and its first pane (2) takes the keyboard.
        let mut tree = sketch();
        assert_eq!(tree.close(1), Closed::Next(2));
        assert_eq!(tree.panes(), vec![2, 3]);
    }

    #[test]
    fn close_of_the_only_pane_leaves_the_tree() {
        let mut tree = Tree::Pane(1);
        assert_eq!(tree.close(1), Closed::Last);
        assert_eq!(tree, Tree::Pane(1));
    }

    #[test]
    fn close_of_a_missing_pane_changes_nothing() {
        let mut tree = sketch();
        let before = tree.clone();
        assert_eq!(tree.close(9), Closed::NotHere);
        assert_eq!(tree, before);
    }

    #[test]
    fn close_finds_a_deep_pane() {
        let mut tree = sketch();
        assert_eq!(tree.close(2), Closed::Next(3));
        assert_eq!(tree.panes(), vec![1, 3]);
    }

    #[test]
    fn areas_fill_the_room_with_the_gap_between_halves() {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        let left = area_of(&tree, SQUARE, 8.0, 1);
        let right = area_of(&tree, SQUARE, 8.0, 2);
        assert!(close_to(left.x, 0.0));
        assert!(close_to(left.w, 496.0));
        assert!(close_to(right.x, 504.0));
        assert!(close_to(right.w, 496.0));
        assert!(close_to(left.h, 1000.0) && close_to(right.h, 1000.0));
    }

    #[test]
    fn areas_follow_the_share_along_the_way() {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Down, 2));
        if let Tree::Split(split) = &mut tree {
            split.share = 0.25;
        }
        let top = area_of(&tree, SQUARE, 0.0, 1);
        let bottom = area_of(&tree, SQUARE, 0.0, 2);
        assert!(close_to(top.h, 250.0));
        assert!(close_to(bottom.y, 250.0));
        assert!(close_to(bottom.h, 750.0));
        assert!(close_to(top.w, 1000.0));
    }

    #[test]
    fn areas_never_go_below_zero() {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        let small = Area {
            x: 0.0,
            y: 0.0,
            w: 4.0,
            h: 4.0,
        };
        let left = area_of(&tree, small, 8.0, 1);
        let right = area_of(&tree, small, 8.0, 2);
        assert!(close_to(left.w, 0.0));
        assert!(close_to(right.w, 0.0));
    }

    #[test]
    fn areas_of_the_sketch() {
        let tree = sketch();
        let one = area_of(&tree, SQUARE, 0.0, 1);
        let two = area_of(&tree, SQUARE, 0.0, 2);
        let three = area_of(&tree, SQUARE, 0.0, 3);
        assert!(close_to(one.w, 500.0) && close_to(one.h, 1000.0));
        assert!(close_to(two.x, 500.0) && close_to(two.h, 500.0));
        assert!(close_to(three.y, 500.0) && close_to(three.h, 500.0));
        assert!(close_to(three.x, 500.0) && close_to(three.w, 500.0));
    }

    #[test]
    fn beside_finds_the_pane_on_each_side() {
        let tree = sketch();
        assert_eq!(tree.beside(1, Side::Right), Some(2));
        assert_eq!(tree.beside(2, Side::Left), Some(1));
        assert_eq!(tree.beside(2, Side::Down), Some(3));
        assert_eq!(tree.beside(3, Side::Up), Some(2));
        assert_eq!(tree.beside(1, Side::Left), None);
        assert_eq!(tree.beside(1, Side::Up), None);
        assert_eq!(tree.beside(9, Side::Right), None);
    }

    #[test]
    fn beside_ignores_corners() {
        // A two by two grid: from the top left, the bottom right pane only
        // touches at a corner, so the answer is the top right pane.
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(1, Way::Down, 3));
        assert!(tree.split(2, Way::Down, 4));
        assert_eq!(tree.beside(1, Side::Right), Some(2));
        assert_eq!(tree.beside(4, Side::Left), Some(3));
        assert_eq!(tree.beside(3, Side::Right), Some(4));
    }

    #[test]
    fn beside_takes_the_longest_overlap_then_reading_order() {
        // Pane 1 on the left; on its right, pane 2 on top with a quarter of
        // the height and pane 3 below with three quarters: pane 3 overlaps
        // pane 1 more (750 against 250).
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(2, Way::Down, 3));
        if let Tree::Split(split) = &mut tree
            && let Tree::Split(inner) = &mut split.second
        {
            inner.share = 0.25;
        }
        assert_eq!(tree.beside(1, Side::Right), Some(3));

        // Two equal panes on the right: the first in reading order wins.
        let mut tie = Tree::Pane(1);
        assert!(tie.split(1, Way::Right, 2));
        assert!(tie.split(2, Way::Down, 3));
        assert_eq!(tie.beside(1, Side::Right), Some(2));
    }

    #[test]
    fn next_wraps_round_in_reading_order() {
        let tree = sketch();
        assert_eq!(tree.next(1, true), Some(2));
        assert_eq!(tree.next(3, true), Some(1));
        assert_eq!(tree.next(1, false), Some(3));
        assert_eq!(tree.next(9, true), None);
        assert_eq!(Tree::Pane(1).next(1, true), None);
    }

    #[test]
    fn even_gives_a_row_of_three_equal_widths() {
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(2, Way::Right, 3));
        tree.even();
        let widths: Vec<f32> = [1, 2, 3]
            .iter()
            .map(|pane| area_of(&tree, SQUARE, 8.0, *pane).w)
            .collect();
        assert!(close_to(widths[0], widths[1]));
        assert!(close_to(widths[1], widths[2]));
        assert!(close_to(widths[0], (1000.0 + 8.0) / 3.0 - 8.0));
    }

    #[test]
    fn even_counts_a_split_of_the_other_way_as_one() {
        let mut tree = sketch();
        if let Tree::Split(split) = &mut tree {
            split.share = 0.9;
        }
        tree.even();
        let one = area_of(&tree, SQUARE, 0.0, 1);
        let two = area_of(&tree, SQUARE, 0.0, 2);
        let three = area_of(&tree, SQUARE, 0.0, 3);
        assert!(close_to(one.w, 500.0));
        assert!(close_to(two.h, 500.0) && close_to(three.h, 500.0));
    }

    #[test]
    fn even_handles_a_nested_run_of_the_same_way() {
        // Pane 1 and pane 2 side by side in one split, pane 3 beside them:
        // pane 1 and pane 2 get a third each of the width together.
        let mut tree = Tree::Pane(1);
        assert!(tree.split(1, Way::Right, 2));
        assert!(tree.split(2, Way::Right, 3));
        if let Tree::Split(split) = &mut tree {
            split.share = 0.9;
        }
        tree.even();
        let one = area_of(&tree, SQUARE, 0.0, 1);
        let three = area_of(&tree, SQUARE, 0.0, 3);
        assert!(close_to(one.w, 1000.0 / 3.0));
        assert!(close_to(three.w, 1000.0 / 3.0));
    }

    #[test]
    fn swap_exchanges_two_panes() {
        let mut tree = sketch();
        assert!(tree.swap(1, 3));
        assert_eq!(tree.panes(), vec![3, 2, 1]);
        let three = area_of(&tree, SQUARE, 0.0, 3);
        assert!(close_to(three.x, 0.0));
    }

    #[test]
    fn swap_refuses_a_missing_pane_or_the_same_pane() {
        let mut tree = sketch();
        let before = tree.clone();
        assert!(!tree.swap(1, 9));
        assert!(!tree.swap(9, 1));
        assert!(!tree.swap(2, 2));
        assert_eq!(tree, before);
    }
}

//! One tab's split tree: where each pane sits, and which one takes the keyboard
//! when a pane closes (roadmap M8.117).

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

    /// The room between the sides of every split.
    pub fn dividers(&self, all: Area, gap: f32) -> Vec<Divider> {
        let mut out = Vec::new();
        self.walk_dividers(all, gap, &mut Vec::new(), &mut out);
        out
    }

    fn walk_dividers(&self, all: Area, gap: f32, path: &mut Vec<bool>, out: &mut Vec<Divider>) {
        let Tree::Split(split) = self else {
            return;
        };
        let (first, second) = split.cut(all, gap);
        let area = match split.way {
            Way::Right => Area {
                x: first.x + first.w,
                w: gap,
                ..all
            },
            Way::Down => Area {
                y: first.y + first.h,
                h: gap,
                ..all
            },
        };
        out.push(Divider {
            path: path.clone(),
            way: split.way,
            area,
            whole: all,
        });
        for (side, tree, area) in [(false, &split.first, first), (true, &split.second, second)] {
            path.push(side);
            tree.walk_dividers(area, gap, path, out);
            path.pop();
        }
    }

    /// Gives the first side of the split at `path` its share; whether that
    /// changed it.
    pub fn set_share(&mut self, path: &[bool], share: f32) -> bool {
        let Tree::Split(split) = self else {
            return false;
        };
        match path.split_first() {
            None => std::mem::replace(&mut split.share, share) != share,
            Some((false, rest)) => split.first.set_share(rest, share),
            Some((true, rest)) => split.second.set_share(rest, share),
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

/// The room between two sides of a split, which the person can drag.
#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    /// Which split it is: at each one from the top, whether to go on in the
    /// second side.
    pub path: Vec<bool>,
    pub way: Way,
    pub area: Area,
    /// The room its split shares out.
    whole: Area,
}

impl Divider {
    /// The share the first side has with the pointer at (`x`, `y`), neither
    /// side less than `least` where there is room for both.
    pub fn share_at(&self, (x, y): (f32, f32), least: f32) -> f32 {
        let (at, room, gap) = match self.way {
            Way::Right => (x - self.whole.x, self.whole.w, self.area.w),
            Way::Down => (y - self.whole.y, self.whole.h, self.area.h),
        };
        let all = room + gap;
        let least = ((least + gap) / all).min(0.5);
        ((at + gap / 2.0) / all).clamp(least, 1.0 - least)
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
    fn a_divider_lies_between_its_sides_and_follows_the_pointer() {
        let mut tree = sketch();
        let dividers = tree.dividers(SQUARE, 10.0);
        assert_eq!(dividers.len(), 2);
        let down = &dividers[1];
        assert_eq!((down.way, down.path.as_slice()), (Way::Down, &[true][..]));
        let above = area_of(&tree, SQUARE, 10.0, 2);
        assert!(close_to(down.area.y, above.y + above.h));
        assert!(close_to(down.area.x, above.x) && close_to(down.area.w, above.w));
        // Dragged, its middle is where the pointer is.
        tree.set_share(&down.path, down.share_at((0.0, 300.0), 50.0));
        let moved = &tree.dividers(SQUARE, 10.0)[1];
        assert!(close_to(moved.area.y + 5.0, 300.0));
        // Neither side goes under the least.
        tree.set_share(&down.path, down.share_at((0.0, -90.0), 50.0));
        assert!(close_to(area_of(&tree, SQUARE, 10.0, 2).h, 50.0));
        tree.set_share(&down.path, down.share_at((0.0, 2000.0), 50.0));
        assert!(close_to(area_of(&tree, SQUARE, 10.0, 3).h, 40.0 + 10.0));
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
}

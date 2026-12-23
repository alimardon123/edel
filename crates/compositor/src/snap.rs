//! Windows snap to the screen's edges (roadmap M8.49): where a window
//! dragged by its title bar lands when let go with the pointer at an edge
//! of its screen. Pure maths, tested without a display; the binary's
//! `grabs.rs` asks it on each motion and draws the place it gives.
//!
//! The top edge maximizes, the left and right edges give that half of the
//! area the panels leave, and a corner (the pointer at a side within
//! [`CORNER`] of the top or bottom, or at the top within [`CORNER`] of a
//! side) gives that quarter. The bottom edge alone does nothing, so a
//! window can still be dragged down to a dock. An edge another screen
//! touches does not snap, so a window still crosses between screens.
//!
//! The keyboard snaps too, in a floating workspace (M8.49c): Super+Shift
//! and an arrow moves the focused window from zone to zone ([`step`]),
//! and Super+Alt+Shift and an arrow arranges every window of its screen
//! ([`arrange`]), the focused one taking that half.
//!
//! Beyond Windows (M8.49b): snapped windows that meet at a line share it,
//! so dragging the edge of one there resizes them all at once
//! ([`partners`], [`share_line`]), and a snapped window keeps its share
//! of the area when a panel moves or a screen's scale changes
//! ([`refit`]).

use smithay::utils::{Logical, Point, Rectangle};

use crate::layout::Direction;

/// How close to a side of the screen, in logical pixels, the pointer must
/// be: near enough to mean it, and early enough that the place shows
/// before the pointer hits the edge (M8.103).
pub const SIDE: f64 = 16.0;

/// How close to the top: less, as the pointer holds a title bar there when
/// a window is put against the top by hand.
pub const TOP: f64 = 8.0;

/// How far along an edge from a corner a quarter is offered.
pub const CORNER: f64 = 64.0;

/// Where a window dragged to an edge goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    /// The whole area: the window is maximized.
    Top,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Zone {
    /// The zone's name in the log.
    pub fn name(self) -> &'static str {
        match self {
            Zone::Top => "top",
            Zone::Left => "left",
            Zone::Right => "right",
            Zone::TopLeft => "top-left",
            Zone::TopRight => "top-right",
            Zone::BottomLeft => "bottom-left",
            Zone::BottomRight => "bottom-right",
        }
    }
}

/// The zone the pointer at `at` offers on `screen`, the screen it is on;
/// `screens` are every screen, so an edge another one touches offers none.
pub fn zone(
    at: Point<f64, Logical>,
    screen: Rectangle<i32, Logical>,
    screens: &[Rectangle<i32, Logical>],
) -> Option<Zone> {
    let (x0, y0) = (f64::from(screen.loc.x), f64::from(screen.loc.y));
    let (x1, y1) = (x0 + f64::from(screen.size.w), y0 + f64::from(screen.size.h));
    let open = |side: Side| !touched(side, at, screen, screens);
    let left = at.x - x0 < SIDE && open(Side::Left);
    let right = x1 - at.x <= SIDE && open(Side::Right);
    let top = at.y - y0 < TOP && open(Side::Top);
    let near_top = at.y - y0 < CORNER;
    let near_bottom = y1 - at.y <= CORNER;
    let near_left = at.x - x0 < CORNER;
    let near_right = x1 - at.x <= CORNER;
    match () {
        _ if (left && near_top) || (top && near_left && open(Side::Left)) => Some(Zone::TopLeft),
        _ if (right && near_top) || (top && near_right && open(Side::Right)) => {
            Some(Zone::TopRight)
        }
        _ if left && near_bottom => Some(Zone::BottomLeft),
        _ if right && near_bottom => Some(Zone::BottomRight),
        _ if top => Some(Zone::Top),
        _ if left => Some(Zone::Left),
        _ if right => Some(Zone::Right),
        _ => None,
    }
}

/// The frame a window in `zone` takes in `area`, the part of its screen
/// the panels leave. Halves and quarters split an odd size so the two
/// sides meet without a gap.
pub fn place(zone: Zone, area: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    let (x, y, w, h) = (area.loc.x, area.loc.y, area.size.w, area.size.h);
    let (lw, lh) = (w / 2, h / 2);
    let (rw, bh) = (w - lw, h - lh);
    let r = |x, y, w, h| Rectangle::new((x, y).into(), (w, h).into());
    match zone {
        Zone::Top => area,
        Zone::Left => r(x, y, lw, h),
        Zone::Right => r(x + lw, y, rw, h),
        Zone::TopLeft => r(x, y, lw, lh),
        Zone::TopRight => r(x + lw, y, rw, lh),
        Zone::BottomLeft => r(x, y + lh, lw, bh),
        Zone::BottomRight => r(x + lw, y + lh, rw, bh),
    }
}

/// What Super+Shift and an arrow does to a window in a floating
/// workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// To this zone.
    To(Zone),
    /// Back to the frame it had before it snapped.
    Restore,
    Stay,
}

/// The step `way` takes a window from `now`, the zone it is snapped to
/// (`Top` when maximized), none for a window of its own size: Left and
/// Right give that half, and from the other half its own size back; Up
/// maximizes, and from a half gives its top quarter; Down from a half
/// gives its bottom quarter, from a quarter the half, and from maximized
/// its own size. So two presses reach a quarter, and every press can be
/// undone by the opposite one.
pub fn step(now: Option<Zone>, way: Direction) -> Step {
    use Direction as D;
    use Zone as Z;
    let to = Step::To;
    match (way, now) {
        (D::Left, Some(Z::Right)) | (D::Right, Some(Z::Left)) => Step::Restore,
        (D::Left, Some(Z::TopRight)) => to(Z::TopLeft),
        (D::Left, Some(Z::BottomRight)) => to(Z::BottomLeft),
        (D::Right, Some(Z::TopLeft)) => to(Z::TopRight),
        (D::Right, Some(Z::BottomLeft)) => to(Z::BottomRight),
        (D::Left, Some(Z::TopLeft | Z::BottomLeft | Z::Left)) => Step::Stay,
        (D::Right, Some(Z::TopRight | Z::BottomRight | Z::Right)) => Step::Stay,
        (D::Left, _) => to(Z::Left),
        (D::Right, _) => to(Z::Right),
        (D::Up, Some(Z::Left)) => to(Z::TopLeft),
        (D::Up, Some(Z::Right)) => to(Z::TopRight),
        (D::Up, Some(Z::BottomLeft)) => to(Z::Left),
        (D::Up, Some(Z::BottomRight)) => to(Z::Right),
        (D::Up, Some(Z::Top | Z::TopLeft | Z::TopRight)) => Step::Stay,
        (D::Up, None) => to(Z::Top),
        (D::Down, Some(Z::Left)) => to(Z::BottomLeft),
        (D::Down, Some(Z::Right)) => to(Z::BottomRight),
        (D::Down, Some(Z::TopLeft)) => to(Z::Left),
        (D::Down, Some(Z::TopRight)) => to(Z::Right),
        (D::Down, Some(Z::Top)) => Step::Restore,
        (D::Down, Some(Z::BottomLeft | Z::BottomRight) | None) => Step::Stay,
    }
}

/// The frames `count` windows take in `area` when arranged toward `way`:
/// the first, the focused one, takes that half, and the others share the
/// other half in a row of equal parts across it (stacked for Left and
/// Right, side by side for Up and Down). One window alone takes the half.
/// Odd sizes are split so the parts meet without a gap.
pub fn arrange(
    way: Direction,
    area: Rectangle<i32, Logical>,
    count: usize,
) -> Vec<Rectangle<i32, Logical>> {
    if count == 0 {
        return Vec::new();
    }
    let (x, y, w, h) = (area.loc.x, area.loc.y, area.size.w, area.size.h);
    let r = |x, y, w, h| Rectangle::new((x, y).into(), (w, h).into());
    let (lw, th) = (w / 2, h / 2);
    let (main, rest) = match way {
        Direction::Left => (r(x, y, lw, h), r(x + lw, y, w - lw, h)),
        Direction::Right => (r(x + w - lw, y, lw, h), r(x, y, w - lw, h)),
        Direction::Up => (r(x, y, w, th), r(x, y + th, w, h - th)),
        Direction::Down => (r(x, y + h - th, w, th), r(x, y, w, h - th)),
    };
    let others = (count - 1) as i32;
    let across = matches!(way, Direction::Up | Direction::Down);
    let mut out = vec![main];
    for i in 0..others {
        // Each part from its share's start to the next one's, so they meet.
        let part = |len: i32| (len * i / others, len * (i + 1) / others);
        out.push(if across {
            let (a, b) = part(rest.size.w);
            r(rest.loc.x + a, rest.loc.y, b - a, rest.size.h)
        } else {
            let (a, b) = part(rest.size.h);
            r(rest.loc.x, rest.loc.y + a, rest.size.w, b - a)
        });
    }
    out
}

/// Which of the frames in `others` meet `grabbed`'s right edge (`right`)
/// or its left edge, along a stretch of it: the windows that share the
/// line a resize from that edge moves (M8.49b).
pub fn partners(
    grabbed: Rectangle<i32, Logical>,
    right: bool,
    others: &[Rectangle<i32, Logical>],
) -> Vec<usize> {
    let line = if right {
        grabbed.loc.x + grabbed.size.w
    } else {
        grabbed.loc.x
    };
    let top = grabbed.loc.y;
    let bottom = grabbed.loc.y + grabbed.size.h;
    others
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            let edge = if right { o.loc.x } else { o.loc.x + o.size.w };
            edge == line && o.loc.y < bottom && top < o.loc.y + o.size.h
        })
        .map(|(i, _)| i)
        .collect()
}

/// The line between `grabbed` and its `partners` moved to `wanted`, kept
/// so every frame stays at least `least` wide: the grabbed frame and
/// each partner's, in order, on either side of it. `right` is whether
/// the line is the grabbed frame's right edge.
pub fn share_line(
    grabbed: Rectangle<i32, Logical>,
    right: bool,
    partners: &[Rectangle<i32, Logical>],
    wanted: i32,
    least: i32,
) -> (Rectangle<i32, Logical>, Vec<Rectangle<i32, Logical>>) {
    let g_left = grabbed.loc.x;
    let g_right = grabbed.loc.x + grabbed.size.w;
    let line = if right {
        let most = partners
            .iter()
            .map(|p| p.loc.x + p.size.w - least)
            .min()
            .unwrap_or(i32::MAX);
        wanted.min(most).max(g_left + least)
    } else {
        let lowest = partners
            .iter()
            .map(|p| p.loc.x + least)
            .max()
            .unwrap_or(i32::MIN);
        wanted.max(lowest).min(g_right - least)
    };
    let r = |x: i32, w: i32, of: &Rectangle<i32, Logical>| {
        Rectangle::new((x, of.loc.y).into(), (w, of.size.h).into())
    };
    if right {
        let moved = partners
            .iter()
            .map(|p| r(line, p.loc.x + p.size.w - line, p))
            .collect();
        (r(g_left, line - g_left, &grabbed), moved)
    } else {
        let moved = partners
            .iter()
            .map(|p| r(p.loc.x, line - p.loc.x, p))
            .collect();
        (r(line, g_right - line, &grabbed), moved)
    }
}

/// A snapped `frame` in `was`, the area it snapped in, given the same
/// share of `now`, the area once a panel moved or the scale changed.
pub fn refit(
    frame: Rectangle<i32, Logical>,
    was: Rectangle<i32, Logical>,
    now: Rectangle<i32, Logical>,
) -> Rectangle<i32, Logical> {
    if was == now || was.size.w <= 0 || was.size.h <= 0 {
        return frame;
    }
    let along = |at: i32, from: i32, size: i32, to: i32, to_size: i32| {
        let share = f64::from(at - from) / f64::from(size);
        to + (share * f64::from(to_size)).round() as i32
    };
    let x0 = along(frame.loc.x, was.loc.x, was.size.w, now.loc.x, now.size.w);
    let y0 = along(frame.loc.y, was.loc.y, was.size.h, now.loc.y, now.size.h);
    let x1 = along(
        frame.loc.x + frame.size.w,
        was.loc.x,
        was.size.w,
        now.loc.x,
        now.size.w,
    );
    let y1 = along(
        frame.loc.y + frame.size.h,
        was.loc.y,
        was.size.h,
        now.loc.y,
        now.size.h,
    );
    Rectangle::new((x0, y0).into(), (x1 - x0, y1 - y0).into())
}

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Top,
}

/// Whether another screen touches `screen`'s `side` beside the pointer.
fn touched(
    side: Side,
    at: Point<f64, Logical>,
    screen: Rectangle<i32, Logical>,
    screens: &[Rectangle<i32, Logical>],
) -> bool {
    screens.iter().filter(|o| **o != screen).any(|o| {
        let spans_y = f64::from(o.loc.y) <= at.y && at.y < f64::from(o.loc.y + o.size.h);
        let spans_x = f64::from(o.loc.x) <= at.x && at.x < f64::from(o.loc.x + o.size.w);
        match side {
            Side::Left => o.loc.x + o.size.w == screen.loc.x && spans_y,
            Side::Right => o.loc.x == screen.loc.x + screen.size.w && spans_y,
            Side::Top => o.loc.y + o.size.h == screen.loc.y && spans_x,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    fn at(x: f64, y: f64) -> Point<f64, Logical> {
        (x, y).into()
    }

    #[test]
    fn halves_that_meet_share_their_line_and_keep_a_least_width() {
        let left = rect(0, 32, 640, 768);
        let right = rect(640, 32, 640, 768);
        let away = rect(700, 500, 200, 200);
        assert_eq!(partners(left, true, &[right, away]), vec![0]);
        assert_eq!(partners(right, false, &[away, left]), vec![1]);
        assert!(partners(left, false, &[right]).is_empty());
        let (grabbed, moved) = share_line(left, true, &[right], 800, 96);
        assert_eq!(grabbed, rect(0, 32, 800, 768));
        assert_eq!(moved, vec![rect(800, 32, 480, 768)]);
        // Never past the partner's least width, nor the grabbed one's.
        let (grabbed, moved) = share_line(left, true, &[right], 1270, 96);
        assert_eq!((grabbed.size.w, moved[0].loc.x), (1184, 1184));
        let (grabbed, moved) = share_line(right, false, &[left], 10, 96);
        assert_eq!((grabbed.loc.x, moved[0].size.w), (96, 96));
    }

    #[test]
    fn a_snapped_window_keeps_its_share_when_the_area_changes() {
        let was = rect(0, 32, 1280, 768);
        // A panel moved from the top to the bottom.
        let now = rect(0, 0, 1280, 768);
        assert_eq!(refit(rect(0, 32, 640, 768), was, now), rect(0, 0, 640, 768));
        // Half the logical size, at scale 2: still the right 40 percent.
        let half = rect(0, 16, 640, 384);
        assert_eq!(
            refit(rect(768, 32, 512, 768), was, half),
            rect(384, 16, 256, 384)
        );
        assert_eq!(refit(rect(5, 6, 7, 8), was, was), rect(5, 6, 7, 8));
    }

    #[test]
    fn each_edge_and_corner_gives_its_zone() {
        let screen = rect(0, 0, 1280, 800);
        let one = [screen];
        assert_eq!(zone(at(640.0, 0.0), screen, &one), Some(Zone::Top));
        assert_eq!(zone(at(0.0, 400.0), screen, &one), Some(Zone::Left));
        assert_eq!(zone(at(1279.0, 400.0), screen, &one), Some(Zone::Right));
        assert_eq!(zone(at(0.0, 10.0), screen, &one), Some(Zone::TopLeft));
        assert_eq!(zone(at(20.0, 0.0), screen, &one), Some(Zone::TopLeft));
        assert_eq!(zone(at(1270.0, 0.0), screen, &one), Some(Zone::TopRight));
        assert_eq!(zone(at(0.0, 790.0), screen, &one), Some(Zone::BottomLeft));
        assert_eq!(
            zone(at(1279.0, 799.0), screen, &one),
            Some(Zone::BottomRight)
        );
    }

    #[test]
    fn the_middle_and_the_bottom_edge_give_none() {
        let screen = rect(0, 0, 1280, 800);
        let one = [screen];
        assert_eq!(zone(at(640.0, 400.0), screen, &one), None);
        assert_eq!(zone(at(640.0, 799.0), screen, &one), None);
        assert_eq!(zone(at(640.0, 10.0), screen, &one), None);
        // The sides show their place a little before the edge (M8.103).
        assert_eq!(zone(at(15.0, 400.0), screen, &one), Some(Zone::Left));
        assert_eq!(zone(at(1264.0, 400.0), screen, &one), Some(Zone::Right));
        assert_eq!(zone(at(640.0, 7.0), screen, &one), Some(Zone::Top));
        assert_eq!(zone(at(16.0, 400.0), screen, &one), None);
    }

    #[test]
    fn an_edge_another_screen_touches_gives_none() {
        let screen = rect(0, 0, 1280, 800);
        let right = rect(1280, 0, 1920, 1080);
        let two = [screen, right];
        assert_eq!(zone(at(1279.5, 400.0), screen, &two), None, "crosses over");
        assert_eq!(
            zone(at(1279.5, 10.0), screen, &two),
            None,
            "no top right corner"
        );
        assert_eq!(zone(at(1270.0, 0.0), screen, &two), Some(Zone::Top));
        assert_eq!(zone(at(0.0, 400.0), screen, &two), Some(Zone::Left));
        assert_eq!(zone(at(1280.0, 400.0), right, &two), None);
        assert_eq!(zone(at(3199.0, 400.0), right, &two), Some(Zone::Right));
        // Below the smaller screen's bottom the larger one's side is open.
        let short = rect(1280, 0, 1280, 600);
        assert_eq!(
            zone(at(1279.0, 700.0), screen, &[screen, short]),
            Some(Zone::Right)
        );
    }

    #[test]
    fn the_places_fill_the_area_the_panels_leave_without_gaps() {
        let area = rect(0, 32, 1281, 767);
        assert_eq!(place(Zone::Top, area), area);
        assert_eq!(place(Zone::Left, area), rect(0, 32, 640, 767));
        assert_eq!(place(Zone::Right, area), rect(640, 32, 641, 767));
        assert_eq!(place(Zone::TopLeft, area), rect(0, 32, 640, 383));
        assert_eq!(place(Zone::BottomLeft, area), rect(0, 415, 640, 384));
        assert_eq!(place(Zone::BottomRight, area), rect(640, 415, 641, 384));
        assert_eq!(place(Zone::TopRight, area), rect(640, 32, 641, 383));
    }

    #[test]
    fn the_keys_step_from_zone_to_zone_and_back() {
        use Direction as D;
        assert_eq!(step(None, D::Left), Step::To(Zone::Left));
        assert_eq!(step(None, D::Up), Step::To(Zone::Top));
        assert_eq!(
            step(None, D::Down),
            Step::Stay,
            "Super+H minimizes, not this"
        );
        assert_eq!(step(Some(Zone::Left), D::Up), Step::To(Zone::TopLeft));
        assert_eq!(step(Some(Zone::TopLeft), D::Down), Step::To(Zone::Left));
        assert_eq!(step(Some(Zone::Left), D::Down), Step::To(Zone::BottomLeft));
        assert_eq!(
            step(Some(Zone::BottomLeft), D::Right),
            Step::To(Zone::BottomRight)
        );
        assert_eq!(step(Some(Zone::Left), D::Right), Step::Restore);
        assert_eq!(step(Some(Zone::Top), D::Down), Step::Restore);
        assert_eq!(step(Some(Zone::Top), D::Left), Step::To(Zone::Left));
        assert_eq!(step(Some(Zone::Left), D::Left), Step::Stay);
    }

    #[test]
    fn arranging_gives_the_focused_window_the_half_and_shares_the_rest() {
        let area = rect(0, 32, 1281, 767);
        assert_eq!(arrange(Direction::Left, area, 0), vec![]);
        assert_eq!(
            arrange(Direction::Left, area, 1),
            vec![rect(0, 32, 640, 767)]
        );
        assert_eq!(
            arrange(Direction::Left, area, 3),
            vec![
                rect(0, 32, 640, 767),
                rect(640, 32, 641, 383),
                rect(640, 415, 641, 384)
            ]
        );
        assert_eq!(
            arrange(Direction::Right, area, 2),
            vec![rect(641, 32, 640, 767), rect(0, 32, 641, 767)]
        );
        assert_eq!(
            arrange(Direction::Down, area, 3),
            vec![
                rect(0, 416, 1281, 383),
                rect(0, 32, 640, 384),
                rect(640, 32, 641, 384)
            ]
        );
        assert_eq!(arrange(Direction::Up, area, 2)[0], rect(0, 32, 1281, 383));
    }
}

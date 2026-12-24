//! A drag over the empty desktop draws a selection rectangle (roadmap
//! M8.107). The compositor draws it, not shell-ui, because it needs no
//! client's buffer and so shows on the next frame. While it lasts no window
//! hears the pointer: the press had no window under it, so `pointer_over`
//! returns none. shell-ui is told the same rectangle as it changes
//! (`desktop_box`), so a drag over the desktop's files selects them (M8.51).
//!
//! A right press on the desktop, or the menu key (or Shift+F10) while no
//! surface holds the keyboard, asks shell-ui for the desktop's menu at that
//! point through `desktop_menu`.
//!
//! Logs: `desktop selection X,Y WxH` when a drawn selection is let go, and
//! `desktop menu asked for at X,Y` when the menu is asked for.

use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::utils::{Logical, Physical, Point, Rectangle, Size};

use crate::render::Element;
use crate::state::Edel;

/// How far the pointer moves before the rectangle shows, so a click with a
/// shaky hand draws nothing.
const SLOP: f64 = 4.0;
/// How strongly the accent fills the rectangle, and draws its line.
const FILL: f32 = 0.2;
const LINE: f32 = 0.9;

/// A drag over the empty desktop: where it started and where it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    start: Point<f64, Logical>,
    now: Point<f64, Logical>,
    /// Whether the pointer has moved far enough for the rectangle to show.
    shown: bool,
    /// The rectangle shell-ui was last told, in whole pixels.
    told: Rectangle<i32, Logical>,
}

/// The whole pixels between two points.
fn whole(a: Point<f64, Logical>, b: Point<f64, Logical>) -> Rectangle<i32, Logical> {
    let (a, b): (Point<i32, Logical>, Point<i32, Logical>) = (a.to_i32_round(), b.to_i32_round());
    Rectangle::from_extremities((a.x.min(b.x), a.y.min(b.y)), (a.x.max(b.x), a.y.max(b.y)))
}

impl Selection {
    pub fn new(at: Point<f64, Logical>) -> Selection {
        Selection {
            start: at,
            now: at,
            shown: false,
            told: whole(at, at),
        }
    }

    /// Moves the pointer to `at`. The rectangle shows once the pointer has
    /// moved `SLOP` away, and stays shown when it comes back.
    pub fn to(&mut self, at: Point<f64, Logical>) {
        self.now = at;
        if (at.x - self.start.x).abs() >= SLOP || (at.y - self.start.y).abs() >= SLOP {
            self.shown = true;
        }
    }

    /// The rectangle between the start and the pointer, once it shows.
    pub fn rect(&self) -> Option<Rectangle<f64, Logical>> {
        self.shown.then(|| {
            let loc = Point::from((self.start.x.min(self.now.x), self.start.y.min(self.now.y)));
            let size = Size::from((
                (self.start.x - self.now.x).abs(),
                (self.start.y - self.now.y).abs(),
            ));
            Rectangle::new(loc, size)
        })
    }
}

/// The rectangle's fill and its four sides, kept between frames so only a
/// change is drawn.
#[derive(Default)]
pub struct Buffers {
    fill: SolidColorBuffer,
    /// Top, bottom, left and right, in that order.
    sides: [SolidColorBuffer; 4],
}

/// The rectangle's parts in the screen's pixels: the fill first, then the
/// top, bottom, left and right lines, `line` thick. They cover the box
/// between `near` and `far` exactly once and never overlap, since the
/// accent is see-through and an overlap would show as a darker spot. A box
/// thinner than two lines gives the lines what fits and nothing leaves it.
pub fn parts(
    near: Point<i32, Physical>,
    far: Point<i32, Physical>,
    line: i32,
) -> [Rectangle<i32, Physical>; 5] {
    let (x, y) = (near.x, near.y);
    let w = (far.x - near.x).max(0);
    let h = (far.y - near.y).max(0);
    let top = line.min(h).max(0);
    let bottom = line.min(h - top).max(0);
    let left = line.min(w).max(0);
    let right = line.min(w - left).max(0);
    // The sides lie between the top and the bottom lines.
    let middle = h - top - bottom;
    let at = |x: i32, y: i32, w: i32, h: i32| Rectangle::new((x, y).into(), (w, h).into());
    [
        at(x + left, y + top, w - left - right, middle),
        at(x, y, w, top),
        at(x, y + h - bottom, w, bottom),
        at(x, y + top, left, middle),
        at(x + w - right, y + top, right, middle),
    ]
}

impl Edel {
    /// A left press on the empty desktop starts a selection, unless a
    /// program runs (the greeter and a game session have no desktop).
    pub fn begin_selection(&mut self, at: Point<f64, Logical>) {
        if self.program.is_some() {
            return;
        }
        let selection = Selection::new(at);
        self.show_desktop_box(selection.told, false);
        self.selection = Some(selection);
    }

    /// Tells shell-ui the rectangle when it changed, or that it is `done`.
    pub fn tell_selection(&mut self, done: bool) {
        let Some(selection) = self.selection.as_mut().filter(|s| s.shown || done) else {
            return;
        };
        let now = if selection.shown {
            whole(selection.start, selection.now)
        } else {
            selection.told
        };
        if now != selection.told || done {
            selection.told = now;
            self.show_desktop_box(now, done);
        }
    }

    /// Sends the rectangle as the desktop's files count it, when there are
    /// files on the desktop.
    fn show_desktop_box(&self, mut rect: Rectangle<i32, Logical>, done: bool) {
        if let Some((_, origin)) = self.desktop_files() {
            rect.loc -= origin;
            self.links.show_desktop_box(rect, done);
        }
    }

    /// The left button went up: the selection is let go. A rectangle that
    /// was shown is logged, and the screen is drawn again without it.
    pub fn end_selection(&mut self) {
        self.tell_selection(true);
        let Some(selection) = self.selection.take() else {
            return;
        };
        if let Some(rect) = selection.rect() {
            self.dirty = true;
            eprintln!(
                "edel-compositor: desktop selection {},{} {}x{}",
                rect.loc.x.round() as i32,
                rect.loc.y.round() as i32,
                rect.size.w.round() as i32,
                rect.size.h.round() as i32,
            );
        }
    }

    /// The selection's parts on `screen`, in the screen's pixels at `scale`,
    /// for the frame. A rectangle across two screens is drawn on each.
    pub fn selection_elements(
        &mut self,
        screen: Rectangle<i32, Logical>,
        scale: f64,
    ) -> Vec<Element> {
        let Some(rect) = self.selection.and_then(|selection| selection.rect()) else {
            return Vec::new();
        };
        if !rect.overlaps(screen.to_f64()) {
            return Vec::new();
        }
        let size: Size<i32, Physical> = screen.size.to_f64().to_physical(scale).to_i32_round();
        let near: Point<i32, Physical> = (rect.loc - screen.loc.to_f64())
            .to_physical(scale)
            .to_i32_round();
        let far: Point<i32, Physical> = (rect.loc + rect.size.to_point() - screen.loc.to_f64())
            .to_physical(scale)
            .to_i32_round();
        let near = Point::from((near.x.max(0), near.y.max(0)));
        let far = Point::from((far.x.min(size.w), far.y.min(size.h)));
        // At least one physical pixel, so a line shows on a small scale too.
        let line = (1.0 * scale).round().max(1.0) as i32;
        let [r, g, b, _] = self.tokens.accent.rgba();
        let colour = |a: f32| [r * a, g * a, b * a, a];
        let mut out = Vec::new();
        for (i, part) in parts(near, far, line).into_iter().enumerate() {
            if part.size.w <= 0 || part.size.h <= 0 {
                continue;
            }
            let (buffer, a) = match i {
                0 => (&mut self.selection_buffers.fill, FILL),
                _ => (&mut self.selection_buffers.sides[i - 1], LINE),
            };
            buffer.update((part.size.w, part.size.h), colour(a));
            out.push(Element::Border(SolidColorRenderElement::from_buffer(
                buffer,
                (part.loc.x, part.loc.y),
                1.0,
                1.0,
                Kind::Unspecified,
            )));
        }
        out
    }

    /// Asks shell-ui to open the desktop's menu at `at`, in the global
    /// logical space, unless a program runs.
    pub fn ask_desktop_menu(&mut self, at: Point<i32, Logical>) {
        if self.program.is_some() {
            return;
        }
        eprintln!(
            "edel-compositor: desktop menu asked for at {},{}",
            at.x, at.y
        );
        self.links.show_desktop_menu(at.x, at.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Point<f64, Logical> {
        Point::from((x, y))
    }

    #[test]
    fn nothing_shows_under_the_slop_and_it_stays_once_shown() {
        let mut s = Selection::new(at(10.0, 10.0));
        s.to(at(12.0, 12.0));
        assert_eq!(s.rect(), None);
        s.to(at(20.0, 10.0));
        assert!(s.rect().is_some());
        // Back at the start, the rectangle is still there.
        s.to(at(10.0, 10.0));
        assert!(s.rect().is_some());
    }

    #[test]
    fn the_rectangle_is_right_dragged_up_and_left() {
        let mut s = Selection::new(at(100.0, 80.0));
        s.to(at(40.0, 30.0));
        let rect = s.rect().expect("shown");
        assert_eq!(rect.loc, Point::from((40.0, 30.0)));
        assert_eq!(rect.size, Size::from((60.0, 50.0)));
    }

    /// Every pixel of `near`..`far` is covered by exactly one part, and no
    /// part leaves the box.
    fn covers_once(near: Point<i32, Physical>, far: Point<i32, Physical>, line: i32) {
        let parts = parts(near, far, line);
        for part in parts {
            assert!(
                part.loc.x >= near.x && part.loc.y >= near.y,
                "{part:?} leaves the box"
            );
            assert!(part.loc.x + part.size.w <= far.x, "{part:?} leaves the box");
            assert!(part.loc.y + part.size.h <= far.y, "{part:?} leaves the box");
        }
        let mut area = 0;
        for y in near.y..far.y {
            for x in near.x..far.x {
                let covering = parts
                    .iter()
                    .filter(|p| {
                        x >= p.loc.x
                            && x < p.loc.x + p.size.w
                            && y >= p.loc.y
                            && y < p.loc.y + p.size.h
                    })
                    .count();
                assert_eq!(covering, 1, "pixel {x},{y} covered {covering} times");
                area += 1;
            }
        }
        let total: i32 = parts.iter().map(|p| p.size.w * p.size.h).sum();
        assert_eq!(total, area);
    }

    #[test]
    fn parts_cover_the_box_exactly_once() {
        covers_once(Point::from((0, 0)), Point::from((100, 50)), 2);
        covers_once(Point::from((0, 0)), Point::from((3, 3)), 2);
        covers_once(Point::from((0, 0)), Point::from((1, 40)), 1);
    }
}

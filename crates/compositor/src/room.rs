//! Where a floating window goes once its screen changed (roadmap M5.2g's
//! areas, asked by Alimardon on 2026-12-23): a frame is kept with the
//! [`Room`] it was put in, and [`Kept::place`] works out its place in the
//! room there is now, always from the frame a person chose. So a scale or
//! resolution undone gives every window back exactly as it was, however
//! often it changed in between. Pure maths, tested without a display.

use smithay::utils::{Logical, Point, Rectangle, Size};

/// The room windows have on a screen: the area its panels leave them, and
/// the size of the whole screen, which tells a screen that changed from a
/// panel that did.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Room {
    pub area: Rectangle<i32, Logical>,
    /// Empty where it is not known, which counts as unchanged.
    pub screen: Size<i32, Logical>,
}

/// A frame, and the room it was put in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kept {
    pub frame: Rectangle<i32, Logical>,
    pub room: Room,
}

impl Kept {
    pub fn new(frame: Rectangle<i32, Logical>, room: Room) -> Kept {
        Kept { frame, room }
    }

    /// The frame's place in the room `now`. A screen with another scale or
    /// resolution: the same share of the area, so the desktop looks as it
    /// did. A screen turned on its side: its own size, no bigger than the
    /// area, as a share of the other shape would squash it. The same
    /// screen (a panel came, went or moved): its own size where it is.
    /// Always moved just enough to be inside the area.
    pub fn place(&self, now: Room) -> Rectangle<i32, Logical> {
        let (was, is) = (self.room.screen, now.screen);
        let mut frame = self.frame;
        if was != is && !was.is_empty() && !is.is_empty() {
            if (was.w >= was.h) == (is.w >= is.h) {
                frame = crate::snap::refit(frame, self.room.area, now.area);
            }
            frame.size.w = frame.size.w.min(now.area.size.w);
            frame.size.h = frame.size.h.min(now.area.size.h);
        }
        inside(frame, now.area)
    }

    /// Takes `now` as the frame's room when a panel came, went or moved and
    /// the frame stands where it was all the same: a later scale then gives
    /// it its share of the area it is seen in, not of one long gone. A
    /// frame moved aside for the panel keeps its first room and goes back.
    pub fn settle(&mut self, now: Room) {
        if self.room.screen == now.screen && self.place(now) == self.frame {
            self.room = now;
        }
    }
}

/// `frame` moved just enough to be inside `area`; one bigger than the area
/// keeps its top left corner there, where its bar is.
pub fn inside(
    mut frame: Rectangle<i32, Logical>,
    area: Rectangle<i32, Logical>,
) -> Rectangle<i32, Logical> {
    let max_x = area.loc.x + (area.size.w - frame.size.w).max(0);
    let max_y = area.loc.y + (area.size.h - frame.size.h).max(0);
    frame.loc.x = frame.loc.x.clamp(area.loc.x, max_x);
    frame.loc.y = frame.loc.y.clamp(area.loc.y, max_y);
    frame
}

/// Where the pointer at `at` goes once the screens that lay at `was` lie
/// at `now`: the same place on the glass of its own screen, so it stays
/// where the hand left it. Unmoved where that screen lies as it did, went,
/// or was never known.
pub fn same_glass(
    at: Point<f64, Logical>,
    was: &[(String, Rectangle<i32, Logical>)],
    now: &[(String, Rectangle<i32, Logical>)],
) -> Point<f64, Logical> {
    let Some((name, old)) = was.iter().find(|(_, s)| s.to_f64().contains(at)) else {
        return at;
    };
    let Some((_, new)) = now.iter().find(|(n, _)| n == name) else {
        return at;
    };
    if old == new || new.is_empty() {
        return at;
    }
    let along = |at: f64, old: (i32, i32), new: (i32, i32)| {
        f64::from(new.0) + (at - f64::from(old.0)) / f64::from(old.1) * f64::from(new.1)
    };
    Point::from((
        along(at.x, (old.loc.x, old.size.w), (new.loc.x, new.size.w)),
        along(at.y, (old.loc.y, old.size.h), (new.loc.y, new.size.h)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn the_pointer_stays_where_it_is_on_the_glass() {
        let screens = |list: &[(&str, Rectangle<i32, Logical>)]| -> Vec<_> {
            list.iter().map(|(n, s)| (n.to_string(), *s)).collect()
        };
        let one = screens(&[("a", rect(0, 0, 1280, 800))]);
        let twice = screens(&[("a", rect(0, 0, 640, 400))]);
        let at = Point::from((1000.0, 300.0));
        assert_eq!(same_glass(at, &one, &twice), (500.0, 150.0).into());
        assert_eq!(
            same_glass((500.0, 150.0).into(), &twice, &one),
            at,
            "undone"
        );
        assert_eq!(same_glass(at, &one, &one), at, "nothing changed");
        assert_eq!(same_glass(at, &[], &one), at, "the first screen");
        // It follows its own screen, wherever that lies now.
        let two = screens(&[("a", rect(0, 0, 640, 400)), ("b", rect(640, 0, 1280, 800))]);
        let moved = screens(&[
            ("a", rect(0, 0, 1280, 800)),
            ("b", rect(1280, 0, 1280, 800)),
        ]);
        assert_eq!(
            same_glass((740.0, 80.0).into(), &two, &moved),
            (1380.0, 80.0).into()
        );
        let gone = screens(&[("a", rect(0, 0, 640, 400))]);
        assert_eq!(
            same_glass((740.0, 80.0).into(), &two, &gone),
            (740.0, 80.0).into()
        );
    }

    /// A screen of `w` by `h` with a 48 px panel along its bottom.
    fn room(w: i32, h: i32) -> Room {
        Room {
            area: rect(0, 0, w, h - 48),
            screen: (w, h).into(),
        }
    }

    #[test]
    fn a_scale_keeps_each_windows_share_and_undone_gives_it_back() {
        // Settings on the family PC's 1024x768 screen, filling its width,
        // then the scale at 125 percent (Alimardon's photo, 2026-12-23).
        let wide = Kept::new(rect(0, 0, 1024, 700), room(1024, 768));
        let at_125 = room(819, 614);
        let place = wide.place(at_125);
        assert_eq!((place.loc.x, place.size.w), (0, 819));
        assert!(at_125.area.contains_rect(place), "{place:?}");
        assert_eq!(wide.place(room(1024, 768)), wide.frame);
        // In the middle, it stays in the middle.
        let half = Kept::new(rect(256, 180, 512, 360), room(1024, 768));
        assert_eq!(
            half.place(Room {
                area: rect(0, 0, 512, 360),
                screen: (512, 384).into()
            }),
            rect(128, 90, 256, 180)
        );
    }

    #[test]
    fn a_turned_screen_keeps_a_windows_size_where_it_fits() {
        let kept = Kept::new(rect(600, 100, 900, 600), room(1920, 1080));
        let turned = room(1080, 1920);
        assert_eq!(kept.place(turned), rect(180, 100, 900, 600));
        let wide = Kept::new(rect(100, 100, 1700, 600), room(1920, 1080));
        assert_eq!(wide.place(turned), rect(0, 100, 1080, 600));
        assert_eq!(wide.place(room(1920, 1080)), wide.frame);
    }

    #[test]
    fn a_panel_never_resizes_a_window() {
        let kept = Kept::new(rect(100, 100, 600, 400), room(1280, 800));
        let two_panels = Room {
            area: rect(64, 32, 1216, 720),
            screen: (1280, 800).into(),
        };
        assert_eq!(kept.place(two_panels), kept.frame);
        let corner = Kept::new(rect(0, 0, 600, 400), room(1280, 800));
        assert_eq!(corner.place(two_panels), rect(64, 32, 600, 400));
        // Classic's panel along the bottom after a bar along the top: the
        // window stood still, so a scale takes its share of what is left
        // above the panel; one the bar had moved aside goes back instead.
        let top = Room {
            area: rect(0, 40, 1280, 760),
            screen: (1280, 800).into(),
        };
        let mut still = Kept::new(rect(721, 117, 302, 229), top);
        let bottom = Room {
            area: rect(0, 0, 1280, 760),
            screen: (1280, 800).into(),
        };
        still.settle(bottom);
        let half = Room {
            area: rect(0, 0, 640, 360),
            screen: (640, 400).into(),
        };
        assert_eq!(still.place(half), rect(361, 55, 151, 109));
        still.settle(half);
        assert_eq!(still.place(bottom), still.frame);
        let mut aside = Kept::new(rect(0, 0, 600, 400), bottom);
        aside.settle(top);
        assert_eq!(aside.room, bottom);
        // A screen whose size is not known counts as the same one.
        let unknown = Kept::new(rect(10, 10, 300, 200), Room::default());
        assert_eq!(unknown.place(room(1280, 800)), unknown.frame);
    }
}

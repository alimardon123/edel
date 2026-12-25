//! A window's parts in the screen's own pixels: where its title bar and its
//! border go round its content. Every part is measured from the content's
//! pixels, never rounded on its own, so at 125 or 150 percent the parts
//! still meet: rounded apart, two neighbours missed each other by a pixel
//! and what lay below showed as a hairline. Pure maths, tested without a
//! display.

use smithay::utils::{Logical, Physical, Point, Rectangle, Size};

use crate::frame::Insets;

/// `length` logical pixels in a screen's pixels.
pub fn px(length: i32, scale: f64) -> i32 {
    (f64::from(length) * scale).round() as i32
}

/// Whether `length` ends on a whole pixel at `scale`. An app's last row or
/// column that does not is often painted half see-through (GTK's is).
pub fn whole(length: i32, scale: f64) -> bool {
    let at = f64::from(length) * scale;
    (at - at.round()).abs() < 1e-3
}

/// Where the parts go, in a screen's pixels; a part a window does not have
/// is empty.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Parts {
    /// The title bar, with the border's top and the bar's part of its sides.
    pub bar: Rectangle<i32, Physical>,
    pub left: Rectangle<i32, Physical>,
    /// The right side and the bottom reach a pixel below the content where
    /// that ends inside one, so a see-through end shows them, not what lies
    /// under the window. A maximized window has them for that alone.
    pub right: Rectangle<i32, Physical>,
    pub bottom: Rectangle<i32, Physical>,
    /// Whether the right side or the bottom reaches below the content.
    pub under: bool,
}

/// The parts round `content`, whose size is `size` in logical pixels, on a
/// screen of `screen` pixels at `scale`. A frame that ends one pixel short
/// of the screen's right edge, as no whole logical size fills it, takes
/// that pixel too.
pub fn parts(
    content: Rectangle<i32, Physical>,
    size: Size<i32, Logical>,
    insets: Insets,
    scale: f64,
    screen: Size<i32, Physical>,
) -> Parts {
    let (x, y) = (content.loc.x, content.loc.y);
    let (w, h) = (content.size.w, content.size.h);
    let [head, side, foot] = [insets.top, insets.side, insets.bottom].map(|n| px(n, scale));
    let under_right = i32::from(!whole(size.w, scale));
    let under_bottom = i32::from(!whole(size.h, scale));
    let end = x + w + side;
    let short = i32::from(!whole(1, scale) && x >= 0 && end + 1 == screen.w);
    let rect = |x, y, w: i32, h: i32| {
        if w <= 0 || h <= 0 {
            return Rectangle::default();
        }
        Rectangle::new(Point::from((x, y)), Size::from((w, h)))
    };
    Parts {
        bar: rect(x - side, y - head, w + 2 * side + short, head),
        left: rect(x - side, y, side, h),
        right: rect(x + w - under_right, y, side + under_right + short, h),
        bottom: rect(
            x - side,
            y + h - under_bottom,
            w + 2 * side + short,
            foot + under_bottom,
        ),
        under: under_right + under_bottom > 0,
    }
}

/// The part of a surface tree drawn at `origin` that may be taken as solid,
/// from its window's `geometry` (logical, in the tree): `content` without
/// the pixels an edge ends inside.
pub fn solid(
    content: Rectangle<i32, Physical>,
    geometry: Rectangle<i32, Logical>,
    scale: f64,
) -> Rectangle<i32, Physical> {
    let cut = |at: i32| i32::from(!whole(at, scale));
    let (left, top) = (cut(geometry.loc.x), cut(geometry.loc.y));
    let right = cut(geometry.loc.x + geometry.size.w);
    let bottom = cut(geometry.loc.y + geometry.size.h);
    Rectangle::new(
        content.loc + Point::from((left, top)),
        Size::from((
            (content.size.w - left - right).max(0),
            (content.size.h - top - bottom).max(0),
        )),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Insets = Insets {
        top: 29,
        side: 2,
        bottom: 2,
        bar: 28,
    };

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Physical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    /// The pixels a window at `x`, `y` of `w` by `h` logical has.
    fn content(x: i32, y: i32, w: i32, h: i32, scale: f64) -> Rectangle<i32, Physical> {
        rect(px(x, scale), px(y, scale), px(w, scale), px(h, scale))
    }

    #[test]
    fn at_a_whole_scale_the_parts_are_the_frame() {
        let got = parts(
            content(102, 129, 300, 200, 1.0),
            (300, 200).into(),
            FRAME,
            1.0,
            (1280, 800).into(),
        );
        assert_eq!(got.bar, rect(100, 100, 304, 29));
        assert_eq!(got.left, rect(100, 129, 2, 200));
        assert_eq!(got.right, rect(402, 129, 2, 200));
        assert_eq!(got.bottom, rect(100, 329, 304, 2));
    }

    #[test]
    fn at_every_scale_the_parts_meet_and_the_line_is_even() {
        for step in 120..=360 {
            let scale = f64::from(step) / 120.0;
            for n in 0..40 {
                let (x, y, w, h) = (40 + n, 60 + 3 * n, 200 + n, 101 + n);
                let inside = content(x, y, w, h, scale);
                let got = parts(inside, (w, h).into(), FRAME, scale, (9999, 9999).into());
                let line = px(2, scale);
                let end = inside.loc + inside.size;
                assert_eq!(got.bar.loc.y + got.bar.size.h, inside.loc.y);
                assert_eq!(got.left.loc.y, inside.loc.y);
                assert_eq!(got.left.loc.x + got.left.size.w, inside.loc.x);
                assert_eq!(got.left.size.w, line);
                assert!(got.right.loc.x <= end.x && got.bottom.loc.y <= end.y);
                assert_eq!(got.right.loc.x + got.right.size.w, end.x + line);
                assert_eq!(got.bottom.loc.y + got.bottom.size.h, end.y + line);
                for part in [got.bar, got.bottom] {
                    assert_eq!(part.loc.x, inside.loc.x - line);
                    assert_eq!(part.loc.x + part.size.w, end.x + line);
                }
            }
        }
    }

    #[test]
    fn a_maximized_window_reaches_the_screens_edge_and_has_no_line() {
        let bar = FRAME.maximized();
        // 1280 pixels at 1.75 are 731.4 logical, so 731 end at 1279.
        let got = parts(
            content(0, 28, 731, 389, 1.75),
            (731, 389).into(),
            bar,
            1.75,
            (1280, 800).into(),
        );
        assert_eq!(got.bar, rect(0, 0, 1280, 49));
        assert_eq!(got.left, Rectangle::default());
        assert_eq!(got.right.loc.x + got.right.size.w, 1280);
        // At a whole scale, or where it ends on a pixel, there is nothing.
        for (w, scale) in [(1280, 1.0), (1024, 1.25)] {
            let got = parts(
                content(0, 28, w, 572, scale),
                (w, 572).into(),
                bar,
                scale,
                (1280, 800).into(),
            );
            assert_eq!(got.right, Rectangle::default());
            assert_eq!(got.bottom, Rectangle::default());
        }
    }

    #[test]
    fn an_end_inside_a_pixel_is_not_solid() {
        let whole = |w, h| Rectangle::from_size(Size::<i32, Logical>::from((w, h)));
        let pixels = rect(10, 20, 1280, 698);
        assert_eq!(solid(pixels, whole(853, 465), 1.5), rect(10, 20, 1279, 697));
        assert_eq!(solid(pixels, whole(852, 464), 1.5), pixels);
        assert_eq!(solid(pixels, whole(853, 465), 1.0), pixels);
    }
}

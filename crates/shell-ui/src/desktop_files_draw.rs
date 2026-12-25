//! How the desktop's files look (M8.51): each a picture and up to two lines
//! of its name in its slot, a light under the pointer, the accent behind a
//! selected one, and the line a name is typed in. The name's ink follows
//! the wallpaper right behind it, with a soft edge in the other shade, so
//! it reads on any picture. Drawing only, tested without a display.

use edel::draw::{fill, mix};
use edel::tokens::{Colour, Tokens, contrast};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::name_field::NameField;
use crate::paint::{self, Text};
use crate::popup::{self, Rect};

/// The room above the icon and between it and the name.
const TOP: f32 = 7.0;
const GAP: f32 = 4.0;
/// The room a name keeps at each side of its slot.
const SIDE: f32 = 5.0;
/// How strongly a cut file is drawn until it is pasted, and one a drag
/// carries.
pub const CUT: f32 = 0.45;
pub const HELD: f32 = 0.8;
/// How wide the line a name is typed in may grow.
pub const FIELD_WIDE: f32 = 260.0;

/// One file as it is drawn.
pub struct Shown<'a> {
    /// Its slot, from the drawing's corner.
    pub at: Rect,
    /// The name's lines, already cut to the slot.
    pub lines: &'a [String],
    /// Its icon, drawn at the size it is shown at, or its small picture.
    pub picture: Option<&'a Pixmap>,
    /// Whether `picture` is what the file shows, which gets a frame.
    pub preview: bool,
    pub link: bool,
    pub chosen: bool,
    pub hover: bool,
    /// How strongly it is drawn, 0 to 1.
    pub strength: f32,
    /// Where the keys are, shown by a ring.
    pub lead: bool,
    /// The wallpaper right behind its name.
    pub behind: Colour,
}

/// The height of one line of a name.
pub fn line_height(tokens: &Tokens) -> f32 {
    (tokens.panel_text_size as f32 * 1.25).ceil()
}

/// `name` in at most two lines that fit a slot `wide`: at spaces where it
/// has them, else where the line is full; the second is cut with an
/// ellipsis when drawn.
pub fn lines(name: &str, wide: f32, tokens: &Tokens, text: &mut Text) -> Vec<String> {
    let size = tokens.panel_text_size as f32;
    let room = wide - 2.0 * SIDE;
    popup::wrap(name, 2, room, |s| text.line(s, size).width)
}

/// Where the picture of a file lies in its slot `at`.
pub fn picture_at(at: &Rect, icon: f32) -> Rect {
    Rect::new(at.x + (at.w - icon) / 2.0, at.y + TOP, icon, icon)
}

/// Where the line a name is typed in lies for the slot `at`, kept inside
/// `0..wide`: as wide as the slot, and wider as what is `typed` grows.
pub fn field_at(at: &Rect, icon: f32, wide: f32, typed: f32, tokens: &Tokens) -> Rect {
    let w = (typed + 24.0).clamp(at.w, FIELD_WIDE).min(wide);
    let x = (at.x + (at.w - w) / 2.0).clamp(GAP, (wide - w - GAP).max(GAP));
    let y = at.y + TOP + icon + GAP - 3.0;
    Rect::new(x, y, w, line_height(tokens) + 8.0)
}

/// `c` seen through at `a`, 0 to 1.
fn thin(c: Colour, a: f32) -> Colour {
    Colour { a, ..c }
}

/// Black or white, whichever reads better over `behind`, and the other.
fn inks(behind: Colour, tokens: &Tokens) -> (Colour, Colour) {
    let (light, dark) = (tokens.backdrop_text, tokens.backdrop_deep);
    if contrast(light, behind) >= contrast(dark, behind) {
        (light, dark)
    } else {
        (dark, light)
    }
}

/// Draws one file into `pixmap` at scale `s`, its icon `icon` big.
pub fn file(pixmap: &mut Pixmap, one: &Shown, icon: f32, tokens: &Tokens, text: &mut Text, s: f32) {
    let at = one.at;
    let (ink, edge) = inks(one.behind, tokens);
    // The light ends under the name, whether it has one line or two.
    let tall = TOP + icon + GAP + one.lines.len().max(1) as f32 * line_height(tokens) + TOP;
    let inner = Rect::new(at.x + 1.0, at.y + 1.0, at.w - 2.0, tall.min(at.h - 2.0));
    let round = tokens.radius_control as f32 * s;
    let light = match (one.chosen, one.hover) {
        (true, over) => Some(thin(tokens.accent, if over { 0.34 } else { 0.26 })),
        (false, true) => Some(thin(ink, 0.12)),
        _ => None,
    };
    if let Some(light) = light {
        let (x, y, w, h) = inner.device(s);
        fill(pixmap, x, y, w, h, round, light);
    }
    if one.lead {
        paint::outline(pixmap, inner.device(s), round, s, tokens.accent);
    }
    let strength = one.strength;
    let place = picture_at(&at, icon);
    if let Some(picture) = one.picture {
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        // Centred, and a small picture stands on the icons' ground.
        let x = (place.x * s + (icon * s - w) / 2.0).round();
        let y = (place.y * s + (icon * s - h) / 2.0).round();
        if one.preview && strength == 1.0 {
            framed(pixmap, picture, (x, y, w, h), tokens, s);
        } else {
            let faint = PixmapPaint {
                opacity: strength,
                ..PixmapPaint::default()
            };
            let still = Transform::identity();
            pixmap.draw_pixmap(x as i32, y as i32, picture.as_ref(), &faint, still, None);
        }
    }
    if one.link {
        let side = 16.0;
        let (x, y) = (place.x - 1.0, place.y + icon - side + 1.0);
        let corner = (x * s, y * s);
        fill(
            pixmap,
            corner.0,
            corner.1,
            side * s,
            side * s,
            tokens.radius_small as f32 * s,
            tokens.panel,
        );
        let inset = 2.0 * s;
        paint::icon(
            pixmap,
            "link",
            12.0 * s,
            corner.0 + inset,
            corner.1 + inset,
            tokens.panel_text,
        );
    }
    name(pixmap, one, icon, (ink, edge), strength, tokens, text, s);
}

/// What a picture shows, as a small print: rounded, in a thin light frame
/// that lifts it off any wallpaper.
fn framed(
    pixmap: &mut Pixmap,
    picture: &Pixmap,
    (x, y, w, h): (f32, f32, f32, f32),
    tokens: &Tokens,
    s: f32,
) {
    let round = tokens.radius_small as f32 * s;
    let shade = thin(tokens.backdrop_deep, 0.10);
    for (by, drop, colour) in [
        (3.5, 1.5, shade),
        (2.5, 1.0, shade),
        (1.5, 0.0, tokens.backdrop_text),
    ] {
        let (by, drop) = (by * s, drop * s);
        let (x, y, w, h) = (x - by, y - by + drop, w + 2.0 * by, h + 2.0 * by);
        fill(pixmap, x, y, w, h, round + by, colour);
    }
    paint::rounded_picture(pixmap, picture, (x, y, w, h), round);
}

/// The name under the picture, on the accent when the file is selected.
#[allow(clippy::too_many_arguments)]
fn name(
    pixmap: &mut Pixmap,
    one: &Shown,
    icon: f32,
    (ink, edge): (Colour, Colour),
    strength: f32,
    tokens: &Tokens,
    text: &mut Text,
    s: f32,
) {
    let (size, step) = (tokens.panel_text_size as f32 * s, line_height(tokens));
    let top = one.at.y + TOP + icon + GAP;
    let room = (one.at.w - 2.0 * SIDE) * s;
    let mut lines: Vec<_> = one
        .lines
        .iter()
        .map(|line| text.fit(line, size, room))
        .collect();
    let ink = if one.chosen { tokens.accent_text } else { ink };
    if one.chosen {
        let wide = lines.iter().map(|l| l.width).fold(0.0, f32::max) + 8.0 * s;
        fill(
            pixmap,
            (one.at.x + one.at.w / 2.0) * s - wide / 2.0,
            (top - 1.0) * s,
            wide,
            (lines.len() as f32 * step + 2.0) * s,
            tokens.radius_small as f32 * s,
            tokens.accent,
        );
    }
    for (i, line) in lines.iter_mut().enumerate() {
        let x = (one.at.x + one.at.w / 2.0) * s - line.width / 2.0;
        let y = popup::middle(top + i as f32 * step, step, size, s);
        if !one.chosen {
            // The soft edge: the line drawn faint a pixel to each side.
            for (dx, dy) in [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0), (0.0, 1.6)] {
                text.draw_faint(
                    pixmap,
                    line,
                    (x + dx * s, y + dy * s),
                    edge,
                    0.22 * strength,
                );
            }
        }
        text.draw_faint(pixmap, line, (x, y), ink, strength);
    }
}

/// Draws the line a name is typed in at `at`: the text, what is selected and
/// the caret, moved along so the caret is always in sight. `wrong` rings it
/// in red, as for a name that is taken.
pub fn field(
    pixmap: &mut Pixmap,
    at: Rect,
    field: &NameField,
    wrong: bool,
    tokens: &Tokens,
    text: &mut Text,
    s: f32,
) {
    let (x, y, w, h) = at.device(s);
    let round = tokens.radius_control as f32 * s;
    fill(pixmap, x, y, w, h, round, tokens.panel);
    let ring = if wrong {
        tokens.terminal.red
    } else {
        tokens.accent
    };
    paint::outline(pixmap, (x, y, w, h), round, 2.0 * s, ring);
    let size = tokens.panel_text_size as f32 * s;
    let inset = 8.0 * s;
    let Some(mut inside) = Pixmap::new((w - 2.0 * inset).max(1.0) as u32, h.max(1.0) as u32) else {
        return;
    };
    let room = inside.width() as f32;
    let mut along = |to: usize| match to {
        0 => 0.0,
        _ => text.line(&field.text[..to], size).width,
    };
    let (from, to) = field.chosen();
    let (from, to, caret) = (along(from), along(to), along(field.caret));
    let whole = along(field.text.len());
    // Short names stand in the middle, as under the icon.
    let shift = if whole <= room {
        (room - whole) / 2.0
    } else {
        (room - 2.0 * s - caret).min(0.0)
    };
    let mid = (h - size * 1.4) / 2.0;
    if to > from {
        let light = mix(tokens.panel, tokens.accent, 0.35);
        fill(
            &mut inside,
            from + shift,
            mid,
            to - from,
            size * 1.4,
            2.0 * s,
            light,
        );
    }
    let mut line = text.line(&field.text, size);
    let y0 = popup::middle(0.0, at.h, size, s);
    text.draw(&mut inside, &mut line, shift, y0, tokens.panel_text);
    fill(
        &mut inside,
        caret + shift,
        mid,
        (1.5 * s).max(1.0),
        size * 1.4,
        0.0,
        tokens.panel_text,
    );
    pixmap.draw_pixmap(
        (x + inset) as i32,
        y as i32,
        inside.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use edel::tokens::Scheme;

    fn colour(v: f32) -> Colour {
        Colour {
            r: v,
            g: v,
            b: v,
            a: 1.0,
        }
    }

    #[test]
    fn a_name_is_dark_on_a_light_wallpaper_and_light_on_a_dark_one() {
        for scheme in [Scheme::Light, Scheme::Dark] {
            let tokens = Tokens::built_in_scheme(scheme);
            for (behind, dark) in [(0.95, true), (0.1, false)] {
                let (ink, _) = inks(colour(behind), &tokens);
                assert_eq!(ink.r < 0.5, dark, "{scheme:?} over {behind}");
                assert!(contrast(ink, colour(behind)) >= 4.5);
            }
        }
    }

    #[test]
    fn a_long_name_takes_two_lines_and_a_short_one_one() {
        let tokens = Tokens::built_in();
        let mut text = Text::load(&tokens.font);
        assert_eq!(lines("Work", 96.0, &tokens, &mut text).len(), 1);
        let two = lines(
            "Letter to the school about it.odt",
            96.0,
            &tokens,
            &mut text,
        );
        assert_eq!(two.len(), 2);
        let long = lines("IMG_20261224_170102_burst.jpg", 96.0, &tokens, &mut text);
        assert_eq!(long.len(), 2, "broken where the line is full");
    }

    #[test]
    fn the_typing_line_stays_on_the_screen() {
        let tokens = Tokens::built_in();
        let first = Rect::new(12.0, 12.0, 96.0, 100.0);
        let at = field_at(&first, 48.0, 1280.0, 900.0, &tokens);
        assert_eq!((at.x, at.w), (GAP, FIELD_WIDE));
        let at = field_at(&first, 48.0, 1280.0, 20.0, &tokens);
        assert_eq!((at.x, at.w), (first.x, first.w), "a short name keeps to it");
        let last = Rect::new(1180.0, 12.0, 96.0, 100.0);
        assert_eq!(
            field_at(&last, 48.0, 1280.0, 900.0, &tokens).right(),
            1280.0 - GAP
        );
    }
}

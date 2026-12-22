//! The start screen's pictures (M8.97): Plymouth's theme in the splash
//! feature (`features/splash/usr/share/plymouth/themes/edel/`) shows them
//! from the boot runlevel until the login screen. They are drawn here,
//! with the lock screen's own backdrop and the tokens, so the start screen
//! is the login screen's backdrop with a spinner on it and the login
//! screen comes over it without a jump; the test checks the files against
//! this drawing, and `EDEL_WRITE_DOCS=1 cargo test -p edel-shell-ui
//! splash` writes them afresh after a change to either. Only the test
//! uses it, so the program carries none of it.
#![cfg(test)]

use crate::{lock, paint};
use edel::tokens::{Colour, Tokens};
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// Where the theme's pictures live in the repository.
const DIR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../features/splash/usr/share/plymouth/themes/edel"
);

/// The backdrop's size, the VM tests' and the look's screen: Plymouth
/// scales it to every screen (`ScaleBackgroundImage`).
const BACKDROP: (u32, u32) = (1280, 800);

/// The spinner's frames: one turn in 36, which Plymouth plays at its
/// own pace, about one turn a second.
const FRAMES: u32 = 36;

/// The spinner's square, its ring's radius and its stroke, in pixels.
const SPINNER: u32 = 52;
const RING: f32 = 20.0;
const STROKE: f32 = 3.5;

/// How far the moving arc's tail reaches behind its head, a share of a
/// turn, and how strongly the faint whole ring shows under it.
const TAIL: f32 = 0.6;
const TRACK: f32 = 0.08;

/// Every picture the theme reads, by its file name: the backdrop, the
/// spinner's frames, and the password field's parts Plymouth needs to
/// load the theme at all (`entry.png`, `bullet.png`, `lock.png`), though
/// it never asks, as the data partition is unlocked before it starts.
fn pictures(tokens: &Tokens) -> Vec<(String, Pixmap)> {
    let mut all = vec![("background.png".to_string(), backdrop(tokens))];
    for frame in 0..FRAMES {
        all.push((
            format!("throbber-{:04}.png", frame + 1),
            spinner(frame, tokens.backdrop_text),
        ));
    }
    all.push(("entry.png".into(), entry(tokens)));
    all.push(("bullet.png".into(), dot(8, tokens.backdrop_text)));
    all.push(("lock.png".into(), icon("lock", 18, tokens.backdrop_text)));
    all.push((
        "capslock.png".into(),
        icon("caps-lock", 18, tokens.backdrop_text),
    ));
    all
}

/// The lock screen's backdrop, as the login screen draws it.
fn backdrop(tokens: &Tokens) -> Pixmap {
    let mut pixmap = Pixmap::new(BACKDROP.0, BACKDROP.1).expect("the backdrop's size");
    lock::backdrop(&mut pixmap, tokens);
    pixmap
}

/// One frame of the spinner in `colour`: the faint whole ring, and over it
/// an arc whose round head turns clockwise from the top, `frame` of
/// [`FRAMES`] of a turn on, its tail fading to nothing behind it.
fn spinner(frame: u32, colour: Colour) -> Pixmap {
    let turn = std::f32::consts::TAU;
    let head = turn * frame as f32 / FRAMES as f32;
    let centre = SPINNER as f32 / 2.0;
    let tip = (centre + RING * head.sin(), centre - RING * head.cos());
    coverage(SPINNER, SPINNER, colour, |x, y| {
        let (dx, dy) = (x - centre, y - centre);
        let cap = ((x - tip.0).powi(2) + (y - tip.1).powi(2)).sqrt() <= STROKE / 2.0;
        if cap {
            return 1.0;
        }
        if ((dx * dx + dy * dy).sqrt() - RING).abs() > STROKE / 2.0 {
            return 0.0;
        }
        let at = dx.atan2(-dy).rem_euclid(turn);
        let behind = (head - at).rem_euclid(turn) / turn;
        let arc = if behind <= TAIL {
            (1.0 - behind / TAIL).powf(1.6)
        } else {
            0.0
        };
        arc.max(TRACK)
    })
}

/// A round dot `px` across: a typed character in the password field.
fn dot(px: u32, colour: Colour) -> Pixmap {
    let r = px as f32 / 2.0;
    coverage(px, px, colour, |x, y| {
        if (x - r).powi(2) + (y - r).powi(2) <= r * r {
            1.0
        } else {
            0.0
        }
    })
}

/// The password field: the lock screen's glass.
fn entry(tokens: &Tokens) -> Pixmap {
    let (w, h) = (280.0, 36.0);
    let mut pixmap = Pixmap::new(w as u32, h as u32).expect("the field's size");
    paint::glass(&mut pixmap, (0.0, 0.0, w, h), h / 2.0, 1.0, tokens);
    pixmap
}

/// The shell's icon `name`, `px` square.
fn icon(name: &str, px: u32, colour: Colour) -> Pixmap {
    let mut pixmap = Pixmap::new(px, px).expect("the icon's size");
    paint::icon(&mut pixmap, name, px as f32, 0.0, 0.0, colour);
    pixmap
}

/// A `w` by `h` picture of `colour`, each pixel as opaque as the share of
/// its 16 samples `alpha` gives, smoothing every edge.
fn coverage(w: u32, h: u32, colour: Colour, alpha: impl Fn(f32, f32) -> f32) -> Pixmap {
    let mut pixmap = Pixmap::new(w, h).expect("a picture's size");
    let pixels = pixmap.pixels_mut();
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0.0;
            for sy in 0..4 {
                for sx in 0..4 {
                    let at = |p: u32, s: u32| p as f32 + (s as f32 + 0.5) / 4.0;
                    sum += alpha(at(x, sx), at(y, sy));
                }
            }
            let a = (sum / 16.0 * colour.a).clamp(0.0, 1.0);
            let channel = |c: f32| (c * a * 255.0).round() as u8;
            pixels[(y * w + x) as usize] = PremultipliedColorU8::from_rgba(
                channel(colour.r),
                channel(colour.g),
                channel(colour.b),
                (a * 255.0).round() as u8,
            )
            .expect("premultiplied");
        }
    }
    pixmap
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn the_start_screens_pictures_are_drawn_from_the_tokens() {
        let (tokens, _) = edel::tokens::load(edel::tokens::Scheme::Dark);
        let write = std::env::var_os("EDEL_WRITE_DOCS").is_some();
        let mut stale = Vec::new();
        for (name, pixmap) in pictures(&tokens) {
            let path = Path::new(DIR).join(&name);
            if write {
                pixmap.save_png(&path).expect("writing a picture");
                continue;
            }
            match Pixmap::load_png(&path) {
                Ok(saved) if saved.data() == pixmap.data() => {}
                _ => stale.push(name),
            }
        }
        assert!(
            stale.is_empty(),
            "the start screen's pictures differ from their drawing: {stale:?}; \
             write them with EDEL_WRITE_DOCS=1 cargo test -p edel-shell-ui splash"
        );
    }
}

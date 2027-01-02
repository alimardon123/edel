//! For an app's tests: its window drawn without a screen in the desktop's own
//! fonts, and kept as a picture in `out/look/` to look at while designing it.

use std::path::Path;
use std::time::Duration;

use cpui::FontSpec;
use cpui_test::{Harness, Setup};

use crate::Look;

/// A window of this size, light or dark, with twice the pixels.
pub fn setup(look: &Look, dark: bool, (width, height): (f32, f32)) -> Setup {
    let (light, night) = look.themes();
    let tokens = look.tokens(false);
    let mut fonts = cpui_test::fonts();
    fonts.ui = vec![FontSpec::Name(tokens.font.clone())];
    fonts.mono = vec![FontSpec::Name(tokens.monospace.clone())];
    let setup = Setup::new().size(width, height).scale(2.0).fonts(fonts);
    setup.theme(if dark { night } else { light })
}

/// Lets the window's threads work for a moment and draws what they said.
pub fn wait<A: cpui::App>(harness: &mut Harness<A>, millis: u64) {
    for _ in 0..millis.div_ceil(20) {
        std::thread::sleep(Duration::from_millis(20));
        harness.advance(Duration::from_millis(20));
    }
}

/// Keeps what the window shows now as `out/look/NAME.png`.
pub fn keep<A: cpui::App>(harness: &Harness<A>, name: &str) {
    let shot = harness.snapshot();
    let mut out = tiny_skia::Pixmap::new(shot.width, shot.height).expect("a window of some size");
    for (pixel, colour) in out.pixels_mut().iter_mut().zip(&shot.pixels) {
        let [_, r, g, b] = colour.to_be_bytes();
        *pixel = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).expect("a solid colour");
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/look");
    std::fs::create_dir_all(&folder).expect("out/look can be made");
    let file = folder.join(format!("{name}.png"));
    out.save_png(file).expect("the picture can be written");
}

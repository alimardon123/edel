//! The message that the panel stopped working (M8.56, second part). When
//! the compositor gives up on shell-ui after its crashes (`shellui.rs`),
//! nobody is left stranded: the compositor draws a small glass panel
//! itself, centred 48 px from the top of every screen and over the
//! windows, the lock screen and a game alike. It says what to press
//! (Super+Shift+Escape, `restart_shell`, which starts shell-ui again) and
//! where the reason is, as Cinnamon does. The panel is painted once for
//! each scale, from the tokens and the glass that `frame_rate.rs` shares,
//! and kept in `ShellUi::notice`.

use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::MemoryRenderBufferRenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::output::Output;
use smithay::utils::{Physical, Point, Rectangle, Size};
use tiny_skia::Pixmap;

use edel::tokens::{Colour, Tokens};
use edel_compositor::frame::Text;
use edel_compositor::messages;

use crate::frame_rate::glass_panel;
use crate::glance::painted;
use crate::render::{Drawn, Element};
use crate::state::Edel;

/// The panel's width and its place from the top, logical pixels.
const WIDTH: f32 = 420.0;
const TOP: f64 = 48.0;
const PAD: f32 = 16.0;
/// The title's size, the two lines' under it, and the gaps.
const TITLE: f32 = 22.0;
const LINE: f32 = 13.0;
const TITLE_GAP: f32 = 8.0;
const LINE_GAP: f32 = 6.0;

impl Edel {
    /// The message over `output` while the compositor has given up on
    /// shell-ui (M8.56). Nothing otherwise, and nothing before the text
    /// font loads.
    pub fn stranded_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        scale: f64,
    ) -> Vec<Drawn> {
        if !self.shell_ui.given_up {
            return Vec::new();
        }
        let shows = format!("{scale}");
        if !self.shell_ui.notice.iter().any(|p| p.shows == shows) {
            let Some(text) = self.text.as_mut() else {
                return Vec::new();
            };
            let Some(pixmap) = paint(scale as f32, &self.tokens, text) else {
                return Vec::new();
            };
            self.shell_ui.notice.push(painted(shows.clone(), &pixmap));
        }
        let Some(picture) = self.shell_ui.notice.iter().find(|p| p.shows == shows) else {
            return Vec::new();
        };
        let Some(mode) = output.current_mode() else {
            return Vec::new();
        };
        // Centred across the screen's physical pixels.
        let pixels = (f64::from(picture.pixels.0), f64::from(picture.pixels.1));
        let x = ((f64::from(mode.size.w) - pixels.0) / 2.0).round().max(0.0);
        let at = Point::<f64, Physical>::from((x, TOP * scale));
        let size = Size::<f64, Physical>::from(pixels)
            .to_logical(scale)
            .to_i32_round();
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            &picture.buffer,
            None,
            Some(Rectangle::from_size(pixels.into())),
            Some(size),
            Kind::Unspecified,
        ) {
            Ok(element) => vec![Drawn::Plain(Element::Bar(element))],
            Err(e) => {
                eprintln!("edel-compositor: drawing the stopped panel's message failed: {e}");
                Vec::new()
            }
        }
    }
}

/// The message at `scale`: its title, the key that starts shell-ui again
/// and where the reason is, each centred in the panel.
fn paint(scale: f32, tokens: &Tokens, text: &mut Text) -> Option<Pixmap> {
    let s = scale;
    let (w, pad) = ((WIDTH * s).ceil(), PAD * s);
    let lines = [
        (messages::STRANDED_RESTART, LINE),
        (messages::STRANDED_LOG, LINE),
    ];
    // The height: the title's line, then the two lines, each under the last.
    let mut y = pad;
    y += TITLE * s * 1.3 + TITLE_GAP * s;
    y += lines.len() as f32 * (LINE * s * 1.5 + LINE_GAP * s);
    let h = (y - LINE_GAP * s + pad).ceil();
    let mut pixmap = Pixmap::new(w as u32, h as u32)?;
    glass_panel(&mut pixmap, tokens, s)?;
    let ink = tokens.backdrop_text;
    let dim = Colour {
        a: ink.a * 0.7,
        ..ink
    };
    let mut top = pad;
    text.set_size(TITLE * s);
    let title = messages::STRANDED_TITLE;
    let x = ((w - text.width(title)) / 2.0).round();
    text.draw_on(&mut pixmap, title, x, (top + text.ascent()).round(), ink);
    top += TITLE * s * 1.3 + TITLE_GAP * s;
    for (line, size) in lines {
        text.set_size(size * s);
        let x = ((w - text.width(line)) / 2.0).round();
        text.draw_on(&mut pixmap, line, x, (top + text.ascent()).round(), dim);
        top += size * s * 1.5 + LINE_GAP * s;
    }
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_paints_its_panel_at_each_scale() {
        let Ok(mut text) = Text::load("Inter", 12.0) else {
            return;
        };
        for scale in [1.0, 2.0] {
            let pixmap = paint(scale, &Tokens::built_in(), &mut text).unwrap();
            assert_eq!(pixmap.width(), (WIDTH * scale).ceil() as u32);
            // The panel, not the screen, at its middle near the top.
            let middle = pixmap.pixel(pixmap.width() / 2, 4).unwrap();
            assert!(middle.alpha() > 200);
        }
    }

    #[test]
    fn each_line_fits_inside_the_panel() {
        let Ok(mut text) = Text::load("Inter", 12.0) else {
            return;
        };
        let room = WIDTH - 2.0 * PAD;
        text.set_size(TITLE);
        assert!(text.width(messages::STRANDED_TITLE) <= room);
        text.set_size(LINE);
        for line in [messages::STRANDED_RESTART, messages::STRANDED_LOG] {
            assert!(text.width(line) <= room, "{line} is too wide");
        }
    }
}

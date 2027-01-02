//! What our small CPUI apps share (ADR-004's small apps decision): the
//! toolkit's theme made of the design tokens, as Settings' style is, icons
//! drawn once and kept, and the parts more than one app is made of. An app
//! takes its colours, corners, text size and icons from here, so one change
//! of the tokens restyles them all.

#[cfg(feature = "files")]
pub mod board;
pub mod buttons;
#[cfg(feature = "files")]
pub mod exchange;
pub mod keys;
pub mod menu;
#[cfg(feature = "pictures")]
pub mod pictures;
#[cfg(test)]
mod tests;

use std::collections::HashMap;

use cpui::{Bitmap, Color, FontSpec, Options, Theme, Ui};
use edel::app_icons::{Icons, Picture};
use edel::tokens::{Colour, FILL, SECOND_TEXT, Scheme, TEXT_CONTRAST, Tokens};

/// Between a card's edge and what is in it, logical pixels.
pub const PAD: f32 = 13.0;
/// The text size the window's heights and widths are drawn for.
const DRAWN_AT: f32 = 13.0;

/// A height or width at the theme's text size: a person's larger text, or
/// a release's, gets its room everywhere.
pub fn grown(theme: &Theme, size: f32) -> f32 {
    (size * theme.font_size / DRAWN_AT).round()
}

pub fn colour(colour: Colour) -> Color {
    let [r, g, b, a] = colour.bytes();
    Color::hex(u32::from_be_bytes([0, r, g, b])).alpha(f32::from(a) / 255.0)
}

/// The toolkit's theme in one scheme.
pub fn theme(tokens: &Tokens) -> Theme {
    let base = match tokens.scheme {
        Scheme::Dark => Theme::dark(),
        Scheme::Light => Theme::light(),
    };
    let text = colour(tokens.title_text);
    let card = colour(tokens.card);
    let themed = base
        .with_font_size(tokens.text_size as f32)
        .with_accent(colour(tokens.accent));
    let control = grown(&themed, 30.0);
    // A list's row, never lower than its text needs.
    let row = (tokens.row as f32).max(grown(&themed, 30.0));
    Theme {
        background: colour(tokens.window),
        foreground: text,
        // Solid also where a card is glass: a tile lies on its own edge.
        surface: colour(tokens.window).mix(card.alpha(1.0), card.a),
        muted: text.alpha(FILL),
        muted_foreground: colour(tokens.window).mix(text, SECOND_TEXT),
        border: colour(tokens.line),
        border_strong: text.alpha(0.16),
        accent_foreground: colour(tokens.accent_text),
        secondary: text.alpha(FILL),
        secondary_foreground: text,
        danger: colour(danger(tokens)),
        radius_sm: tokens.radius_small as f32,
        radius: tokens.radius_control as f32,
        radius_lg: tokens.radius_window as f32,
        control_height: control,
        row_height: row,
        ..themed
    }
}

/// The red of words and icons about what is gone, so as readable as any others.
pub fn danger(tokens: &Tokens) -> Colour {
    edel::tokens::nearest_passing(tokens.title_close_hover, tokens.card, TEXT_CONTRAST)
}

/// The look of both schemes, and every picture drawn so far.
pub struct Look {
    tokens: [Tokens; 2],
    apps: Icons,
    drawn: HashMap<(String, u32, [u8; 4]), Option<Bitmap>>,
}

impl Look {
    /// The look the settings ask for now.
    pub fn read() -> Look {
        let read = |place: std::path::PathBuf| std::fs::read_to_string(place).ok();
        let machine = read(edel::places::machine_settings());
        let person = edel::places::person_settings().and_then(read);
        let icons = edel::settings::icon_theme_in(machine.as_deref(), person.as_deref());
        Look {
            tokens: [Scheme::Light, Scheme::Dark].map(|s| edel::tokens::on_this_machine(s).0),
            apps: Icons::new(edel::apps::data_dirs(), &icons),
            drawn: HashMap::new(),
        }
    }

    /// The release's own look, the same on every machine, for an app's
    /// tests. `icons` holds the apps' icons the tests make up.
    pub fn built_in(icons: Vec<std::path::PathBuf>) -> Look {
        Look {
            tokens: [Scheme::Light, Scheme::Dark].map(Tokens::built_in_scheme),
            apps: Icons::new(icons, "hicolor"),
            drawn: HashMap::new(),
        }
    }

    /// The same look with other tokens, as a new release or a person has.
    pub fn changed(mut self, change: impl Fn(&mut Tokens)) -> Look {
        self.tokens.iter_mut().for_each(change);
        self
    }

    pub fn tokens(&self, dark: bool) -> &Tokens {
        &self.tokens[usize::from(dark)]
    }

    /// Light and dark, for the toolkit to pick from.
    pub fn themes(&self) -> (Theme, Theme) {
        (theme(&self.tokens[0]), theme(&self.tokens[1]))
    }

    /// A window's options with the look in them: both themes and the
    /// desktop's fonts.
    pub fn options(&self, title: &str, app_id: &str) -> Options {
        let (light, dark) = self.themes();
        let tokens = self.tokens(false);
        Options::new(title)
            .app_id(app_id)
            .themes(light, dark)
            .font(FontSpec::Name(tokens.font.clone()))
            .mono_font(FontSpec::Name(tokens.monospace.clone()))
    }

    /// One of our own icons in a colour.
    pub fn icon(&mut self, ui: &mut Ui<'_>, name: &str, size: u32, colour: Colour) {
        let picture = self.bitmap(ui, name, size, colour);
        show(ui, picture.as_ref(), size);
    }

    /// The same icon as a picture, for a button or a menu to draw; none
    /// where it could not be drawn.
    pub fn bitmap(&mut self, ui: &Ui<'_>, name: &str, size: u32, colour: Colour) -> Option<Bitmap> {
        let px = pixels(ui, size);
        self.drawn
            .entry((name.to_string(), px, colour.bytes()))
            .or_insert_with(|| {
                let mask = edel::icons::mask(name, px)?;
                let [r, g, b, _] = colour.bytes();
                let rgba = mask.pixels().iter().flat_map(|p| [r, g, b, p.alpha()]);
                Bitmap::from_rgba(mask.width(), mask.height(), rgba.collect::<Vec<u8>>())
            })
            .clone()
    }

    /// An app's own icon, by its name in the icon theme or its path; false
    /// where there is none to draw.
    pub fn file_icon(&mut self, ui: &mut Ui<'_>, icon: &str, size: u32) -> bool {
        let px = pixels(ui, size);
        let apps = &mut self.apps;
        let picture = (self.drawn)
            .entry((icon.to_string(), px, [0; 4]))
            .or_insert_with(|| drawn(apps.get(icon, px)?));
        if picture.is_some() {
            show(ui, picture.as_ref(), size);
        }
        picture.is_some()
    }

    /// An app's own icon, or our sign for an app that has none.
    pub fn app_icon(&mut self, ui: &mut Ui<'_>, icon: Option<&str>, size: u32) {
        if !icon.is_some_and(|icon| self.file_icon(ui, icon, size)) {
            let ink = self.tokens(ui.theme().is_dark()).title_text;
            self.icon(ui, "app-generic", size, ink);
        }
    }
}

/// A picture `edel` drew, for the toolkit to show.
pub fn drawn(picture: &Picture) -> Option<Bitmap> {
    let rgba = picture.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Bitmap::from_rgba(picture.width(), picture.height(), rgba.collect::<Vec<u8>>())
}

/// How many of the screen's pixels `size` is.
pub fn pixels(ui: &Ui<'_>, size: u32) -> u32 {
    (size as f32 * ui.scale_factor()).round().max(1.0) as u32
}

/// The picture, or as much room where it could not be drawn.
pub fn show(ui: &mut Ui<'_>, picture: Option<&Bitmap>, size: u32) {
    match picture {
        Some(bitmap) => {
            ui.image(bitmap).w(size).h(size);
        }
        None => ui.row().w(size).h(size).children(|_| {}),
    }
}

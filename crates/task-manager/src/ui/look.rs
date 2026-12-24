//! The toolkit's look from our own: its theme made of the design tokens, as
//! Settings' style is, and icons drawn once and kept.

use std::collections::HashMap;

use cpui::{Bitmap, Color, FontWeight, Theme, Ui};
use edel::app_icons::Icons;
use edel::tokens::{Colour, FILL, SECOND_TEXT, Scheme, TEXT_CONTRAST, Tokens};

use crate::model::{Group, Section};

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
        // Red words, so as readable as any others.
        danger: colour(edel::tokens::nearest_passing(
            tokens.title_close_hover,
            tokens.card,
            TEXT_CONTRAST,
        )),
        radius_sm: tokens.radius_small as f32,
        radius: tokens.radius_control as f32,
        radius_lg: tokens.radius_window as f32,
        control_height: control,
        row_height: row,
        ..themed
    }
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

    /// The release's own look, the same on every machine, for the tests.
    /// `icons` holds the apps' icons the tests make up.
    #[cfg(test)]
    pub fn built_in(icons: Vec<std::path::PathBuf>) -> Look {
        Look {
            tokens: [Scheme::Light, Scheme::Dark].map(Tokens::built_in_scheme),
            apps: Icons::new(icons, "hicolor"),
            drawn: HashMap::new(),
        }
    }

    /// The same look with other tokens, as a new release or a person has.
    #[cfg(test)]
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

    /// One of our own icons in a colour.
    pub fn icon(&mut self, ui: &mut Ui<'_>, name: &str, size: u32, colour: Colour) {
        let px = pixels(ui, size);
        let picture = self
            .drawn
            .entry((name.to_string(), px, colour.bytes()))
            .or_insert_with(|| {
                let mask = edel::icons::mask(name, px)?;
                let [r, g, b, _] = colour.bytes();
                let rgba = mask.pixels().iter().flat_map(|p| [r, g, b, p.alpha()]);
                Bitmap::from_rgba(mask.width(), mask.height(), rgba.collect::<Vec<u8>>())
            });
        show(ui, picture.as_ref(), size);
    }

    /// An app's own icon; ours for the system's parts and for programs
    /// without one.
    pub fn app_icon(&mut self, ui: &mut Ui<'_>, group: &Group, size: u32) {
        let px = pixels(ui, size);
        if let Some(icon) = &group.icon {
            let apps = &mut self.apps;
            let picture = (self.drawn)
                .entry((icon.clone(), px, [0; 4]))
                .or_insert_with(|| {
                    let pixmap = apps.get(icon, px)?;
                    let rgba = pixmap.pixels().iter().flat_map(|p| {
                        let c = p.demultiply();
                        [c.red(), c.green(), c.blue(), c.alpha()]
                    });
                    Bitmap::from_rgba(pixmap.width(), pixmap.height(), rgba.collect::<Vec<u8>>())
                });
            if picture.is_some() {
                show(ui, picture.as_ref(), size);
                return;
            }
        }
        let own = match (group.section, group.key.as_str()) {
            (_, "system:desktop") => "page-workspaces",
            (_, "system:sound") => "page-sound",
            (_, "system:typing") => "page-region",
            (_, "system:others") => "person",
            (Section::System, _) => "gear",
            _ => return letter(ui, &group.name, size),
        };
        let muted = self.tokens(ui.theme().is_dark()).title_text_unfocused;
        self.icon(ui, own, size, muted);
    }
}

/// A program without an icon: its first letter on a quiet square.
fn letter(ui: &mut Ui<'_>, name: &str, size: u32) {
    let first: String = name
        .chars()
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    let t = ui.theme();
    let square = ui
        .row()
        .w(size)
        .h(size)
        .rounded(t.radius_sm)
        .bg(t.foreground.alpha(0.1));
    square.items_center().justify_center().children(|ui| {
        ui.text(first)
            .text_size(t.font_size - 2.0)
            .font_weight(FontWeight(650))
            .text_color(t.muted_foreground);
    });
}

fn pixels(ui: &Ui<'_>, size: u32) -> u32 {
    (size as f32 * ui.scale_factor()).round().max(1.0) as u32
}

/// The picture, or as much room where it could not be drawn.
fn show(ui: &mut Ui<'_>, picture: Option<&Bitmap>, size: u32) {
    match picture {
        Some(bitmap) => {
            ui.image(bitmap).w(size).h(size);
        }
        None => ui.row().w(size).h(size).children(|_| {}),
    }
}

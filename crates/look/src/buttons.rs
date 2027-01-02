//! The shades our apps' controls are drawn in, the round button with one of
//! our icons, and the ground a few of them lie on.

use cpui::accesskit::Role;
use cpui::{Color, IconName, IconSource, Response, Theme, Ui};
use edel::tokens::{Colour, Scheme, Tokens};

use crate::{Look, colour, grown};

/// The colours made of the tokens, as the desktop's stylesheets make them.
#[derive(Clone, Copy)]
pub struct Shades {
    pub ink: Colour,
    pub quiet: Color,
    /// The same for an icon, which is drawn solid.
    pub quiet_ink: Colour,
    pub hover: Color,
    pub press: Color,
    pub chosen: Color,
    pub chosen_line: Color,
    pub line: Color,
    /// A card, and what buttons lie on.
    pub card: Color,
    /// The chosen one of a few buttons, and its icon.
    pub raised: Color,
    pub raised_ink: Colour,
    pub accent: Colour,
    pub on_accent: Colour,
}

impl Shades {
    pub fn of(tokens: &Tokens) -> Shades {
        let text = colour(tokens.title_text);
        let accent = colour(tokens.accent);
        let (raised, raised_ink) = match tokens.scheme {
            Scheme::Light => (colour(tokens.window).mix(accent, 0.2), tokens.accent),
            Scheme::Dark => (colour(tokens.title_button_hover), tokens.title_text),
        };
        Shades {
            ink: tokens.title_text,
            quiet: text.alpha(0.6),
            quiet_ink: tokens.title_text.towards(tokens.control(), 0.4),
            hover: text.alpha(0.07),
            press: text.alpha(0.12),
            chosen: accent.alpha(0.17),
            chosen_line: accent.alpha(0.38),
            line: colour(tokens.line),
            card: colour(tokens.control()),
            raised,
            raised_ink,
            accent: tokens.accent,
            on_accent: tokens.accent_text,
        }
    }
}

/// How a round button stands.
#[derive(Clone, Copy, PartialEq)]
pub enum Stand {
    /// It can be pressed.
    Free,
    /// It is on, and lies on a ground of its own.
    On,
    /// It cannot be pressed now.
    Off,
    /// It can be pressed and lies on the accent.
    OnAccent,
}

/// A round button with one of our icons. Its label is its tooltip and what a
/// screen reader says.
///
/// ```ignore
/// if Round::new("plus", tr("New tab")).show(ui, look).clicked() { ... }
/// ```
#[must_use = "a button is drawn by `show`"]
pub struct Round<'a> {
    icon: &'a str,
    label: &'a str,
    size: f32,
    sign: Option<u32>,
    stand: Stand,
    ink: Option<Colour>,
}

/// Under this size a button is a small one, in a row or a tab.
const SMALL: f32 = 28.0;

impl<'a> Round<'a> {
    pub fn new(icon: &'a str, label: &'a str) -> Round<'a> {
        Round {
            icon,
            label,
            size: 30.0,
            sign: None,
            stand: Stand::Free,
            ink: None,
        }
    }

    /// How wide it is at the usual text size; 30 unless it is said.
    pub fn size(self, size: f32) -> Self {
        Round { size, ..self }
    }

    /// How large its icon is; what suits its size unless it is said.
    pub fn sign(self, sign: u32) -> Self {
        let sign = Some(sign);
        Round { sign, ..self }
    }

    pub fn stand(self, stand: Stand) -> Self {
        Round { stand, ..self }
    }

    /// Its icon in a colour of its own, in place of what its stand gives.
    pub fn ink(self, ink: Colour) -> Self {
        let ink = Some(ink);
        Round { ink, ..self }
    }

    pub fn show(self, ui: &mut Ui<'_>, look: &mut Look) -> Response {
        let whole = ui.theme();
        let shades = Shades::of(look.tokens(whole.is_dark()));
        let size = grown(&whole, self.size);
        let ink = self.ink.unwrap_or(match self.stand {
            Stand::On => shades.raised_ink,
            Stand::OnAccent => shades.on_accent,
            Stand::Free | Stand::Off => shades.ink,
        });
        let small = size < SMALL;
        let sign = self.sign.unwrap_or(if small { 12 } else { 16 });
        let picture = look.bitmap(ui, self.icon, sign, ink);
        let picture = picture.map_or(IconSource::Named(IconName::Plus), IconSource::Bitmap);
        let theme = Theme {
            radius: size / 2.0,
            radius_sm: size / 2.0,
            control_height: size,
            control_height_sm: size,
            ..whole
        };
        let ground = match self.stand {
            Stand::On => shades.raised,
            _ => Color::hex(0).alpha(0.0),
        };
        ui.row().rounded(size / 2.0).bg(ground).children(|ui| {
            ui.with_theme(theme, |ui| {
                let button = ui.button(self.label).ghost().icon(picture).icon_only();
                let button = if small { button.small() } else { button };
                let button = button.disabled(self.stand == Stand::Off);
                let button = button.aria_role(Role::Button).tooltip(self.label);
                button.response()
            })
        })
    }
}

/// A few round buttons on one ground, `tall` at the usual text size and with
/// `gap` between them.
pub fn pill<R>(
    ui: &mut Ui<'_>,
    shades: &Shades,
    (tall, gap): (f32, i32),
    inside: impl FnOnce(&mut Ui<'_>) -> R,
) -> R {
    let tall = grown(&ui.theme(), tall);
    let row = ui.row().h(tall).px(3).gap(gap).rounded(tall / 2.0);
    row.bg(shades.card).items_center().children(inside)
}

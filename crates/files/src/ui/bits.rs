//! The small pieces the window is made of: its shades, a round button, a
//! button with words, a row of the side list.

use cpui::accesskit::Role;
use cpui::{Color, IconName, IconSource, Response, Theme, Ui};
use edel::i18n::tr;
use edel::tokens::{Colour, Scheme, Tokens};
use edel_look::{Look, colour, grown};

use crate::tags::{Tag, Tags};

/// The round buttons and an icon's size in one.
pub const ROUND: f32 = 34.0;
pub const ICON: u32 = 16;

/// The colours made of the tokens, as Files' stylesheet makes them.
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
    /// The places' card and what buttons lie on.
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

/// How a round button stands: it can be pressed, it is on, or neither.
#[derive(Clone, Copy, PartialEq)]
pub enum Stand {
    Free,
    On,
    Off,
    /// It can be pressed and lies on the accent.
    OnAccent,
}

/// A button with one of our icons, `size` wide, round in a pill.
pub fn round(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    label: &str,
    size: f32,
    stand: Stand,
) -> Response {
    let whole = ui.theme();
    let shades = Shades::of(look.tokens(whole.is_dark()));
    let size = grown(&whole, size);
    let ink = match stand {
        Stand::On => shades.raised_ink,
        Stand::OnAccent => shades.on_accent,
        _ => shades.ink,
    };
    let small = size < 28.0;
    let picture = look.bitmap(ui, icon, if small { 12 } else { ICON }, ink);
    let picture = picture.map_or(IconSource::Named(IconName::Plus), IconSource::Bitmap);
    let theme = Theme {
        radius: size / 2.0,
        radius_sm: size / 2.0,
        control_height: size,
        control_height_sm: size,
        ..whole
    };
    let ground = if stand == Stand::On {
        shades.raised
    } else {
        Color::hex(0).alpha(0.0)
    };
    ui.row().rounded(size / 2.0).bg(ground).children(|ui| {
        ui.with_theme(theme, |ui| {
            let button = ui.button(label).ghost().icon(picture).icon_only();
            let button = if small { button.small() } else { button };
            let button = button.disabled(stand == Stand::Off);
            button.aria_role(Role::Button).tooltip(label).response()
        })
    })
}

/// A few round buttons on one ground.
pub fn pill<R>(ui: &mut Ui<'_>, shades: &Shades, inside: impl FnOnce(&mut Ui<'_>) -> R) -> R {
    let tall = grown(&ui.theme(), ROUND);
    let row = ui.row().h(tall).px(3).gap(1).rounded(tall / 2.0);
    row.bg(shades.card).items_center().children(inside)
}

/// A short line between tools.
pub fn part(ui: &mut Ui<'_>, shades: &Shades) {
    let line = ui.row().w(1).h(18).mx(6).bg(shades.line);
    line.children(|_| {});
}

/// A row of the side list, chosen in the accent. `end` is kept free for what
/// lies on its right.
pub fn place(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    name: &str,
    on: bool,
    aimed: bool,
    end: f32,
) -> Response {
    let theme = ui.theme();
    let shades = Shades::of(look.tokens(theme.is_dark()));
    let tall = grown(&theme, 34.0);
    ui.stack().w_fill().h(tall).children(|ui| {
        let ground = ui.canvas(cpui::Sizing::FILL, tall).pointer_events_none();
        ground.paint(|p| {
            let (w, h) = p.size();
            if on {
                p.rounded(
                    cpui::Rect::new(0.0, 0.0, w, h),
                    h / 2.0,
                    colour(shades.accent),
                );
            } else if aimed {
                p.rounded(cpui::Rect::new(0.0, 0.0, w, h), h / 2.0, shades.chosen_line);
            }
        });
        let ink = if on { shades.on_accent } else { shades.ink };
        ui.row()
            .fill()
            .pl(17)
            .pr(17.0 + end)
            .gap(12)
            .items_center()
            .children(|ui| {
                look.icon(ui, icon, ICON, ink);
                ui.text(name).text_color(colour(ink)).truncate();
            });
        // Over the words, which would keep the press to themselves.
        let row = ui.canvas(cpui::Sizing::FILL, tall).focusable();
        row.aria_role(Role::Link).aria_label(name).paint(|p| {
            let (w, h) = p.size();
            if p.response().hovered() && !on {
                p.rounded(cpui::Rect::new(0.0, 0.0, w, h), h / 2.0, shades.hover);
            }
        })
    })
}

/// How wide a tag's dot is beside a name.
const DOT: f32 = 9.0;

/// The dots of a file's tags with room `after` them, which say their names to a screen reader.
pub fn dots(ui: &mut Ui<'_>, tags: Tags, after: f32) {
    if !tags.any() {
        return;
    }
    let size = grown(&ui.theme(), DOT);
    let row = ui.row().gap(4).pr(after).items_center();
    row.children(|ui| {
        for tag in tags.each() {
            let dot = ui.canvas(size, size).pointer_events_none();
            let dot = dot.aria_role(Role::Image).aria_label(tag.words());
            dot.paint(|p| {
                let (w, h) = p.size();
                let whole = cpui::Rect::new(0.0, 0.0, w, h);
                p.rounded(whole, h / 2.0, colour(tag.colour()));
            });
        }
    });
}

/// A line of all the tags to press, those `on` with a ring; the one pressed.
pub fn all_dots(ui: &mut Ui<'_>, shades: &Shades, on: Tags, role: Role) -> Option<Tag> {
    let size = grown(&ui.theme(), 24.0);
    let mut out = None;
    for tag in Tag::ALL {
        let ring = on.has(tag);
        let dot = ui.canvas(size, size).focusable().aria_role(role);
        let said = if ring { tr("on") } else { tr("off") };
        let dot = dot.aria_label(tag.words()).aria_value(said).paint(|p| {
            let (w, h) = p.size();
            let round = |p: &mut cpui::Painter<'_>, less: f32, ink| {
                let whole = cpui::Rect::new(less, less, w - 2.0 * less, h - 2.0 * less);
                p.rounded(whole, h / 2.0 - less, ink);
            };
            let ink = colour(tag.colour());
            if ring {
                round(p, 1.0, ink);
                round(p, 3.0, shades.card);
            } else if p.response().hovered() || p.response().focused() {
                round(p, 1.0, shades.press);
            }
            round(p, 5.0, ink);
        });
        if dot.clicked() {
            out = Some(tag);
        }
    }
    out
}

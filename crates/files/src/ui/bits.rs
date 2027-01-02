//! The small pieces the window is made of: a short line between tools, a row
//! of the side list, the dots of tags.

use cpui::accesskit::Role;
use cpui::{Response, Ui};
use edel::i18n::tr;
use edel_look::buttons::Shades;
use edel_look::{Look, colour, grown};

use crate::tags::{Tag, Tags};

/// The round buttons and an icon's size in one.
pub const ROUND: f32 = 34.0;
pub const ICON: u32 = 16;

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

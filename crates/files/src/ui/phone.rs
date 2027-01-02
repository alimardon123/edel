//! The window on a phone: a title in place of the path, what matters at the
//! bottom, where a thumb reaches, and the tools only once files are chosen.

use cpui::accesskit::Role;
use cpui::{FontWeight, Rect, Response, Sizing, Ui};
use edel::i18n::tr;
use edel_look::buttons::{Round, Shades, pill};
use edel_look::{Look, colour, grown};

use super::bits::ROUND;
use super::keys::Do;
use super::tab::Where;
use super::{Go, Window};
use crate::places;

/// A window narrower than this is laid out as on a phone.
pub(super) const PHONE: f32 = 480.0;
/// The round buttons are for a thumb here.
const THUMB: f32 = 34.0;

impl Window {
    /// What stands over the files: a large title and a search field on the
    /// home page, else the way back and the folder's name.
    pub(super) fn phone_head(&mut self, ui: &mut Ui<'_>) -> (Option<Do>, Option<Go>) {
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        // An open search has a way back, over the page too.
        let finding = self.tab().is_some_and(|tab| tab.find.is_some());
        let page = self.on_page() && !finding;
        let (mut out, mut go) = (None, None);
        let bar = ui.row().w_fill().px(16).pt(14).gap(10).items_center();
        bar.children(|ui| {
            let tab = self.tab();
            let (name, size) = match tab {
                _ if page => (tr("Files").to_owned(), 1.9),
                Some(_) if finding => (tr("Search").to_owned(), 1.3),
                Some(tab) => (self.called(&tab.at), 1.3),
                None => (String::new(), 1.3),
            };
            let back = self.tab().is_some_and(|tab| tab.can_go(false));
            if !page {
                let way = circle(ui, &mut self.look, "chevron-left", tr("Back"), &shades);
                if way.clicked() {
                    match (finding, back) {
                        (true, _) => out = Some(Do::Find),
                        (_, true) => out = Some(Do::Back),
                        _ => go = Some(Go::Here(Where::Home)),
                    }
                }
            }
            ui.row().w_fill().pl(4).children(|ui| {
                let title = ui.text(&name).text_size(theme.font_size * size);
                title.font_weight(FontWeight(700)).truncate();
            });
            if !page && !finding {
                let find = circle(ui, &mut self.look, "search", tr("Search"), &shades);
                if find.clicked() {
                    out = Some(Do::Find);
                }
            }
            let more = circle(ui, &mut self.look, "more", tr("Menu"), &shades);
            out = self.menu(ui, &more).or(out.take());
        });
        if page {
            let tall = grown(&theme, 42.0);
            let line = ui.row().w_fill().px(16).pt(12);
            let field = line.children(|ui| {
                ui.stack().w_fill().h(tall).children(|ui| {
                    let ground = ui.row().fill().px(16).gap(12).items_center();
                    ground.rounded(tall / 2.0).bg(shades.card).children(|ui| {
                        self.look.icon(ui, "search", 16, shades.ink);
                        ui.text(tr("Search")).text_color(shades.quiet);
                    });
                    over(ui, tr("Search"), tall, tall / 2.0, Role::Button, &shades)
                })
            });
            if field.clicked() {
                out = Some(Do::Find);
            }
        }
        (out, go)
    }

    /// The bottom: what to do with the chosen files, else the three places a
    /// person goes to most.
    pub(super) fn phone_foot(&mut self, ui: &mut Ui<'_>) -> (Option<Do>, Option<Go>) {
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let chosen = self.tab().map_or(0, |tab| tab.chosen.len());
        let (mut out, mut go) = (None, None);
        if chosen > 0 && !self.on_page() {
            let all = match self.in_trash() {
                true => vec![
                    ("undo", tr("Put back"), Do::PutBack),
                    ("trash", tr("Delete"), Do::Delete),
                ],
                false => vec![
                    ("copy", tr("Copy"), Do::Copy),
                    ("cut", tr("Cut"), Do::Cut),
                    ("edit", tr("Rename"), Do::Rename),
                    ("trash", tr("Trash"), Do::ToTrash),
                ],
            };
            let all: Vec<_> = all
                .into_iter()
                .map(|(icon, name, what)| (icon, name, self.can(&what).then_some(what)))
                .collect();
            let tall = grown(&theme, 58.0);
            let line = ui.row().w_fill().px(14).pt(4).pb(12);
            line.children(|ui| {
                let bar = ui.row().w_fill().h(tall).px(18).items_center();
                bar.rounded(tall / 2.0).bg(shades.card).children(|ui| {
                    let count = ui.text(chosen.to_string());
                    let count = count.text_size(theme.font_size * 1.2);
                    count.font_weight(FontWeight(700));
                    for (icon, name, what) in all {
                        let ink = match what {
                            Some(_) => shades.ink,
                            None => shades.quiet_ink,
                        };
                        let pressed = mark(ui, &mut self.look, icon, name, ink, &shades);
                        if pressed.clicked() && what.is_some() {
                            out = what;
                        }
                    }
                });
            });
            return (out, go);
        }
        ui.row()
            .w_fill()
            .h(1)
            .mx(14)
            .bg(shades.line)
            .children(|_| {});
        let at = self.tab().map(|tab| tab.at.clone());
        let browse = Where::Folder(places::home());
        ui.row().w_fill().px(14).py(4).children(|ui| {
            for (icon, name, to) in [
                ("home", tr("Home"), Where::Home),
                ("folder", tr("Browse"), browse),
                ("clock", tr("Recent"), Where::Recent),
            ] {
                let on = match (&at, &to) {
                    (Some(Where::Folder(_)), Where::Folder(_)) => true,
                    (at, to) => at.as_ref() == Some(to),
                };
                let ink = if on { shades.accent } else { shades.quiet_ink };
                if mark(ui, &mut self.look, icon, name, ink, &shades).clicked() {
                    go = Some(Go::Here(to));
                }
            }
        });
        (out, go)
    }
}

fn circle(ui: &mut Ui<'_>, look: &mut Look, icon: &str, name: &str, shades: &Shades) -> Response {
    pill(ui, shades, (ROUND, 1), |ui| {
        Round::new(icon, name).size(THUMB - 6.0).show(ui, look)
    })
}

/// An icon with its name under it, as wide as there is room for.
fn mark(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    name: &str,
    ink: edel::tokens::Colour,
    shades: &Shades,
) -> Response {
    let theme = ui.theme();
    let tall = grown(&theme, 50.0);
    ui.stack().w_fill().h(tall).children(|ui| {
        ui.column().fill().center().gap(4).children(|ui| {
            look.icon(ui, icon, 18, ink);
            let name = ui.text(name).text_size(theme.font_size - 2.0);
            name.text_color(colour(ink)).truncate();
        });
        over(ui, name, tall, 12.0, Role::Button, shades)
    })
}

/// What takes the press for what it lies over.
fn over(
    ui: &mut Ui<'_>,
    name: &str,
    tall: f32,
    corner: f32,
    role: Role,
    shades: &Shades,
) -> Response {
    let whole = ui.canvas(Sizing::FILL, tall).focusable();
    whole.aria_role(role).aria_label(name).paint(|p| {
        let (w, h) = p.size();
        if p.response().hovered() {
            p.rounded(Rect::new(0.0, 0.0, w, h), corner, shades.hover);
        }
    })
}

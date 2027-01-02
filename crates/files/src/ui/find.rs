//! The search's own rows: the field, and under it what narrows the search.

use cpui::accesskit::Role;
use cpui::{IconSource, Response, Theme, Ui};
use edel::i18n::{tr, trf};
use edel_look::buttons::{Round, Shades, Stand};
use edel_look::menu::wide;
use edel_look::{Look, colour, grown};

use super::Window;
use super::bits::ROUND;
use super::menu;
use super::tab::Where;
use crate::places;
use crate::seek::{Age, Big, Group, Reach};
use crate::tags::Tag;

impl Window {
    pub(super) fn find_bar(&mut self, ui: &mut Ui<'_>) {
        let theme = ui.theme();
        let tall = grown(&theme, ROUND);
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let Some((name, at)) = self.tab().map(|tab| (self.called(&tab.at), tab.at.clone())) else {
            return;
        };
        let (kept, mut keep) = (self.is_kept(), false);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let extra = tab.twice() && tab.extra().next().is_some();
        let mut choose = false;
        let Some(find) = &mut tab.find else { return };
        let going = find.going;
        let was = find.want.clone();
        let mut done = false;
        ui.row()
            .w_fill()
            .px(14)
            .pt(10)
            .gap(10)
            .items_center()
            .children(|ui| {
                let theme = Theme {
                    control_height: tall,
                    radius: tall / 2.0,
                    ..theme
                };
                let field = ui.with_theme(theme, |ui| {
                    let field = ui.text_input(&mut find.want.words).w_fill();
                    let words = match (find.want.reach, &at) {
                        (Reach::Home, _) | (_, Where::Home | Where::Recent) => {
                            tr("Search in all your folders").into()
                        }
                        (Reach::Only, _) => trf("Search in {name}", &[("name", &name)]),
                        (Reach::Inside, _) => trf(
                            "Search in {name} and every folder in it",
                            &[("name", &name)],
                        ),
                    };
                    field.placeholder(words).aria_label(tr("Search")).response()
                });
                if std::mem::take(&mut find.fresh) {
                    ui.focus(&field);
                }
                done = field.focused() && ui.input().keys.contains(&cpui::Key::Escape);
                self.typing |= field.focused();
                if field.submitted() {
                    ui.clear_focus();
                }
                if going {
                    ui.text(tr("Searching…")).text_color(shades.quiet);
                }
            });
        let (want, look) = (&mut find.want, &mut self.look);
        let home = matches!(&at, Where::Folder(path) if *path == places::home());
        // On a narrow window they go on in a second line.
        let row = ui.flow().w_fill().px(16).pt(9).gap(8);
        row.children(|ui| {
            if !matches!(at, Where::Home | Where::Recent) {
                let inside = trf("In {name}", &[("name", &name)]);
                let only = trf("Only {name} itself", &[("name", &name)]);
                let mut all = vec![(Reach::Inside, &inside[..]), (Reach::Only, &only[..])];
                if !home {
                    all.push((Reach::Home, tr("In all your folders")));
                }
                let now = all.iter().find(|(reach, _)| *reach == want.reach);
                let words = now.map_or(&inside[..], |(_, words)| *words);
                let button = chip(ui, look, words, true, Chip::Menu);
                if let Some(reach) = choice(ui, look, &button, &all, want.reach) {
                    want.reach = reach;
                }
            }
            narrow(
                ui,
                look,
                tr("Any kind"),
                &Group::ALL,
                Group::words,
                &mut want.group,
            );
            narrow(
                ui,
                look,
                tr("Any date"),
                &Age::ALL,
                Age::words,
                &mut want.age,
            );
            narrow(
                ui,
                look,
                tr("Any size"),
                &Big::ALL,
                Big::words,
                &mut want.big,
            );
            if self.kept.tagged() || want.tag.is_some() {
                narrow(
                    ui,
                    look,
                    tr("Any tag"),
                    &Tag::ALL,
                    Tag::words,
                    &mut want.tag,
                );
            }
            if chip(ui, look, tr("Words inside"), want.inside, Chip::Switch).clicked() {
                want.inside = !want.inside;
            }
            if chip(ui, look, tr("There twice"), want.twice, Chip::Switch).clicked() {
                want.twice = !want.twice;
            }
            if extra {
                let words = tr("Choose all but one of each");
                choose = chip(ui, look, words, false, Chip::Button).clicked();
            }
            if let Some(on) = kept {
                let (words, stand) = match on {
                    true => (tr("Remove this search from the side list"), Stand::On),
                    false => (tr("Keep this search in the side list"), Stand::Free),
                };
                keep = Round::new("pin", words)
                    .stand(stand)
                    .show(ui, look)
                    .clicked();
            }
        });
        let changed = find.want != was;
        if keep {
            self.keep();
            ui.request_repaint();
            return;
        }
        if choose {
            tab.chosen = tab.extra().collect();
            ui.clear_focus();
            ui.request_repaint();
        }
        if done {
            tab.stop();
        }
        if changed || done {
            tab.read(&mut self.reader, self.hidden);
            ui.request_repaint();
        }
    }
}

/// One thing that narrows the search, or none of them.
fn narrow<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    look: &mut Look,
    any: &'static str,
    all: &[T],
    words: impl Fn(T) -> &'static str,
    now: &mut Option<T>,
) {
    let button = chip(ui, look, now.map_or(any, &words), now.is_some(), Chip::Menu);
    let mut rows = vec![(None, any)];
    rows.extend(all.iter().map(|one| (Some(*one), words(*one))));
    if let Some(one) = choice(ui, look, &button, &rows, *now) {
        *now = one;
    }
}

/// The menu under `button`, with the one that counts now ticked.
fn choice<T: Copy + PartialEq>(
    ui: &mut Ui<'_>,
    look: &mut Look,
    button: &Response,
    all: &[(T, &str)],
    now: T,
) -> Option<T> {
    let mut out = None;
    ui.dropdown_menu(button).children(|ui| {
        wide(ui, 190.0);
        for (one, words) in all {
            if menu::tick(ui, look, words, *one == now) {
                out = Some(*one);
            }
        }
    });
    out
}

#[derive(Clone, Copy, PartialEq)]
enum Chip {
    Menu,
    Switch,
    Button,
}

/// A round button with words, in the accent where it narrows the search;
/// `what` it does when pressed.
fn chip(ui: &mut Ui<'_>, look: &mut Look, words: &str, on: bool, what: Chip) -> Response {
    let whole = ui.theme();
    let shades = Shades::of(look.tokens(whole.is_dark()));
    let tall = grown(&whole, 30.0);
    let line = if on {
        colour(shades.accent)
    } else {
        shades.line
    };
    let ground = if on {
        shades.chosen
    } else {
        shades.chosen.alpha(0.0)
    };
    let theme = Theme {
        radius: tall / 2.0,
        control_height: tall - 2.0,
        ..whole
    };
    let shape = ui.row().rounded(tall / 2.0).bg(ground).border(1, line);
    shape.children(|ui| {
        ui.with_theme(theme, |ui| {
            let way = look.bitmap(ui, "chevron-down", 16, shades.quiet_ink);
            let button = ui.button(words).ghost();
            let button = match way.filter(|_| what == Chip::Menu) {
                Some(way) => button.icon_end(IconSource::Bitmap(way)),
                None if what == Chip::Switch => button.aria_role(Role::Switch),
                None => button,
            };
            button.response()
        })
    })
}

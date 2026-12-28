//! Two dialogs about what is chosen: the app to open it with, and a page
//! with its details.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use cpui::accesskit::Role;
use cpui::{FontWeight, Rect, Sizing, Ui};
use edel::i18n::{tr, trf};
use edel_look::grown;

use super::bits::Shades;
use super::change::{entry, name_of};
use super::view::{counted, icon_of, when};
use super::{Window, run_app};
use crate::details::{self, About, May, Total, WHO, may, running, with};
use crate::folder::{Entry, Wake};
use crate::kinds;
use crate::opens::{self, Opens};

pub const WITH: &str = "open-with";
pub const DETAILS: &str = "details";

/// The apps for some files, asked for away from the window.
struct Apps {
    from: Receiver<Opens>,
    known: Option<Opens>,
}

impl Apps {
    fn ask(paths: Vec<PathBuf>, wake: Wake) -> Apps {
        let (out, from) = channel();
        std::thread::spawn(move || {
            if out.send(opens::of(&paths)).is_ok() {
                wake();
            }
        });
        Apps { from, known: None }
    }

    fn hear(&mut self) -> Option<&Opens> {
        if let Ok(known) = self.from.try_recv() {
            self.known = Some(known);
        }
        self.known.as_ref()
    }
}

pub struct With {
    paths: Vec<PathBuf>,
    apps: Apps,
    /// The one pressed, by its id; else the first.
    chosen: Option<String>,
    find: String,
    always: bool,
    /// Only the choice changes, nothing opens.
    only_choose: bool,
    fresh: bool,
}

pub struct Details {
    paths: Vec<PathBuf>,
    first: Entry,
    about: Option<About>,
    total: Total,
    apps: Option<Apps>,
}

impl Window {
    pub(super) fn open_with(&mut self, paths: Vec<PathBuf>, only_choose: bool) {
        self.with = Some(With {
            apps: Apps::ask(paths.clone(), self.reader.wake.clone()),
            paths,
            chosen: None,
            find: String::new(),
            always: only_choose,
            only_choose,
            fresh: true,
        });
    }

    pub(super) fn show_details(&mut self, paths: Vec<PathBuf>) {
        let Some(first) = paths.first() else { return };
        let wake = &self.reader.wake;
        let one = entry(first);
        let single = paths.len() == 1;
        let opens = single && !one.is_folder();
        self.details = Some(Details {
            about: single.then(|| About::of(first)).flatten(),
            total: Total::start(paths.clone(), wake.clone()),
            apps: opens.then(|| Apps::ask(paths.clone(), wake.clone())),
            first: one,
            paths,
        });
    }

    pub(super) fn ask_with(&mut self, ui: &mut Ui<'_>) {
        let Some(with) = &mut self.with else { return };
        ui.open_dialog(WITH);
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let (shades, corner) = (Shades::of(tokens), tokens.radius_control);
        let (small, tall) = (theme.font_size - 1.0, grown(&theme, 38.0));
        let (files, look) = (&mut self.files, &mut self.look);
        let title = match &with.paths[..] {
            [one] => trf("Open “{name}” with", &[("name", &name_of(one))]),
            many => trf("Open {n} files with", &[("n", &many.len().to_string())]),
        };
        let answer = ui.dialog(WITH).title(title).children(|ui| {
            let find = ui.text_input(&mut with.find).w_fill();
            let find = find
                .placeholder(tr("Find an app"))
                .aria_label(tr("Find an app"));
            let find = find.response();
            if std::mem::take(&mut with.fresh) {
                ui.focus(&find);
            }
            let known = with.apps.hear();
            let words = with.find.trim().to_lowercase();
            let apps = known.map_or(&[][..], |known| &known.apps);
            let shown: Vec<usize> = (0..apps.len())
                .filter(|at| apps[*at].name.to_lowercase().contains(&words))
                .collect();
            let is = |at: &usize| Some(&apps[*at].id) == with.chosen.as_ref();
            let mut now = shown.iter().position(is).unwrap_or(0);
            let (mut pressed, mut twice) = (None, false);
            for (key, by) in [(cpui::Key::Up, -1), (cpui::Key::Down, 1)] {
                if ui.key_pressed(key) && !shown.is_empty() {
                    now = now.saturating_add_signed(by).min(shown.len() - 1);
                    pressed = Some(now);
                }
            }
            let card = ui.column().w_fill().h(tall * 6.0 + 12.0).p(6);
            card.rounded(corner).bg(theme.background).children(|ui| {
                if known.is_none() || shown.is_empty() {
                    let words = match known {
                        None => "",
                        Some(_) => tr("No app has this name."),
                    };
                    ui.column().fill().center().children(|ui| {
                        ui.text(words).text_color(shades.quiet);
                    });
                    return;
                }
                let list = ui.list(shown.len()).row_height(tall).fill();
                let list = list.show(|ui, at| {
                    let app = &apps[shown[at]];
                    let on = at == now;
                    ui.stack().w_fill().h(tall).children(|ui| {
                        let row = ui.row().fill().px(10).gap(12).items_center();
                        let row = row.rounded(corner);
                        let row = if on { row.bg(shades.chosen) } else { row };
                        row.children(|ui| {
                            files.show_app(ui, look, app.icon.as_deref(), 24);
                            ui.text(&app.name).w_fill().truncate();
                            let usual = known.and_then(|known| known.usual.as_ref());
                            let words = if usual == Some(&app.id) {
                                tr("Used now")
                            } else if known.is_some_and(|known| shown[at] < known.fitting) {
                                tr("Fits")
                            } else {
                                ""
                            };
                            ui.text(words).text_size(small).text_color(shades.quiet);
                        });
                        // Over the words, which would keep the press.
                        let over = ui.canvas(Sizing::FILL, tall);
                        let over = over.aria_role(Role::ListBoxOption).aria_label(&app.name);
                        let over = over.paint(|p| {
                            let (w, h) = p.size();
                            if p.response().hovered() && !on {
                                p.rounded(Rect::new(0.0, 0.0, w, h), corner as f32, shades.hover);
                            }
                        });
                        if over.clicked() {
                            pressed = Some(at);
                            twice |= over.double_clicked();
                        }
                    });
                });
                if let Some(at) = pressed {
                    ui.scroll_to_row(&list, at);
                }
            });
            if let Some(at) = pressed {
                now = at;
                with.chosen = Some(apps[shown[at]].id.clone());
            }
            let kind = known.and_then(|known| known.kind.as_ref());
            if !with.only_choose && kind.is_some() {
                let words = tr("Always open files of this kind with it");
                ui.checkbox(&mut with.always, words);
            }
            let app = shown.get(now).map(|at| apps[*at].id.clone());
            ui.row().w_fill().gap(8).justify_end().children(|ui| {
                let no = ui.button(tr("Cancel")).clicked();
                let words = match with.only_choose {
                    true => tr("Choose"),
                    false => tr("Open"),
                };
                let yes = ui.button(words).primary().disabled(app.is_none());
                let yes = yes.clicked() || twice || find.submitted();
                match (no, yes) {
                    (true, _) => Some(None),
                    (_, true) if app.is_some() => Some(app),
                    _ => None,
                }
            })
        });
        let answer = answer.flatten();
        if answer.is_none() && !ui.dialog_dismissed(WITH) {
            return;
        }
        ui.close_dialog(WITH);
        let (Some(with), Some(Some(app))) = (self.with.take(), answer) else {
            return;
        };
        let kind = with.apps.known.and_then(|known| known.kind);
        if let Some(kind) = kind.filter(|_| with.always)
            && !opens::always(&kind, &app)
        {
            ui.toast(tr("The choice could not be kept")).key("with");
        }
        if with.only_choose {
            // The page under it says the new one.
            if self.details.is_some() {
                self.show_details(with.paths);
            }
        } else if let Some(mut start) = opens::start(&app, &with.paths) {
            run_app(&mut start);
        }
    }

    pub(super) fn details_page(&mut self, ui: &mut Ui<'_>) {
        // One dialog at a time: the choice of an app comes first.
        if self.with.is_some() {
            ui.close_dialog(DETAILS);
            return;
        }
        let Some(page) = &mut self.details else {
            return;
        };
        ui.open_dialog(DETAILS);
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let small = theme.font_size - 1.0;
        let (files, look) = (&mut self.files, &mut self.look);
        let single = page.paths.len() == 1;
        let name = match single {
            true => page.first.shown(),
            false => counted(page.paths.len(), ("", tr("{n} chosen"))),
        };
        let mut mode = page.about.as_ref().map_or(0, |about| about.mode);
        let (before, mut other) = (mode, false);
        let done = ui.dialog(DETAILS).title(tr("Properties")).children(|ui| {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                files.show(ui, icon_of(&page.first), 48);
                ui.column().w_fill().gap(2).children(|ui| {
                    let name = ui.text(name).font_weight(FontWeight(600));
                    name.w_fill().line_clamp(3).selectable();
                    if single {
                        let kind = ui.text(page.first.kind.words());
                        kind.text_size(small).text_color(shades.quiet);
                    }
                });
            });
            let line = |ui: &mut Ui<'_>, words: &str, inside: &mut dyn FnMut(&mut Ui<'_>)| {
                ui.row().w_fill().gap(12).items_center().children(|ui| {
                    let label = ui.text(words).w(grown(&theme, 110.0));
                    label.text_size(small).text_color(shades.quiet);
                    inside(ui);
                });
            };
            let fact = |ui: &mut Ui<'_>, words: &str, value: &str| {
                line(ui, words, &mut |ui| {
                    let value = ui.text(value).w_fill().line_clamp(3);
                    value.text_size(small).selectable();
                });
            };
            let sum = page.total.now();
            ui.column().w_fill().gap(8).children(|ui| {
                let mut size = kinds::size(sum.bytes);
                if !single || page.first.is_folder() {
                    let n = sum.files as usize;
                    let many = counted(n, (tr("1 file"), tr("{n} files")));
                    size = format!("{size}, {many}");
                    if sum.folders > 0 {
                        let n = sum.folders as usize;
                        let many = counted(n, (tr("1 folder"), tr("{n} folders")));
                        size = format!("{size}, {many}");
                    }
                }
                if !sum.done {
                    size += " …";
                }
                fact(ui, tr("Size"), &size);
                if sum.shut {
                    fact(ui, "", tr("Some folders in it may not be read."));
                }
                let over = page.paths[0].parent();
                if let Some(over) = over {
                    fact(ui, tr("In"), &over.display().to_string());
                }
                let Some(about) = &page.about else { return };
                if let Some(link) = &about.link {
                    fact(ui, tr("Leads to"), &link.display().to_string());
                }
                if let Some(made) = about.made {
                    fact(ui, tr("Made"), &when(made));
                }
                fact(ui, tr("Changed"), &when(about.changed));
                if !about.folder {
                    fact(ui, tr("Opened"), &when(about.opened));
                }
                if let Some(apps) = &mut page.apps {
                    line(ui, tr("Opens with"), &mut |ui| {
                        let known = apps.hear();
                        let usual = known.and_then(|known| {
                            let usual = known.usual.as_ref()?;
                            known.apps.iter().find(|app| app.id == *usual)
                        });
                        if let Some(app) = usual {
                            files.show_app(ui, look, app.icon.as_deref(), 20);
                        }
                        let words = match (known, usual) {
                            (_, Some(app)) => &app.name[..],
                            (Some(_), None) => tr("No app yet"),
                            _ => "",
                        };
                        ui.text(words).w_fill().text_size(small).truncate();
                        let can = known.is_some_and(|known| !known.apps.is_empty());
                        let change = ui.button(tr("Change")).small().disabled(!can);
                        other |= change.clicked();
                    });
                }
                if about.link.is_some() || !(about.file || about.folder) {
                    return;
                }
                ui.row().w_fill().h(1).bg(shades.line).children(|_| {});
                let three = [
                    trf("{name}, the owner", &[("name", &about.owner)]),
                    trf("Group {name}", &[("name", &about.group)]),
                    tr("Everyone else").to_owned(),
                ];
                for (who, words) in WHO.into_iter().zip(three) {
                    line(ui, &words, &mut |ui| {
                        let mut now = may(mode, who, about.folder);
                        let mut all = vec![
                            (May::Nothing, tr("Nothing")),
                            (May::Read, tr("Only look")),
                            (May::Change, tr("Look and change")),
                        ];
                        if now == May::Other {
                            all.push((May::Other, tr("Something else")));
                        }
                        let choice = ui.select(&mut now, &all).small().w_fill();
                        let choice = choice.aria_label(&words).disabled(!about.ours);
                        if choice.changed() {
                            mode = with(mode, who, now, about.folder);
                        }
                    });
                }
                if about.file {
                    let mut runs = mode & 0o100 != 0;
                    let words = tr("May be run as a program");
                    let choice = ui.checkbox(&mut runs, words).disabled(!about.ours);
                    if choice.changed() {
                        mode = running(mode, runs);
                    }
                }
            });
            let end = ui.row().w_fill().pt(4).justify_end();
            end.children(|ui| ui.button(tr("Close")).primary().clicked())
        });
        if mode != before {
            let path = &page.paths[0];
            let told = details::set_mode(path, mode);
            // A disk from a camera takes no such thing, and may not say so.
            page.about = About::of(path);
            if told.is_err() || page.about.as_ref().is_none_or(|now| now.mode != mode) {
                ui.toast(tr("This cannot be changed here")).key("mode");
            }
            ui.request_repaint();
        }
        if other {
            let paths = page.paths.clone();
            self.open_with(paths, true);
            ui.request_repaint();
        } else if done == Some(true) || ui.dialog_dismissed(DETAILS) {
            ui.close_dialog(DETAILS);
            self.details = None;
        }
    }
}

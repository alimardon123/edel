//! What stands over the files: the tabs once there is more than one, the
//! row with the path, and the tools under it.

use std::path::PathBuf;

use cpui::{Align, Theme, Ui};
use edel::i18n::{tr, trf};
use edel_look::buttons::{Round, Shades, Stand, pill};
use edel_look::menu::wide;
use edel_look::{colour, grown};

use super::bits::{ROUND, part};
use super::cloud;
use super::keys::Do;
use super::menu;
use super::tab::Where;
use super::{Go, Window, far};
use crate::folder::By;
use crate::places;
use crate::views::View;

/// A button in a pill.
const IN_PILL: f32 = 28.0;

/// From this room for the files two columns fit.
const COLUMNS: f32 = 440.0;

impl Window {
    /// The tabs; only the open one has a shape, and a short line parts two
    /// that are not open, as in Files and the terminal.
    pub(super) fn tabs_bar(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        if self.tabs.len() < 2 {
            return None;
        }
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let tall = grown(&theme, 30.0);
        let widest = grown(&theme, 190.0);
        let (mut open, mut close, mut out) = (None, None, None);
        let names = self.tabs.iter().map(|tab| self.called(&tab.at));
        let names: Vec<_> = names.collect();
        let (look, active) = (&mut self.look, self.active);
        ui.row()
            .w_fill()
            .px(14)
            .pt(11)
            .gap(2)
            .items_center()
            .children(|ui| {
                for (at, name) in names.iter().enumerate() {
                    let on = at == active;
                    let bare = at == 0 || on || at == active + 1;
                    let line = theme.foreground.alpha(if bare { 0.0 } else { 0.25 });
                    ui.row().w(1).h(16).mr(3).bg(line).children(|_| {});
                    let shape = ui.row().h(tall).pl(14).pr(if on { 4 } else { 14 }).gap(6);
                    let shape = shape.rounded(tall / 2.0).items_center().max_w(widest);
                    let shape = if on {
                        shape.bg(shades.card)
                    } else {
                        shape.hover(|s| s.bg(shades.hover))
                    };
                    let (_, pressed) = shape.children_with_response(|ui| {
                        let weight = cpui::FontWeight(if on { 600 } else { 400 });
                        let ink = if on { colour(shades.ink) } else { shades.quiet };
                        ui.text(name).font_weight(weight).text_color(ink).truncate();
                        if on {
                            let label = trf("Close {name}", &[("name", name)]);
                            if Round::new("close", &label)
                                .size(22.0)
                                .show(ui, look)
                                .clicked()
                            {
                                close = Some(at);
                            }
                        }
                    });
                    if pressed.middle_clicked() {
                        close = Some(at);
                    } else if pressed.clicked() && close.is_none() {
                        open = Some(at);
                    }
                }
                if Round::new("plus", tr("New tab")).show(ui, look).clicked() {
                    out = Some(Do::NewTab);
                }
            });
        if let Some(at) = close {
            self.close_tab(at);
            ui.request_repaint();
        } else if let Some(at) = open {
            self.show_tab(at);
            ui.request_repaint();
        }
        out
    }

    /// Back and forward, the path, and the buttons at the end.
    pub(super) fn top_bar(&mut self, ui: &mut Ui<'_>, room: f32) -> (Option<Do>, Option<Go>) {
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let (mut out, mut go) = (None, None);
        let (as_, page) = (self.shown_as(), self.on_page());
        ui.row()
            .w_fill()
            .px(14)
            .pt(12)
            .gap(10)
            .items_center()
            .children(|ui| {
                let words = if self.side_open {
                    tr("Hide side list")
                } else {
                    tr("Show side list")
                };
                // A narrow window has no room for the list.
                if ui.window_size().0 >= super::NARROW {
                    pill(ui, &shades, (ROUND, 1), |ui| {
                        if Round::new("side-list", words)
                            .size(IN_PILL)
                            .show(ui, &mut self.look)
                            .clicked()
                        {
                            out = Some(Do::SideList);
                        }
                    });
                }
                let ways = [false, true].map(|way| self.tab().is_some_and(|tab| tab.can_go(way)));
                pill(ui, &shades, (ROUND, 1), |ui| {
                    for (icon, words, can, what) in [
                        ("chevron-left", tr("Back"), ways[0], Do::Back),
                        ("chevron-right", tr("Forward"), ways[1], Do::Forward),
                    ] {
                        let stand = if can { Stand::Free } else { Stand::Off };
                        if Round::new(icon, words)
                            .size(IN_PILL)
                            .stand(stand)
                            .show(ui, &mut self.look)
                            .clicked()
                        {
                            out = Some(what);
                        }
                    }
                });
                // What the buttons on both sides take.
                let taken = match room < 520.0 {
                    true if page => 200.0,
                    true => {
                        let more = [
                            room >= COLUMNS,
                            ui.window_size().0 >= super::PREVIEWS,
                            // The gaps, and the side list's button.
                            ui.window_size().0 >= super::NARROW,
                        ];
                        268.0 + 34.0 * more.iter().filter(|on| **on).count() as f32
                    }
                    false => 474.0,
                };
                let left = room - grown(&theme, taken);
                go = self.path(ui, &shades, left);
                ui.spacer();
                if room >= 520.0 {
                    pill(ui, &shades, (ROUND, 1), |ui| {
                        for (icon, words, what) in [
                            ("tab-new", tr("New tab"), Do::NewTab),
                            ("window-new", tr("New window"), Do::NewWindow),
                        ] {
                            if Round::new(icon, words)
                                .size(IN_PILL)
                                .show(ui, &mut self.look)
                                .clicked()
                            {
                                out = Some(what);
                            }
                        }
                    });
                }
                let finding = self.tab().is_some_and(|tab| tab.find.is_some());
                pill(ui, &shades, (ROUND, 1), |ui| {
                    let stand = if finding { Stand::On } else { Stand::Free };
                    if Round::new("search", tr("Search"))
                        .size(IN_PILL)
                        .stand(stand)
                        .show(ui, &mut self.look)
                        .clicked()
                    {
                        out = Some(Do::Find);
                    }
                });
                // The page is shown in one way, and a phone has no room to say so.
                if !page || room >= 520.0 {
                    pill(ui, &shades, (ROUND, 1), |ui| {
                        for (icon, words, on, what) in [
                            ("grid", tr("Icons"), as_.view == View::Grid, Do::Grid),
                            ("list", tr("List"), as_.view == View::List, Do::List),
                            (
                                "compact",
                                tr("Compact"),
                                as_.view == View::Compact,
                                Do::Compact,
                            ),
                            (
                                "columns",
                                tr("Columns"),
                                as_.view == View::Columns,
                                Do::Columns,
                            ),
                            ("info", tr("Preview"), self.preview, Do::Preview),
                        ] {
                            if what == Do::Preview && ui.window_size().0 < super::PREVIEWS {
                                continue;
                            }
                            // One column alone would be the compact view.
                            if what == Do::Columns && room < COLUMNS {
                                continue;
                            }
                            let stand = match on {
                                // The page is shown in one way only.
                                _ if page => Stand::Off,
                                true => Stand::On,
                                false => Stand::Free,
                            };
                            if Round::new(icon, words)
                                .size(IN_PILL)
                                .stand(stand)
                                .show(ui, &mut self.look)
                                .clicked()
                            {
                                out = Some(what);
                            }
                        }
                    });
                }
                let more = pill(ui, &shades, (ROUND, 1), |ui| {
                    Round::new("more", tr("Menu"))
                        .size(IN_PILL)
                        .show(ui, &mut self.look)
                });
                out = self.menu(ui, &more).or(out.take());
            });
        (out, go)
    }

    /// The path, a step for each folder, or as text to type one.
    fn path(&mut self, ui: &mut Ui<'_>, shades: &Shades, room: f32) -> Option<Go> {
        let theme = ui.theme();
        let tall = grown(&theme, ROUND);
        if let Some(typed) = &mut self.typed {
            let round = Theme {
                control_height: tall,
                radius: tall / 2.0,
                ..theme
            };
            let field = ui.with_theme(round, |ui| {
                let field = ui.text_input(typed).w(room.max(160.0));
                field.aria_label(tr("Path")).response()
            });
            if std::mem::take(&mut self.typed_new) {
                ui.focus(&field);
                let all = 0..typed.len();
                ui.select_text(&field, all);
            }
            if field.submitted() {
                let to = typed.trim().to_string();
                self.typed = None;
                return Some(Go::Typed(to));
            }
            if ui.input().keys.contains(&cpui::Key::Escape) || field.lost_focus() {
                self.typed = None;
            }
            return None;
        }
        let at = self.tab()?.at.clone();
        let steps = steps(&at, &self.roots());
        // From the end, as many as there is room for, the last always.
        let wide = |name: &str| name.chars().count() as f32 * theme.font_size * 0.56 + 30.0;
        let mut left = room - 40.0;
        let mut from = steps.len() - 1;
        left -= wide(&steps[from].1);
        while from > 0 && left > wide(&steps[from - 1].1) + 20.0 {
            from -= 1;
            left -= wide(&steps[from].1);
        }
        let mut go = None;
        let look = &mut self.look;
        let whole = ui
            .row()
            .h(tall)
            .px(16)
            .gap(4)
            .rounded(tall / 2.0)
            .bg(shades.card);
        let (_, whole) = whole.items_center().children_with_response(|ui| {
            let quiet = shades.quiet_ink;
            if from > 0 && left > 0.0 {
                ui.text("…").text_color(shades.quiet);
                look.icon(ui, "chevron-right", 14, quiet);
            }
            for (n, (icon, name, path)) in steps.iter().enumerate().skip(from) {
                let last = n + 1 == steps.len();
                let step = ui.row().h_fill().px(4).gap(7).items_center();
                let (_, pressed) = step.children_with_response(|ui| {
                    let ink = if last { shades.ink } else { quiet };
                    if let Some(icon) = icon {
                        look.icon(ui, icon, 15, ink);
                    }
                    let weight = cpui::FontWeight(if last { 600 } else { 400 });
                    ui.text(name)
                        .font_weight(weight)
                        .text_color(colour(ink))
                        .truncate();
                });
                if pressed.clicked() && !last {
                    go = Some(Go::Here(path.clone()));
                } else if pressed.middle_clicked() {
                    go = Some(Go::Beside(path.clone()));
                } else if pressed.clicked() {
                    // The open folder's own name turns the path into text.
                    go = Some(Go::Type);
                }
                if !last {
                    look.icon(ui, "chevron-right", 14, quiet);
                }
            }
        });
        if whole.clicked() && go.is_none() {
            go = Some(Go::Type);
        }
        go
    }

    /// What can be done with the files; in the Trash, the two things that
    /// can be done there.
    pub(super) fn tools(&mut self, ui: &mut Ui<'_>, room: f32) -> Option<Do> {
        let halves = self.tab().is_some_and(|tab| tab.beside.is_some());
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let as_ = self.shown_as();
        let mut out = None;
        let all = match self.in_trash() {
            true => vec![
                Some(("undo", tr("Put back"), Do::PutBack)),
                Some(("trash", tr("Delete for good"), Do::Delete)),
            ],
            false => vec![
                Some(("folder-new-solid", tr("New folder"), Do::NewFolder)),
                Some(("document-new-solid", tr("New file"), Do::NewFile)),
                None,
                Some(("cut", tr("Cut"), Do::Cut)),
                Some(("copy", tr("Copy"), Do::Copy)),
                Some(("paste", tr("Paste"), Do::Paste)),
                Some(("edit", tr("Rename"), Do::Rename)),
                Some(("trash", tr("Move to Trash"), Do::ToTrash)),
            ],
        };
        let stands: Vec<Stand> = all
            .iter()
            .map(|one| match one {
                Some((_, _, what)) if self.can(what) => Stand::Free,
                _ => Stand::Off,
            })
            .collect();
        let empty = self.in_trash().then(|| self.can(&Do::EmptyTrash));
        ui.row()
            .w_fill()
            .px(20)
            .pt(8)
            .pb(4)
            .gap(3)
            .items_center()
            .children(|ui| {
                let look = &mut self.look;
                for (one, stand) in all.into_iter().zip(stands) {
                    let Some((icon, words, what)) = one else {
                        part(ui, &shades);
                        continue;
                    };
                    if Round::new(icon, words)
                        .stand(stand)
                        .show(ui, look)
                        .clicked()
                    {
                        out = Some(what);
                    }
                }
                if let Some(can) = empty {
                    part(ui, &shades);
                    if ui
                        .button(tr("Empty the Trash"))
                        .ghost()
                        .disabled(!can)
                        .clicked()
                    {
                        out = Some(Do::EmptyTrash);
                    }
                }
                ui.spacer();
                if room >= super::HALVES {
                    let (words, stand) = match halves {
                        true => (tr("One folder"), Stand::On),
                        false => (tr("Two folders side by side"), Stand::Free),
                    };
                    if Round::new("split-right", words)
                        .stand(stand)
                        .show(ui, look)
                        .clicked()
                    {
                        out = Some(Do::Halves);
                    }
                }
                let (by, down) = (as_.sort, as_.down);
                let button = Round::new("sort", tr("Sort")).show(ui, look);
                ui.dropdown_menu(&button).align(Align::End).children(|ui| {
                    wide(ui, 190.0);
                    for (which, words) in columns() {
                        let on = which == by;
                        let icon = match (on, down) {
                            (true, true) => "chevron-down",
                            (true, false) => "chevron-up",
                            _ => "",
                        };
                        if menu::item(ui, look, icon, words, None, true) {
                            out = Some(Do::Sort(which));
                        }
                    }
                });
            });
        let line = ui.row().w_fill().h(1).mx(14).bg(shades.line);
        line.children(|_| {});
        out
    }
}

pub fn columns() -> [(By, &'static str); 4] {
    [
        (By::Name, tr("Name")),
        (By::Size, tr("Size")),
        (By::Kind, tr("Kind")),
        (By::Changed, tr("Changed")),
    ]
}

impl Window {
    /// What the title and the tabs call it: a disk's or a server's own name
    /// at its top.
    pub(super) fn called(&self, at: &Where) -> String {
        let top = |root: &Root| matches!(at, Where::Folder(path) if *path == root.2);
        let root = self.roots().into_iter().find(top);
        root.map_or_else(|| at.name(), |root| root.1)
    }

    pub(super) fn roots(&self) -> Vec<Root> {
        let disks = self.disks.iter().flat_map(|disks| &disks.all);
        let disks = disks.filter_map(|one| Some(("disk", one.name.clone(), one.at.clone()?)));
        let servers = self.servers.iter().flat_map(|servers| &servers.all);
        let servers = servers.filter_map(|one| {
            let (top, _) = one.at.clone()?;
            Some((far::ICON, one.name(), top))
        });
        let clouds = self.clouds.iter().flat_map(|clouds| &clouds.all);
        let clouds =
            clouds.filter_map(|one| Some((cloud::ICON, one.name.clone(), one.at.clone()?)));
        disks.chain(servers).chain(clouds).collect()
    }
}

/// The top of a disk or server, with its icon and name.
type Root = (&'static str, String, PathBuf);

/// The folders on the way to `at`, from the person's home, the disk or the
/// server.
pub fn steps(at: &Where, roots: &[Root]) -> Vec<(Option<&'static str>, String, Where)> {
    let path = match at {
        Where::Folder(path) => path,
        Where::Home => return vec![(Some("home"), at.name(), at.clone())],
        Where::Recent => return vec![(Some("clock"), at.name(), at.clone())],
    };
    let (home, trash) = (places::home(), places::trash());
    let of = roots.iter().find(|root| path.starts_with(&root.2));
    let (icon, root) = if path.starts_with(&trash) {
        ("trash", trash)
    } else if path.starts_with(&home) {
        ("home", home)
    } else if let Some((icon, _, top)) = of {
        (*icon, top.clone())
    } else {
        ("disk", "/".into())
    };
    let rest = path.strip_prefix(&root).unwrap_or(path);
    let first = Where::Folder(root.clone());
    let name = of.map_or_else(|| first.name(), |of| of.1.clone());
    let mut out = vec![(Some(icon), name, first)];
    let mut on = root;
    for part in rest {
        on.push(part);
        let name = part.to_string_lossy().into_owned();
        out.push((None, name, Where::Folder(on.clone())));
    }
    out
}

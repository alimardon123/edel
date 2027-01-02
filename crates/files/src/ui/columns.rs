//! Names alone: beside each other for a folder with many files, or in
//! columns, where each folder opens beside the last.

use std::path::{Path, PathBuf};

use cpui::{Rect, Response, Sizing, Ui};
use edel_look::buttons::Shades;
use edel_look::{Look, grown};

use super::bits::dots;
use super::change::{Carried, Renaming};
use super::tab::{Reader, Tab, Where};
use super::view::{Touched, face, note, nothing, over, tags_of};
use super::{Files, Go, Memory, Window};
use crate::work::Ask;

/// The least a column is wide.
const WIDE: f32 = 210.0;

/// What a line needs of the window, borrowed apart from its tabs.
struct Lines<'a> {
    known: &'a Memory,
    wanted: &'a mut Vec<Ask>,
    files: &'a mut Files,
    look: &'a mut Look,
    carried: &'a mut Carried,
    renaming: &'a mut Option<Renaming>,
    cut: &'a [PathBuf],
    shades: &'a Shades,
    icon: u32,
    tall: f32,
    corner: f32,
    scale: f32,
}

impl Lines<'_> {
    /// The file at `at`, `wide` across. In columns `next` is the name of the
    /// folder that is open in the next one.
    fn line(
        &mut self,
        ui: &mut Ui<'_>,
        tab: &Tab,
        at: usize,
        wide: f32,
        next: Option<Option<&std::ffi::OsStr>>,
        touched: &mut Touched,
    ) {
        let which = tab.shown[at];
        let one = &tab.all[which as usize];
        let on = tab.chosen.contains(&which);
        let open = next.flatten() == Some(&one.name);
        let (name, path) = (one.shown(), tab.path(which));
        let aimed = self.carried.aimed.as_ref() == Some(&path);
        let mut naming = self.renaming.as_mut().filter(|one| one.path == path);
        let named = naming.is_some();
        let (tall, corner, shades) = (self.tall, self.corner, self.shades);
        let cell = ui.stack().w(wide).h(tall).children(|ui| {
            let ground = ui.canvas(Sizing::FILL, tall).pointer_events_none();
            ground.paint(|p| {
                let (w, h) = p.size();
                let whole = Rect::new(0.0, 0.0, w, h);
                if on || aimed {
                    p.rounded(whole, corner, shades.chosen);
                } else if open {
                    p.rounded(whole, corner, shades.press);
                }
            });
            let inside = ui.row().fill().px(9).gap(9).items_center();
            let inside = match self.cut.contains(&path) {
                true => inside.opacity(0.45),
                false => inside,
            };
            inside.children(|ui| {
                face(
                    ui,
                    self.files,
                    one,
                    &path,
                    self.icon,
                    (self.scale, corner),
                    self.known,
                    self.wanted,
                );
                match naming.take() {
                    Some(renaming) => {
                        touched.renamed = Window::name_field(ui, renaming, one.is_folder());
                    }
                    None => {
                        ui.text(&name).w_fill().truncate();
                        dots(ui, tags_of(one), 14.0);
                        if next.is_some() && one.is_folder() {
                            self.look.icon(ui, "chevron-right", 13, shades.quiet_ink);
                        }
                    }
                }
            });
            (!named).then(|| over(ui, &name, tall, corner, on, shades))
        });
        if let Some(cell) = cell {
            note(ui, &cell, at, touched);
            if one.is_folder() {
                let put = self.carried.onto(ui, &cell, &path);
                touched.put = put.or(touched.put.take());
            }
        }
    }
}

impl Window {
    /// What lines are drawn with, and the tab whose files they are.
    fn lines<'a>(&'a mut self, ui: &Ui<'_>, shades: &'a Shades) -> (Lines<'a>, &'a Tab) {
        let theme = ui.theme();
        let icon = self.shown_as().row;
        let corner = self.look.tokens(theme.is_dark()).radius_control as f32;
        let board = self.board.as_ref().filter(|board| board.cut);
        let lines = Lines {
            known: &self.known,
            wanted: &mut self.wanted,
            files: &mut self.files,
            look: &mut self.look,
            carried: &mut self.carried,
            renaming: &mut self.renaming,
            cut: board.map_or(&[][..], |board| &board.paths[..]),
            shades,
            icon,
            tall: grown(&theme, icon as f32 + 10.0),
            corner,
            scale: ui.scale_factor(),
        };
        (lines, &self.tabs[self.active])
    }

    /// Names beside each other, for a folder with many files.
    pub(super) fn compact(
        &mut self,
        ui: &mut Ui<'_>,
        room: f32,
        shades: &Shades,
        touched: &mut Touched,
    ) -> (Response, usize) {
        let theme = ui.theme();
        let inner = room - 28.0;
        let (mut lines, tab) = self.lines(ui, shades);
        let least = grown(&theme, lines.icon as f32 + 180.0);
        let across = ((inner / least) as usize).max(1);
        let gap = 6.0;
        let wide = (inner - gap * (across - 1) as f32) / across as f32;
        let (count, tall) = (tab.shown.len(), lines.tall);
        let list = ui.list(count.div_ceil(across)).row_height(tall + 2.0);
        let area = list.fill().show(|ui, line| {
            let row = ui.row().w_fill().h(tall).px(14).gap(gap);
            row.children(|ui| {
                for at in line * across..((line + 1) * across).min(count) {
                    lines.line(ui, tab, at, wide, None, touched);
                }
            });
        });
        (area, across)
    }

    /// The open folder with those it is in at its left, and the one chosen
    /// in it at its right. Only the open one has the keyboard; a press in
    /// another opens that.
    pub(super) fn columns(
        &mut self,
        ui: &mut Ui<'_>,
        room: f32,
        shades: &Shades,
        touched: &mut Touched,
    ) -> Response {
        let theme = ui.theme();
        let many = ((room / grown(&theme, WIDE)) as usize).max(1);
        let way = self.line_up(many);
        let wide = (room / many as f32).floor();
        let asked = self.asked_in.take();
        let (mut lines, tab) = self.lines(ui, shades);
        let (mut elsewhere, mut deselect) = (None, false);
        // The menu hangs off the column it was asked for in.
        let mut hangs: Option<(PathBuf, Response)> = None;
        let mut reveal = Vec::new();
        let (_, area) = ui.row().fill().children_with_response(|ui| {
            for (n, at) in way.iter().enumerate() {
                let own = tab.at.base() == *at;
                let one = match own {
                    true => tab,
                    false => match tab.sides.iter().find(|side| side.at.base() == *at) {
                        Some(side) => side,
                        None => continue,
                    },
                };
                if n > 0 {
                    ui.column().w(1).h_fill().bg(shades.line).children(|_| {});
                }
                let next = way.get(n + 1).and_then(|next| next.file_name());
                let mut hit = Touched::default();
                let across = wide - if n > 0 { 1.0 } else { 0.0 };
                let (list, column) = ui.key(at, |ui| {
                    let column = ui.column().w(across).h_fill().pt(6);
                    column.children_with_response(|ui| {
                        if let Some(words) = nothing(one) {
                            ui.column().fill().px(16).center().children(|ui| {
                                let words = ui.text(words).text_color(shades.quiet);
                                words.text_align(cpui::Align::Center);
                            });
                            return None;
                        }
                        let tall = lines.tall;
                        let list = ui.list(one.shown.len()).row_height(tall + 2.0);
                        Some(list.fill().show(|ui, line| {
                            let row = ui.row().w_fill().h(tall).px(8);
                            row.children(|ui| {
                                lines.line(ui, one, line, across - 16.0, Some(next), &mut hit);
                            });
                        }))
                    })
                });
                let whole = list.as_ref().unwrap_or(&column);
                let asks = whole.secondary_clicked() || column.secondary_clicked();
                if asks || hangs.is_none() && asked.as_ref() == Some(at) {
                    hangs = Some((at.clone(), *whole));
                }
                let bare = whole.clicked() || column.clicked() || asks;
                if at.is_absolute()
                    && !crate::trash::holds(at)
                    && let Some(put) = lines.carried.onto_half(ui, &column, at)
                {
                    hit.put = hit.put.take().or(Some(put));
                }
                if let Some(list) = list
                    && one.reveal | one.top
                {
                    let next = next.filter(|_| !own);
                    let to = one.cursor.filter(|_| one.reveal && own).or_else(|| {
                        let is = |at: &u32| Some(&*one.all[*at as usize].name) == next;
                        one.shown.iter().position(is)
                    });
                    reveal.push((at.clone(), list, to));
                }
                if own {
                    deselect = bare && !hit.any();
                    let put = touched.put.take();
                    *touched = hit;
                    touched.put = touched.put.take().or(put);
                    continue;
                }
                // The second press of two comes where the first one made the
                // columns move on.
                hit.pressed = hit.pressed.filter(|(_, clicks)| *clicks == 1);
                touched.put = touched.put.take().or(hit.put.take());
                if hit.any() {
                    elsewhere = Some((at.clone(), hit));
                } else if bare {
                    elsewhere = Some((at.clone(), Touched::default()));
                }
            }
        });
        if let Some(tab) = self.tabs.get_mut(self.active) {
            for (at, list, to) in reveal {
                match to {
                    Some(row) => ui.scroll_to_row(&list, row),
                    None => ui.set_top_row(&list, 0, 0),
                }
                tab.each(&mut |one| {
                    if one.at.base() == at {
                        (one.top, one.reveal) = (false, false);
                    }
                });
            }
            if deselect {
                tab.chosen.clear();
                ui.request_repaint();
            }
            // As above, and never what another file was pressed for.
            if let Some((at, 2..)) = touched.pressed
                && tab.cursor != Some(at)
            {
                touched.pressed = None;
            }
        }
        if let Some((at, hit)) = elsewhere {
            let put = touched.put.take();
            self.go(Go::Here(Where::Folder(at)));
            *touched = hit;
            touched.put = put;
            ui.request_repaint();
        }
        let Some((at, response)) = hangs else {
            return area;
        };
        self.asked_in = Some(at);
        response
    }

    /// Has the folders of the columns read, and says which stand there, from
    /// the left.
    fn line_up(&mut self, many: usize) -> Vec<PathBuf> {
        let roots = self.roots();
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return Vec::new();
        };
        let mut way: Vec<PathBuf> = super::bars::steps(&tab.at, &roots)
            .into_iter()
            .map(|(_, _, at)| at.base())
            .collect();
        // A folder with folders in it keeps the room where they open, so
        // that nothing moves away under the pointer. Two columns are too few
        // to leave one empty.
        let next = tab.folder_chosen().filter(|_| many > 1);
        let folders = || tab.shown.iter().any(|at| tab.all[*at as usize].is_folder());
        let waits = tab.loading && tab.shown.is_empty();
        let keeps = next.is_some() || many > 2 && (waits || folders());
        way.drain(..way.len().saturating_sub(many - usize::from(keeps)));
        way.extend(next);
        tab.keep_sides(&way, reader, hidden);
        way
    }

    /// The left and right arrows go to the folder this one is in, and into
    /// the one chosen.
    pub(super) fn walk_across(&mut self, right: bool) {
        let roots = self.roots();
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if right {
            let Some(at) = tab.folder_chosen() else {
                return;
            };
            tab.go(Where::Folder(at));
            tab.press(0, false, false);
            tab.reveal = true;
        } else if super::bars::steps(&tab.at, &roots).len() < 2 || !tab.up() {
            return;
        }
        tab.read(reader, hidden);
    }
}

impl Tab {
    /// The one folder chosen, if it is one.
    fn folder_chosen(&self) -> Option<PathBuf> {
        let one = self.chosen.first().filter(|_| self.chosen.len() == 1)?;
        let folder = self.all.get(*one as usize)?.is_folder();
        folder.then(|| self.path(*one))
    }

    /// Has these folders beside the open one, and no others.
    fn keep_sides(&mut self, way: &[PathBuf], reader: &mut Reader, hidden: bool) {
        let own = self.at.base();
        let wants = |at: &Path| at != own && way.iter().any(|one| one == at);
        self.sides.retain(|side| wants(&side.at.base()));
        for at in way.iter().filter(|at| wants(at)) {
            if self.sides.iter().all(|side| side.at.base() != **at) {
                let mut side = Tab::new(Where::Folder(at.clone()));
                side.read(reader, hidden);
                side.reveal = true;
                self.sides.push(side);
            }
        }
    }
}

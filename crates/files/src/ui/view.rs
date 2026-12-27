//! The files, as icons or as a list; only what is in view is built. Also the
//! preview at the side and the line at the bottom.

use std::ops::Range;
use std::path::Path;

use cpui::accesskit::Role;
use cpui::{Align, Font, Rect, Response, Sizing, Ui};
use edel::i18n::{tr, trf};
use edel_look::{colour, grown};

use super::bars::columns;
use super::bits::{Shades, Stand, dots, round};
use super::change::{Load, Put, Renamed};
use super::keys::Do;
use super::{Go, Known, Window};
use crate::folder::Entry;
use crate::kinds::{self, Kind};
use crate::tags::Tags;
use crate::views::View;
use crate::work::Ask;

/// How wide the preview is.
pub const PREVIEW: f32 = 270.0;

/// What happened to the files in this frame.
#[derive(Default)]
struct Touched {
    pressed: Option<(usize, u32)>,
    menu: Option<usize>,
    beside: Option<usize>,
    /// Pressed and pulled away.
    carried: Option<usize>,
    put: Option<Put>,
    renamed: Option<Renamed>,
}

impl Window {
    pub(super) fn is_split(&self, room: f32) -> bool {
        room >= super::HALVES && self.tab().is_some_and(|tab| tab.beside.is_some())
    }

    /// The files of one folder, or of two side by side. What is pressed in a
    /// half gives it the keyboard, and with it the path and the tools.
    pub(super) fn halves(&mut self, ui: &mut Ui<'_>, room: f32) -> Option<Go> {
        if !self.is_split(room) {
            return self.files(ui, room);
        }
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let (shades, corner) = (Shades::of(tokens), tokens.radius_tile);
        let (accent, ink) = (colour(tokens.accent), tokens.title_text);
        let was = self.tab()?.right;
        let (mut now, mut close, mut go) = (was, None, None);
        let mut across = self.across;
        let gap = 10.0;
        let wide = (room - 28.0 - gap) / 2.0;
        let row = ui.row().fill().px(14).pb(10).gap(gap);
        row.children(|ui| {
            for right in [false, true] {
                self.turn(right);
                let Some(at) = self.tab().map(|tab| tab.at.clone()) else {
                    return;
                };
                let (name, on) = (self.called(&at), right == was);
                let aimed = self.carried.aimed.as_ref() == Some(&at.base());
                let line = if on || aimed { accent } else { shades.line };
                // A name is changed only in the half with the keyboard.
                let held = if on { None } else { self.renaming.take() };
                self.pressed = false;
                let half = ui.column().w(wide).h_fill().rounded(corner);
                let half = half.border(1, line).overflow_hidden();
                let (went, area) = half.children_with_response(|ui| {
                    let head = ui.row().w_fill().h(grown(&theme, 40.0));
                    let head = head.pl(18).pr(8).gap(9).items_center();
                    head.children(|ui| {
                        self.look.icon(ui, "folder", 16, ink);
                        let words = ui.text(&name).font_weight(cpui::FontWeight(600));
                        words.w_fill().truncate();
                        let words = trf("Close {name}", &[("name", &name)]);
                        let look = &mut self.look;
                        if round(ui, look, "close", &words, 24.0, Stand::Free).clicked() {
                            close = Some(right);
                        }
                    });
                    let to = ui.column().fill().children(|ui| self.files(ui, wide - 2.0));
                    self.foot(ui);
                    to
                });
                if let Some(to) = self.open_to_change()
                    && let Some((what, to, own)) = self.carried.onto_half(ui, &area, &to)
                {
                    self.put(ui, what, to, own);
                }
                if held.is_some() {
                    self.renaming = held;
                }
                if on {
                    across = self.across;
                }
                if !on && (self.pressed || went.is_some() || area.clicked()) {
                    now = right;
                    ui.request_repaint();
                }
                go = went.or(go.take());
            }
        });
        if let Some(right) = close {
            now = !right;
        }
        self.across = across;
        self.turn(now);
        if now != was {
            self.typed = None;
        }
        if close.is_some() {
            let tab = self.tabs.get_mut(self.active)?;
            if let Some(mut other) = tab.beside.take() {
                other.stop();
            }
            tab.right = false;
            ui.request_repaint();
        }
        go
    }

    fn turn(&mut self, right: bool) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.turn(right);
        }
    }

    /// The files; the folder or file to open, where one was.
    pub(super) fn files(&mut self, ui: &mut Ui<'_>, room: f32) -> Option<Go> {
        let tab = self.tab()?;
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let words = if let Some(why) = tab.failed {
            Some(match why {
                std::io::ErrorKind::PermissionDenied => {
                    tr("You may not look into this folder. It belongs to another account.")
                }
                std::io::ErrorKind::NotFound => tr("This folder is not there any more."),
                _ => tr("This folder could not be read."),
            })
        } else if !tab.shown.is_empty() {
            None
        } else if tab.loading {
            Some("")
        } else if tab.seeking().is_some() {
            Some(tr("Nothing here fits that search."))
        } else {
            Some(tr("This folder is empty."))
        };
        if let Some(words) = words {
            let area = ui.column().fill().center();
            let (_, area) = area.children_with_response(|ui| {
                ui.text(words).text_color(shades.quiet);
            });
            if area.secondary_clicked() {
                self.menu_on_file = false;
            }
            self.pressed = area.clicked() || area.secondary_clicked();
            self.put_here(ui, &area);
            self.context_did = self.context(ui, &area).or(self.context_did.take());
            return None;
        }
        let mut touched = Touched::default();
        let (area, across) = match self.shown_as().view {
            View::Grid => self.grid(ui, room, &shades, &mut touched),
            View::List => (self.list(ui, &shades, &mut touched), 1),
            View::Compact => self.compact(ui, room, &shades, &mut touched),
        };
        self.across = across;
        if let Some(how) = touched.renamed {
            self.renamed(how);
            ui.request_repaint();
        }
        if let Some((what, to, own)) = touched.put.take() {
            self.put(ui, what, to, own);
        }
        self.put_here(ui, &area);
        if let Some(pinch) = ui.pinch_on(&area) {
            self.pinched += pinch.factor.ln();
            // One notch of a wheel is one size.
            if self.pinched.abs() > 0.15 {
                let by = if self.pinched > 0.0 { 1 } else { -1 };
                self.pinched = 0.0;
                self.show_as(|shown| shown.zoom(by));
                ui.request_repaint();
            }
        }
        let tab = self.tabs.get_mut(self.active)?;
        if std::mem::take(&mut tab.top) {
            ui.set_top_row(&area, 0, 0);
        }
        // Not before what is to be seen was read.
        if let Some(at) = tab.cursor
            && std::mem::take(&mut tab.reveal)
        {
            ui.scroll_to_row(&area, at / across);
        }
        let mut go = None;
        let (more, range) = (ui.input().command, ui.input().shift);
        if let Some((at, clicks)) = touched.pressed {
            ui.clear_focus();
            if clicks == 2 && !more && !range {
                go = Some(Go::Open(at));
            } else {
                tab.press(at, more, range);
                ui.request_repaint();
            }
        } else if let Some(at) = touched.beside {
            go = Some(Go::OpenBeside(at));
        } else if area.secondary_clicked() {
            self.menu_on_file = touched.menu.is_some();
            match touched.menu {
                Some(at) if !tab.chosen.contains(&tab.shown[at]) => tab.press(at, false, false),
                Some(_) => {}
                None => tab.chosen.clear(),
            }
        } else if area.clicked() {
            tab.chosen.clear();
        }
        if let Some(at) = touched.carried {
            if !tab.chosen.contains(&tab.shown[at]) {
                tab.press(at, false, false);
            }
            self.carried.paths = self.chosen();
        }
        self.pressed = touched.pressed.is_some()
            || touched.beside.is_some()
            || touched.carried.is_some()
            || area.clicked()
            || area.secondary_clicked();
        self.context_did = self.context(ui, &area).or(self.context_did.take());
        go
    }

    /// Takes another app's files let go beside the folders shown.
    fn put_here(&mut self, ui: &mut Ui<'_>, area: &Response) {
        let Some(to) = self.open_to_change() else {
            return;
        };
        let Some((at, _)) = &self.carried.dropped else {
            return;
        };
        if area.rect().contains(at.0, at.1)
            && let Some((_, files)) = self.carried.dropped.take()
        {
            self.put(ui, files, to, false);
        }
    }

    fn grid(
        &mut self,
        ui: &mut Ui<'_>,
        room: f32,
        shades: &Shades,
        touched: &mut Touched,
    ) -> (Response, usize) {
        let weigh = self.weighs();
        let theme = ui.theme();
        let icon = self.shown_as().icon;
        let wide = grown(&theme, icon as f32 + 66.0);
        let inner = room - 28.0;
        let across = ((inner / (wide + 6.0)) as usize).max(1);
        // What is left over goes between them, so both edges look the same.
        let gap = ((inner - across as f32 * wide) / across as f32).clamp(6.0, 40.0);
        let small = theme.font_size - 1.0;
        // The lines of a name, closer than in a text.
        let line_tall = (theme.font_size * 1.3).round();
        let tall = icon as f32 + 34.0 + 3.0 * line_tall;
        let corner = self.look.tokens(theme.is_dark()).radius_tile;
        let picture_corner = self.look.tokens(theme.is_dark()).radius_control as f32;
        let tab = &self.tabs[self.active];
        let (known, wanted, files) = (&self.known, &mut self.wanted, &mut self.files);
        let cut = self
            .board
            .as_ref()
            .filter(|board| board.cut)
            .map(|board| &board.paths[..])
            .unwrap_or(&[]);
        let (carried, renaming) = (&mut self.carried, &mut self.renaming);
        let scale = ui.scale_factor();
        let count = tab.shown.len();
        let area = ui
            .list(count.div_ceil(across))
            .row_height(tall + 8.0)
            .fill()
            .show(|ui, line| {
                let row = ui
                    .row()
                    .w_fill()
                    .h(tall)
                    .px(14.0 + gap / 2.0)
                    .gap(gap)
                    .items_start();
                row.children(|ui| {
                    for at in line * across..((line + 1) * across).min(count) {
                        let which = tab.shown[at];
                        let one = &tab.all[which as usize];
                        let on = tab.chosen.contains(&which);
                        let name = one.shown();
                        let path = tab.path(which);
                        let more = below(one, &path, known, wanted, weigh);
                        let tags = tags_of(one);
                        let lines = if fits(ui, &name, wide - 16.0) {
                            1.0
                        } else {
                            2.0
                        };
                        let high = icon as f32 + 17.0 + (lines + 1.0) * line_tall + 8.0;
                        let aimed = carried.aimed.as_ref() == Some(&path);
                        let mut naming = renaming.as_mut().filter(|one| one.path == path);
                        let named = naming.is_some();
                        let tile = ui.stack().w(wide).h(high.min(tall)).children(|ui| {
                            let ground = ui
                                .canvas(Sizing::FILL, high.min(tall))
                                .pointer_events_none();
                            ground.paint(|p| {
                                let (w, h) = p.size();
                                if on || aimed {
                                    let corner = corner as f32;
                                    p.rounded(
                                        Rect::new(0.0, 0.0, w, h),
                                        corner,
                                        shades.chosen_line,
                                    );
                                    let inside = Rect::new(1.0, 1.0, w - 2.0, h - 2.0);
                                    p.rounded(inside, corner - 1.0, p.theme().background);
                                    p.rounded(inside, corner - 1.0, shades.chosen);
                                }
                            });
                            let inside = ui.column().w_fill().pt(10).px(6).items_center();
                            let inside = if cut.contains(&path) {
                                inside.opacity(0.45)
                            } else {
                                inside
                            };
                            inside
                                .line_height(line_tall / theme.text_scale)
                                .children(|ui| {
                                    let (w, h) = (icon as f32 * 1.25, icon as f32);
                                    ui.row()
                                        .w_fill()
                                        .h(h)
                                        .justify_center()
                                        .items_end()
                                        .children(|ui| {
                                            let picture = small_picture(
                                                one,
                                                &path,
                                                (w, h),
                                                scale,
                                                known,
                                                wanted,
                                            );
                                            match picture {
                                                Some(picture) => {
                                                    framed(ui, picture, scale, picture_corner);
                                                }
                                                None => files.show(ui, icon_of(one), icon),
                                            }
                                        });
                                    ui.row().h(7).children(|_| {});
                                    if let Some(renaming) = naming.take() {
                                        touched.renamed =
                                            Window::name_field(ui, renaming, one.is_folder());
                                        return;
                                    }
                                    let text = ui.text(&name).w_fill().text_align(Align::Center);
                                    text.line_clamp(2);
                                    if !tags.any() {
                                        let below = ui.text(more).w_fill();
                                        let below = below.text_align(Align::Center);
                                        below.text_size(small).text_color(shades.quiet).truncate();
                                        return;
                                    }
                                    let line = ui.row().w_fill().gap(4);
                                    line.justify_center().items_center().children(|ui| {
                                        dots(ui, tags, 0.0);
                                        let below = ui.text(more).text_size(small);
                                        below.text_color(shades.quiet).truncate();
                                    });
                                });
                            if named {
                                // The field takes the pointer itself.
                                return None;
                            }
                            Some(over(ui, &name, high.min(tall), corner as f32, on, shades))
                        });
                        if let Some(tile) = tile {
                            note(ui, &tile, at, touched);
                            if one.is_folder() {
                                touched.put = carried.onto(ui, &tile, &path).or(touched.put.take());
                            }
                        }
                    }
                });
            });
        (area, across)
    }

    fn list(&mut self, ui: &mut Ui<'_>, shades: &Shades, touched: &mut Touched) -> Response {
        let weigh = self.weighs();
        let theme = ui.theme();
        let tab = &self.tabs[self.active];
        let small = theme.font_size - 1.0;
        let room = ui.available_width();
        // On a narrow window the name and the size are enough.
        let widths = [90.0, 100.0, 150.0].map(|w| grown(&theme, w));
        let shown = [true, room > 420.0, room > 560.0];
        let as_ = self.shown_as();
        let (by, down) = (as_.sort, as_.down);
        let mut sort = None;
        let look = &mut self.look;
        ui.row()
            .w_fill()
            .h(grown(&theme, 32.0))
            .px(24)
            .items_center()
            .children(|ui| {
                for (n, (which, words)) in columns().into_iter().enumerate() {
                    if n > 0 && !shown[n - 1] {
                        continue;
                    }
                    let cell = ui.row().gap(5).items_center();
                    let cell = if n == 0 {
                        cell.w_fill()
                    } else {
                        cell.w(widths[n - 1])
                    };
                    let (_, cell) = cell.children_with_response(|ui| {
                        let ink = if which == by {
                            colour(shades.ink)
                        } else {
                            shades.quiet
                        };
                        ui.text(words).text_size(small).text_color(ink);
                        if which == by {
                            let way = if down { "chevron-down" } else { "chevron-up" };
                            look.icon(ui, way, 11, shades.ink);
                        }
                    });
                    if cell.clicked() {
                        sort = Some(which);
                    }
                }
            });
        let (known, wanted, files) = (&self.known, &mut self.wanted, &mut self.files);
        let cut = self
            .board
            .as_ref()
            .filter(|board| board.cut)
            .map(|board| &board.paths[..])
            .unwrap_or(&[]);
        let (carried, renaming) = (&mut self.carried, &mut self.renaming);
        let corner = self.look.tokens(theme.is_dark()).radius_control as f32;
        let (icon, scale) = (as_.row, ui.scale_factor());
        // A find has the folder it lies in under its name.
        let want = tab.seeking().map(|find| &find.want);
        let lines = if want.is_some() { 44.0 } else { 0.0 };
        let tall = grown(&theme, (icon as f32 + 12.0).max(lines));
        let area = ui
            .list(tab.shown.len())
            .row_height(tall)
            .fill()
            .show(|ui, at| {
                let which = tab.shown[at];
                let one = &tab.all[which as usize];
                let on = tab.chosen.contains(&which);
                let name = one.shown();
                let path = tab.path(which);
                let aimed = carried.aimed.as_ref() == Some(&path);
                let mut naming = renaming.as_mut().filter(|one| one.path == path);
                let named = naming.is_some();
                let row = ui.stack().w_fill().h(tall).px(14).children(|ui| {
                    let ground = ui.canvas(Sizing::FILL, tall).pointer_events_none();
                    ground.paint(|p| {
                        let (w, h) = p.size();
                        if on || aimed {
                            p.rounded(Rect::new(0.0, 1.0, w, h - 2.0), corner, shades.chosen);
                        }
                    });
                    let inside = ui.row().fill().px(10).items_center();
                    let inside = if cut.contains(&path) {
                        inside.opacity(0.45)
                    } else {
                        inside
                    };
                    inside.children(|ui| {
                        ui.row().w_fill().gap(11).items_center().children(|ui| {
                            face(ui, files, one, &path, icon, (scale, corner), known, wanted);
                            if let Some(renaming) = naming.take() {
                                touched.renamed = Window::name_field(ui, renaming, one.is_folder());
                                return;
                            }
                            let Some(want) = want else {
                                ui.text(&name).truncate();
                                dots(ui, tags_of(one), 14.0);
                                return;
                            };
                            ui.column().w_fill().gap(1).children(|ui| {
                                marked(ui, &name, &want.marks(&name), shades);
                                let inside = crate::seek::lies_in(&one.name);
                                if !inside.is_empty() {
                                    let inside = ui.text(inside).text_size(small);
                                    inside.text_color(shades.quiet).truncate();
                                }
                            });
                            dots(ui, tags_of(one), 14.0);
                        });
                        let cells = [
                            below(one, &path, known, wanted, weigh),
                            one.kind.words().to_string(),
                            one.facts.map_or(String::new(), |facts| when(facts.changed)),
                        ];
                        for (n, words) in cells.iter().enumerate().filter(|(n, _)| shown[*n]) {
                            let text = ui.text(words).w(widths[n]).text_color(shades.quiet);
                            text.tabular_nums(true).truncate();
                        }
                    });
                    (!named).then(|| over(ui, &name, tall, corner, on, shades))
                });
                if let Some(row) = row {
                    note(ui, &row, at, touched);
                    if one.is_folder() {
                        touched.put = carried.onto(ui, &row, &path).or(touched.put.take());
                    }
                }
            });
        if let Some(by) = sort {
            self.sort(by);
            ui.request_repaint();
        }
        area
    }

    /// Names alone beside each other, for a folder with many files.
    fn compact(
        &mut self,
        ui: &mut Ui<'_>,
        room: f32,
        shades: &Shades,
        touched: &mut Touched,
    ) -> (Response, usize) {
        let theme = ui.theme();
        let icon = self.shown_as().row;
        let tall = grown(&theme, icon as f32 + 10.0);
        let inner = room - 28.0;
        let across = ((inner / grown(&theme, icon as f32 + 180.0)) as usize).max(1);
        let gap = 6.0;
        let wide = (inner - gap * (across - 1) as f32) / across as f32;
        let corner = self.look.tokens(theme.is_dark()).radius_control as f32;
        let tab = &self.tabs[self.active];
        let (known, wanted, files) = (&self.known, &mut self.wanted, &mut self.files);
        let board = self.board.as_ref().filter(|board| board.cut);
        let cut = board.map_or(&[][..], |board| &board.paths[..]);
        let (carried, renaming) = (&mut self.carried, &mut self.renaming);
        let (scale, count) = (ui.scale_factor(), tab.shown.len());
        let list = ui.list(count.div_ceil(across)).row_height(tall + 2.0);
        let area = list.fill().show(|ui, line| {
            let row = ui.row().w_fill().h(tall).px(14).gap(gap);
            row.children(|ui| {
                for at in line * across..((line + 1) * across).min(count) {
                    let which = tab.shown[at];
                    let one = &tab.all[which as usize];
                    let on = tab.chosen.contains(&which);
                    let (name, path) = (one.shown(), tab.path(which));
                    let aimed = carried.aimed.as_ref() == Some(&path);
                    let mut naming = renaming.as_mut().filter(|one| one.path == path);
                    let named = naming.is_some();
                    let cell = ui.stack().w(wide).h(tall).children(|ui| {
                        let ground = ui.canvas(Sizing::FILL, tall).pointer_events_none();
                        ground.paint(|p| {
                            let (w, h) = p.size();
                            if on || aimed {
                                p.rounded(Rect::new(0.0, 0.0, w, h), corner, shades.chosen);
                            }
                        });
                        let inside = ui.row().fill().px(9).gap(9).items_center();
                        let inside = match cut.contains(&path) {
                            true => inside.opacity(0.45),
                            false => inside,
                        };
                        inside.children(|ui| {
                            face(ui, files, one, &path, icon, (scale, corner), known, wanted);
                            match naming.take() {
                                Some(renaming) => {
                                    touched.renamed =
                                        Window::name_field(ui, renaming, one.is_folder());
                                }
                                None => {
                                    ui.text(&name).w_fill().truncate();
                                    dots(ui, tags_of(one), 14.0);
                                }
                            }
                        });
                        (!named).then(|| over(ui, &name, tall, corner, on, shades))
                    });
                    if let Some(cell) = cell {
                        note(ui, &cell, at, touched);
                        if one.is_folder() {
                            touched.put = carried.onto(ui, &cell, &path).or(touched.put.take());
                        }
                    }
                }
            });
        });
        (area, across)
    }

    /// The one chosen, bigger, or the folder itself.
    pub(super) fn preview_card(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        let weigh = self.weighs();
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let (shades, corner) = (Shades::of(tokens), tokens.radius_tile);
        let inner_corner = tokens.radius_control;
        let small = theme.font_size - 1.0;
        let scale = ui.scale_factor();
        let tab = &self.tabs[self.active];
        let (known, wanted, files) = (&self.known, &mut self.wanted, &mut self.files);
        let wide = grown(&theme, PREVIEW);
        let mut out = None;
        let card = ui.column().w(wide).h_fill().rounded(corner).bg(shades.card);
        let card = card.border(1, shades.line).p(14).gap(12);
        card.children(|ui| {
            let which = match tab.chosen.len() {
                1 => tab.chosen.first().copied(),
                many => {
                    let words = match many {
                        0 => tr("Choose a file to see it here.").to_string(),
                        _ => trf("{n} chosen", &[("n", &many.to_string())]),
                    };
                    ui.column().fill().center().children(|ui| {
                        ui.text(words)
                            .text_color(shades.quiet)
                            .text_align(Align::Center);
                    });
                    return;
                }
            };
            let Some(one) = which.and_then(|which| tab.all.get(which as usize)) else {
                return;
            };
            let path = tab.path(which.unwrap_or(0));
            let inner = wide - 30.0;
            let text = match one.kind {
                Kind::Text | Kind::Code | Kind::Web | Kind::Other => {
                    let ask = Ask::Text(path.clone());
                    match known.get(&ask) {
                        Some(Known::Text(text)) if !text.is_empty() => Some(text),
                        Some(_) => None,
                        None => {
                            wanted.push(ask);
                            None
                        }
                    }
                }
                _ => None,
            };
            let room = (inner, inner * 0.85);
            if let Some(text) = text {
                let page = ui.column().w_fill().h(inner).p(10).overflow_hidden();
                let page = page.rounded(inner_corner).bg(theme.background);
                page.children(|ui| {
                    ui.text(text).mono().text_size(small - 1.0).w_fill();
                });
            } else {
                ui.column().w_fill().h(room.1).center().children(|ui| {
                    match small_picture(one, &path, room, scale, known, wanted) {
                        Some(picture) => {
                            let (w, h) = picture.size();
                            let (w, h) = (w as f32 / scale, h as f32 / scale);
                            let frame = ui.row().size(w, h).rounded(inner_corner);
                            frame.overflow_hidden().children(|ui| {
                                ui.image(picture).size(w, h);
                            });
                        }
                        None => files.show(ui, icon_of(one), 112),
                    }
                });
            }
            let name = ui.text(one.shown()).font_weight(cpui::FontWeight(600));
            name.w_fill().line_clamp(3);
            let facts = [
                (tr("Kind"), one.kind.words().to_string()),
                (tr("Size"), below(one, &path, known, wanted, weigh)),
                (
                    tr("Changed"),
                    one.facts.map_or(String::new(), |facts| when(facts.changed)),
                ),
                (
                    tr("In"),
                    path.parent()
                        .map_or(String::new(), |at| at.display().to_string()),
                ),
            ];
            ui.column().w_fill().gap(7).children(|ui| {
                for (words, value) in facts.iter().filter(|(_, value)| !value.is_empty()) {
                    ui.row().w_fill().gap(10).items_start().children(|ui| {
                        let label = ui.text(words).w(grown(&theme, 62.0));
                        label.text_size(small).text_color(shades.quiet);
                        ui.text(value).w_fill().text_size(small).line_clamp(3);
                    });
                }
            });
            ui.spacer();
            if ui.button(tr("Open")).w_fill().clicked() {
                out = Some(Do::Open);
            }
        });
        out
    }

    /// What the folder holds at the left, what is chosen at the right.
    pub(super) fn foot(&mut self, ui: &mut Ui<'_>) {
        let weigh = self.weighs();
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let small = theme.font_size - 1.0;
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let folders = tab
            .shown
            .iter()
            .filter(|at| tab.all[**at as usize].is_folder())
            .count();
        let files = tab.shown.len() - folders;
        let holds = [
            (
                folders > 0 || files == 0,
                (tr("1 folder"), tr("{n} folders")),
                folders,
            ),
            (files > 0, (tr("1 file"), tr("{n} files")), files),
        ];
        let holds: Vec<String> = holds
            .iter()
            .filter(|(on, ..)| *on)
            .map(|(_, words, n)| counted(*n, *words))
            .collect();
        let holds = match tab.seeking() {
            // Told once it ended, as it grows until then.
            Some(find) if !find.going => {
                let many = tab.shown.len().to_string();
                let took = format!("{:.1}", find.took.as_secs_f32());
                match &took[..] {
                    "0.0" => trf("{n} found", &[("n", &many)]),
                    _ => trf("{n} found in {s} seconds", &[("n", &many), ("s", &took)]),
                }
            }
            _ => holds.join(", "),
        };
        let known = &self.known;
        ui.row()
            .w_fill()
            .h(grown(&theme, 34.0))
            .px(26)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.text(holds).text_size(small).text_color(shades.quiet);
                ui.spacer();
                let chosen = || tab.chosen.iter().filter_map(|at| tab.all.get(*at as usize));
                let (name, more) = match tab.chosen.len() {
                    0 => return,
                    1 => {
                        let Some(one) = chosen().next() else { return };
                        let path = tab.path(tab.chosen.first().copied().unwrap_or(0));
                        (
                            one.shown(),
                            below(one, &path, known, &mut Vec::new(), weigh),
                        )
                    }
                    many => {
                        let all: u64 = chosen()
                            .filter(|one| !one.is_folder())
                            .filter_map(|one| Some(one.facts?.size))
                            .sum();
                        (
                            trf("{n} chosen", &[("n", &many.to_string())]),
                            kinds::size(all),
                        )
                    }
                };
                let name = ui
                    .text(name)
                    .text_size(small)
                    .font_weight(cpui::FontWeight(600));
                name.truncate();
                ui.text(more).text_size(small).text_color(shades.quiet);
            });
    }
}

fn tags_of(one: &Entry) -> Tags {
    one.facts.map_or(Tags::default(), |facts| facts.tags)
}

/// A name with the words that were searched for marked in it.
fn marked(ui: &mut Ui<'_>, name: &str, marks: &[Range<usize>], shades: &Shades) {
    let size = ui.theme().font_size;
    ui.stack().w_fill().children(|ui| {
        let under = ui.canvas(Sizing::FILL, Sizing::FILL).pointer_events_none();
        under.paint(|p| {
            let (w, h) = p.size();
            for one in marks {
                let wide = |to| p.measure(Font::ui(size), &name[..to]);
                let from = (wide(one.start) - 1.5).max(0.0);
                let to = (wide(one.end) + 1.5).min(w);
                if from < to {
                    p.rounded(Rect::new(from, 0.0, to - from, h), 4.0, shades.chosen_line);
                }
            }
        });
        ui.text(name).truncate();
    });
}

/// What takes the pointer for a file: it lies over the file's picture and
/// words, which would keep the press to themselves.
fn over(
    ui: &mut Ui<'_>,
    name: &str,
    tall: f32,
    corner: f32,
    on: bool,
    shades: &Shades,
) -> Response {
    let hover = shades.hover;
    let whole = ui
        .canvas(Sizing::FILL, tall)
        .aria_role(Role::ListBoxOption)
        .aria_label(name);
    whole.paint(|p| {
        let (w, h) = p.size();
        if p.response().hovered() && !on {
            p.rounded(Rect::new(0.0, 0.0, w, h), corner, hover);
        }
    })
}

fn note(ui: &mut Ui<'_>, on: &Response, at: usize, touched: &mut Touched) {
    if on.clicked() {
        touched.pressed = Some((at, on.clicks()));
    }
    if on.secondary_clicked() {
        touched.menu = Some(at);
    }
    if on.middle_clicked() {
        touched.beside = Some(at);
    }
    let was = ui.is_dragging();
    if ui.drag_source(on, || Load) && !was {
        touched.carried = Some(at);
    }
}

/// Whether `name` is about one line in `room`.
fn fits(ui: &Ui<'_>, name: &str, room: f32) -> bool {
    name.chars().count() as f32 * ui.theme().font_size * 0.53 < room
}

/// `n` in words: the first for one, the second for any other number.
pub fn counted(n: usize, (one, more): (&str, &str)) -> String {
    if n == 1 {
        return one.to_string();
    }
    let mut digits = n.to_string();
    for at in (1..digits.len())
        .rev()
        .filter(|at| (digits.len() - at).is_multiple_of(3))
        .collect::<Vec<_>>()
    {
        // A narrow space reads the same in every language.
        digits.insert(at, '\u{202f}');
    }
    more.replace("{n}", &digits)
}

/// The size of a file, or how much is in a folder: how many things, or how
/// big all of them are where it is to `weigh` them.
fn below(
    one: &Entry,
    path: &Path,
    known: &super::Memory,
    wanted: &mut Vec<Ask>,
    weigh: bool,
) -> String {
    if !one.is_folder() {
        return one
            .facts
            .map_or(String::new(), |facts| kinds::size(facts.size));
    }
    let ask = match weigh {
        true => Ask::Weigh(path.to_path_buf()),
        false => Ask::Count(path.to_path_buf()),
    };
    match known.get(&ask) {
        Some(Known::Count(n)) => counted(*n, (tr("1 item"), tr("{n} items"))),
        Some(Known::Weight(bytes, false)) => kinds::size(*bytes),
        // Some of it belongs to another account.
        Some(Known::Weight(bytes, true)) => trf("over {size}", &[("size", &kinds::size(*bytes))]),
        Some(_) => String::new(),
        None => {
            wanted.push(ask);
            // A big folder takes a while.
            if weigh { "…".into() } else { String::new() }
        }
    }
}

/// The picture itself, small, once it is drawn.
pub fn small_picture<'k>(
    one: &Entry,
    path: &Path,
    room: (f32, f32),
    scale: f32,
    known: &'k super::Memory,
    wanted: &mut Vec<Ask>,
) -> Option<&'k cpui::Bitmap> {
    if one.kind != Kind::Picture || !edel::pictures::reads(path) {
        return None;
    }
    let px = |n: f32| (n * scale).round() as u32;
    let ask = Ask::Small(path.to_path_buf(), px(room.0), px(room.1));
    match known.get(&ask) {
        Some(Known::Picture(picture)) => Some(picture),
        Some(_) => None,
        None => {
            wanted.push(ask);
            None
        }
    }
}

/// A small picture with its corners and its shadow.
fn framed(ui: &mut Ui<'_>, picture: &cpui::Bitmap, scale: f32, corner: f32) {
    let (w, h) = picture.size();
    let (w, h) = (w as f32 / scale, h as f32 / scale);
    let frame = ui.row().size(w, h).rounded(corner.min(h / 8.0).min(8.0));
    frame.shadow_sm().overflow_hidden().children(|ui| {
        ui.image(picture).size(w, h);
    });
}

/// The icon of a line, or the picture itself where the line is tall enough
/// to see something in it.
#[expect(clippy::too_many_arguments, reason = "borrowed apart from the window")]
fn face(
    ui: &mut Ui<'_>,
    files: &mut super::Files,
    one: &Entry,
    path: &Path,
    icon: u32,
    (scale, corner): (f32, f32),
    known: &super::Memory,
    wanted: &mut Vec<Ask>,
) {
    let room = (icon as f32, icon as f32);
    let picture = match icon >= 32 {
        true => small_picture(one, path, room, scale, known, wanted),
        false => None,
    };
    let place = ui.row().size(room.0, room.1).center();
    place.children(|ui| match picture {
        Some(picture) => framed(ui, picture, scale, corner),
        None => files.show(ui, icon_of(one), icon),
    });
}

/// The icon theme's name for it; the person's own folders have theirs.
pub fn icon_of(one: &Entry) -> &'static str {
    one.kind.icon()
}

/// When a file changed: the time where it was today, the day else.
pub fn when(seconds: i64) -> String {
    let Ok(at) = jiff::Timestamp::from_second(seconds) else {
        return String::new();
    };
    let zone = jiff::tz::TimeZone::system();
    let (at, now) = (at.to_zoned(zone), jiff::Zoned::now());
    if at.date() == now.date() {
        return trf(
            "Today, {time}",
            &[("time", &at.strftime("%H:%M").to_string())],
        );
    }
    let how = if at.year() == now.year() {
        "%-d %b, %H:%M"
    } else {
        "%-d %b %Y"
    };
    at.strftime(how).to_string()
}

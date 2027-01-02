//! The home page: what was used last, the person's folders, and the disks,
//! servers and clouds with the room on them. It shows what the side list and
//! the workers know, and keeps nothing of its own.

use std::path::{Path, PathBuf};

use cpui::accesskit::Role;
use cpui::{Color, FontWeight, Rect, Response, Sizing, Ui};
use edel::i18n::{tr, trf};
use edel_look::buttons::{Round, Shades, Stand};
use edel_look::{Look, grown};

use super::cloud::{self, Sky};
use super::far::{self, Far};
use super::keys::Do;
use super::phone::PHONE;
use super::side::{bar, room_left};
use super::tab::Where;
use super::view::{ago, counted, icon_of, small_picture};
use super::{Files, Go, Known, Memory, Window, menu};
use crate::disks::Disk;
use crate::folder::Entry;
use crate::front::{PARTS, Part};
use crate::kinds::Kind;
use crate::servers::{self, Server};
use crate::work::Ask;
use crate::{places, seek};

/// Between two cards.
const GAP: f32 = 10.0;
/// The least width of a file's card and of the others.
const FILE: f32 = 150.0;
const CARD: f32 = 215.0;

/// A disk, a server or a cloud.
struct Store {
    icon: &'static str,
    name: String,
    /// Its top, while it is open.
    at: Option<PathBuf>,
    /// What is said in place of its room while it is not.
    shut: &'static str,
    /// What opens and closes it; none for what is always there.
    what: Option<What>,
    leaving: bool,
}

#[derive(Clone)]
enum What {
    Disk(Disk),
    Server(Server),
    Cloud(String),
}

/// How the cards are drawn.
struct Pen {
    shades: Shades,
    /// A file's page, as the window.
    page: Color,
    corner: f32,
    small: f32,
    scale: f32,
}

impl Window {
    pub(super) fn home(&mut self, ui: &mut Ui<'_>, room: f32) -> Option<Go> {
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let pen = Pen {
            shades: Shades::of(tokens),
            page: theme.background,
            corner: tokens.radius_tile as f32,
            small: theme.font_size - 1.0,
            scale: ui.scale_factor(),
        };
        let room = room - 40.0;
        let fits = |least: f32| ((room + GAP) / (grown(&theme, least) + GAP)) as usize;
        let wide = |many: usize| (room - GAP * (many - 1) as f32) / many as f32;
        let stores = self.stores();
        let (mut go, mut put, mut did) = (None, None, None);
        let (front, mut turn) = (self.front, None);
        let phone = ui.window_size().0 < PHONE;
        let tab = self.tabs.get(self.active)?;
        let (known, wanted, files) = (&self.known, &mut self.wanted, &mut self.files);
        let (look, side, carried) = (&mut self.look, &self.side, &mut self.carried);
        let page = ui.scroll().fill();
        page.children(|ui| {
            let page = ui.column().w_fill().px(20).pb(20).gap(GAP);
            page.children(|ui| {
                let many = fits(FILE).clamp(2, 6);
                let last = tab.all.iter().filter(|one| !one.is_folder()).take(many);
                let last: Vec<&Entry> = last.collect();
                // The parts, each called by its name, which also hides it.
                let mut part = |ui: &mut Ui<'_>, look: &mut Look, part: Part| {
                    if !front.shows(part) {
                        return false;
                    }
                    let line = head(ui, menu::words(part));
                    ui.context_menu(&line).children(|ui| {
                        turn = menu::parts(ui, look, &front).or(turn.take());
                    });
                    true
                };
                if !last.is_empty() && part(ui, look, Part::Recent) {
                    ui.row().w_fill().gap(GAP).items_start().children(|ui| {
                        for one in last {
                            let card = file(ui, files, one, wide(many), &pen, known, wanted);
                            let to = PathBuf::from(&one.name);
                            if card.clicked() {
                                go = Some(Go::File(to.clone()));
                            }
                            ui.context_menu(&card).children(|ui| {
                                let words = tr("Show in its folder");
                                if menu::item(ui, look, "folder", words, None, true) {
                                    go = Some(Go::There(to));
                                }
                            });
                        }
                    });
                }
                let many = if phone { 3 } else { fits(CARD).clamp(1, 5) };
                if part(ui, look, Part::Folders) {
                    // What lies on the desktop is in view there.
                    let own = side.own.iter().skip(1);
                    let own = own.filter(|one| one.icon != "page-displays");
                    let own = own.map(|one| (one, false));
                    let mut all: Vec<_> = own
                        .chain(side.pinned.iter().map(|one| (one, true)))
                        .collect();
                    // On a phone that is Browse, at the bottom.
                    let home = side.own.first().filter(|_| !phone);
                    all.extend(home.map(|one| (one, false)));
                    for line in all.chunks(many) {
                        ui.row().w_fill().gap(GAP).children(|ui| {
                            for (one, pinned) in line {
                                let to = Where::Folder(one.path.clone());
                                let name = match one.path == places::home() {
                                    // The page itself is called Home.
                                    true => to.name(),
                                    false => one.name.clone(),
                                };
                                let below = match (pinned, count(&one.path, known, wanted)) {
                                    (true, Some(items)) => {
                                        trf("pinned, {items}", &[("items", &items)])
                                    }
                                    (true, None) => tr("pinned").into(),
                                    (false, items) => items.unwrap_or_default(),
                                };
                                let aimed = carried.aimed.as_ref() == Some(&one.path);
                                if phone {
                                    let card = folder(ui, files, &name, wide(many), aimed, &pen);
                                    put = carried.onto(ui, &card, &one.path).or(put.take());
                                    go = lead(&card, to).or(go.take());
                                    continue;
                                }
                                let card = card(ui, &name, (wide(many), 52.0), aimed, &pen, |ui| {
                                    let inside = ui.row().fill().px(14).gap(13).items_center();
                                    inside.children(|ui| {
                                        files.show(ui, "folder", 30);
                                        two(ui, &name, &below, &pen);
                                    });
                                });
                                put = carried.onto(ui, &card, &one.path).or(put.take());
                                go = lead(&card, to).or(go.take());
                            }
                        });
                    }
                }
                if part(ui, look, Part::Disks) {
                    let many = if phone { 1 } else { many };
                    for line in stores.chunks(many) {
                        ui.row().w_fill().gap(GAP).children(|ui| {
                            for one in line {
                                let has = one.at.as_ref().and_then(|at| left(at, known, wanted));
                                let below = match (&one.at, has) {
                                    (None, _) => one.shut.into(),
                                    (_, Some((free, whole))) => room_left(free, whole),
                                    _ => String::new(),
                                };
                                let size = (wide(many), 68.0);
                                let mut close = false;
                                let card = ui.stack().children(|ui| {
                                    let card = card(ui, &one.name, size, false, &pen, |ui| {
                                        let inside =
                                            ui.column().fill().px(14).justify_center().gap(9);
                                        inside.children(|ui| {
                                            let end = if one.what.is_some() { 30.0 } else { 0.0 };
                                            let line = ui.row().w_fill().pr(end).gap(13);
                                            line.items_center().children(|ui| {
                                                look.icon(ui, one.icon, 18, pen.shades.ink);
                                                two(ui, &one.name, &below, &pen);
                                            });
                                            if let Some((free, whole)) = has {
                                                let used = 1.0 - free as f32 / whole as f32;
                                                bar(ui, &pen.shades, used);
                                            }
                                        });
                                    });
                                    if one.at.is_some() && one.what.is_some() {
                                        let words = match one.what {
                                            Some(What::Disk(_)) => tr("Eject"),
                                            Some(What::Server(_)) => tr("Disconnect"),
                                            _ => tr("Close"),
                                        };
                                        let words = format!("{words}: {}", one.name);
                                        let stand =
                                            if one.leaving { Stand::Off } else { Stand::Free };
                                        let end = ui.row().w(size.0).px(9).pt(12).justify_end();
                                        end.children(|ui| {
                                            close = Round::new("eject", &words)
                                                .size(28.0)
                                                .stand(stand)
                                                .show(ui, look)
                                                .clicked();
                                        });
                                    }
                                    card
                                });
                                if close {
                                    did = one.what.clone().map(|what| (what, true));
                                } else if let Some(at) = &one.at {
                                    go = lead(&card, Where::Folder(at.clone())).or(go.take());
                                } else if card.clicked() {
                                    did = one.what.clone().map(|what| (what, false));
                                }
                            }
                        });
                    }
                }
                if PARTS.iter().all(|one| !front.shows(*one)) {
                    let words = tr("Everything here is hidden. The menu brings it back.");
                    let line = ui.row().w_fill().pt(40).justify_center();
                    line.children(|ui| {
                        ui.text(words).text_color(pen.shades.quiet);
                    });
                }
            });
        });
        if let Some(part) = turn {
            self.act(ui, Do::Front(part));
        }
        if let Some((what, to, own)) = put {
            self.put(ui, what, to, own);
        }
        match did {
            Some((What::Disk(disk), true)) => {
                if let Some(disks) = &mut self.disks {
                    disks.eject(&disk);
                }
            }
            Some((What::Disk(disk), false)) => self.open_disk(disk),
            Some((What::Server(server), true)) => self.far(Far::Leave(server)),
            Some((What::Server(server), false)) => self.far(Far::Join(server.address)),
            Some((What::Cloud(name), true)) => self.sky(ui, Sky::Leave(name)),
            Some((What::Cloud(name), false)) => self.sky(ui, Sky::Open(name)),
            None => {}
        }
        go
    }

    /// This computer first, then what the side list has.
    fn stores(&self) -> Vec<Store> {
        let computer = PathBuf::from("/");
        let mut all = vec![Store {
            icon: "disk",
            name: Where::Folder(computer.clone()).name(),
            at: Some(computer),
            shut: "",
            what: None,
            leaving: false,
        }];
        let disks = self.disks.as_ref();
        let known = disks.map_or(&[][..], |disks| &disks.all);
        all.extend(known.iter().map(|one| Store {
            icon: if one.locked { "lock" } else { "disk" },
            name: one.name.clone(),
            at: one.at.clone(),
            shut: if one.locked {
                tr("Locked")
            } else {
                tr("Not open")
            },
            what: Some(What::Disk(one.clone())),
            leaving: disks.is_some_and(|disks| disks.busy.contains(&one.id)),
        }));
        let others = self.side.other_disks(known).into_iter();
        all.extend(others.map(|one| Store {
            icon: one.icon,
            name: one.name,
            at: Some(one.path),
            shut: "",
            what: None,
            leaving: false,
        }));
        if let Some(clouds) = &self.clouds {
            all.extend(clouds.all.iter().map(|one| Store {
                icon: cloud::ICON,
                name: one.name.clone(),
                at: one.at.clone(),
                shut: tr("Not connected"),
                what: Some(What::Cloud(one.name.clone())),
                leaving: clouds.leaving.contains(&one.name),
            }));
        }
        if let Some(servers) = &self.servers {
            let names = servers::names(servers.all.iter());
            all.extend(servers.all.iter().zip(names).map(|(one, name)| Store {
                icon: far::ICON,
                name,
                at: one.at.clone().map(|(_, at)| at),
                shut: tr("Not connected"),
                what: Some(What::Server(one.clone())),
                leaving: servers.leaving.contains(&one.address),
            }));
        }
        all
    }
}

fn head(ui: &mut Ui<'_>, words: &str) -> Response {
    let line = ui.row().w_fill().pt(10).pb(2);
    let (_, line) = line.children_with_response(|ui| {
        ui.text(words).font_weight(FontWeight(600));
    });
    line
}

/// A name and what is said of it under it.
fn two(ui: &mut Ui<'_>, name: &str, below: &str, pen: &Pen) {
    ui.column().w_fill().gap(1).children(|ui| {
        ui.text(name).truncate();
        if !below.is_empty() {
            let below = ui.text(below).text_size(pen.small);
            below.text_color(pen.shades.quiet).truncate();
        }
    });
}

/// A folder on a phone: its icon with the name under it.
fn folder(
    ui: &mut Ui<'_>,
    files: &mut Files,
    name: &str,
    wide: f32,
    aimed: bool,
    pen: &Pen,
) -> Response {
    let tall = grown(&ui.theme(), 84.0);
    let ground = match aimed {
        true => pen.shades.chosen_line,
        false => pen.page,
    };
    ui.stack().size(wide, tall).children(|ui| {
        let inside = ui.column().size(wide, tall).rounded(pen.corner).bg(ground);
        inside.center().gap(8).children(|ui| {
            files.show(ui, "folder", 48);
            ui.text(name).text_size(pen.small).truncate();
        });
        press(ui, name, tall, pen)
    })
}

/// A card to press, `size` wide and high, with what is `inside`.
fn card(
    ui: &mut Ui<'_>,
    name: &str,
    size: (f32, f32),
    aimed: bool,
    pen: &Pen,
    inside: impl FnOnce(&mut Ui<'_>),
) -> Response {
    let (wide, tall) = (size.0, grown(&ui.theme(), size.1));
    let ground = if aimed {
        pen.shades.chosen_line
    } else {
        pen.shades.card
    };
    ui.stack().size(wide, tall).children(|ui| {
        let card = ui.column().size(wide, tall).rounded(pen.corner).bg(ground);
        card.children(inside);
        press(ui, name, tall, pen)
    })
}

/// What takes the pointer and the keyboard for a card: it lies over its
/// words, which would keep the press to themselves.
fn press(ui: &mut Ui<'_>, name: &str, tall: f32, pen: &Pen) -> Response {
    let whole = ui.canvas(Sizing::FILL, tall).focusable();
    whole.aria_role(Role::Link).aria_label(name).paint(|p| {
        let (w, h) = p.size();
        if p.response().hovered() {
            p.rounded(Rect::new(0.0, 0.0, w, h), pen.corner, pen.shades.hover);
        }
    })
}

fn lead(card: &Response, to: Where) -> Option<Go> {
    if card.middle_clicked() {
        return Some(Go::Beside(to));
    }
    card.clicked().then_some(Go::Here(to))
}

/// A file used last: its picture or its first words, its name, and where it
/// lies and when it was used.
fn file(
    ui: &mut Ui<'_>,
    files: &mut Files,
    one: &Entry,
    wide: f32,
    pen: &Pen,
    known: &Memory,
    wanted: &mut Vec<Ask>,
) -> Response {
    let tall = (wide * 0.56).round();
    let text_scale = ui.theme().text_scale;
    let path = PathBuf::from(&one.name);
    let name = path.file_name().unwrap_or(&one.name).to_string_lossy();
    ui.column().w(wide).gap(7).children(|ui| {
        let pressed = ui.stack().size(wide, tall).children(|ui| {
            let page = ui.row().size(wide, tall).rounded(pen.corner);
            let page = page
                .bg(pen.page)
                .border(1, pen.shades.line)
                .overflow_hidden();
            // A picture fills its card, so it is asked for with room to spare.
            let room = (wide, wide * 1.5);
            if let Some(picture) = small_picture(one, &path, room, pen.scale, known, wanted) {
                let (w, h) = picture.size();
                let (w, h) = (w as f32 / pen.scale, h as f32 / pen.scale);
                page.children(|ui| {
                    let (x, y) = ((wide - w) / 2.0, (tall - h) / 2.0);
                    ui.image(picture).size(w, h).offset(x, y);
                });
            } else if let Some(text) = words(one, &path, known, wanted) {
                let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
                let first = lines.next().unwrap_or_default();
                let rest: Vec<&str> = lines.take(8).collect();
                // Only whole lines, the first of them a little taller.
                let size = pen.small - 2.0;
                let line = (size * 1.4).round();
                let many = ((tall - 24.0 - line) / line).max(1.0) as u32;
                page.items_start().children(|ui| {
                    let inside = ui.column().w_fill().px(12).pt(10).gap(2);
                    inside.children(|ui| {
                        let first = ui.text(first).text_size(pen.small);
                        first.font_weight(FontWeight(600)).truncate();
                        let rest = ui.text(rest.join("\n")).w_fill();
                        let rest = rest.text_size(size).line_height(line / text_scale);
                        rest.text_color(pen.shades.quiet).line_clamp(many);
                    });
                });
            } else {
                page.center()
                    .children(|ui| files.show(ui, icon_of(one), 48));
            }
            press(ui, &name, tall, pen)
        });
        let over = path.parent().map(|over| Where::Folder(over.into()).name());
        let when = one.facts.map_or(String::new(), |facts| ago(facts.changed));
        let below = [over.unwrap_or_default(), when];
        let below = below.iter().filter(|one| !one.is_empty()).cloned();
        two(ui, &name, &below.collect::<Vec<_>>().join(", "), pen);
        pressed
    })
}

/// The first words in it, where a file of its kind has any to show.
fn words<'k>(
    one: &Entry,
    path: &Path,
    known: &'k Memory,
    wanted: &mut Vec<Ask>,
) -> Option<&'k str> {
    let has = match one.kind {
        Kind::Text | Kind::Code | Kind::Other => true,
        Kind::Document | Kind::Slides => seek::is_packed(path),
        _ => false,
    };
    if !has {
        return None;
    }
    let ask = Ask::Text(path.to_path_buf());
    match known.get(&ask) {
        Some(Known::Text(text)) => Some(text)
            .filter(|text| !text.trim().is_empty())
            .map(|t| &t[..]),
        Some(_) => None,
        None => {
            wanted.push(ask);
            None
        }
    }
}

/// How many things are in a folder.
fn count(path: &Path, known: &Memory, wanted: &mut Vec<Ask>) -> Option<String> {
    let ask = Ask::Count(path.to_path_buf());
    match known.get(&ask) {
        Some(Known::Count(n)) => Some(counted(*n, (tr("1 item"), tr("{n} items")))),
        Some(_) => None,
        None => {
            wanted.push(ask);
            None
        }
    }
}

/// The free and the whole room there.
fn left(path: &Path, known: &Memory, wanted: &mut Vec<Ask>) -> Option<(u64, u64)> {
    let ask = Ask::Room(path.to_path_buf());
    match known.get(&ask) {
        Some(Known::Room(free, whole)) => Some((*free, *whole)),
        Some(_) => None,
        None => {
            wanted.push(ask);
            None
        }
    }
}

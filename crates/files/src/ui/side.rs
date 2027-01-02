//! The places at the side, a card of its own in the window, and the room on
//! the disk at its foot.

use std::path::Path;

use cpui::Ui;
use cpui::accesskit::Role;
use edel::i18n::{tr, trf};
use edel_look::buttons::{Round, Shades, Stand};
use edel_look::{colour, grown};

use super::bits::{all_dots, place};
use super::cloud::{self, Sky};
use super::far::{Far, ICON};
use super::tab::Where;
use super::{Go, Window, menu};
use crate::disks::Disk;
use crate::kept::Search;
use crate::seek::{Reach, Want};
use crate::tags::Tags;
use crate::{kinds, places, servers};

pub const WIDE: f32 = 206.0;

/// What the side list shows, read again when the person comes back.
pub struct Side {
    /// Home and its folders.
    pub own: Vec<places::Place>,
    pub pinned: Vec<places::Place>,
    disks: Vec<places::Place>,
}

impl Side {
    pub fn read() -> Side {
        Side {
            own: places::own(),
            pinned: places::pinned(),
            disks: places::disks(),
        }
    }
}

impl Side {
    /// The disks that are open and not among `known`.
    pub fn other_disks(&self, known: &[Disk]) -> Vec<places::Place> {
        let is =
            |one: &&places::Place| known.iter().any(|disk| disk.at.as_ref() == Some(&one.path));
        self.disks.iter().filter(|one| !is(one)).cloned().collect()
    }

    pub fn pins(&self, path: &Path) -> bool {
        self.pinned.iter().any(|one| one.path == path)
    }

    pub fn pin(&mut self, path: &Path, on: bool) {
        if let Err(error) = places::pin_or_not(path, on) {
            eprintln!("edel-files: the pinned folders: {error}");
        }
        self.pinned = places::pinned();
    }
}

impl Window {
    pub(super) fn side(&mut self, ui: &mut Ui<'_>) -> Option<Go> {
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let shades = Shades::of(tokens);
        let on_accent = tokens.accent_text;
        let (corner, small) = (tokens.radius_tile, theme.font_size - 1.0);
        let here = self.tab().map(|tab| tab.at.clone());
        let mut go = None;
        let disks = self.disks.as_ref();
        let all = disks.map_or(Vec::new(), |disks| disks.all.clone());
        let busy = disks.map_or(Vec::new(), |disks| disks.busy.clone());
        // Those that were opened some other way.
        let others = self.side.other_disks(&all);
        let (mut open, mut eject, mut far, mut unpin) = (None, None, None, None);
        let servers = self.servers.as_ref().map_or(Vec::new(), |servers| {
            let names = servers::names(servers.all.iter());
            let all = servers.all.iter().zip(names);
            all.map(|(one, name)| (one.clone(), name, servers.leaving.contains(&one.address)))
                .collect()
        });
        let clouds: Vec<_> = self.clouds.as_ref().map_or(Vec::new(), |clouds| {
            let all = clouds.all.iter();
            all.map(|one| (one.clone(), clouds.leaving.contains(&one.name)))
                .collect()
        });
        let mut sky = None;
        let now = self.to_keep();
        let same = |one: &Search| {
            let now = now.as_ref();
            now.is_some_and(|now| now.folder == one.folder && now.want == one.want)
        };
        let searches = self.kept.searches().iter();
        let searches: Vec<_> = searches.map(|one| (one.clone(), same(one))).collect();
        let tagged = self.kept.tagged();
        // The search is what is open then, not the folder.
        let here = here.filter(|_| !searches.iter().any(|(_, on)| *on));
        // The ring says which tag's files are shown.
        let only = |now: &Search| {
            let tag = now.want.tag?;
            let want = Want {
                tag: Some(tag),
                reach: Reach::Home,
                ..Want::default()
            };
            (now.want == want).then(|| Tags::one(tag))
        };
        let lit = now.as_ref().and_then(only).unwrap_or_default();
        let (mut seek, mut called, mut dropped) = (None, None, None);
        let (look, side) = (&mut self.look, &self.side);
        let (mut put, doing) = (None, &mut self.doing);
        let carried = &mut self.carried;
        let mut row =
            |ui: &mut Ui<'_>, look: &mut _, icon: &str, name: &str, to: Where, end: f32| {
                // What is let go on Home lies in the home folder then.
                let into = match &to {
                    Where::Folder(at) => Some(at.clone()),
                    Where::Home => Some(places::home()),
                    Where::Recent => None,
                };
                let aimed = into.is_some() && carried.aimed == into;
                let pressed = place(ui, look, icon, name, here.as_ref() == Some(&to), aimed, end);
                if let Some(at) = &into {
                    put = carried.onto(ui, &pressed, at).or(put.take());
                }
                if pressed.middle_clicked() {
                    go = Some(Go::Beside(to));
                } else if pressed.clicked() {
                    go = Some(Go::Here(to));
                }
                pressed
            };
        let words = |ui: &mut Ui<'_>, words: &str| {
            let head = ui.row().h(grown(&theme, 28.0)).px(15).items_center();
            head.children(|ui| {
                ui.text(words)
                    .text_size(small)
                    .text_color(shades.quiet)
                    .response()
            });
        };
        let wide = grown(&theme, WIDE);
        let card = ui.column().w(wide).h_fill().rounded(corner);
        let card = card.bg(shades.card).border(1, shades.line).p(10);
        card.children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                words(ui, tr("Places"));
                for (n, one) in side.own.iter().enumerate() {
                    let to = match n {
                        0 => Where::Home,
                        _ => Where::Folder(one.path.clone()),
                    };
                    row(ui, look, one.icon, &one.name, to, 0.0);
                }
                let line = ui.row().w_fill().h(1).my(6).mx(10).bg(shades.line);
                line.children(|_| {});
                row(ui, look, "clock", tr("Recent"), Where::Recent, 0.0);
                row(
                    ui,
                    look,
                    "trash",
                    tr("Trash"),
                    Where::Folder(places::trash()),
                    0.0,
                );
                if !side.pinned.is_empty() {
                    words(ui, tr("Pinned"));
                }
                for one in &side.pinned {
                    let to = Where::Folder(one.path.clone());
                    let pressed = row(ui, look, one.icon, &one.name, to, 0.0);
                    ui.context_menu(&pressed).children(|ui| {
                        let words = tr("Unpin from the side list");
                        if menu::item(ui, look, "pin", words, None, true) {
                            unpin = Some(one.path.clone());
                        }
                    });
                }
                if !searches.is_empty() {
                    words(ui, tr("Searches"));
                }
                for (one, on) in &searches {
                    let pressed = place(ui, look, "search", &one.name, *on, false, 0.0);
                    if pressed.clicked() {
                        seek = Some((one.folder.clone(), one.want.clone()));
                    }
                    ui.context_menu(&pressed).children(|ui| {
                        if menu::item(ui, look, "edit", tr("Rename"), None, true) {
                            called = Some(one.clone());
                        }
                        let words = tr("Remove from the side list");
                        if menu::item(ui, look, "unpin", words, None, true) {
                            dropped = Some(one.clone());
                        }
                    });
                }
                if tagged {
                    words(ui, tr("Tags"));
                    let line = ui.row().w_fill().px(11).pb(4).items_center();
                    let pressed = line
                        .justify_between()
                        .children(|ui| all_dots(ui, &shades, lit, Role::Link));
                    if let Some(tag) = pressed {
                        let want = Want {
                            tag: Some(tag),
                            ..Want::default()
                        };
                        seek = Some((None, want));
                    }
                }
                if !all.is_empty() || !others.is_empty() {
                    words(ui, tr("Disks"));
                }
                for disk in &all {
                    let Some(at) = &disk.at else {
                        let icon = if disk.locked { "lock" } else { "disk" };
                        if place(ui, look, icon, &disk.name, false, false, 0.0).clicked() {
                            open = Some(disk.clone());
                        }
                        continue;
                    };
                    ui.stack().w_fill().children(|ui| {
                        let to = Where::Folder(at.clone());
                        let on = here.as_ref() == Some(&to);
                        row(ui, look, "disk", &disk.name, to, 20.0);
                        let stand = match busy.contains(&disk.id) {
                            true => Stand::Off,
                            false if on => Stand::OnAccent,
                            false => Stand::Free,
                        };
                        let end = ui.row().fill().pr(6).items_center().justify_end();
                        end.children(|ui| {
                            if Round::new("eject", tr("Eject"))
                                .size(26.0)
                                .stand(stand)
                                .show(ui, look)
                                .clicked()
                            {
                                eject = Some(disk.clone());
                            }
                        });
                    });
                }
                for one in &others {
                    let to = Where::Folder(one.path.clone());
                    row(ui, look, one.icon, &one.name, to, 0.0);
                }
                if !clouds.is_empty() {
                    ui.stack().w_fill().children(|ui| {
                        words(ui, tr("Clouds"));
                        let end = ui.row().fill().pr(6).items_center().justify_end();
                        end.children(|ui| {
                            let words = tr("Add a cloud");
                            if Round::new("plus", words)
                                .size(26.0)
                                .show(ui, look)
                                .clicked()
                            {
                                sky = Some(Sky::New);
                            }
                        });
                    });
                }
                for (one, leaving) in &clouds {
                    let name = &one.name;
                    let many = one.waiting.to_string();
                    let sends = one.waiting > 0;
                    let free = if sends { 16.0 } else { 0.0 };
                    let icon = if sends { "status-sync" } else { cloud::ICON };
                    ui.stack().w_fill().children(|ui| {
                        let to = one.at.clone().map(Where::Folder);
                        let on = to.is_some() && here == to;
                        let pressed = match to {
                            Some(to) => row(ui, look, icon, name, to, free + 20.0),
                            None => {
                                let pressed = place(ui, look, icon, name, false, false, free);
                                if pressed.clicked() {
                                    sky = Some(Sky::Open(name.clone()));
                                }
                                pressed
                            }
                        };
                        let open = one.at.is_some();
                        ui.context_menu(&pressed).children(|ui| {
                            if open {
                                let words = tr("Close");
                                if menu::item(ui, look, "eject", words, None, !leaving) {
                                    sky = Some(Sky::Leave(name.clone()));
                                }
                                return;
                            }
                            if menu::item(ui, look, "edit", tr("Rename"), None, true) {
                                sky = Some(Sky::Name(name.clone()));
                            }
                            if menu::item(ui, look, "trash", tr("Forget"), None, true) {
                                sky = Some(Sky::Forget(name.clone()));
                            }
                        });
                        let stand = match leaving {
                            true => Stand::Off,
                            false if on => Stand::OnAccent,
                            false => Stand::Free,
                        };
                        let end = ui
                            .row()
                            .fill()
                            .pl(6)
                            .pr(6)
                            .gap(2)
                            .items_center()
                            .justify_end();
                        end.children(|ui| {
                            if sends {
                                let ink = if on { on_accent } else { shades.quiet_ink };
                                ui.text(&many).text_size(small).text_color(colour(ink));
                            }
                            let close = tr("Close");
                            if open
                                && Round::new("eject", close)
                                    .size(26.0)
                                    .stand(stand)
                                    .show(ui, look)
                                    .clicked()
                            {
                                sky = Some(Sky::Leave(name.clone()));
                            }
                        });
                    });
                }
                if !servers.is_empty() {
                    ui.stack().w_fill().children(|ui| {
                        words(ui, tr("Servers"));
                        let end = ui.row().fill().pr(6).items_center().justify_end();
                        end.children(|ui| {
                            let words = tr("Connect to a server");
                            if Round::new("plus", words)
                                .size(26.0)
                                .show(ui, look)
                                .clicked()
                            {
                                far = Some(Far::New);
                            }
                        });
                    });
                }
                for (server, name, leaving) in &servers {
                    let Some((_, at)) = &server.at else {
                        let pressed = place(ui, look, ICON, name, false, false, 0.0);
                        if pressed.clicked() {
                            far = Some(Far::Join(server.address.clone()));
                        }
                        ui.context_menu(&pressed).children(|ui| {
                            if menu::item(ui, look, "edit", tr("Rename"), None, true) {
                                far = Some(Far::Name(server.clone()));
                            }
                            if menu::item(ui, look, "trash", tr("Forget"), None, true) {
                                far = Some(Far::Forget(server.address.clone()));
                            }
                        });
                        continue;
                    };
                    ui.stack().w_fill().children(|ui| {
                        let to = Where::Folder(at.clone());
                        let on = here.as_ref() == Some(&to);
                        let pressed = row(ui, look, ICON, name, to, 20.0);
                        ui.context_menu(&pressed).children(|ui| {
                            if menu::item(ui, look, "edit", tr("Rename"), None, true) {
                                far = Some(Far::Name(server.clone()));
                            }
                            if menu::item(ui, look, "eject", tr("Disconnect"), None, !leaving) {
                                far = Some(Far::Leave(server.clone()));
                            }
                        });
                        let stand = match leaving {
                            true => Stand::Off,
                            false if on => Stand::OnAccent,
                            false => Stand::Free,
                        };
                        let end = ui.row().fill().pr(6).items_center().justify_end();
                        end.children(|ui| {
                            let words = tr("Disconnect");
                            if Round::new("eject", words)
                                .size(26.0)
                                .stand(stand)
                                .show(ui, look)
                                .clicked()
                            {
                                far = Some(Far::Leave(server.clone()));
                            }
                        });
                    });
                }
            });
            Window::jobs_line(ui, look, doing);
            if let Some((free, whole)) = self.room {
                ui.column()
                    .w_fill()
                    .px(17)
                    .pt(9)
                    .pb(4)
                    .gap(8)
                    .children(|ui| {
                        ui.row().gap(12).items_center().children(|ui| {
                            look.icon(ui, "disk", 16, shades.ink);
                            ui.text(tr("This computer")).text_size(small);
                        });
                        let used = 1.0 - free as f32 / whole as f32;
                        bar(ui, &shades, used);
                        ui.text(room_left(free, whole))
                            .text_size(small)
                            .text_color(shades.quiet);
                    });
            }
        });
        if let Some((folder, want)) = seek {
            self.seek(folder, want);
            ui.request_repaint();
        }
        if let Some(search) = called {
            self.name_search(search);
        }
        if let Some(search) = dropped {
            self.kept.remove(&search);
        }
        if let Some(path) = unpin {
            self.side.pin(&path, false);
        }
        if let Some(disk) = open {
            self.open_disk(disk);
        }
        if let (Some(disk), Some(disks)) = (eject, &mut self.disks) {
            disks.eject(&disk);
        }
        if let Some(sky) = sky {
            self.sky(ui, sky);
        }
        if let Some(far) = far {
            self.far(far);
        }
        if let Some((what, to, own)) = put {
            self.put(ui, what, to, own);
        }
        go
    }
}

/// How full something is.
pub fn bar(ui: &mut Ui<'_>, shades: &Shades, used: f32) {
    let line = ui.canvas(cpui::Sizing::FILL, 5).pointer_events_none();
    line.paint(|p| {
        let (w, h) = p.size();
        let bar = |w| cpui::Rect::new(0.0, 0.0, w, h);
        p.rounded(bar(w), h / 2.0, shades.press);
        p.rounded(bar((w * used).max(h)), h / 2.0, colour(shades.accent));
    });
}

pub fn room_left(free: u64, whole: u64) -> String {
    let (free, whole) = (kinds::size(free), kinds::size(whole));
    trf(
        "{free} free of {whole}",
        &[("free", &free), ("whole", &whole)],
    )
}

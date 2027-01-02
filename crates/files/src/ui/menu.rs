//! The menu under its button, and the one on a right click.

use cpui::accesskit::Role;
use cpui::{Align, IconSource, Response, Ui};
use edel::i18n::{tr, trf};
use edel_look::{Look, grown};

use super::Window;
use super::bits::{Shades, all_dots};
use super::keys::{Do, key};
use super::phone::PHONE;
use super::tab::Where;
use crate::actions::On;
use crate::front::{Front, PARTS, Part};
use crate::jobs::Job;
use crate::tags::Tag;
use crate::views::View;

impl Window {
    pub(super) fn menu(&mut self, ui: &mut Ui<'_>, button: &Response) -> Option<Do> {
        let wide = grown(&ui.theme(), 250.0);
        let (side, preview, hidden) = (self.side_open, self.preview, self.hidden);
        let halves = self.tab().is_some_and(|tab| tab.beside.is_some());
        let own = self
            .tab()
            .is_some_and(|tab| self.reader.views.has_own(&tab.at.base()));
        let phone = ui.window_size().0 < PHONE;
        let view = self.shown_as().view;
        let cannot: Vec<Do> = [Do::Undo, Do::Redo, Do::NewFolder, Do::Paste]
            .into_iter()
            .filter(|what| !self.can(what))
            .collect();
        let weigh = self.shown_as().weigh;
        let front = self.on_page().then_some(self.front);
        let look = &mut self.look;
        let menu = ui.dropdown_menu(button).align(Align::End);
        menu.children(|ui| {
            ui.column().w(wide).children(|_| {});
            let mut out = None;
            let mut one = |ui: &mut Ui<'_>, icon: &str, words: &str, on: Option<bool>, what: Do| {
                if row(
                    ui,
                    look,
                    icon,
                    words,
                    on,
                    Some(&what),
                    !cannot.contains(&what),
                ) {
                    out = Some(what);
                }
            };
            one(ui, "tab-new", tr("New tab"), None, Do::NewTab);
            one(ui, "window-new", tr("New window"), None, Do::NewWindow);
            ui.menu_separator();
            if phone && front.is_none() {
                // The tools over the files, which a phone has no room for.
                one(
                    ui,
                    "folder-new-solid",
                    tr("New folder"),
                    None,
                    Do::NewFolder,
                );
                one(ui, "paste", tr("Paste"), None, Do::Paste);
                one(ui, "", tr("Icons"), Some(view == View::Grid), Do::Grid);
                one(ui, "", tr("List"), Some(view == View::List), Do::List);
                ui.menu_separator();
            }
            one(ui, "undo", tr("Undo"), None, Do::Undo);
            one(ui, "redo", tr("Do again"), None, Do::Redo);
            ui.menu_separator();
            if !phone {
                one(ui, "", tr("Side list"), Some(side), Do::SideList);
            }
            if let Some(front) = front {
                ui.menu_separator();
                for part in PARTS {
                    let on = Some(front.shows(part));
                    one(ui, "", words(part), on, Do::Front(part));
                }
            } else {
                one(ui, "", tr("Preview"), Some(preview), Do::Preview);
                one(
                    ui,
                    "",
                    tr("Two folders side by side"),
                    Some(halves),
                    Do::Halves,
                );
                one(ui, "", tr("Hidden files"), Some(hidden), Do::Hidden);
                one(ui, "", tr("Sizes of folders"), Some(weigh), Do::Weigh);
                ui.menu_separator();
                one(ui, "plus", tr("Bigger icons"), None, Do::Zoom(1));
                one(ui, "minimize", tr("Smaller icons"), None, Do::Zoom(-1));
                one(
                    ui,
                    "grid",
                    tr("Use this view for all folders"),
                    None,
                    Do::ViewForAll,
                );
                if own {
                    one(
                        ui,
                        "restart",
                        tr("Back to the usual view"),
                        None,
                        Do::UsualView,
                    );
                }
            }
            ui.menu_separator();
            one(
                ui,
                super::far::ICON,
                tr("Connect to a server"),
                None,
                Do::Connect,
            );
            one(ui, super::cloud::ICON, tr("Add a cloud"), None, Do::Cloud);
            one(ui, "terminal", tr("Open in Terminal"), None, Do::Terminal);
            one(
                ui,
                "copy",
                tr("Find files that are there twice"),
                None,
                Do::Twice,
            );
            one(ui, "info", tr("Properties"), None, Do::Details);
            one(ui, "restart", tr("Refresh"), None, Do::Again);
            out
        })
        .flatten()
    }

    /// On what is chosen, or on the folder itself, in the order of today's
    /// Files: what deletes stands alone and red, Properties is the last.
    pub(super) fn context(&mut self, ui: &mut Ui<'_>, area: &Response) -> Option<Do> {
        let in_trash = self.in_trash();
        let cannot: Vec<Do> = [
            Do::NewFolder,
            Do::NewFile,
            Do::Cut,
            Do::Copy,
            Do::Paste,
            Do::Rename,
            Do::ToTrash,
            Do::OpenWith,
            Do::Pack,
            Do::Unpack,
            Do::Turn(true),
            Do::Join,
            Do::Delete,
            Do::EmptyTrash,
        ]
        .into_iter()
        .filter(|what| !self.can(what))
        .collect();
        let tab = self.tabs.get(self.active)?;
        let one = tab
            .chosen
            .first()
            .and_then(|one| tab.all.get(*one as usize));
        let single = tab.chosen.len() == 1;
        let folder = one.is_some_and(|one| one.is_folder());
        let pinned = self.to_pin().map(|(_, pinned)| pinned);
        // Looked for once for each menu, not in every frame.
        if area.secondary_clicked() {
            let job = self.to_desktop();
            self.on_desktop = job.map(|job| matches!(job, Job::Unlink { .. }));
            self.offers = self.offered();
        }
        let on_desktop = self.on_desktop;
        let offers: Vec<String> = match self.acted_on() {
            Some((over, files)) if !self.offers.is_empty() => {
                let on = On {
                    over: &over,
                    files: &files,
                };
                self.offers.iter().map(|one| one.words(&on)).collect()
            }
            _ => Vec::new(),
        };
        let can_tag = self.can(&Do::Tag(Tag::Red));
        let tags = can_tag.then(|| self.tags());
        let mut tagged = None;
        let shades = Shades::of(self.look.tokens(ui.theme().is_dark()));
        // The files of a search and of Recent are from many folders.
        let found = matches!(tab.at, Where::Home | Where::Recent) || tab.find.is_some();
        let look = &mut self.look;
        let on_file = self.menu_on_file && one.is_some();
        let out = ui
            .context_menu(area)
            .children(|ui| {
                let wide = grown(&ui.theme(), 230.0);
                ui.column().w(wide).children(|_| {});
                let mut out = None;
                let mut one = |ui: &mut Ui<'_>, icon: &str, words: &str, what: Do| {
                    // The rows for pictures are under one of their own, and
                    // so are those of other apps.
                    if matches!(what, Do::Turn(_)) {
                        out = edit_picture(ui, look, icon).or(out.take());
                    } else if matches!(what, Do::Act(_)) {
                        out = offered(ui, look, icon, &offers).or(out.take());
                    } else if row(
                        ui,
                        look,
                        icon,
                        words,
                        None,
                        Some(&what),
                        !cannot.contains(&what),
                    ) {
                        out = Some(what);
                    }
                };
                if on_file && in_trash {
                    one(ui, "undo", tr("Put back"), Do::PutBack);
                    ui.menu_separator();
                    one(ui, "trash", tr("Delete for good"), Do::Delete);
                } else if in_trash {
                    one(ui, "output", tr("Select all"), Do::SelectAll);
                    ui.menu_separator();
                    one(ui, "trash", tr("Empty the Trash"), Do::EmptyTrash);
                } else if on_file {
                    one(ui, "open", tr("Open"), Do::Open);
                    if folder {
                        one(ui, "tab-new", tr("Open in new tab"), Do::OpenInTab);
                    }
                    if single && found {
                        one(ui, "folder", tr("Show in its folder"), Do::ShowThere);
                    }
                    if !cannot.contains(&Do::OpenWith) {
                        one(ui, "app-generic", tr("Open with"), Do::OpenWith);
                    }
                    if single {
                        one(ui, "picture", tr("Preview"), Do::Preview);
                    }
                    ui.menu_separator();
                    one(ui, "cut", tr("Cut"), Do::Cut);
                    one(ui, "copy", tr("Copy"), Do::Copy);
                    if single {
                        one(ui, "link", tr("Copy as path"), Do::CopyPath);
                    }
                    one(ui, "edit", tr("Rename"), Do::Rename);
                    ui.menu_separator();
                    one(ui, "trash", tr("Move to Trash"), Do::ToTrash);
                    ui.menu_separator();
                    if let Some(pinned) = pinned {
                        let words = match pinned {
                            true => tr("Unpin from the side list"),
                            false => tr("Pin to the side list"),
                        };
                        one(ui, "pin", words, Do::Pin);
                    }
                    if let Some(there) = on_desktop {
                        let words = match there {
                            true => tr("Remove from desktop"),
                            false => tr("Add to desktop"),
                        };
                        one(ui, "page-displays", words, Do::Desktop);
                    }
                    if !cannot.contains(&Do::Unpack) {
                        one(ui, "output", tr("Extract here"), Do::Unpack);
                    }
                    one(ui, "archive", tr("Compress"), Do::Pack);
                    if !cannot.contains(&Do::Join) {
                        one(ui, "document", tr("Join into one PDF"), Do::Join);
                    }
                    if !cannot.contains(&Do::Turn(true)) {
                        one(ui, "picture", "", Do::Turn(true));
                    }
                    if !offers.is_empty() {
                        one(ui, "more", "", Do::Act(0));
                    }
                    ui.menu_separator();
                    if let Some(tags) = tags {
                        let line = ui.row().w_fill().px(8).py(2).gap(4).items_center();
                        let pressed =
                            line.children(|ui| all_dots(ui, &shades, tags, Role::CheckBox));
                        if let Some(tag) = pressed {
                            tagged = Some(tag);
                            ui.close_popover();
                        }
                        ui.menu_separator();
                    }
                    one(ui, "info", tr("Properties"), Do::Details);
                } else {
                    one(ui, "restart", tr("Refresh"), Do::Again);
                    one(ui, "document", tr("New file"), Do::NewFile);
                    one(ui, "folder-new", tr("New folder"), Do::NewFolder);
                    one(ui, "paste", tr("Paste"), Do::Paste);
                    ui.menu_separator();
                    one(ui, "output", tr("Select all"), Do::SelectAll);
                    one(ui, "terminal", tr("Open in Terminal"), Do::Terminal);
                    if !offers.is_empty() {
                        one(ui, "more", "", Do::Act(0));
                    }
                    ui.menu_separator();
                    one(ui, "info", tr("Properties"), Do::Details);
                }
                out
            })
            .flatten();
        tagged.map(Do::Tag).or(out)
    }
}

/// A row that opens more of them to the side.
fn aside(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    words: &str,
    inside: impl FnOnce(&mut Ui<'_>, &mut Look) -> Option<Do>,
) -> Option<Do> {
    let ink = look.tokens(ui.theme().is_dark()).title_text;
    let picture = look.bitmap(ui, icon, 16, ink);
    let mut menu = ui.submenu(words);
    if let Some(picture) = picture {
        menu = menu.icon(IconSource::Bitmap(picture));
    }
    menu.children(|ui| inside(ui, look)).flatten()
}

/// So many rows of other apps stand there at once; more are scrolled to.
const MOST: usize = 9;

/// What other apps offer. All of it is here, so that they never make the
/// menu itself longer.
fn offered(ui: &mut Ui<'_>, look: &mut Look, icon: &str, offers: &[String]) -> Option<Do> {
    aside(ui, look, icon, tr("Actions"), |ui, look| {
        let all = |ui: &mut Ui<'_>, look: &mut Look| {
            let mut out = None;
            for (at, words) in offers.iter().enumerate() {
                if item(ui, look, "", words, None, true) {
                    out = Some(Do::Act(at));
                }
            }
            out
        };
        if offers.len() <= MOST {
            return all(ui, look);
        }
        let theme = ui.theme();
        let (wide, tall) = (grown(&theme, 230.0), grown(&theme, 36.0 * MOST as f32));
        ui.scroll().w(wide).h(tall).children(|ui| all(ui, look))
    })
}

/// The rows for pictures, under one of their own: only they need them.
fn edit_picture(ui: &mut Ui<'_>, look: &mut Look, icon: &str) -> Option<Do> {
    aside(ui, look, icon, tr("Turn or make smaller"), |ui, look| {
        let mut out = None;
        let turns = [
            ("undo", tr("Turn left"), Do::Turn(false)),
            ("redo", tr("Turn right"), Do::Turn(true)),
        ];
        for (icon, words, what) in turns {
            if item(ui, look, icon, words, None, true) {
                out = Some(what);
            }
        }
        ui.menu_separator();
        ui.menu_label(tr("A smaller copy beside it"));
        for (words, side) in [
            (tr("Large"), 2560),
            (tr("Medium"), 1600),
            (tr("Small"), 800),
        ] {
            let pixels = trf("{n} pixels", &[("n", &side.to_string())]);
            let words = format!("{words}, {pixels}");
            if item(ui, look, "", &words, None, true) {
                out = Some(Do::Shrink(side));
            }
        }
        out
    })
}

/// One of a few that exclude each other.
pub fn tick(ui: &mut Ui<'_>, look: &mut Look, words: &str, on: bool) -> bool {
    row(ui, look, "", words, Some(on), None, true)
}

/// An item with its key; without an icon where `icon` is empty.
pub fn item(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    words: &str,
    what: Option<&Do>,
    can: bool,
) -> bool {
    row(ui, look, icon, words, None, what, can)
}

/// What a part of the home page is called.
pub(super) fn words(part: Part) -> &'static str {
    match part {
        Part::Recent => tr("Go on where you stopped"),
        Part::Folders => tr("Folders"),
        Part::Disks => tr("Disks and servers"),
    }
}

/// The parts of the home page, each to show or to hide.
pub(super) fn parts(ui: &mut Ui<'_>, look: &mut Look, front: &Front) -> Option<Part> {
    let pressed = PARTS.map(|part| {
        let on = Some(front.shows(part));
        row(ui, look, "", words(part), on, None, true).then_some(part)
    });
    pressed.into_iter().flatten().next()
}

fn row(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    words: &str,
    on: Option<bool>,
    what: Option<&Do>,
    can: bool,
) -> bool {
    let red = matches!(what, Some(Do::ToTrash | Do::Delete | Do::EmptyTrash));
    let tokens = look.tokens(ui.theme().is_dark());
    let ink = match red {
        true => edel_look::danger(tokens),
        false => tokens.title_text,
    };
    let picture = (!icon.is_empty())
        .then(|| look.bitmap(ui, icon, 16, ink))
        .flatten();
    let item = ui.menu_item(words).disabled(!can);
    let item = item.when_some(picture, |item, p| item.icon(IconSource::Bitmap(p)));
    let item = item.when(red, |item| item.danger());
    let item = item.when_some(on, |item, on| item.checked(on));
    item.when_some(what.and_then(key), |item, key| item.shortcut(key))
        .clicked()
}

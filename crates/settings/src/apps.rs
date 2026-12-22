//! The Apps page (roadmap M6.14a): what each app may use. The page is
//! a list and a detail view in one `gtk::Stack`. The list holds every app on
//! this computer, Flatpak apps and others together by name, a search field
//! that filters it live by name or id, and under each name a line that says
//! what the app may use (`summary`). Opening an app shows its page, built anew
//! each time from `SECTIONS`: a table of parts, each a heading, when it shows
//! and what it builds, so the page grows by one entry per part. The first part
//! is what a Flatpak app may use: a choice per permission of
//! `edel::app_permissions` (Camera, Screenshots, Notifications and Files), each
//! one app's entry in that key's table of the person's settings file, such as
//! `camera = { "org.gnome.Snapshot" = "never" }`. The choice without an entry
//! is the one that applies without the key, so its entry is taken out rather
//! than written (ADR-008). An app that is not a Flatpak app is not sandboxed,
//! so its page says so and offers no choice. The page follows the files while
//! it is open: the summaries and the open app's choices are shown again
//! whenever a file changes. shell-ui lays the choices onto Flatpak's own
//! state. An app with uses in the record shell-ui keeps on this computer has
//! a Recent use part too (M6.14b), read when its page opens. `--app ID` opens
//! one app's page when the page is built. The Version part (M7.20) says the
//! app's version and, when its last update can be undone, offers Undo update,
//! from `edel app undo-update --plan`; a held app offers Update. An AI
//! agent's page has a Changes part under its Folder row (M8.89): what the
//! agent changed in its copy, from `edel app changes`, with Show the
//! differences, Accept and Discard. Under it, the Proposed changes part
//! (M8.89) shows the changes the agent proposes to the system, from
//! `edel app proposal`, with Make these changes, which asks the password
//! and shows the digest it applies, and Discard the proposal.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::rc::Rc;

use gtk::gio;
use gtk::prelude::*;
use gtk::{gdk, glib};

use edel::app_icons::Icons;
use edel::app_permissions::{self, ALLOW, ASK, NEVER, PERMISSIONS, Permission, Place};
use edel::app_undo::Check;
use edel::app_use::{self, Use};
use edel::apps::{self, App};
use edel::i18n::{n_, tr, trf};
use edel::places;
use edel::settings::{self, PAGES};

use crate::ask::{self, Ask};
use crate::files::Files;
use crate::{cmd, icon, widgets};

/// The side of an app's icon in the list, and on its page, in logical pixels.
const LIST_ICON: i32 = 32;
const PAGE_ICON: i32 = 64;

/// Undo update, as the administrator for a default app (`edel app
/// undo-update ID`), and what its dialog says (M7.20).
const UNDO: Ask = Ask {
    title: n_("Undo update"),
    prompt: n_(
        "Undoing the update of a default app changes it for everyone, so Edel OS asks for your password.",
    ),
    button: n_("Undo update"),
    args: &["app", "undo-update"],
    detail: &[],
    note: None,
    name: false,
    danger: false,
    long: false,
};

/// Update a held default app, as the administrator (`edel app update ID`),
/// and what its dialog says (M7.20).
const UPDATE: Ask = Ask {
    title: n_("Update"),
    prompt: n_(
        "Updating a default app changes it for everyone, so Edel OS asks for your password.",
    ),
    button: n_("Update"),
    args: &["app", "update"],
    detail: &[],
    note: None,
    name: false,
    danger: false,
    long: false,
};

/// Make the proposed changes, as the administrator (`edel app proposal ID
/// --apply HEX`, the digest last read), and what its dialog says (M8.89).
const PROPOSAL: Ask = Ask {
    title: n_("Make the proposed changes"),
    prompt: n_(
        "An agent proposes these changes to the system. Making them changes the computer for everyone, so Edel OS asks for your password.",
    ),
    button: n_("Make these changes"),
    args: &["app", "proposal"],
    detail: &[],
    note: None,
    name: false,
    danger: false,
    long: false,
};

thread_local! {
    /// The app `--app ID` asked for, taken when the page is built (M6.14a).
    static ASKED_APP: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Asks the page to show the app `id` when it is built, as `--app ID` does.
pub fn open_app(id: &str) {
    ASKED_APP.with(|asked| *asked.borrow_mut() = Some(id.to_string()));
}

/// The names of the apps on this computer, read once for the sidebar's
/// search, which finds the Apps page by an app's name (M6.14a).
pub fn names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| {
        apps::read_all(&apps::dirs())
            .into_iter()
            .map(|app| app.name)
            .collect()
    })
}

/// The AI agents' app ids, read once (`app_permissions::agent_apps`): an
/// agent's page starts closed, and its list row says so (M8.89).
fn agents() -> &'static [String] {
    static AGENTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    AGENTS.get_or_init(app_permissions::agent_apps)
}

/// The folder row of an AI agent's page (M8.89): its button shows the one
/// folder `apps.folder` names, or None, and Remove takes the folder away.
struct Folder {
    /// The agent's Flatpak id, the name of its entry in `apps.folder`.
    app: String,
    button: gtk::Button,
    remove: gtk::Button,
}

/// The Proposed changes part of an AI agent's page (M8.89): the changes the
/// agent proposes to the system, read from `edel app proposal ID`, with the
/// buttons that make them or discard them. Shown for every agent.
#[derive(Clone)]
struct Proposal {
    /// The agent's Flatpak id.
    app: String,
    /// The proposed changes, one line each, or what the page says instead.
    value: gtk::Label,
    /// The two buttons, shown only when there is a proposal with a digest.
    actions: gtk::Box,
    /// The digest of the proposal last read, which Make these changes
    /// applies; None when there is no proposal.
    digest: Rc<RefCell<Option<String>>>,
}

/// The Changes part of an AI agent's page (M8.89): what the agent changed in
/// its copy of the folder, read from `edel app changes`, with the buttons that
/// show the differences, accept them or discard them. Shown only while the
/// folder row has a folder.
#[derive(Clone)]
struct Changes {
    /// The agent's Flatpak id.
    app: String,
    group: gtk::Box,
    /// The list of changes, or None.
    value: gtk::Label,
    /// The three buttons, shown only when there is a change.
    actions: gtk::Box,
    /// The unified diff, in a scrolled window that shows after Show the
    /// differences.
    diff: gtk::ScrolledWindow,
    text: gtk::Label,
}

/// One choice on an app's page: one app's one permission.
struct Slot {
    /// The settings key, such as `apps.camera`.
    key: &'static str,
    /// The app's Flatpak id, the name of its entry in the key's table.
    app: String,
    /// What each item of the choice writes: `None` is the choice without
    /// an entry, the one that applies without the key.
    items: Vec<Option<&'static str>>,
    choice: Rc<widgets::Choice>,
}

/// One part of an app's page (M6.14a): what it may use today; later the
/// app's workspace, startup, pins and storage join as one entry each.
struct Section {
    /// Its heading.
    title: &'static str,
    /// Whether it shows for this app, given the uses the record holds for
    /// it (M6.14b).
    shown: fn(&App, &[Use]) -> bool,
    /// Builds it under its heading.
    build: fn(&gtk::Box, &App, &Rc<Ui>),
}

/// The parts of an app's page, in the order they show. Two parts share a
/// heading: each shows for one kind of app.
const SECTIONS: &[Section] = &[
    Section {
        title: n_("Version"),
        shown: |app, _| sandboxed(app),
        build: version,
    },
    Section {
        title: n_("What it may use"),
        shown: |app, _| sandboxed(app),
        build: permissions,
    },
    Section {
        title: n_("What it may use"),
        shown: |app, _| boxed(app),
        build: box_reach,
    },
    Section {
        title: n_("What it may use"),
        shown: |app, _| unsandboxed(app),
        build: not_sandboxed,
    },
    Section {
        title: n_("Recent use"),
        shown: |_, uses| !uses.is_empty(),
        build: recent_use,
    },
];

/// One app's row in the list.
struct ListRow {
    button: gtk::Button,
    summary: gtk::Label,
}

struct Ui {
    /// The apps, sorted by name; `rows` has one row for each, in this order.
    apps: Vec<App>,
    rows: Vec<ListRow>,
    /// The list and the app's page, one view at a time.
    stack: gtk::Stack,
    /// Holds the open app's page, built again each time one is opened.
    detail: gtk::Box,
    /// The line the list shows when a search finds no app.
    nothing: gtk::Label,
    /// The choices on the open app's page, one per permission.
    slots: RefCell<Vec<Slot>>,
    /// The folder row of an AI agent's page, when the page is one.
    folder: RefCell<Option<Folder>>,
    /// The Changes part under the folder row, when the page is an AI agent's.
    changes: RefCell<Option<Changes>>,
    /// The Proposed changes part under the Changes part, when the page is an
    /// AI agent's (M8.89).
    proposal: RefCell<Option<Proposal>>,
    /// The row of the app whose page is open, to which the focus goes back.
    opened: Cell<Option<usize>>,
    /// The app's uses in the record, read when its page opens, which the
    /// Recent use part shows (M6.14b).
    uses: RefCell<Vec<Use>>,
    problem: gtk::Label,
    /// Kept so the page follows the files while it is open.
    monitors: Vec<gio::FileMonitor>,
}

impl Ui {
    /// Shows what the files give now: each app's summary in the list and the
    /// choices on the open app's page. `Choice::set_selected` only shows a
    /// value and never calls back, so this writes nothing.
    fn update(&self) {
        let files = Files::here();
        let (machine, person) = files.texts();
        let all = app_permissions::choices_between(machine.as_deref(), Some(&person));
        for (app, row) in self.apps.iter().zip(&self.rows) {
            let agent = agents().contains(&app.id);
            let text = if boxed(app) {
                summary(true, true, &[])
            } else {
                summary(sandboxed(app), agent, &entries_of(&all, &app.id, agent))
            };
            row.summary.set_label(&text);
            row.button
                .update_property(&[gtk::accessible::Property::Label(&trf(
                    "{name}, {summary}",
                    &[("name", &app.name), ("summary", &text)],
                ))]);
        }
        for slot in self.slots.borrow().iter() {
            let entry = all
                .get(slot.key)
                .and_then(|table| table.get(&slot.app))
                .map(String::as_str);
            // An app with no entry shows the first item, the choice that
            // applies without one.
            let at = slot
                .items
                .iter()
                .position(|item| *item == entry)
                .unwrap_or(0);
            slot.choice.set_selected(at);
        }
        if let Some(folder) = self.folder.borrow().as_ref() {
            let value = all.get("apps.folder").and_then(|t| t.get(&folder.app));
            folder
                .button
                .set_label(value.map_or(tr("None"), String::as_str));
            folder.remove.set_visible(value.is_some());
        }
        // The Changes part shows with a folder, and its list is read again
        // each time the folder is set, not on every change to the files.
        let reload = match self.changes.borrow().as_ref() {
            Some(parts) => {
                let shown = all
                    .get("apps.folder")
                    .and_then(|t| t.get(&parts.app))
                    .is_some();
                let was = parts.group.is_visible();
                parts.group.set_visible(shown);
                (shown && !was).then(|| parts.clone())
            }
            None => None,
        };
        if let Some(parts) = reload {
            load_changes(parts);
        }
    }

    /// Writes `app`'s `value` under `key` to the person's file, or takes the
    /// app's entry out for None, then shows what the files give now. The CI
    /// line says what was written for an app, as the other pages do.
    fn set_value(&self, key: &'static str, app: &str, value: Option<&str>) {
        let files = Files::here();
        let result = table_text(&files.person_text(), key, app, value)
            .and_then(|text| files.set(key, text.as_deref()));
        if result.is_ok() {
            let done = if value.is_some() {
                "written"
            } else {
                "taken out"
            };
            eprintln!("edel-settings: apps {key} {app} {done}");
        }
        self.report(result);
        self.update();
    }

    /// Writes the choice slot `index` now shows to the person's file, or
    /// takes the app's entry out for the choice without one.
    fn choose(&self, index: usize) {
        let (key, app, value) = {
            let slots = self.slots.borrow();
            let Some(slot) = slots.get(index) else {
                return;
            };
            (
                slot.key,
                slot.app.clone(),
                slot.items.get(slot.choice.selected()).copied().flatten(),
            )
        };
        self.set_value(key, &app, value);
    }

    /// Shows why a choice was not written, or takes an old message away.
    fn report(&self, result: Result<(), String>) {
        match result {
            Ok(()) => self.problem.set_visible(false),
            Err(e) => {
                self.problem.set_label(&e);
                self.problem.set_visible(true);
            }
        }
    }

    /// Shows the rows whose name or id holds `query`, and the line that says
    /// none does when none does (M6.14a).
    fn filter(&self, query: &str) {
        let mut found = false;
        for (app, row) in self.apps.iter().zip(&self.rows) {
            let shown = matches(&app.name, &app.id, query);
            row.button.set_visible(shown);
            found |= shown;
        }
        self.nothing.set_visible(!found && !query.trim().is_empty());
    }

    /// Shows the page of the app at `at` in `apps`: its header, then each part
    /// of `SECTIONS` that shows for it. Built anew each time, so the choices
    /// of the page before are dropped (M6.14a).
    fn open(self: &Rc<Self>, at: usize) {
        let Some(app) = self.apps.get(at) else {
            return;
        };
        *self.slots.borrow_mut() = Vec::new();
        *self.folder.borrow_mut() = None;
        *self.changes.borrow_mut() = None;
        *self.proposal.borrow_mut() = None;
        while let Some(child) = self.detail.first_child() {
            self.detail.remove(&child);
        }
        let back = back_button(self);
        self.detail.append(&back);
        self.detail.append(&header(app));
        // The record is read once for this page, and the parts see it here.
        *self.uses.borrow_mut() = recorded(app);
        let uses = self.uses.borrow();
        for section in SECTIONS
            .iter()
            .filter(|section| (section.shown)(app, uses.as_slice()))
        {
            widgets::heading(&self.detail, tr(section.title));
            (section.build)(&self.detail, app, self);
        }
        // The choices start at their first item, so show what the files give.
        self.update();
        self.opened.set(Some(at));
        self.stack.set_visible_child_name("app");
        back.grab_focus();
        eprintln!("edel-settings: app {} shown", app.id);
    }

    /// Goes back to the list, with the focus on the row of the app whose page
    /// was open.
    fn show_list(&self) {
        self.stack.set_visible_child_name("list");
        if let Some(row) = self.opened.take().and_then(|at| self.rows.get(at)) {
            row.button.grab_focus();
        }
    }
}

/// The items of `permission`'s choice in the order people see them: `None`
/// is the choice without an entry, then each value the permission takes.
/// For the notifications and the files the first value is that choice, so
/// it is `None`, and only the others are listed. An AI agent starts closed
/// (M8.89): its files, keys and logins are `None` (closed) or `allow`.
fn items(permission: &Permission, agent: bool) -> Vec<Option<&'static str>> {
    if agent && matches!(permission.place, Place::Files | Place::Keys | Place::Logins) {
        return vec![None, Some(ALLOW)];
    }
    let values = permission.choices.iter().map(|choice| Some(*choice));
    if permission.asks_first {
        std::iter::once(None).chain(values).collect()
    } else {
        std::iter::once(None).chain(values.skip(1)).collect()
    }
}

/// The words of one item of `permission`'s choice, as the person reads
/// them; the files' choice is about which files, so its words say so. An
/// AI agent's files, keys and logins say what closed and open mean (M8.89).
fn word(permission: &Permission, item: Option<&'static str>, agent: bool) -> &'static str {
    if agent {
        match (permission.place, item) {
            (Place::Files, None) => return tr("Only files you pick"),
            (Place::Files, Some(ALLOW)) => return tr("All its files"),
            (Place::Keys | Place::Logins, None) => return tr("Never"),
            (Place::Keys | Place::Logins, Some(ALLOW)) => return tr("Allow"),
            _ => {}
        }
    }
    let files = permission.place == Place::Files;
    match item {
        None if files => tr("All its files"),
        Some(ASK) if files => tr("Only files you pick"),
        None if permission.asks_first => tr("Ask the first time"),
        None | Some(ALLOW) => tr("Allow"),
        Some(ASK) => tr("Ask every time"),
        Some(NEVER) => tr("Never"),
        Some(other) => other,
    }
}

/// The choices an app has that differ from the one that applies without its
/// key, in `PERMISSIONS` order, each with its value as `items` names it
/// (M6.14a). An entry no item of the choice shows is the default, as the page
/// shows it, so it is left out.
fn entries_of(
    all: &app_permissions::Choices,
    app: &str,
    agent: bool,
) -> Vec<(Permission, &'static str)> {
    PERMISSIONS
        .iter()
        .filter_map(|permission| {
            let entry = all.get(permission.key)?.get(app)?;
            items(permission, agent)
                .into_iter()
                .flatten()
                .find(|item| *item == entry.as_str())
                .map(|item| (*permission, item))
        })
        .collect()
}

/// What an app's list row says it may use (M6.14a): `Not sandboxed` for an
/// app that is not a Flatpak app, `Sandboxed` alone when no choice differs
/// from the default, else `Sandboxed` with up to two of its choices and
/// `and N more` for the rest.
fn summary(app_is_flatpak: bool, agent: bool, choices: &[(Permission, &'static str)]) -> String {
    if !app_is_flatpak {
        return tr("Not sandboxed").to_string();
    }
    if choices.is_empty() {
        return tr("Sandboxed").to_string();
    }
    let parts: Vec<String> = choices
        .iter()
        .take(2)
        .map(|(permission, value)| {
            trf(
                "{title}: {word}",
                &[
                    ("title", tr(permission.title)),
                    ("word", word(permission, Some(*value), agent)),
                ],
            )
        })
        .collect();
    let mut shown = parts.join(", ");
    let more = choices.len().saturating_sub(2);
    if more > 0 {
        shown = trf(
            "{parts} and {n} more",
            &[("parts", &shown), ("n", &more.to_string())],
        );
    }
    trf(
        "{status} · {parts}",
        &[("status", tr("Sandboxed")), ("parts", &shown)],
    )
}

/// Whether an app is listed for search text `query`: its name or its id
/// holds it, whatever the case. An empty query lists every app (M6.14a).
fn matches(app_name: &str, app_id: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || app_name.to_lowercase().contains(&query)
        || app_id.to_lowercase().contains(&query)
}

/// The text of `key`'s table in the person's file once `app`'s entry is
/// `value` (`None` takes the entry out). Only the person's file is read:
/// the machine's entries stay the machine's. The table is one inline
/// table, as `edel settings set` takes it, or `None` when it is left empty,
/// so the key goes out of the file. A file that is not settings is refused
/// with its message and nothing is written.
fn table_text(
    person: &str,
    key: &str,
    app: &str,
    value: Option<&str>,
) -> Result<Option<String>, String> {
    let mut table = if person.trim().is_empty() {
        BTreeMap::new()
    } else {
        settings::read(person)
            .map_err(|e| format!("{e:#}"))?
            .file
            .apps
            .choices()
            .remove(key)
            .unwrap_or_default()
    };
    if let Some(value) = value {
        table.insert(app.to_string(), value.to_string());
    } else {
        table.remove(app);
    }
    if table.is_empty() {
        return Ok(None);
    }
    let pairs: Vec<String> = table
        .iter()
        .map(|(app, value)| format!("{app:?} = {value:?}"))
        .collect();
    Ok(Some(format!("{{ {} }}", pairs.join(", "))))
}

/// Whether an app is sandboxed: one Flatpak runs, not merely one whose id
/// looks like a Flatpak app's (`App::sandboxed`).
fn sandboxed(app: &App) -> bool {
    app.sandboxed()
}

fn unsandboxed(app: &App) -> bool {
    !sandboxed(app) && !boxed(app)
}

/// Whether the app is a command-line agent in a box of its own (M8.89).
fn boxed(app: &App) -> bool {
    app_permissions::is_box(&app.id)
}

/// The app icons the chosen icon theme draws (M8.21 part g): the machine's
/// `appearance.icon_theme` with the person's over it, read from the files as
/// they stand. Built once per list or page, not per icon.
fn icons_now() -> Icons {
    let (machine, person) = Files::here().texts();
    let theme = settings::icon_theme_in(machine.as_deref(), Some(&person));
    Icons::new(apps::data_dirs(), &theme)
}

/// The icon of `app` at `size` pixels: its own, found in the icon theme
/// `icons` draws (the chosen one, then what it inherits, then hicolor), else
/// our generic one.
fn app_icon(icons: &Icons, app: &App, size: i32) -> gtk::Image {
    let found = app
        .icon
        .as_deref()
        .and_then(|name| icons.find(name, size as u32));
    match found {
        Some(path) => {
            let image = gtk::Image::from_file(path);
            image.set_pixel_size(size);
            image
        }
        None => icon::image("app-generic", size),
    }
}

/// The settings files this page follows: the machine's and the person's.
fn monitors() -> Vec<gio::FileMonitor> {
    let files = Files::here();
    std::iter::once(&files.machine)
        .chain(files.person.as_ref())
        .filter_map(|path| {
            gio::File::for_path(path)
                .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
                .ok()
        })
        .collect()
}

/// Every app on this computer, once each by id, sorted by name whatever the
/// case (`read_all` already keeps the first file of an id).
fn listed() -> Vec<App> {
    let mut listed = apps::read_all(&apps::dirs());
    let mut seen = BTreeSet::new();
    listed.retain(|app| seen.insert(app.id.clone()));
    listed.sort_by_key(|app| app.name.to_lowercase());
    listed
}

/// One app's row in the list: its icon, its name and what it may use, and a
/// chevron that says it opens (M6.14a).
fn list_row(group: &gtk::Box, app: &App, icons: &Icons) -> ListRow {
    let button = gtk::Button::builder()
        .css_classes(["edel-row", "edel-app-row", "flat"])
        .build();
    let row = gtk::Box::builder().spacing(12).build();
    let picture = app_icon(icons, app, LIST_ICON);
    picture.set_valign(gtk::Align::Center);
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    words.append(
        &gtk::Label::builder()
            .label(&app.name)
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["edel-row-title"])
            .build(),
    );
    let summary = gtk::Label::builder()
        .xalign(0.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .css_classes(["edel-row-subtitle"])
        .build();
    words.append(&summary);
    row.append(&picture);
    row.append(&words);
    row.append(&icon::image("chevron-right", 16));
    button.set_child(Some(&row));
    group.append(&button);
    ListRow { button, summary }
}

/// The page of an app: its heading, the icon and name, and its id with
/// whether it is sandboxed.
fn header(app: &App) -> gtk::Box {
    let head = gtk::Box::builder().spacing(16).margin_top(12).build();
    let picture = app_icon(&icons_now(), app, PAGE_ICON);
    picture.set_valign(gtk::Align::Center);
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    words.append(
        &gtk::Label::builder()
            .label(&app.name)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["edel-page-title"])
            .build(),
    );
    let status = if !unsandboxed(app) {
        tr("Sandboxed")
    } else {
        tr("Not sandboxed")
    };
    words.append(
        &gtk::Label::builder()
            .label(trf(
                "{id} · {status}",
                &[("id", &app.id), ("status", status)],
            ))
            .xalign(0.0)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["edel-row-subtitle"])
            .build(),
    );
    head.append(&picture);
    head.append(&words);
    head
}

/// The button at the top of an app's page that goes back to the list.
fn back_button(ui: &Rc<Ui>) -> gtk::Button {
    let back = gtk::Button::builder()
        .halign(gtk::Align::Start)
        .css_classes(["edel-back"])
        .build();
    let words = gtk::Box::builder().spacing(4).build();
    words.append(&icon::image("back", 14));
    words.append(&gtk::Label::new(Some(tr("Apps"))));
    back.set_child(Some(&words));
    back.update_property(&[gtk::accessible::Property::Label(tr("Back to the apps"))]);
    let weak = Rc::downgrade(ui);
    back.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.show_list();
        }
    });
    back
}

/// What a Flatpak app may use: a choice per permission, each written to the
/// person's settings file (M6.14a), with the permission's own icon (M6.14a).
fn permissions(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let group = widgets::group(content);
    let agent = agents().contains(&app.id);
    for permission in PERMISSIONS {
        let items = items(permission, agent);
        let labels: Vec<String> = items
            .iter()
            .map(|item| word(permission, *item, agent).to_string())
            .collect();
        let choice = widgets::Choice::new(labels);
        let row = widgets::row(&group, tr(permission.title), &choice.widget());
        row.set_icon(permission.icon);
        // A screen reader hears the app too, as every app has a Camera row.
        choice
            .widget()
            .update_property(&[gtk::accessible::Property::Label(&trf(
                "{what} for {app}",
                &[("what", tr(permission.title)), ("app", &app.name)],
            ))]);
        // Reset and Copy as command work on a key's whole table, which
        // holds every app's entry, so each choice is changed here instead.
        row.reset.set_visible(false);
        row.copy.set_visible(false);
        let index = ui.slots.borrow().len();
        ui.slots.borrow_mut().push(Slot {
            key: permission.key,
            app: app.id.clone(),
            items,
            choice: Rc::clone(&choice),
        });
        let weak = Rc::downgrade(ui);
        choice.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.choose(index);
            }
        });
    }
    if agent {
        agent_parts(&group, content, app, ui);
    }
}

/// The buttons under an agent's list, in line with the rows' own words,
/// hidden until there is something to act on.
fn agent_actions() -> gtk::Box {
    gtk::Box::builder()
        .spacing(8)
        .margin_start(14)
        .margin_end(14)
        .margin_bottom(14)
        .visible(false)
        .build()
}

/// What every AI agent's page has (M8.89): its folder in `group`, then the
/// changes it made in its copy and the ones it proposes to the system.
fn agent_parts(group: &gtk::Box, content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    folder_row(group, app, ui);
    changes_part(content, app, ui);
    proposal_part(content, app, ui);
}

/// What a command-line agent's box may use (M8.89): its folder alone, as
/// nothing else of the person's or the machine's is in the box.
fn box_reach(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let group = widgets::group(content);
    widgets::text_row(
        &group,
        tr(
            "This agent runs in a box of its own. It sees only the folder you allow, as its own copy, and can use the internet.",
        ),
    );
    agent_parts(&group, content, app, ui);
}

/// The Changes part (M8.89): the list of what the agent changed in its copy,
/// under the folder row, with Show the differences, Accept and Discard. It
/// stays hidden until the folder row has a folder (`Ui::update`).
fn changes_part(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let group = widgets::group(content);
    group.set_margin_top(12);
    group.set_visible(false);
    let value = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    let row = widgets::row(&group, tr("Changes"), value.upcast_ref());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    let show = widgets::action(tr("Show the differences"), false);
    let accept = widgets::action(tr("Accept"), true);
    let discard = widgets::action(tr("Discard"), false);
    for (button, what) in [
        (&show, tr("Show the differences")),
        (&accept, tr("Accept")),
        (&discard, tr("Discard")),
    ] {
        name_button(button, what, app);
    }
    let actions = agent_actions();
    actions.append(&show);
    actions.append(&accept);
    actions.append(&discard);
    group.append(&actions);
    let text = gtk::Label::builder()
        .xalign(0.0)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    let diff = gtk::ScrolledWindow::builder()
        .max_content_height(320)
        .margin_start(14)
        .margin_end(14)
        .margin_bottom(14)
        .propagate_natural_height(true)
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .vscrollbar_policy(gtk::PolicyType::Automatic)
        .visible(false)
        .build();
    diff.set_child(Some(&text));
    group.append(&diff);
    let parts = Changes {
        app: app.id.clone(),
        group,
        value,
        actions,
        diff,
        text,
    };
    *ui.changes.borrow_mut() = Some(parts);
    let weak = Rc::downgrade(ui);
    show.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            show_differences(&ui);
        }
    });
    let weak = Rc::downgrade(ui);
    accept.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            finish_changes(&ui, "accept", "accepted");
        }
    });
    let weak = Rc::downgrade(ui);
    discard.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            finish_changes(&ui, "discard", "discarded");
        }
    });
}

/// Reads the list of changes in the background and shows it, with the three
/// buttons when there is a change. A list that cannot be read says so.
fn load_changes(parts: Changes) {
    parts.value.set_label(tr("Looking for changes"));
    parts.actions.set_visible(false);
    parts.diff.set_visible(false);
    glib::spawn_future_local(async move {
        let arg = parts.app.clone();
        let Ok(outcome) = gio::spawn_blocking(move || cmd::edel(&["app", "changes", &arg])).await
        else {
            return;
        };
        if !outcome.ok {
            parts.value.set_label(tr("Its changes could not be read"));
            return;
        }
        let lines = change_lines(&outcome.out);
        if lines.is_empty() {
            parts.value.set_label(tr("None"));
        } else {
            parts.value.set_label(&lines.join("\n"));
        }
        parts.actions.set_visible(!lines.is_empty());
    });
}

/// The lines of `edel app changes` that name a change: `changed`, `added`
/// and `removed` paths, and the `you changed` lines of the files the person
/// changed meanwhile. Any other line, such as the sentence of a folder with
/// no change, is left out.
fn change_lines(out: &str) -> Vec<String> {
    const WORDS: [&str; 4] = ["changed ", "added ", "removed ", "you changed "];
    out.lines()
        .filter(|line| WORDS.iter().any(|word| line.starts_with(word)))
        .map(str::to_string)
        .collect()
}

/// Runs `edel app changes ID --diff` and shows its whole output, selectable,
/// in the scrolled window below the buttons. A failure is the problem line.
fn show_differences(ui: &Rc<Ui>) {
    let Some(parts) = ui.changes.borrow().clone() else {
        return;
    };
    let weak = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        let arg = parts.app.clone();
        let Ok(outcome) =
            gio::spawn_blocking(move || cmd::edel(&["app", "changes", &arg, "--diff"])).await
        else {
            return;
        };
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if outcome.ok {
            parts.text.set_label(&outcome.out);
            parts.diff.set_visible(true);
        } else {
            ui.report(Err(outcome.shown()));
        }
    });
}

/// Runs `edel app accept ID` or `discard ID` in the background, then reads
/// the list again. `done` is the word the CI line and the record use. A
/// refusal, such as a file the person changed meanwhile, is the problem line.
fn finish_changes(ui: &Rc<Ui>, verb: &'static str, done: &'static str) {
    let Some(parts) = ui.changes.borrow().clone() else {
        return;
    };
    let weak = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        let arg = parts.app.clone();
        let Ok(outcome) = gio::spawn_blocking(move || cmd::edel(&["app", verb, &arg])).await else {
            return;
        };
        let Some(ui) = weak.upgrade() else {
            return;
        };
        if outcome.ok {
            eprintln!("edel-settings: apps changes {} {done}", parts.app);
            ui.report(Ok(()));
        } else {
            ui.report(Err(outcome.shown()));
        }
        load_changes(parts);
    });
}

/// Gives `button` its accessible name, `what` for `app` (a screen reader
/// hears "Accept for Name", as every row of an agent's page says it).
fn name_button(button: &gtk::Button, what: &str, app: &App) {
    button.update_property(&[gtk::accessible::Property::Label(&trf(
        "{what} for {app}",
        &[("what", what), ("app", &app.name)],
    ))]);
}

/// The Proposed changes part (M8.89): the changes the agent proposes to the
/// system, under the Changes part, with Make these changes and Discard the
/// proposal. Unlike Changes it is shown for every agent, and it is read when
/// the page is built (`load_proposal`).
fn proposal_part(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let group = widgets::group(content);
    group.set_margin_top(12);
    let value = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .selectable(true)
        .css_classes(["monospace"])
        .build();
    let row = widgets::row(&group, tr("Proposed changes"), value.upcast_ref());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    let make = widgets::action(tr("Make these changes"), true);
    let discard = widgets::action(tr("Discard the proposal"), false);
    name_button(&make, tr("Make these changes"), app);
    name_button(&discard, tr("Discard the proposal"), app);
    let actions = agent_actions();
    actions.append(&make);
    actions.append(&discard);
    group.append(&actions);
    let parts = Proposal {
        app: app.id.clone(),
        value,
        actions,
        digest: Rc::new(RefCell::new(None)),
    };
    *ui.proposal.borrow_mut() = Some(parts.clone());
    // Tells the desktop test that Tab reached the button, so that the page
    // has scrolled to the proposal.
    let app_id = app.id.clone();
    make.connect_has_focus_notify(move |make| {
        if make.has_focus() {
            eprintln!("edel-settings: apps proposal {app_id} focused");
        }
    });
    let weak = Rc::downgrade(ui);
    make.connect_clicked(move |button: &gtk::Button| {
        if let Some(ui) = weak.upgrade() {
            apply_proposal(&ui, button.upcast_ref());
        }
    });
    let weak = Rc::downgrade(ui);
    discard.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            discard_proposal(&ui);
        }
    });
    load_proposal(parts);
}

/// Reads `edel app proposal ID` in the background and shows the proposed
/// changes, with the two buttons when there is a digest to apply. A list
/// that cannot be read says so; no change says None.
fn load_proposal(parts: Proposal) {
    parts.value.set_label(tr("Looking for proposals"));
    parts.actions.set_visible(false);
    glib::spawn_future_local(async move {
        let arg = parts.app.clone();
        let Ok(outcome) = gio::spawn_blocking(move || cmd::edel(&["app", "proposal", &arg])).await
        else {
            return;
        };
        if !outcome.ok {
            parts.value.set_label(tr("Its proposal could not be read"));
            return;
        }
        let (lines, digest) = proposal_lines(&outcome.out);
        eprintln!(
            "edel-settings: apps proposal {} shows {}",
            parts.app,
            lines.len()
        );
        if lines.is_empty() {
            parts.value.set_label(tr("None"));
        } else {
            parts.value.set_label(&lines.join("\n"));
        }
        parts
            .actions
            .set_visible(!lines.is_empty() && digest.is_some());
        *parts.digest.borrow_mut() = digest;
    });
}

/// What `edel app proposal` prints, read apart: the lines that propose a
/// change, without their word `propose` (`region.timezone="Asia/Tashkent"
/// (now UTC)`), and the digest, the HEX of the line that starts `digest `.
/// A line that only holds the word `digest` in its middle is not the digest,
/// and the sentence of an agent with no change gives neither.
fn proposal_lines(out: &str) -> (Vec<String>, Option<String>) {
    let lines = out
        .lines()
        .filter_map(|line| line.strip_prefix("propose "))
        .map(str::to_string)
        .collect();
    let digest = out
        .lines()
        .find_map(|line| line.strip_prefix("digest "))
        .map(|hex| hex.trim().to_string())
        .filter(|hex| !hex.is_empty());
    (lines, digest)
}

/// Shows what a proposal button gave: the problem line and, on a failure,
/// the same words in the part's own line, then reads the proposal again. A
/// failure waits three seconds first, so the person can read the words.
fn report_and_reload(ui: &Rc<Ui>, parts: Proposal, outcome: &cmd::Outcome) {
    let failed = (!outcome.ok).then(|| outcome.shown());
    match &failed {
        Some(message) => {
            ui.report(Err(message.clone()));
            parts.value.set_label(message);
        }
        None => ui.report(Ok(())),
    }
    glib::spawn_future_local(async move {
        if failed.is_some() {
            glib::timeout_future_seconds(3).await;
        }
        load_proposal(parts);
    });
}

/// Asks the password and runs `edel app proposal ID --apply HEX` as the
/// administrator, with the digest last read, so only the changes the person
/// was shown are made (`PROPOSAL`). Nothing runs without a digest.
fn apply_proposal(ui: &Rc<Ui>, near: &gtk::Widget) {
    let Some(parts) = ui.proposal.borrow().clone() else {
        return;
    };
    let Some(digest) = parts.digest.borrow().clone() else {
        return;
    };
    let weak = Rc::downgrade(ui);
    let args = vec![parts.app.clone(), "--apply".into(), digest];
    let id = parts.app.clone();
    let done = move |outcome: cmd::Outcome| {
        eprintln!(
            "edel-settings: apps proposal {id} applied exit {}",
            outcome.code.unwrap_or(-1)
        );
        if let Some(ui) = weak.upgrade() {
            report_and_reload(&ui, parts, &outcome);
        }
    };
    ask::ask_with(near, &PROPOSAL, args, |_| {}, done);
}

/// Runs `edel app proposal ID --drop` in the background, which throws the
/// proposal away as the person, then reads the proposal again.
fn discard_proposal(ui: &Rc<Ui>) {
    let Some(parts) = ui.proposal.borrow().clone() else {
        return;
    };
    let weak = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        let arg = parts.app.clone();
        let Ok(outcome) =
            gio::spawn_blocking(move || cmd::edel(&["app", "proposal", &arg, "--drop"])).await
        else {
            return;
        };
        if outcome.ok {
            eprintln!("edel-settings: apps proposal {} dropped", parts.app);
        }
        let Some(ui) = weak.upgrade() else {
            return;
        };
        report_and_reload(&ui, parts, &outcome);
    });
}

/// The Folder row of an AI agent's page (M8.89): the one folder in the home
/// it may reach besides the files a person picks. Its button asks for a
/// folder in the system's chooser; Remove takes the folder away. Both write
/// `apps.folder` to the person's file, as the choices do.
fn folder_row(group: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let button = widgets::action(tr("None"), false);
    button.update_property(&[gtk::accessible::Property::Label(&trf(
        "{what} for {app}",
        &[("what", tr("Folder")), ("app", &app.name)],
    ))]);
    let remove = widgets::action(tr("Remove"), false);
    remove.set_visible(false);
    let control = gtk::Box::builder().spacing(8).build();
    control.append(&button);
    control.append(&remove);
    let row = widgets::row(group, tr("Folder"), control.upcast_ref());
    row.set_icon("folder");
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    *ui.folder.borrow_mut() = Some(Folder {
        app: app.id.clone(),
        button: button.clone(),
        remove: remove.clone(),
    });
    let id = app.id.clone();
    let weak = Rc::downgrade(ui);
    remove.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.set_value("apps.folder", &id, None);
        }
    });
    let id = app.id.clone();
    let weak = Rc::downgrade(ui);
    button.connect_clicked(move |button| {
        let button = button.clone();
        let id = id.clone();
        let weak = weak.clone();
        glib::spawn_future_local(async move {
            let dialog = gtk::FileDialog::builder()
                .title(tr("Choose the folder it may use"))
                .modal(true)
                .build();
            let window = button.root().and_downcast::<gtk::Window>();
            let picked = dialog
                .select_folder_future(window.as_ref())
                .await
                .ok()
                .and_then(|file| file.path());
            let Some(ui) = weak.upgrade() else {
                return;
            };
            // The folder is written under `~/`, as `apps.folder` names it.
            let folder = picked
                .as_deref()
                .and_then(|path| path.strip_prefix(glib::home_dir()).ok())
                .map(|rel| format!("~/{}", rel.display()))
                .filter(|folder| app_permissions::folder_ok(folder));
            match folder {
                Some(folder) => ui.set_value("apps.folder", &id, Some(&folder)),
                None if picked.is_some() => {
                    ui.report(Err(
                        tr("Choose a folder inside your home folder").to_string()
                    ));
                }
                None => {}
            }
        });
    });
}

/// The Version part (M7.20): the app's version, and Undo update when its
/// last update can be undone, or Update when the app is held. What `edel app
/// undo-update --plan` says is read off the page, in the background. A
/// default app's change asks for the password (`ask.rs`); the person's own
/// app runs as the person. The page is built again after a change.
fn version(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let group = widgets::group(content);
    let button = widgets::action(tr("Undo update"), false);
    button.set_visible(false);
    let row = widgets::row(&group, tr("Version"), button.upcast_ref());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(tr("Looking for its last update"));
    let id = app.id.clone();
    let weak = Rc::downgrade(ui);
    let subtitle = row.subtitle.clone();
    glib::spawn_future_local(async move {
        let arg = id.clone();
        let Ok(outcome) =
            gio::spawn_blocking(move || cmd::edel(&["app", "undo-update", "--plan", &arg])).await
        else {
            return;
        };
        let check = outcome.ok.then(|| Check::read(&outcome.out)).flatten();
        // CI reads this line to know the page showed the version.
        let (held, undo) = check
            .as_ref()
            .map_or((false, false), |c| (c.held, !c.undo.is_empty()));
        eprintln!("edel-settings: app {id} version held {held} undo {undo}");
        let Some(check) = check else {
            subtitle.set_label(tr("Its version could not be read"));
            return;
        };
        subtitle.set_label(&version_words(&check));
        if !(check.held || !check.undo.is_empty()) {
            return;
        }
        button.set_label(if check.held {
            tr("Update")
        } else {
            tr("Undo update")
        });
        button.set_visible(true);
        let verb = if check.held { "update" } else { "undo-update" };
        let (default, held) = (check.default, check.held);
        let done = {
            let (weak, id) = (weak.clone(), id.clone());
            move |outcome: cmd::Outcome| {
                eprintln!(
                    "edel-settings: app {id} {verb} exit {}",
                    outcome.code.map_or("none".into(), |c| c.to_string())
                );
                let Some(ui) = weak.upgrade() else { return };
                ui.report(if outcome.ok {
                    Ok(())
                } else {
                    Err(outcome.shown())
                });
                // The page is built again, so its version is read anew.
                if let Some(at) = ui.apps.iter().position(|app| app.id == id) {
                    ui.open(at);
                }
            }
        };
        let weak_button = button.downgrade();
        button.connect_clicked(move |_| {
            let Some(button) = weak_button.upgrade() else {
                return;
            };
            if default {
                let what: &'static Ask = if held { &UPDATE } else { &UNDO };
                ask::ask_with(
                    button.upcast_ref(),
                    what,
                    vec![id.clone()],
                    |_| {},
                    done.clone(),
                );
            } else {
                // Only a person's own app runs without the password, so only
                // its button waits for the command.
                button.set_sensitive(false);
                let busy = widgets::busy(&button);
                let (arg, done) = (id.clone(), done.clone());
                glib::spawn_future_local(async move {
                    let ran = gio::spawn_blocking(move || cmd::edel(&["app", verb, &arg])).await;
                    drop(busy);
                    let Ok(outcome) = ran else {
                        return;
                    };
                    done(outcome);
                });
            }
        });
    });
}

/// The words of the Version part's line under the name (M7.20), from what
/// `edel app undo-update --plan` says: the held version, the version an
/// undo brings back, or the version alone when there is no undo.
fn version_words(check: &Check) -> String {
    if check.held {
        trf(
            "Stays on {version} until you update it",
            &[("version", &check.version)],
        )
    } else if check.undo.is_empty() {
        check.version.clone()
    } else if check.undo == "before" {
        trf(
            "{version}; Undo update brings back the version before it, with your data as it is",
            &[("version", &check.version)],
        )
    } else if check.data {
        trf(
            "{version}, updated on {date}; Undo update brings back {before} and your data from just before",
            &[
                ("version", &check.version),
                ("date", &check.date),
                ("before", &check.undo),
            ],
        )
    } else {
        trf(
            "{version}, updated on {date}; Undo update brings back {before}, your data as it is",
            &[
                ("version", &check.version),
                ("date", &check.date),
                ("before", &check.undo),
            ],
        )
    }
}

/// What an app that is not a Flatpak app may use: everything, so there is
/// nothing to allow or refuse here (M6.14a).
fn not_sandboxed(content: &gtk::Box, _app: &App, _ui: &Rc<Ui>) {
    let group = widgets::group(content);
    widgets::text_row(
        &group,
        tr(
            "This app is not sandboxed: it can use everything you can, so there is nothing to allow or refuse here.",
        ),
    );
}

/// The uses of the app in the record, newest first (M6.14b), read from the
/// person's state directory. A record that is missing or cannot be read
/// holds no uses.
fn recorded(app: &App) -> Vec<Use> {
    let text = places::person_state_dir()
        .and_then(|dir| std::fs::read_to_string(dir.join(places::APP_USE)).ok())
        .unwrap_or_default();
    let uses = app_use::parse(&text);
    app_use::of_app(&uses, &record_ids(app))
        .into_iter()
        .cloned()
        .collect()
}

/// The names the record knows an app by (M6.14b): its id, and for an app
/// outside Flatpak its program's file name, as shell-ui writes them. A
/// Flatpak app runs `flatpak`, which names no app, so its id alone.
fn record_ids(app: &App) -> Vec<&str> {
    let mut ids = vec![app.id.as_str()];
    if !sandboxed(app) {
        let program = app
            .argv
            .first()
            .and_then(|word| Path::new(word).file_name())
            .and_then(|name| name.to_str());
        ids.extend(program);
    }
    ids
}

/// How many uses the Recent use part lists, the newest (M6.14b).
const RECENT_ROWS: usize = 20;

/// Recent use (M6.14b): one row per use of the app, newest first, with the
/// kind's icon and title and the words of when it was and how long it lasted,
/// then the line that says where the record is kept. A use whose start the
/// clock cannot read is left out.
fn recent_use(content: &gtk::Box, app: &App, ui: &Rc<Ui>) {
    let uses = ui.uses.borrow();
    let today = today_day();
    let group = widgets::group(content);
    let dated = uses
        .iter()
        .filter_map(|used| Some((used, local_start(used.start)?)));
    let mut shown = 0;
    for (used, (day, time, date)) in dated.take(RECENT_ROWS) {
        let words = trf(
            "{when} · {how}",
            &[
                ("when", &when(day, today, &time, &date)),
                ("how", &how_long(used.seconds)),
            ],
        );
        let value = gtk::Label::builder()
            .label(&words)
            .xalign(1.0)
            .wrap(true)
            .justify(gtk::Justification::Right)
            .css_classes(["edel-row-subtitle"])
            .build();
        let row = widgets::row(&group, tr(used.kind.title()), value.upcast_ref());
        // The row names the value as its control, so a screen reader hears
        // the words rather than the title twice (as the permissions' rows do).
        value.update_property(&[gtk::accessible::Property::Label(&words)]);
        row.set_icon(used.kind.icon());
        row.reset.set_visible(false);
        row.copy.set_visible(false);
        shown += 1;
    }
    widgets::note_row(
        content,
        &trf(
            "Kept on this computer only, for {days} days.",
            &[("days", &app_use::KEEP_DAYS.to_string())],
        ),
    );
    eprintln!("edel-settings: app {} recent use {shown}", app.id);
}

/// How long a use lasted, in words (M6.14b): `under a minute`, `1 minute`,
/// `5 minutes`, `1 hour`, `2 hours` and `1 hour 5 minutes`.
fn how_long(seconds: u64) -> String {
    let minutes = seconds / 60;
    if minutes == 0 {
        tr("under a minute").to_string()
    } else if minutes < 60 {
        minutes_words(minutes)
    } else {
        hours_words(minutes / 60, minutes % 60)
    }
}

/// `1 minute` or `N minutes`, for 1 to 59 minutes.
fn minutes_words(minutes: u64) -> String {
    if minutes == 1 {
        tr("1 minute").to_string()
    } else {
        trf("{minutes} minutes", &[("minutes", &minutes.to_string())])
    }
}

/// `N hours` with the minutes after it when there are some (M6.14b). Each
/// case is a whole phrase, so a translation keeps its own word order.
fn hours_words(hours: u64, minutes: u64) -> String {
    let h = hours.to_string();
    let m = minutes.to_string();
    match (hours, minutes) {
        (1, 0) => tr("1 hour").to_string(),
        (_, 0) => trf("{hours} hours", &[("hours", &h)]),
        (1, 1) => tr("1 hour 1 minute").to_string(),
        (1, _) => trf("1 hour {minutes} minutes", &[("minutes", &m)]),
        (_, 1) => trf("{hours} hours 1 minute", &[("hours", &h)]),
        _ => trf(
            "{hours} hours {minutes} minutes",
            &[("hours", &h), ("minutes", &m)],
        ),
    }
}

/// When a use started, in words (M6.14b), from its local day, today's local
/// day and its `HH:MM` and short date: `Today at 10:31`, `Yesterday at
/// 10:31`, else `14 Oct at 10:31`. Days are numbers since 1970, local.
fn when(start_day: i64, today: i64, time: &str, date: &str) -> String {
    if start_day == today {
        trf("Today at {time}", &[("time", time)])
    } else if start_day.saturating_add(1) == today {
        trf("Yesterday at {time}", &[("time", time)])
    } else {
        trf("{date} at {time}", &[("date", date), ("time", time)])
    }
}

/// The local day number of now (M6.14b), or `i64::MIN` when glib cannot read
/// the clock, which matches no use's day.
fn today_day() -> i64 {
    glib::DateTime::now_local().map_or(i64::MIN, |now| day_of(&now))
}

/// Where a use's start falls on this computer's clock (M6.14b): its local
/// day number, its `HH:MM` and its short date. glib reads the time zone
/// here and nowhere else.
fn local_start(start: u64) -> Option<(i64, String, String)> {
    let at = glib::DateTime::from_unix_local(i64::try_from(start).ok()?).ok()?;
    let time = at.format("%H:%M").ok()?;
    let date = at.format("%-d %b").ok()?;
    Some((day_of(&at), time.to_string(), date.to_string()))
}

/// The local day number of `at`: days since 1970 on this computer's clock.
fn day_of(at: &glib::DateTime) -> i64 {
    let local = at.to_unix() + at.utc_offset().as_seconds();
    local.div_euclid(86_400)
}

pub fn page() -> gtk::Widget {
    let title = PAGES
        .iter()
        .find(|p| p.section == "apps")
        .map_or("", |p| p.title);
    // The intro belongs to the list, so an app's page does not repeat it.
    let (page, content, problem) = widgets::page(tr(title), "");
    let apps = listed();
    let list = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    list.append(
        &gtk::Label::builder()
            .label(tr(
                "Every app on this computer and what each may use. Open an app to change it.",
            ))
            .xalign(0.0)
            .wrap(true)
            .css_classes(["edel-intro"])
            .build(),
    );
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("Find an app"))
        .margin_top(8)
        .css_classes(["edel-entry"])
        .build();
    search.update_property(&[gtk::accessible::Property::Label(tr("Find an app"))]);
    list.append(&search);
    let count = match apps.len() {
        1 => tr("1 app").to_string(),
        n => trf("{count} apps", &[("count", &n.to_string())]),
    };
    widgets::heading(&list, &count);
    let group = widgets::group(&list);
    let icons = icons_now();
    let rows: Vec<ListRow> = apps
        .iter()
        .map(|app| list_row(&group, app, &icons))
        .collect();
    let nothing = gtk::Label::builder()
        .label(tr("No app matches"))
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["edel-row", "edel-row-subtitle"])
        .build();
    group.append(&nothing);
    let detail = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::SlideLeftRight)
        .transition_duration(150)
        .hhomogeneous(false)
        .vhomogeneous(false)
        .build();
    stack.add_named(&list, Some("list"));
    stack.add_named(&detail, Some("app"));
    content.append(&stack);
    let listed_count = apps.len();
    let ui = Rc::new(Ui {
        apps,
        rows,
        stack,
        detail,
        nothing,
        slots: RefCell::new(Vec::new()),
        folder: RefCell::new(None),
        changes: RefCell::new(None),
        proposal: RefCell::new(None),
        opened: Cell::new(None),
        uses: RefCell::new(Vec::new()),
        problem,
        monitors: monitors(),
    });
    ui.update();
    eprintln!("edel-settings: apps list shows {listed_count} apps");
    for monitor in &ui.monitors {
        let weak = Rc::downgrade(&ui);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(ui) = weak.upgrade() {
                ui.update();
            }
        });
    }
    for (at, row) in ui.rows.iter().enumerate() {
        let weak = Rc::downgrade(&ui);
        row.button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.open(at);
            }
        });
    }
    {
        let weak = Rc::downgrade(&ui);
        search.connect_search_changed(move |search| {
            if let Some(ui) = weak.upgrade() {
                ui.filter(&search.text());
            }
        });
    }
    {
        let weak = Rc::downgrade(&ui);
        search.connect_activate(move |_| {
            // Return opens the first app the search leaves showing.
            if let Some(ui) = weak.upgrade() {
                if let Some(at) = ui.rows.iter().position(|row| row.button.is_visible()) {
                    ui.open(at);
                }
            }
        });
    }
    {
        // Escape goes back from an app's page to the list, as the back button does.
        let weak = Rc::downgrade(&ui);
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(move |_, key, _, _| {
            let app_shown = weak
                .upgrade()
                .filter(|ui| ui.stack.visible_child_name().as_deref() == Some("app"));
            match (key == gdk::Key::Escape, app_shown) {
                (true, Some(ui)) => {
                    ui.show_list();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        page.add_controller(keys);
    }
    // The page's state lives as long as the page does.
    let keep = ui.clone();
    page.connect_destroy(move |_| {
        let _ = &keep;
    });
    let asked = ASKED_APP.with(|asked| asked.borrow_mut().take());
    if let Some(id) = asked {
        match ui.apps.iter().position(|app| app.id == id) {
            Some(at) => ui.open(at),
            None => eprintln!("edel-settings: no app {id} on this computer"),
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows;

    fn permission(key: &str) -> &'static Permission {
        app_permissions::find(key).expect("a permission of the page")
    }

    /// An app as `apps::parse` reads its desktop file, with the id `read_all`
    /// would give it.
    fn desktop_app(id: &str) -> App {
        let mut app =
            apps::parse("[Desktop Entry]\nType=Application\nName=Example\nExec=example\n")
                .expect("a desktop entry");
        app.id = id.to_string();
        app
    }

    /// An app as Flatpak exports it: its desktop file runs `flatpak run`.
    fn flatpak_app(id: &str) -> App {
        let mut app = desktop_app(id);
        app.argv = ["/usr/bin/flatpak", "run", id].map(String::from).to_vec();
        app
    }

    #[test]
    fn the_choice_without_an_entry_is_the_first_item() {
        assert_eq!(
            items(permission("apps.camera"), false),
            [None, Some(ALLOW), Some(ASK), Some(NEVER)]
        );
        assert_eq!(
            items(permission("apps.screenshots"), false),
            [None, Some(ALLOW), Some(NEVER)]
        );
        assert_eq!(
            items(permission("apps.notifications"), false),
            [None, Some(NEVER)]
        );
        assert_eq!(items(permission("apps.files"), false), [None, Some(ASK)]);
    }

    #[test]
    fn the_words_say_what_each_choice_does() {
        assert_eq!(
            word(permission("apps.camera"), None, false),
            "Ask the first time"
        );
        assert_eq!(word(permission("apps.camera"), Some(ALLOW), false), "Allow");
        assert_eq!(
            word(permission("apps.camera"), Some(ASK), false),
            "Ask every time"
        );
        assert_eq!(
            word(permission("apps.screenshots"), Some(NEVER), false),
            "Never"
        );
        assert_eq!(word(permission("apps.notifications"), None, false), "Allow");
        assert_eq!(word(permission("apps.files"), None, false), "All its files");
        assert_eq!(
            word(permission("apps.files"), Some(ASK), false),
            "Only files you pick"
        );
    }

    #[test]
    fn an_entry_is_added_and_the_other_apps_are_kept() {
        let first = table_text("", "apps.camera", "org.a.A", Some(NEVER)).unwrap();
        assert_eq!(first.as_deref(), Some("{ \"org.a.A\" = \"never\" }"));
        let file = "format = 1\n[apps]\ncamera = { \"org.a.A\" = \"never\" }\n";
        let both = table_text(file, "apps.camera", "org.b.B", Some(ALLOW)).unwrap();
        assert_eq!(
            both.as_deref(),
            Some("{ \"org.a.A\" = \"never\", \"org.b.B\" = \"allow\" }")
        );
    }

    #[test]
    fn taking_the_last_entry_out_takes_the_key_out() {
        let file = "format = 1\n[apps]\ncamera = { \"org.a.A\" = \"never\" }\n";
        assert_eq!(table_text(file, "apps.camera", "org.a.A", None), Ok(None));
        let kept = table_text(
            "format = 1\n[apps]\ncamera = { \"org.a.A\" = \"never\", \"org.b.B\" = \"ask\" }\n",
            "apps.camera",
            "org.a.A",
            None,
        );
        assert_eq!(kept.unwrap().as_deref(), Some("{ \"org.b.B\" = \"ask\" }"));
    }

    #[test]
    fn a_table_is_one_the_settings_writer_accepts() {
        for (key, value) in [
            ("apps.camera", ALLOW),
            ("apps.screenshots", NEVER),
            ("apps.notifications", NEVER),
            ("apps.files", ASK),
        ] {
            let text = table_text("", key, "org.example.App", Some(value))
                .unwrap()
                .unwrap();
            assert!(
                settings::set("format = 1\n", key, &text).is_ok(),
                "{key} = {text}"
            );
        }
    }

    #[test]
    fn a_file_that_is_not_settings_is_refused_not_overwritten() {
        assert!(table_text("not toml [", "apps.camera", "org.a.A", Some(NEVER)).is_err());
    }

    #[test]
    fn each_permission_has_a_row_titled_as_the_page_says() {
        for permission in PERMISSIONS {
            assert_eq!(rows::title(permission.key), tr(permission.title));
        }
        assert_eq!(rows::title("apps.files"), "Files");
        assert_eq!(rows::title("apps.folder"), "Folder");
    }

    #[test]
    fn an_agent_starts_closed_on_the_page() {
        // An agent's files, keys and logins start closed: the choice without
        // an entry closes them, and only `allow` opens them.
        for key in ["apps.files", "apps.keys", "apps.logins"] {
            assert_eq!(items(permission(key), true), [None, Some(ALLOW)], "{key}");
        }
        assert_eq!(
            word(permission("apps.files"), None, true),
            "Only files you pick"
        );
        assert_eq!(
            word(permission("apps.files"), Some(ALLOW), true),
            "All its files"
        );
        assert_eq!(word(permission("apps.keys"), None, true), "Never");
        assert_eq!(word(permission("apps.keys"), Some(ALLOW), true), "Allow");
        assert_eq!(word(permission("apps.logins"), None, true), "Never");
        assert_eq!(word(permission("apps.logins"), Some(ALLOW), true), "Allow");
        // An ordinary app keeps its own choices.
        assert_eq!(items(permission("apps.keys"), false), [None, Some(NEVER)]);
        let mut open = app_permissions::Choices::new();
        open.insert(
            "apps.keys",
            [("org.example.Agent".to_string(), "allow".to_string())].into(),
        );
        assert_eq!(
            entries_of(&open, "org.example.Agent", true),
            [(*permission("apps.keys"), ALLOW)]
        );
        assert_eq!(
            entries_of(&app_permissions::Choices::new(), "org.example.Agent", true),
            []
        );
    }

    #[test]
    fn a_list_row_says_what_an_app_may_use() {
        assert_eq!(summary(false, false, &[]), "Not sandboxed");
        assert_eq!(summary(true, false, &[]), "Sandboxed");
        assert_eq!(
            summary(true, false, &[(*permission("apps.camera"), NEVER)]),
            "Sandboxed · Camera: Never"
        );
        let two = [
            (*permission("apps.camera"), NEVER),
            (*permission("apps.files"), ASK),
        ];
        assert_eq!(
            summary(true, false, &two),
            "Sandboxed · Camera: Never, Files: Only files you pick"
        );
        let three = [
            (*permission("apps.camera"), NEVER),
            (*permission("apps.screenshots"), NEVER),
            (*permission("apps.files"), ASK),
        ];
        assert_eq!(
            summary(true, false, &three),
            "Sandboxed · Camera: Never, Screenshots: Never and 1 more"
        );
    }

    #[test]
    fn the_summary_takes_the_choices_the_files_give_each_app() {
        let file = "format = 1\n[apps]\ncamera = { \"org.a.A\" = \"never\" }\nfiles = { \"org.a.A\" = \"allow\", \"org.b.B\" = \"ask\" }\n";
        let all = app_permissions::choices_between(None, Some(file));
        // Files' allow is the choice without an entry, so it is not a choice to name.
        assert_eq!(
            entries_of(&all, "org.a.A", false),
            [(*permission("apps.camera"), NEVER)]
        );
        assert_eq!(
            entries_of(&all, "org.b.B", false),
            [(*permission("apps.files"), ASK)]
        );
        assert_eq!(entries_of(&all, "org.c.C", false), []);
    }

    #[test]
    fn search_finds_an_app_by_its_name_or_its_id() {
        assert!(matches("Firefox", "org.mozilla.firefox", ""));
        assert!(matches("Firefox", "org.mozilla.firefox", "   "));
        assert!(matches("Firefox", "org.mozilla.firefox", "FIRE"));
        assert!(matches("Snapshot", "org.gnome.Snapshot", "gnome"));
        assert!(!matches("Firefox", "org.mozilla.firefox", "chrome"));
    }

    #[test]
    fn an_app_page_shows_one_part_for_its_kind() {
        let shown = |app: &App| SECTIONS.iter().filter(|s| (s.shown)(app, &[])).count();
        let flatpak = flatpak_app("io.mpv.Mpv");
        let plain = desktop_app("example");
        // An app of the image with a reverse-DNS id is not sandboxed.
        let ours = desktop_app("io.github.alimardon123.edel.Settings");
        assert!(sandboxed(&flatpak));
        assert!(!sandboxed(&plain));
        assert!(!sandboxed(&ours));
        // A Flatpak app has its Version and What it may use parts (M7.20).
        assert_eq!(shown(&flatpak), 2);
        assert_eq!(shown(&plain), 1);
    }

    fn one_use(app: &str) -> Use {
        Use {
            start: 1_760_515_862,
            seconds: 125,
            kind: app_use::Kind::Camera,
            app: app.to_string(),
        }
    }

    #[test]
    fn recent_use_shows_only_for_an_app_with_uses() {
        let recent = SECTIONS.last().expect("the Recent use part");
        assert_eq!(recent.title, "Recent use");
        let app = desktop_app("io.mpv.Mpv");
        assert!(!(recent.shown)(&app, &[]));
        assert!((recent.shown)(&app, &[one_use("io.mpv.Mpv")]));
        let plain = desktop_app("example");
        assert!(!(recent.shown)(&plain, &[]));
        assert!((recent.shown)(&plain, &[one_use("example")]));
    }

    #[test]
    fn the_changes_list_keeps_only_the_change_lines() {
        let out = "changed docs/a.txt\nadded new.txt\n  a note\nremoved old/b\n\
                   you changed c.txt meanwhile, so it stays as it is\n";
        assert_eq!(
            change_lines(out),
            [
                "changed docs/a.txt",
                "added new.txt",
                "removed old/b",
                "you changed c.txt meanwhile, so it stays as it is",
            ]
        );
        assert!(change_lines("No changes in this folder.\n").is_empty());
    }

    #[test]
    fn the_proposal_shows_its_changes_without_the_word_and_takes_the_digest() {
        let out = "propose region.timezone=\"Asia/Tashkent\" (now UTC)\n\
                   propose layout.preset=\"mac\" (now classic)\n\
                   digest 3f9a0c\n\
                   to make these changes, run the command shown\n";
        assert_eq!(
            proposal_lines(out),
            (
                vec![
                    "region.timezone=\"Asia/Tashkent\" (now UTC)".to_string(),
                    "layout.preset=\"mac\" (now classic)".to_string(),
                ],
                Some("3f9a0c".to_string()),
            )
        );
    }

    #[test]
    fn a_proposal_with_no_change_has_no_lines_and_no_digest() {
        let out = "example proposes no change to the system\n";
        assert_eq!(proposal_lines(out), (Vec::new(), None));
    }

    #[test]
    fn a_digest_word_in_the_middle_of_a_line_is_not_the_digest() {
        let out = "propose a.b=digest (now x)\nthe digest is above\n";
        assert_eq!(
            proposal_lines(out),
            (vec!["a.b=digest (now x)".to_string()], None)
        );
    }

    #[test]
    fn the_version_line_says_what_an_undo_brings_back() {
        let check = |held: bool, undo: &str, data: bool| Check {
            default: true,
            version: "1.2".into(),
            held,
            undo: undo.into(),
            date: "2026-11-01".into(),
            data,
        };
        assert_eq!(
            version_words(&check(true, "1.1", false)),
            "Stays on 1.2 until you update it"
        );
        assert_eq!(
            version_words(&check(false, "before", true)),
            "1.2; Undo update brings back the version before it, with your data as it is"
        );
        assert_eq!(
            version_words(&check(false, "1.1", true)),
            "1.2, updated on 2026-11-01; Undo update brings back 1.1 and your data from just before"
        );
        assert_eq!(
            version_words(&check(false, "1.1", false)),
            "1.2, updated on 2026-11-01; Undo update brings back 1.1, your data as it is"
        );
        assert_eq!(version_words(&check(false, "", false)), "1.2");
    }

    #[test]
    fn an_app_outside_flatpak_is_known_by_its_program_too() {
        let plain = desktop_app("example-id");
        assert_eq!(record_ids(&plain), ["example-id", "example"]);
        let flatpak = flatpak_app("io.mpv.Mpv");
        assert_eq!(record_ids(&flatpak), ["io.mpv.Mpv"]);
        let uses = [one_use("example")];
        assert_eq!(app_use::of_app(&uses, &record_ids(&plain)).len(), 1);
        assert_eq!(app_use::of_app(&uses, &record_ids(&flatpak)).len(), 0);
    }

    #[test]
    fn how_long_says_the_length_in_words() {
        assert_eq!(how_long(30), "under a minute");
        assert_eq!(how_long(60), "1 minute");
        assert_eq!(how_long(125), "2 minutes");
        assert_eq!(how_long(3600), "1 hour");
        assert_eq!(how_long(3900), "1 hour 5 minutes");
        assert_eq!(how_long(7200), "2 hours");
        assert_eq!(how_long(7260), "2 hours 1 minute");
        assert_eq!(how_long(10_860), "3 hours 1 minute");
    }

    #[test]
    fn when_says_today_yesterday_or_the_date() {
        assert_eq!(when(20_000, 20_000, "10:31", "14 Oct"), "Today at 10:31");
        assert_eq!(
            when(19_999, 20_000, "23:50", "14 Oct"),
            "Yesterday at 23:50"
        );
        assert_eq!(when(19_998, 20_000, "08:05", "13 Oct"), "13 Oct at 08:05");
        assert_eq!(when(20_001, 20_000, "09:00", "15 Oct"), "15 Oct at 09:00");
    }
}

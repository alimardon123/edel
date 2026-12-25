//! The Shortcuts page (roadmap M5.13b, ADR-008): one row per action of
//! `edel::shortcuts::ACTIONS` with its keys as keycaps, a Change button
//! that opens a sheet (`sheet.rs`) in this window for the next chord, and
//! Reset and Copy as command as every row has. The sheet draws the keys
//! as keycaps that light up as they are held. It inhibits the compositor's
//! keyboard shortcuts on Settings' own surface while it shows, so Super+W
//! reaches it and not the overview. A chord another action holds is shown
//! as a conflict with Use here, which writes both lines in one write: the
//! other action's cleared, this action's chord set. Every write is the
//! settings file's own line, as `edel settings set` writes it
//! (`Files::write_shortcuts`).
//!
//! Above the actions sits Your shortcuts (M8.115): one row per app in
//! `[shortcuts.apps]`, with its icon, name, keys, Change and a round close,
//! and Add shortcut in the title's line, which picks an installed app and
//! takes its keys the same way Change does.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::{Rc, Weak};

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use edel::apps::{self, App};
use edel::i18n::{n_, tr, trf};
use edel::settings::CLIPBOARD_HISTORY;
use edel::shortcuts::{ACTIONS, Action, GROUPS, Holder};

use crate::app_picker;
use crate::files::{self, Files};
use crate::sheet::{self, Sheet};
use crate::{actions, choice_row, cmd, rows, widgets};

const INTRO: &str = n_("The keys for each action, and your own to open an app.");

/// The key the apps section writes (`[shortcuts.apps]`).
const APPS_KEY: &str = "shortcuts.apps";

/// What a sheet says when Super is pressed alone on an app: the launcher's
/// key takes no app (M8.115).
const SUPER_ALONE: &str = n_("Super alone opens the app menu. Add a key, as in Super+C.");

/// The action whose row the clipboard's switch follows (M7.13).
const CLIPBOARD_ACTION: &str = "clipboard_history";
/// What the clipboard switch says under its title (M7.13), with the keys
/// the desktop follows for the clipboard history action.
const HISTORY_WHAT: &str =
    n_("Keeps the last texts and pictures you copied, in memory only, for {keys}");

/// The title of the one closed row that holds the 18 numbered workspace
/// keys, the first action of which is `go_to_workspace_1`.
const NUMBERED: &str = n_("All 18 workspace keys");
const FIRST_NUMBERED: &str = "go_to_workspace_1";

/// One action's row: its keycaps and Change button, and the line under
/// the row that shows a refused value.
struct Line {
    action: &'static Action,
    key: &'static str,
    row: widgets::Row,
    place: gtk::Box,
    change: gtk::Button,
    error: gtk::Label,
    /// The closed row this action sits in, for the numbered keys.
    fold: Option<gtk::Expander>,
}

/// The Keep clipboard history switch (M7.13), the row after the Clipboard
/// history shortcut in its card. Off is the one choice written; on is what
/// applies without the key, so it is taken out.
struct History {
    switch: gtk::Switch,
    row: widgets::Row,
    /// Set while the page itself moves the switch, so that is no choice.
    quiet: Cell<bool>,
}

/// Your shortcuts (M8.115): the section's parts, and the rows it holds.
struct Apps {
    section: gtk::Box,
    heading: gtk::Box,
    group: gtk::Box,
    /// Where the apps table's value comes from, with Reset and Copy as command.
    source: widgets::Source,
    /// Add shortcut, in the title's line; insensitive when no app is left.
    add: gtk::Button,
    /// Each shown app's id and its Change button, for CI's places.
    rows: RefCell<Vec<(String, gtk::Button)>>,
    /// The ids and keys the rows show, so they are made again, and lose the
    /// keyboard, only when those change.
    shown: RefCell<Vec<(String, Option<String>)>>,
}

struct Ui {
    /// The page's own weak handle, for the rows made when the page changes.
    me: Weak<Ui>,
    lines: Vec<Line>,
    history: Option<History>,
    /// Where a refused write says why, as the Notifications page does.
    problem: gtk::Label,
    monitors: Vec<gtk::gio::FileMonitor>,
    /// The installed apps, read once when the page opens, as Startup's are.
    installed: Vec<App>,
    apps: Apps,
}

impl Ui {
    /// Shows what the files say: the resolved keys, the source line and
    /// whether Reset applies, and your shortcuts. Calls back into nothing.
    fn update(&self) {
        let files = Files::here();
        let resolved = edel::shortcuts::resolve(&files.shortcut_table()).actions;
        for line in &self.lines {
            let keys = resolved
                .iter()
                .find(|(a, _)| a.name == line.action.name)
                .and_then(|(_, keys)| keys.as_ref().map(ToString::to_string));
            show_keys(&line.place, keys.as_deref());
            let source = files.source(line.key);
            let what = tr(line.action.what);
            let line_text = match rows::note(&source, false) {
                Some(note) => format!("{what} · {note}"),
                None => what.to_string(),
            };
            line.row.subtitle.set_label(&line_text);
            line.row.reset.set_visible(rows::resettable(&source));
        }
        if let Some(history) = &self.history {
            history.quiet.set(true);
            history.switch.set_active(history_on(&files));
            history.quiet.set(false);
            let source = files.source(CLIPBOARD_HISTORY);
            let what = history_what(&keys_of(&files, CLIPBOARD_ACTION));
            let line_text = match rows::note(&source, false) {
                Some(note) => format!("{what} · {note}"),
                None => what,
            };
            history.row.subtitle.set_label(&line_text);
            history.row.reset.set_visible(rows::resettable(&source));
        }
        self.update_apps(&files);
    }

    /// Shows your shortcuts as the files give them: one row per app, the
    /// section shown while there is one or a line of its own to take out.
    fn update_apps(&self, files: &Files) {
        let map = files.shortcut_apps();
        let table = edel::shortcuts::resolve(&files.shortcut_table());
        let source = files.source(APPS_KEY);
        let shown = !map.is_empty();
        widgets::show_source(&self.apps.source, &source);
        self.apps
            .section
            .set_visible(shown || rows::resettable(&source));
        self.apps.heading.set_visible(shown);
        self.apps.group.set_visible(shown);
        let listed: Vec<String> = map.keys().cloned().collect();
        self.apps
            .add
            .set_sensitive(!app_picker::offered(&self.installed, &listed).is_empty());
        let mut now: Vec<(String, Option<String>)> = listed
            .into_iter()
            .map(|id| {
                let keys = table.apps.iter().find(|(app, _)| *app == id);
                let keys = keys.map(|(_, keys)| keys.to_string());
                (id, keys)
            })
            .collect();
        now.sort_by_key(|(id, _)| app_name(&self.installed, id).to_lowercase());
        if *self.apps.shown.borrow() == now {
            return;
        }
        while let Some(child) = self.apps.group.first_child() {
            self.apps.group.remove(&child);
        }
        let icons = app_picker::icons_now();
        let rows = now.iter().map(|(id, keys)| {
            let (row, change) = self.app_row(&icons, id, keys.as_deref());
            self.apps.group.append(&row);
            (id.clone(), change)
        });
        *self.apps.rows.borrow_mut() = rows.collect();
        *self.apps.shown.borrow_mut() = now;
    }

    /// The row of the app `id` with its `keys` (None when it has none): the
    /// icon, name and what it is, the keys beside Change, or under the name
    /// in a narrow window (`widgets::folding`), and the round close. Gives
    /// the row and its Change button.
    fn app_row(
        &self,
        icons: &edel::app_icons::Icons,
        id: &str,
        keys: Option<&str>,
    ) -> (gtk::Widget, gtk::Button) {
        let listed = app_picker::listed_app(icons, &self.installed, id);
        let change = widgets::action(tr("Change"), false);
        let beside = gtk::Box::builder()
            .spacing(3)
            .valign(gtk::Align::Center)
            .build();
        show_keys(&beside, keys);
        let under = widgets::keys_flow(keys);
        under.set_visible(false);
        let control = gtk::Box::builder()
            .spacing(10)
            .valign(gtk::Align::Center)
            .build();
        control.append(&beside);
        control.append(&change);
        listed.row.insert_child_after(&control, Some(&listed.words));
        listed.words.append(&under);
        let row = listed.row.clone();
        let fold = widgets::folding(&listed.row, move |narrow| {
            row.set_spacing(if narrow {
                10
            } else {
                app_picker::LISTED_SPACING
            });
            beside.set_visible(!narrow);
            under.set_visible(narrow);
        });
        let weak = self.me.clone();
        let asked = id.to_string();
        change.connect_clicked(move |button| {
            capture(
                button.upcast_ref(),
                weak.clone(),
                Holder::App(asked.clone()),
            );
        });
        let weak = self.me.clone();
        let removed = id.to_string();
        listed.remove.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                remove_app(&ui, &removed);
            }
        });
        (fold.upcast(), change)
    }

    /// Shows a refused value under its row, or hides the message when
    /// the write went through.
    fn report(&self, index: usize, result: Result<(), String>) {
        let line = &self.lines[index];
        match result {
            Ok(()) => line.error.set_visible(false),
            Err(e) => {
                line.error.set_label(&e);
                line.error.set_visible(true);
            }
        }
        self.update();
    }

    /// Shows a refused write in the page's problem line, or hides it, and
    /// shows the page again.
    fn report_problem(&self, result: Result<(), String>) {
        self.show_problem(result);
        self.update();
    }

    /// Shows a refused write in the page's problem line, or hides it. The
    /// page is not shown again: a row's own click may be the caller.
    fn show_problem(&self, result: Result<(), String>) {
        match result {
            Ok(()) => self.problem.set_visible(false),
            Err(e) => {
                self.problem.set_label(&e);
                self.problem.set_visible(true);
            }
        }
    }
}

/// The keys of `action` as the desktop follows them (the person's over the
/// machine's over the release's), or None, as this page shows an action
/// with no keys, when they took them off. Every sentence that names a key
/// takes it from here, so a rebound key is never shown wrong (the
/// whole-system review of 2026-10-25).
pub fn keys_of(files: &Files, action: &str) -> String {
    files
        .shortcut(action)
        .unwrap_or_else(|| tr("None").to_string())
}

/// The keys the desktop follows for the app `id`'s shortcut, or None when it
/// has none (a lost one has none; M8.115).
fn keys_of_app(id: &str) -> Option<String> {
    edel::shortcuts::resolve(&Files::here().shortcut_table())
        .apps
        .into_iter()
        .find(|(app, _)| app == id)
        .map(|(_, keys)| keys.to_string())
}

/// The name of the installed app `id`, or its id when none is installed:
/// what a sentence names.
fn app_name(installed: &[App], id: &str) -> String {
    installed
        .iter()
        .find(|app| app.id == id)
        .map_or_else(|| id.to_string(), |app| app.name.clone())
}

/// The log lines for a change of the apps table, for CI: each app written
/// with its keys, or taken out.
fn app_logs(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>) -> Vec<String> {
    let mut logs = Vec::new();
    for app in old.keys().filter(|app| !new.contains_key(*app)) {
        logs.push(format!("shortcut for app {app} taken out"));
    }
    for (app, keys) in new {
        if old.get(app) != Some(keys) {
            logs.push(format!("shortcut for app {app} {keys} written"));
        }
    }
    logs
}

/// The key of the action `name` in the settings file.
fn shortcut_key(name: &str) -> String {
    format!("shortcuts.{name}")
}

/// What a chord writes (M8.115), as the edits of `[shortcuts]` and
/// `[shortcuts.apps]` in one write, each step valid as it lands: the action
/// whose keys go to another holder is cleared first, the apps table is
/// written next, then this action's own line. `chord` is the keys for
/// `holder` (`""` for none). `other` is the holder that held the keys, for
/// Use here. Gives the edits and the apps' log lines.
fn plan(
    files: &Files,
    holder: &Holder,
    chord: &str,
    other: Option<&Holder>,
) -> (Vec<(String, Option<String>)>, Vec<String>) {
    let mut edits = Vec::new();
    let old = files.shortcut_apps();
    let mut new = old.clone();
    match other {
        Some(Holder::Action(action)) => {
            // An action's own line is cleared, as before; when an app takes
            // the keys, only a line the action has is cleared, as a release
            // default gives way to an app on its own.
            let cleared = matches!(holder, Holder::Action(_))
                || files.shortcut_table().actions.contains_key(action.name);
            if cleared {
                edits.push((shortcut_key(action.name), Some(String::new())));
            }
        }
        Some(Holder::App(app)) => {
            new.remove(app);
        }
        None => {}
    }
    if let Holder::App(app) = holder {
        new.insert(app.clone(), chord.to_string());
    }
    if new != old {
        edits.push((APPS_KEY.to_string(), files.shortcut_apps_line(&new)));
    }
    if let Holder::Action(action) = holder {
        edits.push((
            shortcut_key(action.name),
            files.shortcut_line(action.name, chord),
        ));
    }
    (edits, app_logs(&old, &new))
}

/// Logs each line of `edits` and the apps' `logs` for CI, as they are written.
fn log_edits(edits: &[(String, Option<String>)], logs: &[String]) {
    for (key, value) in edits.iter().filter(|(key, _)| key != APPS_KEY) {
        let name = key.trim_start_matches("shortcuts.");
        match value {
            Some(value) if value.is_empty() => {
                eprintln!("edel-settings: shortcut {name} none written");
            }
            Some(value) => eprintln!("edel-settings: shortcut {name} {value} written"),
            None => eprintln!("edel-settings: shortcut {name} taken out"),
        }
    }
    for line in logs {
        eprintln!("edel-settings: {line}");
    }
}

/// Writes `edits` in one write, logging them, and shows a refused write under
/// the row of `holder` when it is an action, else in the problem line.
fn write(ui: &Ui, holder: Option<&Holder>, edits: &[(String, Option<String>)], logs: &[String]) {
    log_edits(edits, logs);
    let result = Files::here().write_shortcuts(edits);
    let index = match holder {
        Some(Holder::Action(action)) => ui.lines.iter().position(|l| l.action.name == action.name),
        _ => None,
    };
    match index {
        Some(index) => ui.report(index, result),
        None => ui.report_problem(result),
    }
}

/// Takes the app `id` out of your shortcuts, as its round close does. The
/// page is shown again later: the close's own click is what asked.
fn remove_app(ui: &Rc<Ui>, id: &str) {
    let files = Files::here();
    let old = files.shortcut_apps();
    let mut new = old.clone();
    new.remove(id);
    let edits = [(APPS_KEY.to_string(), files.shortcut_apps_line(&new))];
    log_edits(&edits, &app_logs(&old, &new));
    ui.show_problem(files.write_shortcuts(&edits));
    later(ui);
}

/// Shows the page again once the callback that asked for it has returned:
/// the rows it replaces answer that callback's click (as Startup does).
fn later(ui: &Rc<Ui>) {
    let weak = Rc::downgrade(ui);
    glib::idle_add_local_once(move || {
        if let Some(ui) = weak.upgrade() {
            ui.update();
            // The close that had the keyboard is gone.
            ui.apps.add.grab_focus();
        }
    });
}

/// Opens the app picker over the installed apps without a shortcut, the
/// installer left out; the app picked gets its keys next, as Change gives.
fn add_shortcut(ui: &Rc<Ui>, near: &gtk::Button) {
    let listed: Vec<String> = Files::here().shortcut_apps().into_keys().collect();
    let apps: Vec<App> = app_picker::offered(&ui.installed, &listed)
        .into_iter()
        .cloned()
        .collect();
    let near: gtk::Widget = near.clone().upcast();
    let weak = ui.me.clone();
    let from = near.clone();
    app_picker::pick(
        &near,
        tr("Add a shortcut"),
        tr("Enter to choose"),
        apps,
        move |app| capture(&from, weak.clone(), Holder::App(app.id.clone())),
    );
}

/// What the clipboard switch says, with `keys` for the clipboard history.
fn history_what(keys: &str) -> String {
    trf(HISTORY_WHAT, &[("keys", keys)])
}

/// Whether the clipboard history is on: the person's file over the machine's,
/// on when neither says (M7.13, absent is on).
fn history_on(files: &Files) -> bool {
    files
        .chosen(CLIPBOARD_HISTORY)
        .is_none_or(|value| value == "true")
}

/// The Keep clipboard history row, in `holder` (M7.13).
fn clipboard_row(holder: &gtk::Box) -> History {
    let switch = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let row = widgets::row(
        holder,
        rows::title(CLIPBOARD_HISTORY),
        &switch.clone().upcast::<gtk::Widget>(),
    );
    History {
        switch,
        row,
        quiet: Cell::new(false),
    }
}

/// The keycaps of `keys` in `place`, or the word None for an action that
/// has no keys, so a row never looks empty.
fn show_keys(place: &gtk::Box, keys: Option<&str>) {
    widgets::show_keys(place, keys);
    if keys.is_none() {
        let none = gtk::Label::builder()
            .label(tr("None"))
            .css_classes(["edel-source"])
            .build();
        place.append(&none);
        place.set_visible(true);
    }
}

pub fn page() -> gtk::Widget {
    let add = sheet::add_button(tr("Add shortcut"));
    let (page, content, problem) = widgets::page_with(tr("Shortcuts"), tr(INTRO), Some(&add));
    // Your shortcuts sits above the actions (M8.115); it is shown when it
    // has an app or a line of its own to take out.
    let section = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .visible(false)
        .build();
    content.append(&section);
    let heading = widgets::heading(&section, tr("Your shortcuts"));
    let apps_group = widgets::group(&section);
    let (source, _line) = widgets::source_line(&section);
    let mut lines: Vec<Line> = Vec::new();
    let mut history = None;
    let actions = gtk::Box::new(gtk::Orientation::Vertical, content.spacing());
    for section in GROUPS {
        widgets::heading(&actions, tr(section.title()));
        let group = widgets::group(&actions);
        // The rows that go in the closed row, once it is made.
        let mut holder = group.clone();
        let mut fold = None;
        for action in ACTIONS.iter().filter(|a| a.group == section) {
            let Some(key) = rows::row_named(&format!("shortcuts.{}", action.name)) else {
                continue;
            };
            if action.name == FIRST_NUMBERED {
                let inside = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .css_classes(["edel-group"])
                    .build();
                fold = Some(numbered_fold(&group, &inside));
                holder = inside;
            }
            let place = gtk::Box::builder()
                .spacing(3)
                .valign(gtk::Align::Center)
                .visible(false)
                .build();
            let change = widgets::action(tr("Change"), false);
            let control = gtk::Box::builder().spacing(10).build();
            control.append(&place);
            control.append(&change);
            let row = widgets::row(&holder, rows::title(key), &control.upcast());
            let error = gtk::Label::builder()
                .xalign(0.0)
                .wrap(true)
                .visible(false)
                .css_classes(["edel-error"])
                .build();
            holder.append(&error);
            lines.push(Line {
                action,
                key,
                row,
                place,
                change,
                error,
                fold: fold.clone(),
            });
            if action.name == CLIPBOARD_ACTION {
                history = Some(clipboard_row(&holder));
            }
        }
    }
    // In a narrow window each action's keys lie under its words, as an app's
    // do, so the page is never wider than the window.
    let places: Vec<(gtk::Box, gtk::Widget, gtk::Widget)> = lines
        .iter()
        .filter_map(|line| {
            let words = line.row.subtitle.parent()?;
            Some((line.place.clone(), line.place.parent()?, words))
        })
        .collect();
    content.append(&widgets::folding(&actions, move |narrow| {
        for (place, beside, words) in &places {
            place.unparent();
            match narrow {
                true => place.insert_before(words, None::<&gtk::Widget>),
                false => place.insert_after(beside, None::<&gtk::Widget>),
            }
        }
    }));
    let monitors = std::iter::once(&Files::here().machine)
        .chain(Files::here().person.as_ref())
        .filter_map(crate::saved::monitor)
        .collect();
    let installed = apps::read_all(&apps::dirs());
    let ui = Rc::new_cyclic(|me| Ui {
        me: me.clone(),
        lines,
        history,
        problem,
        monitors,
        installed,
        apps: Apps {
            section,
            heading,
            group: apps_group,
            source,
            add: add.clone(),
            rows: RefCell::default(),
            shown: RefCell::default(),
        },
    });
    ui.update();
    for monitor in &ui.monitors {
        let weak = Rc::downgrade(&ui);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(ui) = weak.upgrade() {
                ui.update();
            }
        });
    }
    if let Some(history) = &ui.history {
        let weak = Rc::downgrade(&ui);
        history.switch.connect_active_notify(move |switch| {
            let Some(ui) = weak.upgrade() else { return };
            if let Some(history) = &ui.history {
                if !history.quiet.get() {
                    // On is what applies without the key, so it is taken out.
                    let wanted = switch.is_active().to_string();
                    let result =
                        Files::here().choose_over(CLIPBOARD_HISTORY, &wanted, Some("true"));
                    choice_row::report(&ui.problem, result);
                    ui.update();
                }
            }
        });
        let weak = Rc::downgrade(&ui);
        history.row.reset.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                choice_row::report(&ui.problem, Files::here().set(CLIPBOARD_HISTORY, None));
                ui.update();
            }
        });
        history.row.copy.connect_clicked(move |button| {
            let value = history_on(&Files::here()).to_string();
            button
                .clipboard()
                .set_text(&rows::command(&[(CLIPBOARD_HISTORY, value)]));
            widgets::copied(button);
        });
    }
    let weak = Rc::downgrade(&ui);
    add.connect_clicked(move |button| {
        if let Some(ui) = weak.upgrade() {
            add_shortcut(&ui, button);
        }
    });
    let weak = Rc::downgrade(&ui);
    ui.apps.source.reset.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.report_problem(Files::here().set(APPS_KEY, None));
        }
    });
    ui.apps.source.copy.connect_clicked(move |button| {
        // The line that gives the table as it applies now, or the reset when
        // no app is set.
        let map = Files::here().shortcut_apps();
        let line = if map.is_empty() {
            format!("{} {APPS_KEY}", cmd::line(actions::RESET.args))
        } else {
            rows::command(&[(APPS_KEY, files::keys_table_text(&map))])
        };
        button.clipboard().set_text(&line);
        widgets::copied(button);
    });
    for (index, line) in ui.lines.iter().enumerate() {
        let weak = Rc::downgrade(&ui);
        let action = line.action;
        line.change.connect_clicked(move |button| {
            capture(button.upcast_ref(), weak.clone(), Holder::Action(action));
        });
        let weak = Rc::downgrade(&ui);
        let key = line.key;
        let name = line.action.name;
        line.row.reset.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                let files = Files::here();
                let result = match files.reset_held_by_app(name) {
                    Some((keys, app)) => Err(trf(
                        "{keys} opens {app}. Change that shortcut first.",
                        &[("keys", &keys), ("app", &app_name(&ui.installed, &app))],
                    )),
                    None => files.set(key, None),
                };
                ui.report(index, result);
            }
        });
        line.row.copy.connect_clicked(move |button| {
            let keys = Files::here().shortcut(name).unwrap_or_default();
            button.clipboard().set_text(&rows::command(&[(key, keys)]));
            widgets::copied(button);
        });
    }
    log_places(&page, &ui);
    // The callbacks hold the page's state weakly; the page holds it.
    page.connect_destroy(move |_| {
        let _ = &ui;
    });
    page.upcast()
}

/// The closed row that holds the numbered workspace keys: its title and
/// arrow, with `inside` (the keys' own card) open under it. It sits in
/// the Workspaces card, after the rows before it.
fn numbered_fold(group: &gtk::Box, inside: &gtk::Box) -> gtk::Expander {
    let fold = gtk::Expander::builder()
        .label(tr(NUMBERED))
        .child(inside)
        .css_classes(["edel-row"])
        .build();
    group.append(&fold);
    fold
}

/// Logs where each Change button lies in the window, for CI to click, as
/// `edel-settings: shortcuts group places ACTION X+Y+WxH, app:ID X+Y+WxH,
/// add X+Y+WxH` once two frames agree (as the other groups do; an app's id
/// has its spaces written as `_`). Asked for by a row's key, the page first
/// scrolls that row to the top and gives the keyboard to its Change button;
/// asked for by `shortcuts.apps`, to Add shortcut.
fn log_places(page: &gtk::Widget, ui: &Rc<Ui>) {
    let weak = Rc::downgrade(ui);
    let asked_done = Cell::new(false);
    let last = RefCell::new(String::new());
    let logged = RefCell::new(String::new());
    page.add_tick_callback(move |page, _| {
        let Some(window) = page.root().and_downcast::<gtk::Window>() else {
            return glib::ControlFlow::Continue;
        };
        let Some(ui) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if !page.is_mapped() || page.width() == 0 {
            return glib::ControlFlow::Continue;
        }
        if !asked_done.get() {
            // A key asked for inside a closed row opens that row first, and
            // waits until its control is shown to scroll to it.
            let target: Option<gtk::Widget> = match widgets::asked_row() {
                Some(APPS_KEY) => Some(ui.apps.add.clone().upcast()),
                Some(key) => ui.lines.iter().find(|line| line.key == key).map(|line| {
                    if let Some(fold) = &line.fold {
                        fold.set_expanded(true);
                    }
                    line.change.clone().upcast()
                }),
                None => None,
            };
            if let Some(target) = target {
                if !target.is_mapped() {
                    return glib::ControlFlow::Continue;
                }
                widgets::scroll_to_top(&target);
                widgets::take_asked(page, &target);
            }
            asked_done.set(true);
            return glib::ControlFlow::Continue;
        }
        // A Change button in a closed row is not mapped, so it has no place
        // yet and is left out.
        let mut places: Vec<String> = ui
            .lines
            .iter()
            .filter(|line| line.change.is_mapped())
            .map(|line| {
                format!(
                    "{} {}",
                    line.action.name,
                    widgets::place(line.change.compute_bounds(&window))
                )
            })
            .collect();
        places.extend(
            ui.apps
                .rows
                .borrow()
                .iter()
                .filter(|(_, change)| change.is_mapped())
                .map(|(id, change)| {
                    format!(
                        "app:{} {}",
                        id.replace(' ', "_"),
                        widgets::place(change.compute_bounds(&window))
                    )
                }),
        );
        if ui.apps.add.is_mapped() {
            places.push(format!(
                "add {}",
                widgets::place(ui.apps.add.compute_bounds(&window))
            ));
        }
        let now = places.join(", ");
        let stable = *last.borrow() == now;
        *last.borrow_mut() = now.clone();
        if stable && *logged.borrow() != now {
            eprintln!("edel-settings: shortcuts group places {now}");
            *logged.borrow_mut() = now;
        }
        glib::ControlFlow::Continue
    });
}

/// The keys a chord of these modifiers and this one key is written as, as
/// `edel::shortcuts` reads them, or why not.
pub fn chord(logo: bool, ctrl: bool, alt: bool, shift: bool, key: &str) -> Result<String, String> {
    let mut parts: Vec<&str> = Vec::new();
    for (held, name) in [
        (logo, "Super"),
        (ctrl, "Ctrl"),
        (alt, "Alt"),
        (shift, "Shift"),
    ] {
        if held {
            parts.push(name);
        }
    }
    parts.push(key);
    let text = parts.join("+");
    match edel::shortcuts::parse(&text)? {
        Some(keys) => Ok(keys.to_string()),
        None => Err(text),
    }
}

/// A key's name as `edel::shortcuts` spells it: a letter or digit as
/// itself in capitals, anything else as GDK names it (`Return`, `F5`).
pub fn key_text(name: &str) -> String {
    let mut chars = name.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphanumeric() => c.to_ascii_uppercase().to_string(),
        _ => name.to_string(),
    }
}

/// Whether a key name is a modifier, which takes no chord of its own.
pub fn is_modifier(name: &str) -> bool {
    [
        "Shift_",
        "Control_",
        "Alt_",
        "Super_",
        "Meta_",
        "Hyper_",
        "ISO_Level",
        "Caps_Lock",
        "Num_Lock",
        "Scroll_Lock",
        "Mode_switch",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

/// A chord the dialog took and waits to write on the key's release.
#[derive(Clone)]
struct Pending {
    keycode: u32,
    chord: String,
}

/// What the Change dialog does with one key press. `Typing` carries the
/// chord's text, which the dialog shows before it refuses it; `Refused`
/// carries why the keys cannot be read.
#[derive(Debug, Clone, PartialEq)]
enum Press {
    Close,
    Clear,
    Chord(String),
    Typing(String),
    Refused(String),
}

/// What the Change dialog does with the key `name` pressed while the
/// modifiers are held. Escape alone closes and Backspace alone clears;
/// keys that type or move in an app are refused, as a shortcut would
/// take them from the app (`edel::shortcuts::Keys::types`).
fn press(logo: bool, ctrl: bool, alt: bool, shift: bool, name: &str) -> Press {
    let no_modifier = !(logo || ctrl || alt || shift);
    if no_modifier && name == "Escape" {
        return Press::Close;
    }
    if no_modifier && name == "BackSpace" {
        return Press::Clear;
    }
    match chord(logo, ctrl, alt, shift, &key_text(name)) {
        Ok(text) => match edel::shortcuts::parse(&text) {
            Ok(Some(keys)) if keys.types() => Press::Typing(text),
            _ => Press::Chord(text),
        },
        Err(why) => Press::Refused(why),
    }
}

/// The modifiers the Change dialog shows as held, in the order Super, Ctrl,
/// Alt, Shift. `name` is the key that changed (`""` for a key that is not a
/// modifier): a modifier being pressed counts as held, as GTK's state does
/// not have it yet, and one being released does not, though its state
/// still has it. Meta counts as Alt, as some keyboards send Alt that way
/// once Shift is held. Caps Lock, Num Lock and the ISO levels add nothing.
pub fn held(state: gdk::ModifierType, name: &str, pressed: bool) -> Vec<&'static str> {
    let mut logo = state.contains(gdk::ModifierType::SUPER_MASK);
    let mut ctrl = state.contains(gdk::ModifierType::CONTROL_MASK);
    let mut alt = state.contains(gdk::ModifierType::ALT_MASK);
    let mut shift = state.contains(gdk::ModifierType::SHIFT_MASK);
    let changed = if name.starts_with("Super_") {
        Some(&mut logo)
    } else if name.starts_with("Control_") {
        Some(&mut ctrl)
    } else if name.starts_with("Alt_") || name.starts_with("Meta_") {
        Some(&mut alt)
    } else if name.starts_with("Shift_") {
        Some(&mut shift)
    } else {
        None
    };
    if let Some(flag) = changed {
        *flag = pressed;
    }
    [
        (logo, "Super"),
        (ctrl, "Ctrl"),
        (alt, "Alt"),
        (shift, "Shift"),
    ]
    .into_iter()
    .filter(|(on, _)| *on)
    .map(|(_, word)| word)
    .collect()
}

/// The four modifiers of a key's state, as Super, Ctrl, Alt and Shift.
fn flags(state: gdk::ModifierType) -> (bool, bool, bool, bool) {
    (
        state.contains(gdk::ModifierType::SUPER_MASK),
        state.contains(gdk::ModifierType::CONTROL_MASK),
        state.contains(gdk::ModifierType::ALT_MASK),
        state.contains(gdk::ModifierType::SHIFT_MASK),
    )
}

/// A chord's keys with a space between them, as the sheet's words name them
/// (`Super Q`), and `Page_Up` as `Page Up`.
fn spaced(chord: &str) -> String {
    chord.replace(['+', '_'], " ")
}

/// `words` as markup that stands out in a line of a sheet.
fn strong(words: &str) -> String {
    format!("<b>{}</b>", glib::markup_escape_text(words))
}

/// The action's name as the sheet's title and its note say it, with a
/// capital first (`Close window`).
fn title(key: &str) -> String {
    let plain = rows::plain(key);
    let mut letters = plain.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

/// One key cap: its text, with the classes it has.
fn cap(text: &str, classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text.replace('_', " "))
        .valign(gtk::Align::Center)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

/// Draws the caps of a key press in `place`: one per name in `held`, all
/// lit when `lit`, and with `more` the empty cap of the key still to come.
/// The last drawing is kept in the box's name, so a key that repeats while
/// held does not rebuild the caps. With more than three caps, or two in a
/// narrow window, they sit closer and smaller (`edel-caps-many`), without
/// their `+` signs.
pub fn show_caps(place: &gtk::Box, held: &[&str], more: bool, lit: bool) {
    let shown = format!("{held:?} {more} {lit}");
    if place.widget_name().as_str() == shown {
        return;
    }
    place.set_widget_name(&shown);
    while let Some(child) = place.first_child() {
        place.remove(&child);
    }
    // Three large caps and their signs need the sheet's whole width.
    let narrow = place.root().is_some_and(|root| root.width() < 470);
    let most = if narrow { 2 } else { 3 };
    let many = held.len() + usize::from(more) > most;
    place.set_spacing(if many { 5 } else { 16 });
    let classes: &[&str] = if many {
        &["edel-caps", "edel-caps-many"]
    } else {
        &["edel-caps"]
    };
    place.set_css_classes(classes);
    let lit_class: &[&str] = if lit {
        &["edel-cap", "edel-lit"]
    } else {
        &["edel-cap"]
    };
    let mut caps: Vec<gtk::Label> = held.iter().map(|name| cap(name, lit_class)).collect();
    if more {
        caps.push(cap("", &["edel-cap", "edel-cap-wait"]));
    }
    for (index, label) in caps.iter().enumerate() {
        if index > 0 && !many {
            place.append(&cap("+", &["edel-cap-plus"]));
        }
        place.append(label);
    }
}

/// A chord another holder has, waiting for Use here: the words its note
/// shows, and whether the other keeps its keys (a way out), so Use here is
/// not offered.
#[derive(Clone)]
struct Clash {
    chord: String,
    other: Holder,
    words: String,
    keeps: bool,
}

/// The note under a clash (M8.115): what holds the keys and that Use here
/// takes them away from it, or that a way out keeps its keys. `app` is the
/// name of an app holder. Gives the words as markup and whether the other
/// keeps its keys.
fn clash_words(chord: &str, other: &Holder, app: &str) -> (String, bool) {
    let keys = strong(&spaced(chord));
    match other {
        Holder::Action(action) => {
            let action_name = strong(&title(&format!("shortcuts.{}", action.name)));
            if action.rescue {
                (
                    trf(
                        "{keys} is {action}, which always keeps its keys.",
                        &[("keys", &keys), ("action", &action_name)],
                    ),
                    true,
                )
            } else {
                (
                    trf(
                        "{keys} is {action}. If you use it here, {action} has no keys.",
                        &[("keys", &keys), ("action", &action_name)],
                    ),
                    false,
                )
            }
        }
        Holder::App(_) => (
            trf(
                "{keys} opens {app}. If you use it here, {app} loses its shortcut.",
                &[("keys", &keys), ("app", &strong(app))],
            ),
            false,
        ),
    }
}

/// The keys that move between the sheet's controls or press one, which no
/// shortcut takes unless Super, Ctrl or Alt is held, so the buttons work
/// from the keyboard.
const BUTTON_KEYS: [&str; 5] = ["Tab", "ISO_Left_Tab", "Return", "KP_Enter", "space"];

/// What the sheet of an app does with a key (M8.115): as `press`, but
/// Backspace alone is refused with the words for typing, since an app's
/// shortcut would take the key from its text, and it has no clearing.
fn app_press(logo: bool, ctrl: bool, alt: bool, shift: bool, name: &str) -> Press {
    match press(logo, ctrl, alt, shift, name) {
        Press::Clear => Press::Typing("BackSpace".to_string()),
        other => other,
    }
}

/// The Change sheet's parts and what it shows. The sheet's keys and
/// buttons share it; the buttons hold it weakly, as it holds their row.
struct Dialog {
    /// Who the chord is for: an action, or an app (M8.115).
    holder: Holder,
    under: gtk::Label,
    caps: gtk::Box,
    note: gtk::Box,
    note_text: gtk::Label,
    now: gtk::Label,
    /// Whether the Now line shows at all: an action always, an app once it
    /// has keys.
    has_now: bool,
    first_row: gtk::Box,
    clash_row: gtk::Box,
    again: gtk::Button,
    use_here: gtk::Button,
    pending: RefCell<Option<Pending>>,
    clash: RefCell<Option<Clash>>,
    /// The code of a Super key pressed alone on an app's sheet, refused
    /// when it is let go (`release`).
    lone_super: Cell<Option<u32>>,
}

impl Dialog {
    /// The line the sheet starts with, under its title.
    const FIRST: &'static str = "Hold the new keys together, then let go.";

    fn is_app(&self) -> bool {
        matches!(self.holder, Holder::App(_))
    }

    /// Back to the first state, but for the caps: the first line, no note,
    /// the Now line and the first row of buttons, and no clash.
    fn reset(&self) {
        *self.clash.borrow_mut() = None;
        self.under.set_label(tr(Dialog::FIRST));
        self.note.set_visible(false);
        self.now.set_visible(self.has_now);
        self.first_row.set_visible(true);
        self.clash_row.set_visible(false);
    }

    /// Shows a refused key or typing key's message in the note, with the
    /// caps back to what the modifiers say.
    fn refuse(&self, held: &[&str], words: &str) {
        show_caps(&self.caps, held, true, false);
        self.note_text.set_text(words);
        self.note.set_visible(true);
        self.now.set_visible(false);
    }

    /// Shows a chord another holder has: the caps unlit, the note with
    /// Use here and Try other keys to choose from, or with Try other keys
    /// alone when the other keeps its keys.
    fn show_clash(&self, clash: Clash) {
        let names: Vec<&str> = clash.chord.split('+').collect();
        show_caps(&self.caps, &names, false, false);
        self.under
            .set_label(tr("These keys already do something else."));
        self.note_text.set_markup(&clash.words);
        self.note.set_visible(true);
        self.now.set_visible(false);
        self.first_row.set_visible(false);
        self.clash_row.set_visible(true);
        self.use_here.set_visible(!clash.keeps);
        *self.clash.borrow_mut() = Some(clash);
        log_dialog_places(&self.use_here, &self.again);
    }

    /// Shows the key press `name` with `state` held, and takes what it
    /// asks for: a held modifier's cap lights up, a chord lights them all and
    /// waits for the release, Backspace waits to clear. Escape alone is left to the
    /// sheet, which closes on it.
    fn press(&self, name: &str, code: u32, state: gdk::ModifierType) -> glib::Propagation {
        let (logo, ctrl, alt, shift) = flags(state);
        let quiet = !(logo || ctrl || alt);
        if quiet && (name == "Escape" || BUTTON_KEYS.contains(&name)) {
            return glib::Propagation::Proceed;
        }
        self.reset();
        if is_modifier(name) {
            // Only Super may be tapped alone, the launcher's key: a tap is
            // taken when nothing else is held, and any modifier pressed
            // before its release clears it. On an app's sheet a lone Super
            // is refused when let go, and is no chord.
            let alone = !(logo || ctrl || alt || shift) && name.starts_with("Super_");
            if self.is_app() {
                self.lone_super.set(alone.then_some(code));
                *self.pending.borrow_mut() = None;
            } else {
                *self.pending.borrow_mut() = alone.then(|| Pending {
                    keycode: code,
                    chord: "Super".to_string(),
                });
            }
            show_caps(&self.caps, &held(state, name, true), true, true);
            return glib::Propagation::Stop;
        }
        self.lone_super.set(None);
        let pressed = if self.is_app() {
            app_press(logo, ctrl, alt, shift, name)
        } else {
            press(logo, ctrl, alt, shift, name)
        };
        match pressed {
            Press::Close => return glib::Propagation::Proceed,
            Press::Clear => {
                *self.pending.borrow_mut() = Some(Pending {
                    keycode: code,
                    chord: String::new(),
                });
                show_caps(&self.caps, &[], true, false);
                self.under
                    .set_label(tr("Let go to leave this action without keys."));
            }
            Press::Chord(text) => {
                let names: Vec<&str> = text.split('+').collect();
                show_caps(&self.caps, &names, false, true);
                self.under.set_label(tr("Let go to use these keys."));
                *self.pending.borrow_mut() = Some(Pending {
                    keycode: code,
                    chord: text,
                });
            }
            Press::Typing(text) => {
                *self.pending.borrow_mut() = None;
                self.refuse(
                    &held(state, "", false),
                    &trf(
                        "{keys} is for typing. Add Super, Ctrl or Alt, or use Print or F1 to F12.",
                        &[("keys", &text)],
                    ),
                );
            }
            Press::Refused(why) => {
                *self.pending.borrow_mut() = None;
                self.refuse(&held(state, "", false), &why);
            }
        }
        glib::Propagation::Stop
    }

    /// The key let go: the chord it was waiting for, once, or else the
    /// modifiers still held, when nothing else shows. A lone Super on an
    /// app's sheet is refused here.
    fn release(&self, name: &str, code: u32, state: gdk::ModifierType) -> Option<Pending> {
        if self.lone_super.take() == Some(code) {
            self.refuse(&[], tr(SUPER_ALONE));
            return None;
        }
        let next = self.pending.borrow().clone().filter(|p| p.keycode == code);
        if let Some(next) = next {
            *self.pending.borrow_mut() = None;
            return Some(next);
        }
        if is_modifier(name) && self.pending.borrow().is_none() && self.clash.borrow().is_none() {
            show_caps(&self.caps, &held(state, name, false), true, true);
        }
        None
    }
}

/// The Change sheet for `holder`, an action or an app (M8.115): it takes
/// the next chord, shows it as keycaps that light up as the keys are held,
/// and writes it on release, or shows the conflict first. Escape cancels;
/// Backspace alone clears an action; a key that types is refused (see
/// `press`). The compositor's shortcuts are inhibited on Settings' own
/// surface while the sheet shows, so the chord reaches the sheet and not
/// the overview.
fn capture(near: &gtk::Widget, ui: Weak<Ui>, holder: Holder) {
    let Some(ui_now) = ui.upgrade() else { return };
    let (heading, now_keys) = match &holder {
        Holder::Action(action) => (
            title(&shortcut_key(action.name)),
            Files::here().shortcut(action.name),
        ),
        Holder::App(app) => (
            trf("Open {app}", &[("app", &app_name(&ui_now.installed, app))]),
            keys_of_app(app),
        ),
    };
    drop(ui_now);
    let is_app = matches!(holder, Holder::App(_));
    let sheet = Sheet::new(
        near,
        tr("Change shortcut"),
        470,
        gtk::AccessibleRole::Dialog,
    );
    let (head, under) = sheet::head(&heading, tr(Dialog::FIRST));
    let caps = gtk::Box::builder()
        .spacing(16)
        .halign(gtk::Align::Center)
        .css_classes(["edel-caps"])
        .build();
    caps.set_height_request(136);
    caps.set_tooltip_text(Some(if is_app {
        tr("Print and F1 to F12 also work alone.")
    } else {
        tr("Print and F1 to F12 also work alone, and so does Super.")
    }));
    show_caps(&caps, &[], true, false);
    let note_text = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .build();
    let note = gtk::Box::builder()
        .spacing(10)
        .css_classes(["edel-note"])
        .visible(false)
        .build();
    note.append(&crate::icon::image("status-problem", 16));
    note.append(&note_text);
    let has_now = now_keys.is_some() || !is_app;
    let now_text = match &now_keys {
        Some(keys) => trf("Now {keys}", &[("keys", &strong(&spaced(keys)))]),
        None => tr("Now no keys").to_string(),
    };
    let now = gtk::Label::builder()
        .label(&now_text)
        .use_markup(true)
        .halign(gtk::Align::Center)
        .visible(has_now)
        .css_classes(["edel-source"])
        .build();
    let cancel = sheet::button(tr("Cancel"), false);
    let none = sheet::button(tr("No keys"), false);
    let again = sheet::button(tr("Try other keys"), false);
    let use_here = sheet::button(tr("Use here"), true);
    // An app has no "No keys": its row goes when it is taken out.
    let first_row = if is_app {
        sheet::buttons(&[&cancel])
    } else {
        sheet::buttons(&[&cancel, &none])
    };
    let clash_row = sheet::buttons(&[&again, &use_here]);
    clash_row.set_visible(false);
    let body = sheet::body(8);
    body.append(&head);
    body.append(&caps);
    body.append(&note);
    body.append(&now);
    body.append(&first_row);
    body.append(&clash_row);
    sheet.set_child(&body);

    let dialog = Rc::new(Dialog {
        holder: holder.clone(),
        under,
        caps,
        note,
        note_text,
        now,
        has_now,
        first_row,
        clash_row,
        again: again.clone(),
        use_here: use_here.clone(),
        pending: RefCell::new(None),
        clash: RefCell::new(None),
        lone_super: Cell::new(None),
    });
    {
        let pressing = dialog.clone();
        sheet.hear(
            move |name, code, state| pressing.press(name, code, state),
            {
                let (dialog, sheet, ui, holder) =
                    (dialog.clone(), sheet.clone(), ui.clone(), holder.clone());
                move |name, code, state| {
                    let Some(next) = dialog.release(name, code, state) else {
                        return;
                    };
                    let Some(ui) = ui.upgrade() else { return };
                    if !next.chord.is_empty() {
                        let table = Files::here().shortcut_table();
                        let keys = edel::shortcuts::parse(&next.chord).ok().flatten();
                        if let Some(other) =
                            keys.and_then(|keys| edel::shortcuts::clash(&table, &holder, &keys))
                        {
                            let app = match &other {
                                Holder::App(id) => app_name(&ui.installed, id),
                                Holder::Action(_) => String::new(),
                            };
                            let (words, keeps) = clash_words(&next.chord, &other, &app);
                            dialog.show_clash(Clash {
                                chord: next.chord.clone(),
                                other,
                                words,
                                keeps,
                            });
                            return;
                        }
                    }
                    let (edits, logs) = plan(&Files::here(), &holder, &next.chord, None);
                    finish(&sheet, &ui, &holder, &edits, &logs);
                }
            },
        );
    }
    {
        let sheet = sheet.clone();
        cancel.connect_clicked(move |_| sheet.close());
    }
    {
        let (sheet, ui, holder) = (sheet.clone(), ui.clone(), holder.clone());
        none.connect_clicked(move |_| {
            let Some(ui) = ui.upgrade() else { return };
            let (edits, logs) = plan(&Files::here(), &holder, "", None);
            finish(&sheet, &ui, &holder, &edits, &logs);
        });
    }
    {
        let weak = Rc::downgrade(&dialog);
        again.connect_clicked(move |_| {
            let Some(dialog) = weak.upgrade() else { return };
            dialog.reset();
            show_caps(&dialog.caps, &[], true, false);
        });
    }
    {
        let (sheet, ui, holder) = (sheet.clone(), ui.clone(), holder.clone());
        let weak = Rc::downgrade(&dialog);
        use_here.connect_clicked(move |_| {
            let clash = weak.upgrade().and_then(|d| d.clash.borrow().clone());
            let Some(clash) = clash else { return };
            let Some(ui) = ui.upgrade() else { return };
            let (edits, logs) = plan(&Files::here(), &holder, &clash.chord, Some(&clash.other));
            finish(&sheet, &ui, &holder, &edits, &logs);
        });
    }
    // The sheet takes the compositor's shortcuts while it shows, and gives
    // them back when it closes, however it does.
    let inhibited: Rc<RefCell<Option<gdk::Toplevel>>> = Rc::default();
    {
        let inhibited = inhibited.clone();
        sheet.on_closed(move || {
            if let Some(toplevel) = inhibited.borrow_mut().take() {
                toplevel.restore_system_shortcuts();
            }
        });
    }
    sheet.present();
    if let Some(window) = sheet.window() {
        if let Some(toplevel) = window
            .surface()
            .and_then(|s| s.downcast::<gdk::Toplevel>().ok())
        {
            toplevel.inhibit_system_shortcuts(None::<gdk::Event>);
            *inhibited.borrow_mut() = Some(toplevel);
        }
    }
}

/// Writes the edits of a chord (`write`), then closes the sheet.
fn finish(
    sheet: &Sheet,
    ui: &Rc<Ui>,
    holder: &Holder,
    edits: &[(String, Option<String>)],
    logs: &[String],
) {
    write(ui, Some(holder), edits, logs);
    sheet.close();
    // An app's row was made again: the keyboard goes to its new button.
    if let Holder::App(app) = holder {
        if let Some((_, change)) = ui.apps.rows.borrow().iter().find(|(id, _)| id == app) {
            change.grab_focus();
        }
    }
}

/// Logs where the sheet's Use here and Try other keys lie in the Settings
/// window once two frames agree, as `edel-settings: shortcut dialog places use
/// X+Y+WxH, cancel X+Y+WxH` (CI clicks them). Stops when they no longer show.
fn log_dialog_places(use_here: &gtk::Button, again: &gtk::Button) {
    let again = again.downgrade();
    let last = RefCell::new(String::new());
    use_here.add_tick_callback(move |use_here, _| {
        let (Some(again), Some(window)) = (again.upgrade(), use_here.root()) else {
            return glib::ControlFlow::Break;
        };
        // A way out that keeps its keys has no Use here, which logs as none.
        let use_place = if use_here.is_visible() {
            widgets::place(use_here.compute_bounds(&window))
        } else {
            "none".to_string()
        };
        let line = format!(
            "use {use_place}, cancel {}",
            widgets::place(again.compute_bounds(&window)),
        );
        if again.height() > 0 && *last.borrow() == line {
            eprintln!("edel-settings: shortcut dialog places {line}");
            return glib::ControlFlow::Break;
        }
        *last.borrow_mut() = line;
        glib::ControlFlow::Continue
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_refuses_keys_that_type_and_takes_the_rest() {
        assert_eq!(press(false, false, false, false, "Escape"), Press::Close);
        assert_eq!(press(false, false, false, false, "BackSpace"), Press::Clear);
        assert_eq!(
            press(false, false, false, false, "Print"),
            Press::Chord("Print".into())
        );
        assert_eq!(
            press(false, false, false, false, "F5"),
            Press::Chord("F5".into())
        );
        assert_eq!(
            press(false, false, false, true, "a"),
            Press::Typing("Shift+A".into())
        );
        assert_eq!(
            press(false, false, false, false, "a"),
            Press::Typing("A".into())
        );
        assert_eq!(
            press(false, false, false, false, "space"),
            Press::Typing("Space".into())
        );
        assert_eq!(
            press(true, false, false, false, "Left"),
            Press::Chord("Super+Left".into())
        );
        assert_eq!(
            press(true, false, false, false, "q"),
            Press::Chord("Super+Q".into())
        );
        assert!(matches!(
            press(false, false, false, false, "Hyper_L"),
            Press::Refused(_)
        ));
    }

    #[test]
    fn a_captured_chord_is_written_the_way_the_file_reads_it() {
        assert_eq!(chord(true, false, false, false, "W").unwrap(), "Super+W");
        assert_eq!(
            chord(true, true, true, true, "F5").unwrap(),
            "Super+Ctrl+Alt+Shift+F5"
        );
        assert_eq!(chord(false, true, true, false, "T").unwrap(), "Ctrl+Alt+T");
        assert!(chord(true, false, false, false, "Hyper").is_err());
    }

    #[test]
    fn the_held_modifiers_follow_the_key_pressed_or_let_go() {
        use gdk::ModifierType as M;
        assert_eq!(held(M::empty(), "Super_L", true), vec!["Super"]);
        assert!(held(M::SUPER_MASK, "Super_L", false).is_empty());
        assert_eq!(held(M::SHIFT_MASK, "Meta_L", true), vec!["Alt", "Shift"]);
        assert_eq!(
            held(M::CONTROL_MASK | M::SHIFT_MASK, "Shift_R", false),
            vec!["Ctrl"]
        );
        assert_eq!(
            held(M::SUPER_MASK | M::SHIFT_MASK, "", false),
            vec!["Super", "Shift"]
        );
        assert!(held(M::LOCK_MASK, "Caps_Lock", true).is_empty());
        assert!(held(M::empty(), "ISO_Level3_Shift", true).is_empty());
        assert_eq!(spaced("Super+Shift+V"), "Super Shift V");
        assert_eq!(spaced("Super+Page_Up"), "Super Page Up");
    }

    #[test]
    fn key_names_read_as_edel_settings_spells_them() {
        assert_eq!(key_text("w"), "W");
        assert_eq!(key_text("1"), "1");
        assert_eq!(key_text("Page_Up"), "Page_Up");
        assert_eq!(key_text("Return"), "Return");
        assert!(is_modifier("Super_L") && is_modifier("Shift_R"));
        assert!(is_modifier("ISO_Level3_Shift"));
        assert!(!is_modifier("w") && !is_modifier("Return"));
    }

    #[test]
    fn every_action_has_a_row_to_search_and_change() {
        for action in ACTIONS {
            let key = format!("shortcuts.{}", action.name);
            assert_eq!(
                rows::row_named(&key),
                Some(rows::ROWS.iter().find(|r| r.key == key).unwrap().key),
                "{key} has its row"
            );
        }
        assert_eq!(
            rows::on_page("shortcuts")
                .filter(|r| r.key.starts_with("shortcuts.") && r.key != "shortcuts.apps")
                .count(),
            ACTIONS.len(),
            "one row per action"
        );
    }

    #[test]
    fn an_app_takes_backspace_as_typing_and_no_clearing() {
        assert_eq!(
            app_press(false, false, false, false, "BackSpace"),
            Press::Typing("BackSpace".into())
        );
        assert_eq!(
            press(false, false, false, false, "BackSpace"),
            Press::Clear,
            "an action still clears"
        );
        assert_eq!(
            app_press(true, false, false, false, "q"),
            Press::Chord("Super+Q".into())
        );
    }

    #[test]
    fn a_clash_names_what_holds_the_keys_and_what_use_here_costs() {
        let terminal = edel::shortcuts::find("open_terminal").unwrap();
        let (words, keeps) = clash_words("Super+T", &Holder::Action(terminal), "");
        assert!(words.contains("has no keys"), "{words}");
        assert!(!keeps);
        let close = edel::shortcuts::find("close_window").unwrap();
        let (words, keeps) = clash_words("Super+Q", &Holder::Action(close), "");
        assert!(words.contains("always keeps its keys"), "{words}");
        assert!(keeps, "a way out is not taken from");
        let (words, keeps) = clash_words(
            "Super+C",
            &Holder::App("org.gnome.Calculator".into()),
            "Calculator",
        );
        assert!(words.contains("opens <b>Calculator</b>"), "{words}");
        assert!(words.contains("loses its shortcut"), "{words}");
        assert!(!keeps);
    }

    #[test]
    fn use_here_over_an_app_clears_the_app_before_the_action_takes_its_keys() {
        let dir = std::env::temp_dir().join(format!("edel-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = Files {
            machine: dir.join("machine.toml"),
            person: Some(dir.join("person.toml")),
        };
        files
            .write_shortcuts(&[(
                "shortcuts.apps".to_string(),
                Some(r#"{ "org.gnome.Calculator" = "Super+C" }"#.to_string()),
            )])
            .unwrap();
        let close = edel::shortcuts::find("close_window").unwrap();
        let calc = Holder::App("org.gnome.Calculator".into());
        // The action takes Super+C from the app: the app's table goes first,
        // without it (nothing left, which the machine's none is), then the line.
        let (edits, logs) = plan(&files, &Holder::Action(close), "Super+C", Some(&calc));
        assert_eq!(
            edits,
            vec![
                ("shortcuts.apps".to_string(), None),
                (
                    "shortcuts.close_window".to_string(),
                    Some("Super+C".to_string())
                ),
            ]
        );
        assert_eq!(logs, ["shortcut for app org.gnome.Calculator taken out"]);
        // An app over an action that only has its release default writes the
        // apps table alone, so the action gets its keys back when the app goes.
        let (edits, _) = plan(
            &files,
            &Holder::App("org.x.Y".into()),
            "Super+Q",
            Some(&Holder::Action(close)),
        );
        assert_eq!(edits.len(), 1, "{edits:?}");
        assert_eq!(edits[0].0, "shortcuts.apps");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_what_names_the_rebound_keys() {
        let words = history_what("Super+Shift+V");
        assert!(words.contains("Super+Shift+V"), "{words}");
        assert!(!words.contains("Super+V"), "{words}");
    }
}

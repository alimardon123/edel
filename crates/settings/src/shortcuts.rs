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

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use edel::i18n::{n_, tr, trf};
use edel::settings::CLIPBOARD_HISTORY;
use edel::shortcuts::{ACTIONS, Action, GROUPS};

use crate::files::Files;
use crate::sheet::{self, Sheet};
use crate::{choice_row, rows, widgets};

const INTRO: &str = n_("The keys for each action. Change one and press the keys you want.");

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

struct Ui {
    lines: Vec<Line>,
    history: Option<History>,
    /// Where a refused write of the switch says why, as the Notifications page does.
    problem: gtk::Label,
    monitors: Vec<gtk::gio::FileMonitor>,
}

impl Ui {
    /// Shows what the files say: the resolved keys, the source line and
    /// whether Reset applies. Calls back into nothing.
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
    let (page, content, problem) = widgets::page(tr("Shortcuts"), tr(INTRO));
    let mut lines = Vec::new();
    let mut history = None;
    for section in GROUPS {
        widgets::heading(&content, tr(section.title()));
        let group = widgets::group(&content);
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
    let monitors = std::iter::once(&Files::here().machine)
        .chain(Files::here().person.as_ref())
        .filter_map(crate::saved::monitor)
        .collect();
    let ui = Rc::new(Ui {
        lines,
        history,
        problem,
        monitors,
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
    for (index, line) in ui.lines.iter().enumerate() {
        let weak = Rc::downgrade(&ui);
        line.change.connect_clicked(move |button| {
            if let Some(ui) = weak.upgrade() {
                capture(button, Rc::downgrade(&ui), index);
            }
        });
        let weak = Rc::downgrade(&ui);
        let key = line.key;
        line.row.reset.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.report(index, Files::here().set(key, None));
            }
        });
        let name = line.action.name;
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
/// `edel-settings: shortcuts group places ACTION X+Y+WxH, ...` once two
/// frames agree (as the other groups do). Asked for by a row's key, the
/// page first scrolls that row to the top and gives the keyboard to its
/// Change button.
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
            // A key asked for inside the closed row opens that row first,
            // and waits until its Change button is shown to scroll to it.
            if let Some(line) = widgets::asked_row()
                .and_then(|asked| ui.lines.iter().find(|line| line.key == asked))
            {
                if let Some(fold) = &line.fold {
                    fold.set_expanded(true);
                }
                if !line.change.is_mapped() {
                    return glib::ControlFlow::Continue;
                }
                widgets::scroll_to_top(line.change.upcast_ref());
                widgets::take_asked(page, &line.change);
            }
            asked_done.set(true);
            return glib::ControlFlow::Continue;
        }
        // A Change button in a closed row is not mapped, so it has no place
        // yet and is left out.
        let places: Vec<String> = ui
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

/// A chord another action holds, waiting for Use here.
#[derive(Clone)]
struct Clash {
    chord: String,
    other: &'static Action,
}

/// The keys that move between the sheet's controls or press one, which no
/// shortcut takes unless Super, Ctrl or Alt is held, so the buttons work
/// from the keyboard.
const BUTTON_KEYS: [&str; 5] = ["Tab", "ISO_Left_Tab", "Return", "KP_Enter", "space"];

/// The Change sheet's parts and what it shows. The sheet's keys and
/// buttons share it; the buttons hold it weakly, as it holds their row.
struct Dialog {
    under: gtk::Label,
    caps: gtk::Box,
    note: gtk::Box,
    note_text: gtk::Label,
    now: gtk::Label,
    first_row: gtk::Box,
    clash_row: gtk::Box,
    again: gtk::Button,
    use_here: gtk::Button,
    pending: RefCell<Option<Pending>>,
    clash: RefCell<Option<Clash>>,
}

impl Dialog {
    /// The line the sheet starts with, under its title.
    const FIRST: &'static str = "Hold the new keys together, then let go.";

    /// Back to the first state, but for the caps: the first line, no note,
    /// the Now line and the first row of buttons, and no clash.
    fn reset(&self) {
        *self.clash.borrow_mut() = None;
        self.under.set_label(tr(Dialog::FIRST));
        self.note.set_visible(false);
        self.now.set_visible(true);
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

    /// Shows a chord another action holds: the caps unlit, the note with
    /// Use here and Try other keys to choose from.
    fn show_clash(&self, clash: Clash) {
        let names: Vec<&str> = clash.chord.split('+').collect();
        show_caps(&self.caps, &names, false, false);
        self.under
            .set_label(tr("These keys already do something else."));
        let other = title(&format!("shortcuts.{}", clash.other.name));
        self.note_text.set_markup(&trf(
            "{keys} is {action}. If you use it here, {action} has no keys.",
            &[
                ("keys", &strong(&spaced(&clash.chord))),
                ("action", &strong(&other)),
            ],
        ));
        self.note.set_visible(true);
        self.now.set_visible(false);
        self.first_row.set_visible(false);
        self.clash_row.set_visible(true);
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
            // before its release clears it.
            let alone = !(logo || ctrl || alt || shift);
            *self.pending.borrow_mut() = (alone && name.starts_with("Super_")).then(|| Pending {
                keycode: code,
                chord: "Super".to_string(),
            });
            show_caps(&self.caps, &held(state, name, true), true, true);
            return glib::Propagation::Stop;
        }
        match press(logo, ctrl, alt, shift, name) {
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
    /// modifiers still held, when nothing else shows.
    fn release(&self, name: &str, code: u32, state: gdk::ModifierType) -> Option<Pending> {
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

/// The Change sheet for the action at `index`: it takes the next chord,
/// shows it as keycaps that light up as the keys are held, and writes it on
/// release, or shows the conflict first. Escape cancels; Backspace alone
/// clears; a key that types is refused (see `press`). The compositor's
/// shortcuts are inhibited on Settings' own surface while the sheet shows,
/// so the chord reaches the sheet and not the overview.
fn capture(near: &gtk::Button, ui: Weak<Ui>, index: usize) {
    let Some(ui_now) = ui.upgrade() else { return };
    let action = ui_now.lines[index].action;
    let key = ui_now.lines[index].key;
    drop(ui_now);
    let sheet = Sheet::new(
        near.upcast_ref(),
        tr("Change shortcut"),
        470,
        gtk::AccessibleRole::Dialog,
    );
    let (head, under) = sheet::head(&title(key), tr(Dialog::FIRST));
    let caps = gtk::Box::builder()
        .spacing(16)
        .halign(gtk::Align::Center)
        .css_classes(["edel-caps"])
        .build();
    caps.set_height_request(136);
    caps.set_tooltip_text(Some(tr(
        "Print and F1 to F12 also work alone, and so does Super.",
    )));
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
    let now_text = match Files::here().shortcut(action.name) {
        Some(keys) => trf("Now {keys}", &[("keys", &strong(&spaced(&keys)))]),
        None => tr("Now no keys").to_string(),
    };
    let now = gtk::Label::builder()
        .label(&now_text)
        .use_markup(true)
        .halign(gtk::Align::Center)
        .css_classes(["edel-source"])
        .build();
    let cancel = sheet::button(tr("Cancel"), false);
    let none = sheet::button(tr("No keys"), false);
    let again = sheet::button(tr("Try other keys"), false);
    let use_here = sheet::button(tr("Use here"), true);
    let first_row = sheet::buttons(&[&cancel, &none]);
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
        under,
        caps,
        note,
        note_text,
        now,
        first_row,
        clash_row,
        again: again.clone(),
        use_here: use_here.clone(),
        pending: RefCell::new(None),
        clash: RefCell::new(None),
    });
    {
        let pressing = dialog.clone();
        sheet.hear(
            move |name, code, state| pressing.press(name, code, state),
            {
                let (dialog, sheet, ui) = (dialog.clone(), sheet.clone(), ui.clone());
                move |name, code, state| {
                    let Some(next) = dialog.release(name, code, state) else {
                        return;
                    };
                    let Some(ui) = ui.upgrade() else { return };
                    if !next.chord.is_empty() {
                        let files = Files::here();
                        let table = files.shortcut_table();
                        let keys = edel::shortcuts::parse(&next.chord).ok().flatten();
                        let holder = edel::shortcuts::Holder::Action(action);
                        // Part 2 (M8.113) asks about an app's keys too; until
                        // then only an action holding them is a clash.
                        if let Some(edel::shortcuts::Holder::Action(other)) =
                            keys.and_then(|keys| edel::shortcuts::clash(&table, &holder, &keys))
                        {
                            dialog.show_clash(Clash {
                                chord: next.chord.clone(),
                                other,
                            });
                            return;
                        }
                    }
                    let line = Files::here().shortcut_line(action.name, &next.chord);
                    finish(&sheet, &ui, index, &[(key.to_string(), line)]);
                }
            },
        );
    }
    {
        let sheet = sheet.clone();
        cancel.connect_clicked(move |_| sheet.close());
    }
    {
        let (sheet, ui) = (sheet.clone(), ui.clone());
        none.connect_clicked(move |_| {
            let Some(ui) = ui.upgrade() else { return };
            let line = Files::here().shortcut_line(action.name, "");
            finish(&sheet, &ui, index, &[(key.to_string(), line)]);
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
        let (sheet, ui) = (sheet.clone(), ui.clone());
        let weak = Rc::downgrade(&dialog);
        use_here.connect_clicked(move |_| {
            let clash = weak.upgrade().and_then(|d| d.clash.borrow().clone());
            let Some(clash) = clash else { return };
            let Some(ui) = ui.upgrade() else { return };
            let files = Files::here();
            let other_key = format!("shortcuts.{}", clash.other.name);
            let edits = vec![
                // The holder is cleared first, so the chord may move to it.
                (other_key, Some(String::new())),
                (
                    key.to_string(),
                    files.shortcut_line(action.name, &clash.chord),
                ),
            ];
            finish(&sheet, &ui, index, &edits);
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

/// Writes `edits` in one write and logs each line, then closes the sheet;
/// a refused write is shown under the row instead.
fn finish(sheet: &Sheet, ui: &Rc<Ui>, index: usize, edits: &[(String, Option<String>)]) {
    for (key, value) in edits {
        let name = key.trim_start_matches("shortcuts.");
        match value {
            Some(value) if value.is_empty() => {
                eprintln!("edel-settings: shortcut {name} none written");
            }
            Some(value) => eprintln!("edel-settings: shortcut {name} {value} written"),
            None => eprintln!("edel-settings: shortcut {name} taken out"),
        }
    }
    let result = Files::here().write_shortcuts(edits);
    ui.report(index, result);
    sheet.close();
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
        let line = format!(
            "use {}, cancel {}",
            widgets::place(use_here.compute_bounds(&window)),
            widgets::place(again.compute_bounds(&window)),
        );
        if use_here.height() > 0 && *last.borrow() == line {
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
    fn history_what_names_the_rebound_keys() {
        let words = history_what("Super+Shift+V");
        assert!(words.contains("Super+Shift+V"), "{words}");
        assert!(!words.contains("Super+V"), "{words}");
    }
}

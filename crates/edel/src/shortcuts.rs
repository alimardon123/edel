//! Keyboard shortcuts (roadmap M5.13, ADR-008): `[shortcuts]` in the
//! settings file maps an action to keys, such as `close_window = "Super+X"`. An
//! action the file leaves out keeps its default from [`ACTIONS`]; `""`
//! unbinds one. Checkers refuse an unknown action, two actions on one key
//! and a rescue action (close, launcher, lock) left without keys, so a
//! person can always get out of a window; readers on a machine keep what
//! they can and say what they dropped. `docs/SHORTCUTS.md` is generated
//! from [`ACTIONS`] by [`markdown`], and a test holds it to the table.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::i18n::{n_, trf};

/// A part of the Shortcuts page and of `docs/SHORTCUTS.md`, in the order
/// people see them ([`GROUPS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Windows,
    Apps,
    Workspaces,
    System,
}

impl Group {
    /// The heading people read for the group, in English before translation.
    pub fn title(self) -> &'static str {
        match self {
            Group::Windows => n_("Windows"),
            Group::Apps => n_("Apps"),
            Group::Workspaces => n_("Workspaces"),
            Group::System => n_("System"),
        }
    }
}

/// Every group, in the order the Shortcuts page shows them.
pub const GROUPS: [Group; 4] = [
    Group::Windows,
    Group::Apps,
    Group::Workspaces,
    Group::System,
];

/// One action keys can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action {
    /// Its name in `[shortcuts]`.
    pub name: &'static str,
    /// Its keys when the file says nothing.
    pub default: &'static str,
    /// Whether it must always have keys: a way out of anything on screen.
    pub rescue: bool,
    /// The group it is listed under.
    pub group: Group,
    /// What it does, for `docs/SHORTCUTS.md` and Settings.
    pub what: &'static str,
}

const fn action(
    name: &'static str,
    default: &'static str,
    rescue: bool,
    group: Group,
    what: &'static str,
) -> Action {
    Action {
        name,
        default,
        rescue,
        group,
        what,
    }
}

/// Every action, with the Classic preset's keys (the defaults until the
/// presets ship their own, M5.4). The order is the order people see, by
/// group; a name is a key of the settings file, so names never change.
pub const ACTIONS: &[Action] = &[
    action(
        "close_window",
        "Super+Q",
        true,
        Group::Windows,
        n_("Close the focused window"),
    ),
    action(
        "minimize_window",
        "Super+H",
        false,
        Group::Windows,
        n_("Minimize the focused window; the panel or Alt+Tab brings it back"),
    ),
    action(
        "toggle_maximize",
        "Super+M",
        false,
        Group::Windows,
        n_("Maximize the focused window, or give it its size back"),
    ),
    action(
        "toggle_fullscreen",
        "Super+F",
        false,
        Group::Windows,
        n_("Make the focused window fill its screen, or leave fullscreen"),
    ),
    action(
        "switch_windows",
        "Alt+Tab",
        false,
        Group::Windows,
        n_(
            "Switch windows, the most recently used first, while the modifiers are held; with Shift, back",
        ),
    ),
    action(
        "toggle_tiling",
        "Super+Y",
        false,
        Group::Windows,
        n_("Switch this workspace between floating and tiling"),
    ),
    action(
        "choose_tiling_style",
        "Super+Shift+Y",
        false,
        Group::Windows,
        n_("Open the layout button's menu of tiling styles, with the keyboard on it"),
    ),
    action(
        "focus_window_left",
        "Super+Left",
        false,
        Group::Windows,
        n_("Focus the window to the left of the focused one"),
    ),
    action(
        "focus_window_right",
        "Super+Right",
        false,
        Group::Windows,
        n_("Focus the window to the right of the focused one"),
    ),
    action(
        "focus_window_up",
        "Super+Up",
        false,
        Group::Windows,
        n_("Focus the window above the focused one"),
    ),
    action(
        "focus_window_down",
        "Super+Down",
        false,
        Group::Windows,
        n_("Focus the window below the focused one"),
    ),
    action(
        "move_window_left",
        "Super+Shift+Left",
        false,
        Group::Windows,
        n_(
            "Swap the focused window with the one to its left when tiled, or snap it left when floating",
        ),
    ),
    action(
        "move_window_right",
        "Super+Shift+Right",
        false,
        Group::Windows,
        n_(
            "Swap the focused window with the one to its right when tiled, or snap it right when floating",
        ),
    ),
    action(
        "move_window_up",
        "Super+Shift+Up",
        false,
        Group::Windows,
        n_("Swap the focused window with the one above it when tiled, or snap it up when floating"),
    ),
    action(
        "move_window_down",
        "Super+Shift+Down",
        false,
        Group::Windows,
        n_(
            "Swap the focused window with the one below it when tiled, or snap it down when floating",
        ),
    ),
    action(
        "arrange_windows_left",
        "Super+Alt+Shift+Left",
        false,
        Group::Windows,
        n_(
            "Arrange every window on the screen, the focused one taking the left half, when floating",
        ),
    ),
    action(
        "arrange_windows_right",
        "Super+Alt+Shift+Right",
        false,
        Group::Windows,
        n_(
            "Arrange every window on the screen, the focused one taking the right half, when floating",
        ),
    ),
    action(
        "arrange_windows_up",
        "Super+Alt+Shift+Up",
        false,
        Group::Windows,
        n_(
            "Arrange every window on the screen, the focused one taking the top half, when floating",
        ),
    ),
    action(
        "arrange_windows_down",
        "Super+Alt+Shift+Down",
        false,
        Group::Windows,
        n_(
            "Arrange every window on the screen, the focused one taking the bottom half, when floating",
        ),
    ),
    action(
        "cycle_column_width",
        "Super+R",
        false,
        Group::Windows,
        n_(
            "Make the focused column a third, a half or two thirds of the screen wide, in the scroll style",
        ),
    ),
    action(
        "open_launcher",
        "Super",
        true,
        Group::Apps,
        n_("Open or close the launcher, Super tapped alone"),
    ),
    action(
        "open_search",
        "Super+S",
        false,
        Group::Apps,
        n_("Open or close the search bar in the middle of the screen"),
    ),
    action(
        "open_terminal",
        "Super+T",
        false,
        Group::Apps,
        n_("Open a terminal"),
    ),
    action(
        "open_files",
        "Super+E",
        false,
        Group::Apps,
        n_("Opens the files app (default_apps.files)"),
    ),
    action(
        "open_browser",
        "Super+B",
        false,
        Group::Apps,
        n_("Opens the web browser (default_apps.browser)"),
    ),
    action(
        "open_task_manager",
        "Ctrl+Shift+Escape",
        false,
        Group::Apps,
        n_("Open the Task Manager"),
    ),
    action(
        "take_screenshot",
        "Print",
        false,
        Group::Apps,
        n_("Take a screenshot"),
    ),
    action(
        "show_workspaces",
        "Super+W",
        false,
        Group::Workspaces,
        n_(
            "Open the workspace overview, every workspace in a strip and the shown one's windows spread out, or leave it",
        ),
    ),
    action(
        "next_workspace",
        "Super+Ctrl+Right",
        false,
        Group::Workspaces,
        n_("Show the workspace after the shown one; stops at the last"),
    ),
    action(
        "previous_workspace",
        "Super+Ctrl+Left",
        false,
        Group::Workspaces,
        n_("Show the workspace before the shown one; stops at the first"),
    ),
    action(
        "move_to_next_workspace",
        "Super+Ctrl+Shift+Right",
        false,
        Group::Workspaces,
        n_("Move the focused window to the workspace after the shown one, and follow it"),
    ),
    action(
        "move_to_previous_workspace",
        "Super+Ctrl+Shift+Left",
        false,
        Group::Workspaces,
        n_("Move the focused window to the workspace before the shown one, and follow it"),
    ),
    action(
        "go_to_workspace_1",
        "Super+1",
        false,
        Group::Workspaces,
        n_("Go to workspace 1"),
    ),
    action(
        "go_to_workspace_2",
        "Super+2",
        false,
        Group::Workspaces,
        n_("Go to workspace 2"),
    ),
    action(
        "go_to_workspace_3",
        "Super+3",
        false,
        Group::Workspaces,
        n_("Go to workspace 3"),
    ),
    action(
        "go_to_workspace_4",
        "Super+4",
        false,
        Group::Workspaces,
        n_("Go to workspace 4"),
    ),
    action(
        "go_to_workspace_5",
        "Super+5",
        false,
        Group::Workspaces,
        n_("Go to workspace 5"),
    ),
    action(
        "go_to_workspace_6",
        "Super+6",
        false,
        Group::Workspaces,
        n_("Go to workspace 6"),
    ),
    action(
        "go_to_workspace_7",
        "Super+7",
        false,
        Group::Workspaces,
        n_("Go to workspace 7"),
    ),
    action(
        "go_to_workspace_8",
        "Super+8",
        false,
        Group::Workspaces,
        n_("Go to workspace 8"),
    ),
    action(
        "go_to_workspace_9",
        "Super+9",
        false,
        Group::Workspaces,
        n_("Go to workspace 9"),
    ),
    action(
        "move_to_workspace_1",
        "Super+Shift+1",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 1"),
    ),
    action(
        "move_to_workspace_2",
        "Super+Shift+2",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 2"),
    ),
    action(
        "move_to_workspace_3",
        "Super+Shift+3",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 3"),
    ),
    action(
        "move_to_workspace_4",
        "Super+Shift+4",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 4"),
    ),
    action(
        "move_to_workspace_5",
        "Super+Shift+5",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 5"),
    ),
    action(
        "move_to_workspace_6",
        "Super+Shift+6",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 6"),
    ),
    action(
        "move_to_workspace_7",
        "Super+Shift+7",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 7"),
    ),
    action(
        "move_to_workspace_8",
        "Super+Shift+8",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 8"),
    ),
    action(
        "move_to_workspace_9",
        "Super+Shift+9",
        false,
        Group::Workspaces,
        n_("Move the focused window to workspace 9"),
    ),
    action(
        "lock_screen",
        "Super+L",
        true,
        Group::System,
        n_("Lock the screen"),
    ),
    action(
        "next_keyboard_layout",
        "Super+Space",
        false,
        Group::System,
        n_("Switch to the next keyboard layout of region.keyboard"),
    ),
    action(
        "toggle_game_mode",
        "Super+G",
        false,
        Group::System,
        n_(
            "Turn game mode on or off until the next login: a fullscreen game gets variable refresh",
        ),
    ),
    action(
        "toggle_frame_rate",
        "Super+Shift+G",
        false,
        Group::System,
        n_("Show or hide the frame rate over a fullscreen game until the next login"),
    ),
    action(
        "restart_shell",
        "Super+Shift+Escape",
        true,
        Group::System,
        n_("Start the panel again after the compositor stopped it, as asked"),
    ),
    action(
        "show_tray",
        "Super+Shift+B",
        false,
        Group::System,
        n_("Open or close the tray's apps behind its arrow, with the keyboard on them"),
    ),
    action(
        "clipboard_history",
        "Super+V",
        false,
        Group::System,
        n_("Open the clipboard history: the last texts and pictures you copied"),
    ),
    action(
        UNDO_DESKTOP_EDIT,
        "Super+Z",
        false,
        Group::System,
        n_("Undo the change an editor's Done just made, while its Undo bar shows"),
    ),
];

/// The action that presses the Undo bar's Undo (the key table proposal's
/// option B, 2026-10-25), whose keys the bar shows.
pub const UNDO_DESKTOP_EDIT: &str = "undo_desktop_edit";

/// The keys `name` has from the machine's and the person's settings file
/// texts, the person's over the machine's, laid over the defaults; none
/// when it is unbound. A file that does not read counts as absent.
pub fn keys_in(name: &str, texts: [Option<&str>; 2]) -> Option<Keys> {
    let layers = crate::settings::Layers::read(texts[0], texts[1]);
    resolve(&layers.merged().shortcuts)
        .actions
        .into_iter()
        .find(|(action, _)| action.name == name)
        .and_then(|(_, keys)| keys)
}

/// `[shortcuts]` as a settings file writes it (M8.115): the apps a person's
/// own shortcuts open, and each action's keys.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Written {
    /// The apps a person's own shortcuts open, app id to keys, such as
    /// `"org.gnome.Calculator" = "Super+C"`. None when the file has no
    /// `[shortcuts.apps]` table; an empty one takes the machine's apps away.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apps: Option<BTreeMap<String, String>>,
    /// Action name to keys, such as `close_window = "Super+Q"`.
    #[serde(flatten)]
    pub actions: BTreeMap<String, String>,
}

impl From<BTreeMap<String, String>> for Written {
    /// A table of actions only, with no apps.
    fn from(actions: BTreeMap<String, String>) -> Written {
        Written {
            apps: None,
            actions,
        }
    }
}

/// What every shortcut does once the file is laid over the defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Every action with the keys it has, if any.
    pub actions: Vec<(&'static Action, Option<Keys>)>,
    /// The apps that keep keys, by id, in the order the file lists them.
    pub apps: Vec<(String, Keys)>,
    /// What was left out, and why.
    pub notes: Vec<String>,
}

/// Who holds a chord: an action, or an app whose shortcut it is (M8.115).
#[derive(Debug, Clone, PartialEq)]
pub enum Holder {
    Action(&'static Action),
    App(String),
}

/// What an app's line in `[shortcuts.apps]` must be (M8.115): a desktop
/// file id, and keys a shortcut may use: a key with a modifier, or a key
/// that types nothing. The writers refuse what this refuses, and the
/// readers leave the line out and say why.
pub fn app_entry(app: &str, text: &str) -> Result<Keys, String> {
    if app.is_empty() || app.chars().any(char::is_control) {
        return Err(trf(
            "{app} is not an app id; use the name of its desktop file without .desktop, such as \"org.gnome.Calculator\"",
            &[("app", &format!("{app:?}"))],
        ));
    }
    let app = format!("{app:?}");
    match parse(text) {
        Err(message) => Err(format!("{app}: {message}")),
        Ok(None) => Err(trf(
            "{app} has no keys; leave the app out instead",
            &[("app", &app)],
        )),
        Ok(Some(keys)) if keys.key.is_none() => Err(trf(
            "{app} has {keys}; add a key, as in Super+C",
            &[("app", &app), ("keys", &keys.to_string())],
        )),
        Ok(Some(keys)) if keys.types() => Err(trf(
            "{app} has {keys}, which is for typing; add Super, Ctrl or Alt, or use Print or F1 to F12",
            &[("app", &app), ("keys", &keys.to_string())],
        )),
        Ok(Some(keys)) => Ok(keys),
    }
}

/// The action called `name`.
pub fn find(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|a| a.name == name)
}

/// Keys a person presses together: modifiers and at most one other key.
/// Only modifiers, such as `Super`, is a tap of that modifier alone.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Keys {
    pub logo: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The other key's name as xkbcommon knows it, case aside: `Q`, `1`,
    /// `Return`, `F5`; `None` for modifiers alone.
    pub key: Option<String>,
}

/// Keys other than letters and digits that a shortcut may use.
const NAMED: &[&str] = &[
    "Return",
    "Tab",
    "Space",
    "Escape",
    "Print",
    "BackSpace",
    "Delete",
    "Insert",
    "Home",
    "End",
    "Page_Up",
    "Page_Down",
    "Up",
    "Down",
    "Left",
    "Right",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
];

/// What keys text such as `"Super+Q"` names: `Ok(None)` for `""`, no
/// keys. Modifiers are `Super`, `Ctrl`, `Alt` and `Shift`, in any order and
/// case; the other key is a letter, a digit or one of `Return`, `Tab`,
/// `Space`, `Escape`, `Print`, `BackSpace`, `Delete`, `Insert`, `Home`,
/// `End`, `Page_Up`, `Page_Down`, the arrows and `F1` to `F12`.
pub fn parse(text: &str) -> Result<Option<Keys>, String> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let mut keys = Keys {
        logo: false,
        ctrl: false,
        alt: false,
        shift: false,
        key: None,
    };
    let parts: Vec<&str> = text.split('+').map(str::trim).collect();
    for (i, part) in parts.iter().enumerate() {
        let modifier = match part.to_ascii_lowercase().as_str() {
            "super" => Some(&mut keys.logo),
            "ctrl" | "control" => Some(&mut keys.ctrl),
            "alt" => Some(&mut keys.alt),
            "shift" => Some(&mut keys.shift),
            _ => None,
        };
        match modifier {
            Some(held) if !*held => *held = true,
            Some(_) => return Err(format!("{part} is named twice in {text:?}")),
            None if i + 1 < parts.len() => {
                return Err(format!(
                    "{part:?} is not a modifier; put Super, Ctrl, Alt and Shift before the key, as in \"Super+Q\""
                ));
            }
            None => keys.key = Some(key_name(part).ok_or_else(|| {
                format!("{part:?} is not a key a shortcut can use; use a letter, a digit or a key such as Return, Tab, Print or F5")
            })?),
        }
    }
    Ok(Some(keys))
}

/// The other key's name, spelled as [`NAMED`] does, letters upper case.
fn key_name(part: &str) -> Option<String> {
    let mut chars = part.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return c
            .is_ascii_alphanumeric()
            .then(|| c.to_ascii_uppercase().to_string());
    }
    NAMED
        .iter()
        .find(|n| n.eq_ignore_ascii_case(part))
        .map(|n| (*n).to_string())
}

impl fmt::Display for Keys {
    /// `Super+Ctrl+Alt+Shift+KEY`, the one spelling writers use.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<&str> = Vec::new();
        for (held, name) in [
            (self.logo, "Super"),
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ] {
            if held {
                parts.push(name);
            }
        }
        if let Some(key) = &self.key {
            parts.push(key);
        }
        f.write_str(&parts.join("+"))
    }
}

impl Keys {
    /// Whether these keys type or move in an app, so no shortcut may take
    /// them: with none of Super, Ctrl and Alt held, every key but `Print`
    /// and the function keys, with or without Shift. A chord of modifiers
    /// alone is not a key, so it does not type.
    pub fn types(&self) -> bool {
        let Some(key) = &self.key else {
            return false;
        };
        let plain = !(self.logo || self.ctrl || self.alt);
        let function = key.starts_with('F') && key[1..].parse::<u8>().is_ok();
        plain && key != "Print" && !function
    }
}

/// Text in `[shortcuts]` in the one spelling writers use, or why it names
/// no keys.
pub fn normalize(text: &str) -> Result<String, String> {
    Ok(parse(text)?.map(|k| k.to_string()).unwrap_or_default())
}

/// Who holds a key in [`resolve`]: an action, or an app (M8.115).
enum Who {
    Action(usize),
    App(usize),
}

/// Every action and its keys once the file's `[shortcuts]` is laid over the
/// defaults, the way a reader on a machine must: what it cannot use is left
/// out and noted. Of two holders of one key the first in this order keeps
/// it: a rescue action, then an action the file set, then an app, then an
/// action's default. So an app takes an action's default keys from it, but
/// never a rescue action's, and an action the file sets keeps its keys
/// over an app. A rescue action left without keys gets its default back.
pub fn resolve(file: &Written) -> Table {
    let mut notes = Vec::new();
    let mut table: Vec<(&'static Action, Option<Keys>, bool)> = ACTIONS
        .iter()
        .map(|a| (a, parse(a.default).ok().flatten(), false))
        .collect();
    for (name, text) in &file.actions {
        let Some(row) = table.iter_mut().find(|(a, _, _)| a.name == name) else {
            notes.push(format!(
                "shortcuts.{name}: unknown action; docs/SHORTCUTS.md lists them"
            ));
            continue;
        };
        match parse(text) {
            Ok(keys) => {
                row.1 = keys;
                row.2 = true;
            }
            Err(message) => notes.push(format!("shortcuts.{name}: {message}")),
        }
    }
    for row in table
        .iter_mut()
        .filter(|(a, keys, _)| a.rescue && keys.is_none())
    {
        notes.push(format!(
            "shortcuts.{}: a way out must keep its keys, so it stays {}",
            row.0.name, row.0.default
        ));
        row.1 = parse(row.0.default).ok().flatten();
    }
    let mut apps: Vec<(String, Keys)> = Vec::new();
    for (app, text) in file.apps.iter().flatten() {
        match app_entry(app, text) {
            Ok(keys) => apps.push((app.clone(), keys)),
            Err(message) => notes.push(format!("shortcuts.apps: {message}")),
        }
    }
    // The rank: a rescue action, an action the file set, an app, then an
    // action's default; within a rank, a rescue action's file keys first.
    let mut order: Vec<(u8, bool, Who)> = Vec::new();
    for (i, (a, _, set)) in table.iter().enumerate() {
        let rank = if a.rescue {
            0
        } else if *set {
            1
        } else {
            3
        };
        order.push((rank, !set, Who::Action(i)));
    }
    order.extend((0..apps.len()).map(|i| (2, false, Who::App(i))));
    order.sort_by_key(|(rank, unset, _)| (*rank, *unset));
    // Who took each key, and whether it was an app.
    let mut taken: Vec<(Keys, bool)> = Vec::new();
    let mut app_lost = vec![false; apps.len()];
    for (_, _, who) in order {
        match who {
            Who::Action(i) => {
                let Some(keys) = table[i].1.clone() else {
                    continue;
                };
                if taken.iter().any(|(k, _)| *k == keys) {
                    notes.push(format!(
                        "shortcuts.{}: {keys} belongs to another action, so it has no keys",
                        table[i].0.name
                    ));
                    table[i].1 = None;
                } else {
                    taken.push((keys, false));
                }
            }
            Who::App(i) => {
                let keys = apps[i].1.clone();
                if let Some((_, by_app)) = taken.iter().find(|(k, _)| *k == keys) {
                    let whom = if *by_app { "app" } else { "action" };
                    notes.push(format!(
                        "shortcuts.apps.{}: {keys} belongs to another {whom}, so it has no keys",
                        apps[i].0
                    ));
                    app_lost[i] = true;
                } else {
                    taken.push((keys, true));
                }
            }
        }
    }
    let apps = apps
        .into_iter()
        .zip(app_lost)
        .filter(|(_, lost)| !lost)
        .map(|(app, _)| app)
        .collect();
    let actions = table.into_iter().map(|(a, keys, _)| (a, keys)).collect();
    Table {
        actions,
        apps,
        notes,
    }
}

/// Whoever else holds `keys` once `file` is laid over the defaults, other
/// than `holder` itself: what the Shortcuts page's capture says is "Already
/// used by", before it writes anything (M5.13b, M8.115).
pub fn clash(file: &Written, holder: &Holder, keys: &Keys) -> Option<Holder> {
    let table = resolve(file);
    table
        .actions
        .iter()
        .find(|(a, held)| Holder::Action(a) != *holder && held.as_ref() == Some(keys))
        .map(|(a, _)| Holder::Action(a))
        .or_else(|| {
            table
                .apps
                .iter()
                .find(|(app, held)| Holder::App(app.clone()) != *holder && held == keys)
                .map(|(app, _)| Holder::App(app.clone()))
        })
}

/// What a strict checker refuses in `[shortcuts]`, one line per problem:
/// unknown actions, keys it cannot read, two actions on one key, a rescue
/// action without keys, and an app on keys a way out, an action the file
/// sets or another app holds (M8.115). An app on an action's default keys
/// is no problem: the app takes them.
pub fn check(file: &Written) -> Vec<String> {
    let mut lines = Vec::new();
    let mut keys_of: Vec<(&'static Action, Option<Keys>)> = Vec::new();
    for action in ACTIONS {
        let keys = match file.actions.get(action.name) {
            Some(text) => match parse(text) {
                Ok(keys) => keys,
                Err(message) => {
                    lines.push(format!("shortcuts.{}: {message}", action.name));
                    continue;
                }
            },
            None => parse(action.default).ok().flatten(),
        };
        if action.rescue && keys.is_none() {
            lines.push(format!(
                "shortcuts.{}: a way out must keep its keys; unset it to go back to {}",
                action.name, action.default
            ));
        }
        keys_of.push((action, keys));
    }
    for name in file.actions.keys().filter(|n| find(n).is_none()) {
        lines.push(format!(
            "shortcuts.{name}: unknown action; docs/SHORTCUTS.md lists them"
        ));
    }
    for (i, (action, keys)) in keys_of.iter().enumerate() {
        let Some(keys) = keys else {
            continue;
        };
        if let Some((other, _)) = keys_of[..i].iter().find(|(_, k)| k.as_ref() == Some(keys)) {
            lines.push(format!(
                "shortcuts.{}: {keys} is already {}'s",
                action.name, other.name
            ));
        }
    }
    let mut apps: Vec<(&str, Keys)> = Vec::new();
    for (app, text) in file.apps.iter().flatten() {
        let keys = match app_entry(app, text) {
            Ok(keys) => keys,
            Err(message) => {
                lines.push(format!("shortcuts.apps: {message}"));
                continue;
            }
        };
        let held = keys_of.iter().find(|(action, k)| {
            k.as_ref() == Some(&keys) && (action.rescue || file.actions.contains_key(action.name))
        });
        if let Some((action, _)) = held {
            lines.push(format!(
                "shortcuts.apps: {keys} for {app} is already {}'s",
                action.name
            ));
        } else if let Some((other, _)) = apps.iter().find(|(_, k)| *k == keys) {
            lines.push(format!(
                "shortcuts.apps: {keys} for {app} is already {other}'s"
            ));
        }
        apps.push((app, keys));
    }
    lines
}

/// `docs/SHORTCUTS.md`, from [`ACTIONS`].
pub fn markdown() -> String {
    let mut text = String::from(
        "# Shortcuts\n\n\
         Generated from `ACTIONS` in `crates/edel/src/shortcuts.rs` (roadmap M5.13); a cargo test holds this file to it. \
         Change a shortcut with `edel settings set shortcuts.ACTION=KEYS`, such as `edel settings set shortcuts.close_window=Super+X`, \
         or in `[shortcuts]` of the settings file; `\"\"` unbinds an action, and `edel settings reset shortcuts.ACTION` brings its default back. \
         Modifiers are `Super`, `Ctrl`, `Alt` and `Shift`; the other key is a letter, a digit or one of `Return`, `Tab`, `Space`, \
         `Escape`, `Print`, `BackSpace`, `Delete`, `Insert`, `Home`, `End`, `Page_Up`, `Page_Down`, `Up`, `Down`, `Left`, `Right` \
         and `F1` to `F12`; one modifier alone, such as the launcher's `Super`, is that key tapped with nothing else. A way out (close, launcher, lock) always keeps keys, and no two actions share keys. \
         An action whose step has not landed yet leaves its keys to the app that has the keyboard.\n\n\
         An app gets a key of its own in `[shortcuts.apps]`, by its desktop file id: `\"org.gnome.Calculator\" = \"Super+C\"` opens the calculator on Super+C, \
         `edel settings set 'shortcuts.apps={ \"org.gnome.Calculator\" = \"Super+C\" }'` writes it, and one app has one shortcut. \
         The person's table replaces the machine's whole. A key a way out, an action the file sets or another app holds cannot be taken; \
         an action's default keys can, and the action then has none.\n\n",
    );
    for group in GROUPS {
        if group != GROUPS[0] {
            text.push('\n');
        }
        text.push_str(&format!(
            "## {}\n\n| Action | Keys | What it does | Way out |\n|---|---|---|---|\n",
            group.title()
        ));
        for a in ACTIONS.iter().filter(|a| a.group == group) {
            text.push_str(&format!(
                "| `{}` | `{}` | {} | {} |\n",
                a.name,
                a.default,
                a.what,
                if a.rescue { "yes" } else { "" }
            ));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(pairs: &[(&str, &str)]) -> Written {
        Written::from(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect::<BTreeMap<String, String>>(),
        )
    }

    /// The actions' keys and the notes, as [`resolve`] gives them.
    fn settled(file: &Written) -> (Vec<(&'static Action, Option<Keys>)>, Vec<String>) {
        let table = resolve(file);
        (table.actions, table.notes)
    }

    #[test]
    fn keys_parse_in_any_order_and_case_and_print_one_way() {
        assert_eq!(normalize("super+q").unwrap(), "Super+Q");
        assert_eq!(
            normalize("Shift + Alt + Ctrl + super + f5").unwrap(),
            "Super+Ctrl+Alt+Shift+F5"
        );
        assert_eq!(normalize("control+alt+t").unwrap(), "Ctrl+Alt+T");
        assert_eq!(normalize("Print").unwrap(), "Print");
        assert_eq!(normalize("page_up").unwrap(), "Page_Up");
        assert_eq!(
            normalize("Super").unwrap(),
            "Super",
            "a modifier tapped alone"
        );
        assert_eq!(normalize("").unwrap(), "", "no keys");
        assert_eq!(parse("Super+1").unwrap().unwrap().key.as_deref(), Some("1"));
    }

    #[test]
    fn keys_that_type_are_told_apart_from_shortcuts() {
        let typing = [
            "A",
            "Shift+A",
            "Shift+5",
            "Space",
            "Return",
            "Tab",
            "Left",
            "Shift+Left",
            "Delete",
        ];
        for text in typing {
            assert!(parse(text).unwrap().unwrap().types(), "{text} types");
        }
        let not_typing = [
            "Print",
            "F5",
            "Shift+F5",
            "Shift+Print",
            "Ctrl+A",
            "Super+Left",
            "Super",
        ];
        for text in not_typing {
            assert!(
                !parse(text).unwrap().unwrap().types(),
                "{text} does not type"
            );
        }
    }

    #[test]
    fn keys_that_cannot_be_read_say_why() {
        assert!(parse("Super+Q+W").unwrap_err().contains("not a modifier"));
        assert!(parse("Super+Super+Q").unwrap_err().contains("named twice"));
        assert!(parse("Super+Hyper").unwrap_err().contains("not a key"));
        assert!(parse("Super+é").unwrap_err().contains("not a key"));
    }

    #[test]
    fn every_default_reads_and_no_two_share_keys() {
        let mut seen = Vec::new();
        for a in ACTIONS {
            let keys = parse(a.default).unwrap().unwrap();
            assert_eq!(
                keys.to_string(),
                a.default,
                "{} is written the one way",
                a.name
            );
            assert!(!seen.contains(&keys), "{} shares {keys}", a.name);
            seen.push(keys);
        }
        assert!(check(&Written::default()).is_empty());
    }

    #[test]
    fn check_refuses_a_conflict_an_unbound_way_out_and_an_unknown_action() {
        let lines = check(&file(&[("open_terminal", "Super+Q")]));
        assert_eq!(
            lines,
            ["shortcuts.open_terminal: Super+Q is already close_window's"]
        );
        let lines = check(&file(&[("close_window", "")]));
        assert_eq!(
            lines,
            [
                "shortcuts.close_window: a way out must keep its keys; unset it to go back to Super+Q"
            ]
        );
        let lines = check(&file(&[("cloze", "Super+X")]));
        assert_eq!(
            lines,
            ["shortcuts.cloze: unknown action; docs/SHORTCUTS.md lists them"]
        );
        // Moving close off Super+Q frees it, and unbinding others is fine.
        assert!(
            check(&file(&[
                ("close_window", "Super+X"),
                ("open_terminal", "Super+Q"),
                ("switch_windows", "")
            ]))
            .is_empty()
        );
    }

    #[test]
    fn a_reader_keeps_a_way_out_and_gives_a_contested_key_to_it() {
        let keys = |resolved: &[(&Action, Option<Keys>)], name: &str| {
            resolved
                .iter()
                .find(|(a, _)| a.name == name)
                .and_then(|(_, k)| k.as_ref().map(Keys::to_string))
        };
        let (resolved, notes) = settled(&file(&[("close_window", "Super+X")]));
        assert_eq!(keys(&resolved, "close_window").as_deref(), Some("Super+X"));
        assert!(notes.is_empty(), "{notes:?}");
        // The terminal asks for close's keys: close keeps them.
        let (resolved, notes) = settled(&file(&[("open_terminal", "Super+Q")]));
        assert_eq!(keys(&resolved, "close_window").as_deref(), Some("Super+Q"));
        assert_eq!(keys(&resolved, "open_terminal"), None);
        assert_eq!(
            notes,
            ["shortcuts.open_terminal: Super+Q belongs to another action, so it has no keys"]
        );
        // A way out unbound gets its default back; an action the file set
        // wins a default's keys.
        let (resolved, notes) =
            settled(&file(&[("lock_screen", ""), ("switch_windows", "Super+Y")]));
        assert_eq!(keys(&resolved, "lock_screen").as_deref(), Some("Super+L"));
        assert_eq!(
            keys(&resolved, "switch_windows").as_deref(),
            Some("Super+Y")
        );
        assert_eq!(keys(&resolved, "toggle_tiling"), None);
        assert_eq!(notes.len(), 2, "{notes:?}");
        let (_, notes) = settled(&file(&[
            ("cloze", "Super+X"),
            ("toggle_tiling", "Super+Q+W"),
        ]));
        assert_eq!(notes.len(), 2, "{notes:?}");
    }

    #[test]
    fn a_chord_formats_and_parses_back_to_itself() {
        for text in [
            "Super+Q",
            "Super+Ctrl+Alt+Shift+F5",
            "Ctrl+Alt+T",
            "Super+Shift+Page_Up",
            "Shift+Print",
            "Super+1",
            "Alt+Space",
            "Super+Escape",
        ] {
            let keys = parse(text).unwrap().unwrap();
            assert_eq!(
                parse(&keys.to_string()).unwrap(),
                Some(keys.clone()),
                "{text}"
            );
            assert_eq!(keys.to_string(), text, "{text} is written the one way");
        }
    }

    #[test]
    fn a_clash_names_the_other_action_and_nothing_else() {
        let superq = parse("Super+Q").unwrap().unwrap();
        let superw = parse("Super+W").unwrap().unwrap();
        let action = |name: &str| Holder::Action(find(name).unwrap());
        let named = |holder: Option<Holder>| match holder {
            Some(Holder::Action(a)) => Some(a.name),
            _ => None,
        };
        // Close holds Super+Q, so Super+Q is no clash for close itself.
        assert_eq!(clash(&file(&[]), &action("close_window"), &superq), None);
        assert_eq!(
            named(clash(&file(&[]), &action("open_terminal"), &superq)),
            Some("close_window")
        );
        // Super+W is the overview's by default; moving it frees nothing.
        assert_eq!(
            named(clash(&file(&[]), &action("close_window"), &superw)),
            Some("show_workspaces")
        );
        // Once the overview gives its keys up, Super+W is free.
        let freed = file(&[("show_workspaces", "")]);
        assert_eq!(clash(&freed, &action("close_window"), &superw), None);
    }

    #[test]
    fn every_group_has_actions_and_the_table_is_listed_by_group() {
        for group in GROUPS {
            assert!(
                ACTIONS.iter().any(|a| a.group == group),
                "{group:?} has no action"
            );
        }
        let rank: Vec<usize> = ACTIONS
            .iter()
            .map(|a| GROUPS.iter().position(|g| *g == a.group).unwrap())
            .collect();
        assert!(
            rank.windows(2).all(|pair| pair[0] <= pair[1]),
            "ACTIONS is not sorted by group, in GROUPS order"
        );
    }

    #[test]
    fn the_shortcuts_page_is_generated_from_the_table() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/SHORTCUTS.md");
        if std::env::var_os("EDEL_WRITE_DOCS").is_some() {
            std::fs::write(path, markdown()).unwrap();
        }
        let page = std::fs::read_to_string(path).unwrap_or_default();
        assert!(
            page == markdown(),
            "docs/SHORTCUTS.md is not what ACTIONS gives; run EDEL_WRITE_DOCS=1 cargo test -p edel shortcuts"
        );
    }

    /// A file with actions and apps, as `[shortcuts]` and `[shortcuts.apps]`.
    fn with_apps(actions: &[(&str, &str)], apps: &[(&str, &str)]) -> Written {
        let mut written = file(actions);
        written.apps = Some(
            apps.iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect(),
        );
        written
    }

    fn keys_of_app(table: &Table, app: &str) -> Option<String> {
        table
            .apps
            .iter()
            .find(|(id, _)| id == app)
            .map(|(_, keys)| keys.to_string())
    }

    #[test]
    fn an_app_keeps_keys_it_can_use_and_says_why_it_cannot() {
        let table = resolve(&with_apps(&[], &[("org.gnome.Calculator", "super+c")]));
        assert_eq!(
            keys_of_app(&table, "org.gnome.Calculator").as_deref(),
            Some("Super+C")
        );
        assert!(table.notes.is_empty(), "{:?}", table.notes);
        // An id may hold spaces; it may not be empty or hold a control character.
        assert!(app_entry("org gnome", "Super+C").is_ok());
        assert!(
            app_entry("", "Super+C")
                .unwrap_err()
                .contains("not an app id")
        );
        assert!(
            app_entry("a\tb", "Super+C")
                .unwrap_err()
                .contains("not an app id")
        );
        assert!(app_entry("x", "").unwrap_err().contains("has no keys"));
        assert!(
            app_entry("x", "Super")
                .unwrap_err()
                .contains("add a key, as in Super+C")
        );
        assert!(
            app_entry("x", "A")
                .unwrap_err()
                .contains("which is for typing")
        );
        assert!(app_entry("x", "Hyper+C").is_err());
        // A reader leaves each bad line out and says so.
        let bad = resolve(&with_apps(&[], &[("x", "Super"), ("y", "A"), ("z", "")]));
        assert!(bad.apps.is_empty());
        assert_eq!(bad.notes.len(), 3, "{:?}", bad.notes);
    }

    #[test]
    fn an_app_on_a_way_out_loses_and_the_checker_says_so() {
        let written = with_apps(&[], &[("org.gnome.Calculator", "Super+Q")]);
        let table = resolve(&written);
        assert!(keys_of_app(&table, "org.gnome.Calculator").is_none());
        assert_eq!(
            table.notes,
            [
                "shortcuts.apps.org.gnome.Calculator: Super+Q belongs to another action, so it has no keys"
            ]
        );
        assert_eq!(
            check(&written),
            ["shortcuts.apps: Super+Q for org.gnome.Calculator is already close_window's"]
        );
    }

    #[test]
    fn an_app_on_keys_the_file_sets_for_an_action_loses() {
        let written = with_apps(&[("toggle_tiling", "Super+X")], &[("org.x.Y", "Super+X")]);
        let table = resolve(&written);
        assert!(keys_of_app(&table, "org.x.Y").is_none());
        assert_eq!(
            table
                .actions
                .iter()
                .find(|(a, _)| a.name == "toggle_tiling")
                .and_then(|(_, k)| k.as_ref().map(Keys::to_string))
                .as_deref(),
            Some("Super+X")
        );
        assert_eq!(
            check(&written),
            ["shortcuts.apps: Super+X for org.x.Y is already toggle_tiling's"]
        );
    }

    #[test]
    fn an_app_takes_an_actions_default_keys_and_giving_the_app_up_gives_them_back() {
        let written = with_apps(&[], &[("org.x.Y", "Super+T")]);
        let table = resolve(&written);
        assert_eq!(keys_of_app(&table, "org.x.Y").as_deref(), Some("Super+T"));
        let terminal = table
            .actions
            .iter()
            .find(|(a, _)| a.name == "open_terminal")
            .and_then(|(_, k)| k.clone());
        assert_eq!(terminal, None, "the terminal loses its default keys");
        assert!(
            check(&written).is_empty(),
            "an action's default is no problem"
        );
        let back = resolve(&file(&[]));
        let terminal = back
            .actions
            .iter()
            .find(|(a, _)| a.name == "open_terminal")
            .and_then(|(_, k)| k.as_ref().map(Keys::to_string));
        assert_eq!(terminal.as_deref(), Some("Super+T"));
        // A rescue action's default keys are never an app's.
        assert!(
            keys_of_app(
                &resolve(&with_apps(&[], &[("org.x.Y", "Super+Q")])),
                "org.x.Y"
            )
            .is_none()
        );
    }

    #[test]
    fn two_apps_on_one_key_keep_the_first_and_the_checker_names_it() {
        let written = with_apps(&[], &[("org.a.A", "Super+C"), ("org.b.B", "Super+C")]);
        let table = resolve(&written);
        assert_eq!(keys_of_app(&table, "org.a.A").as_deref(), Some("Super+C"));
        assert!(keys_of_app(&table, "org.b.B").is_none());
        assert_eq!(
            table.notes,
            ["shortcuts.apps.org.b.B: Super+C belongs to another app, so it has no keys"]
        );
        assert_eq!(
            check(&written),
            ["shortcuts.apps: Super+C for org.b.B is already org.a.A's"]
        );
    }

    #[test]
    fn a_clash_names_an_app_that_holds_the_keys() {
        let superc = parse("Super+C").unwrap().unwrap();
        let written = with_apps(&[], &[("org.gnome.Calculator", "Super+C")]);
        let terminal = Holder::Action(find("open_terminal").unwrap());
        assert_eq!(
            clash(&written, &terminal, &superc),
            Some(Holder::App("org.gnome.Calculator".into()))
        );
        let app = Holder::App("org.gnome.Calculator".into());
        assert_eq!(clash(&written, &app, &superc), None, "its own keys");
    }

    #[test]
    fn keys_in_takes_the_persons_text_over_the_machines() {
        let machine = "format = 1\n[shortcuts]\nclose_window = \"Super+X\"\n";
        let person = "format = 1\n[shortcuts]\nclose_window = \"Super+Y\"\n";
        assert_eq!(
            keys_in("close_window", [Some(machine), Some(person)]).map(|k| k.to_string()),
            Some("Super+Y".to_string())
        );
        assert_eq!(
            keys_in("close_window", [Some(machine), None]).map(|k| k.to_string()),
            Some("Super+X".to_string())
        );
    }
}

//! Keyboard shortcuts on screen (roadmap M5.13a): `[shortcuts]` from both
//! settings files, laid over the defaults by `edel::shortcuts::resolve`, the
//! one table `edel settings check` and Settings use, and turned into the
//! keysyms the keyboard reports. Only actions whose step has landed are
//! bound here; the keys of the others (screenshot, lock) reach
//! the app that has the keyboard until then. Keys match on the Latin
//! layout's keysym, whatever the layout. A modifier alone, such as the
//! launcher's `Super` (M5.3b), is a tap: pressed and let go with nothing
//! else between, which `tapped` matches on the release.

use std::collections::BTreeSet;

use smithay::input::keyboard::{ModifiersState, xkb};

use edel::shortcuts::{Keys, Written, resolve};
use edel_compositor::layout::Direction;
use edel_compositor::messages;

/// What a shortcut does in the compositor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Act {
    Close,
    Tiling,
    /// The focused window in or out of fullscreen (M5.20).
    Fullscreen,
    /// The focused window minimized, or maximized and back (M5.18a).
    Minimize,
    Maximize,
    /// The next keyboard layout (M5.21).
    NextLayout,
    /// The keyboard to the window that way (M5.16a), or the focused
    /// window swapped with it, when tiled.
    Focus(Direction),
    Swap(Direction),
    /// Every window of the focused one's screen arranged, the focused one
    /// taking that half, in a floating workspace (M8.49c).
    Arrange(Direction),
    /// The focused column's next width, in the scroll style (M5.16c).
    Widen,
    Terminal,
    /// The files app and the web browser of `[default_apps]` (M6.10).
    Files,
    Browser,
    /// The Task Manager; a second start brings its window forward (M8.109).
    TaskManager,
    /// Go to workspace N, from 0 (M5.2a).
    Workspace(usize),
    /// Move the focused window to workspace N, from 0.
    MoveTo(usize),
    /// Show the workspace after the shown one, or before it (M5.2i).
    NextWorkspace,
    PreviousWorkspace,
    /// Move the focused window to the workspace after the shown one, or
    /// before it, and show that workspace with it (M5.2i).
    MoveToNext,
    MoveToPrevious,
    /// Show or hide shell-ui's launcher (M5.3b).
    Launcher,
    /// Show or hide shell-ui's search bar (M8.110c).
    Search,
    /// Lock the screen (M5.10).
    Lock,
    /// Show or hide shell-ui's tray grid, the apps behind the tray's
    /// arrow, with the keyboard on them (M5.9h).
    Tray,
    /// Open or close shell-ui's tiling styles' menu, with the keyboard on it (M6.9).
    Styles,
    /// The next window in the switcher, held open while the keys'
    /// modifiers are (M5.3c); with Shift as well, the one before.
    Switcher,
    SwitcherBack,
    /// Show every workspace side by side, or leave that (M5.2j).
    Overview,
    /// Game mode on or off until the next login (M7.7).
    GameMode,
    /// The frame rate overlay over a game, shown or hidden (M8.27).
    FrameRate,
    /// Start shell-ui again after the compositor gave up on it (M8.56).
    RestartShell,
    /// shell-ui's clipboard history, open or closed (M7.13).
    ClipboardHistory,
    /// shell-ui's Undo bar pressed, when one shows (the key table
    /// proposal's option B).
    UndoChange,
    /// Open the app with this desktop file id, by its own keys (M8.115).
    App(String),
}

impl Act {
    /// Whether the action's keys also work on the lock screen and the login
    /// screen (`Edel::at_the_door`): only what typing a password needs.
    pub fn at_the_door(&self) -> bool {
        *self == Act::NextLayout
    }

    /// Whether the lock screen itself hears the action's keys: locked,
    /// Super+L asks it for the lock's editor (M5.10c7h). The login screen
    /// hears no shortcut's keys.
    pub fn heard_by_the_lock(&self) -> bool {
        *self == Act::Lock
    }

    /// The action called `name`, if it does anything yet.
    fn of(name: &str) -> Option<Act> {
        let number = |rest: &str| match rest.parse::<usize>() {
            Ok(n @ 1..=9) => Some(n - 1),
            _ => None,
        };
        match name {
            "close_window" => Some(Act::Close),
            "open_launcher" => Some(Act::Launcher),
            "open_search" => Some(Act::Search),
            "show_tray" => Some(Act::Tray),
            "choose_tiling_style" => Some(Act::Styles),
            "lock_screen" => Some(Act::Lock),
            "show_workspaces" => Some(Act::Overview),
            "switch_windows" => Some(Act::Switcher),
            "toggle_tiling" => Some(Act::Tiling),
            "toggle_fullscreen" => Some(Act::Fullscreen),
            "toggle_game_mode" => Some(Act::GameMode),
            "toggle_frame_rate" => Some(Act::FrameRate),
            "restart_shell" => Some(Act::RestartShell),
            "clipboard_history" => Some(Act::ClipboardHistory),
            edel::shortcuts::UNDO_DESKTOP_EDIT => Some(Act::UndoChange),
            "minimize_window" => Some(Act::Minimize),
            "toggle_maximize" => Some(Act::Maximize),
            "next_keyboard_layout" => Some(Act::NextLayout),
            "cycle_column_width" => Some(Act::Widen),
            "next_workspace" => Some(Act::NextWorkspace),
            "previous_workspace" => Some(Act::PreviousWorkspace),
            "move_to_next_workspace" => Some(Act::MoveToNext),
            "move_to_previous_workspace" => Some(Act::MoveToPrevious),
            _ if name.starts_with("focus_window_") => {
                Direction::parse(&name["focus_window_".len()..]).map(Act::Focus)
            }
            _ if name.starts_with("arrange_windows_") => {
                Direction::parse(&name["arrange_windows_".len()..]).map(Act::Arrange)
            }
            _ if name.starts_with("move_window_") => {
                Direction::parse(&name["move_window_".len()..]).map(Act::Swap)
            }
            "open_terminal" => Some(Act::Terminal),
            "open_files" => Some(Act::Files),
            "open_browser" => Some(Act::Browser),
            "open_task_manager" => Some(Act::TaskManager),
            _ => {
                if let Some(rest) = name.strip_prefix("move_to_workspace_") {
                    number(rest).map(Act::MoveTo)
                } else {
                    number(name.strip_prefix("go_to_workspace_")?).map(Act::Workspace)
                }
            }
        }
    }
}

/// An action on keys.
#[derive(Debug, Clone, PartialEq)]
pub struct Binding {
    pub act: Act,
    pub keys: Keys,
    /// The key with the modifiers; none for a modifier tapped alone.
    sym: Option<xkb::Keysym>,
}

/// The bindings `[shortcuts]` gives, the actions' and the apps' (M8.115),
/// and notes on what was left out.
pub fn bind(file: &Written) -> (Vec<Binding>, Vec<String>) {
    let table = resolve(file);
    let mut notes = table.notes;
    let mut bindings = Vec::new();
    for (action, keys) in table.actions {
        let (Some(act), Some(keys)) = (Act::of(action.name), keys) else {
            continue;
        };
        bind_one(&mut bindings, &mut notes, act, keys, action.name);
    }
    for (app, keys) in table.apps {
        let name = format!("apps.{app}");
        bind_one(&mut bindings, &mut notes, Act::App(app), keys, &name);
    }
    (bindings, notes)
}

/// Adds one shortcut to `bindings`, or a note on why it cannot be bound;
/// `name` is the key it came from, as the notes name it.
fn bind_one(
    bindings: &mut Vec<Binding>,
    notes: &mut Vec<String>,
    act: Act,
    keys: Keys,
    name: &str,
) {
    let Some(key) = &keys.key else {
        // A modifier tapped alone: one modifier, as two cannot be let go of
        // at once.
        let held = [keys.logo, keys.ctrl, keys.alt, keys.shift];
        if held.iter().filter(|h| **h).count() == 1 {
            bindings.push(Binding {
                act,
                keys,
                sym: None,
            });
        } else {
            notes.push(messages::modifier_alone(name));
        }
        return;
    };
    let sym = xkb::keysym_from_name(key, xkb::KEYSYM_CASE_INSENSITIVE);
    if sym.raw() == xkb::keysyms::KEY_NoSymbol {
        notes.push(messages::no_such_key(name, key));
        return;
    }
    bindings.push(Binding {
        act,
        keys,
        sym: Some(sym),
    });
}

/// The action the pressed key `latin` (its Latin layout's keysym) does
/// with `modifiers` held, if any.
pub fn find(
    bindings: &[Binding],
    modifiers: &ModifiersState,
    latin: Option<xkb::Keysym>,
) -> Option<Act> {
    let latin = latin?;
    find_exact(bindings, modifiers, latin).or_else(|| {
        // The switcher's keys with Shift as well go back.
        let without = ModifiersState {
            shift: false,
            ..*modifiers
        };
        (modifiers.shift && find_exact(bindings, &without, latin) == Some(Act::Switcher))
            .then_some(Act::SwitcherBack)
    })
}

fn find_exact(bindings: &[Binding], modifiers: &ModifiersState, latin: xkb::Keysym) -> Option<Act> {
    bindings
        .iter()
        .find(|b| {
            b.sym == Some(latin)
                && b.keys.logo == modifiers.logo
                && b.keys.ctrl == modifiers.ctrl
                && b.keys.alt == modifiers.alt
                && b.keys.shift == modifiers.shift
        })
        .map(|b| b.act.clone())
}

/// Whether the switcher's modifiers are still held: it stays open until
/// they are all let go. Keys without modifiers hold it for one press.
pub fn holds_switcher(bindings: &[Binding], modifiers: &ModifiersState) -> bool {
    bindings
        .iter()
        .find(|b| b.act == Act::Switcher)
        .is_some_and(|b| {
            (b.keys.logo && modifiers.logo)
                || (b.keys.ctrl && modifiers.ctrl)
                || (b.keys.alt && modifiers.alt)
                || (b.keys.shift && modifiers.shift)
        })
}

/// The name shell-ui hears for a volume, mute, brightness or power key
/// (`edel-shell-v1`'s `media_key`, M5.9c, M7.8 for the power key), none for
/// any other key. These keys mean one thing on every keyboard, so they are
/// no shortcuts to rebind.
pub fn media_key(sym: u32) -> Option<&'static str> {
    use xkb::keysyms as k;
    Some(match sym {
        k::KEY_XF86AudioRaiseVolume => "volume_up",
        k::KEY_XF86AudioLowerVolume => "volume_down",
        k::KEY_XF86AudioMute => "mute",
        k::KEY_XF86MonBrightnessUp => "brightness_up",
        k::KEY_XF86MonBrightnessDown => "brightness_down",
        k::KEY_XF86PowerOff => "power",
        _ => return None,
    })
}

/// Whether `sym` is a modifier that can be tapped alone.
pub fn is_tap_key(sym: xkb::Keysym) -> bool {
    use xkb::keysyms as k;
    matches!(
        sym.raw(),
        k::KEY_Super_L
            | k::KEY_Super_R
            | k::KEY_Control_L
            | k::KEY_Control_R
            | k::KEY_Alt_L
            | k::KEY_Alt_R
            | k::KEY_Shift_L
            | k::KEY_Shift_R
    )
}

/// The action the modifier `sym`, tapped alone, does, if any.
pub fn tapped(bindings: &[Binding], sym: xkb::Keysym) -> Option<Act> {
    use xkb::keysyms as k;
    let alone = |logo, ctrl, alt, shift| Keys {
        logo,
        ctrl,
        alt,
        shift,
        key: None,
    };
    let keys = match sym.raw() {
        k::KEY_Super_L | k::KEY_Super_R => alone(true, false, false, false),
        k::KEY_Control_L | k::KEY_Control_R => alone(false, true, false, false),
        k::KEY_Alt_L | k::KEY_Alt_R => alone(false, false, true, false),
        k::KEY_Shift_L | k::KEY_Shift_R => alone(false, false, false, true),
        _ => return None,
    };
    bindings
        .iter()
        .find(|b| b.sym.is_none() && b.keys == keys)
        .map(|b| b.act.clone())
}

/// What changed from `old` to `new`, one line per action and per app, for
/// the log.
pub fn changes(old: &[Binding], new: &[Binding]) -> Vec<String> {
    let keys_of = |list: &[Binding], act: &Act| {
        list.iter()
            .find(|b| b.act == *act)
            .map(|b| b.keys.to_string())
    };
    let mut lines: Vec<String> = edel::shortcuts::ACTIONS
        .iter()
        .filter_map(|action| {
            let act = Act::of(action.name)?;
            let (before, after) = (keys_of(old, &act), keys_of(new, &act));
            (before != after).then(|| match after {
                Some(keys) => format!("shortcut {} is {keys}", action.name),
                None => format!("shortcut {} has no keys", action.name),
            })
        })
        .collect();
    // Every app that had keys or has them now (M8.115).
    let apps: BTreeSet<&str> = old
        .iter()
        .chain(new)
        .filter_map(|b| match &b.act {
            Act::App(id) => Some(id.as_str()),
            _ => None,
        })
        .collect();
    for id in apps {
        let act = Act::App(id.to_string());
        let (before, after) = (keys_of(old, &act), keys_of(new, &act));
        if before != after {
            lines.push(match after {
                Some(keys) => format!("shortcut for app {id} is {keys}"),
                None => format!("shortcut for app {id} has no keys"),
            });
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn the_volume_and_brightness_keys_have_names_and_other_keys_none() {
        use xkb::keysyms as k;
        assert_eq!(media_key(k::KEY_XF86AudioRaiseVolume), Some("volume_up"));
        assert_eq!(media_key(k::KEY_XF86AudioLowerVolume), Some("volume_down"));
        assert_eq!(media_key(k::KEY_XF86AudioMute), Some("mute"));
        assert_eq!(media_key(k::KEY_XF86MonBrightnessUp), Some("brightness_up"));
        assert_eq!(
            media_key(k::KEY_XF86MonBrightnessDown),
            Some("brightness_down")
        );
        assert_eq!(media_key(k::KEY_XF86PowerOff), Some("power"));
        assert_eq!(media_key(k::KEY_a), None);
    }

    fn held(logo: bool, ctrl: bool, alt: bool, shift: bool) -> ModifiersState {
        ModifiersState {
            logo,
            ctrl,
            alt,
            shift,
            ..Default::default()
        }
    }

    fn sym(name: &str) -> Option<xkb::Keysym> {
        Some(xkb::keysym_from_name(name, 0))
    }

    /// The login and lock screens take no other action than the next
    /// keyboard layout, whatever action is added later.
    #[test]
    fn only_the_next_layout_acts_where_a_password_is_asked() {
        let file = Written {
            apps: Some(BTreeMap::from([(
                "org.gnome.Calculator".to_string(),
                "Super+C".to_string(),
            )])),
            ..Default::default()
        };
        let (bindings, _) = bind(&file);
        assert!(bindings.len() > 20, "{}", bindings.len());
        let acts: Vec<Act> = bindings.iter().map(|b| b.act.clone()).collect();
        assert!(acts.contains(&Act::App("org.gnome.Calculator".into())));
        // An app's shortcut is no shortcut at the door, nor under the lock.
        let there: Vec<&Act> = acts.iter().filter(|act| act.at_the_door()).collect();
        assert_eq!(there, [&Act::NextLayout]);
        let heard: Vec<&Act> = acts.iter().filter(|act| act.heard_by_the_lock()).collect();
        assert_eq!(heard, [&Act::Lock]);
    }

    #[test]
    fn the_defaults_close_tile_and_open_a_terminal() {
        let (bindings, notes) = bind(&Written::default());
        assert!(notes.is_empty(), "{notes:?}");
        let super_ = held(true, false, false, false);
        assert_eq!(find(&bindings, &super_, sym("q")), Some(Act::Close));
        assert_eq!(find(&bindings, &super_, sym("y")), Some(Act::Tiling));
        assert_eq!(find(&bindings, &super_, sym("f")), Some(Act::Fullscreen));
        assert_eq!(find(&bindings, &super_, sym("h")), Some(Act::Minimize));
        assert_eq!(find(&bindings, &super_, sym("m")), Some(Act::Maximize));
        assert_eq!(
            find(&bindings, &super_, sym("space")),
            Some(Act::NextLayout)
        );
        assert_eq!(find(&bindings, &super_, sym("t")), Some(Act::Terminal));
        // The files app and the browser (M6.10), and the tray's key moved to
        // Super+Shift+B, which Super+B no longer is.
        assert_eq!(find(&bindings, &super_, sym("e")), Some(Act::Files));
        assert_eq!(find(&bindings, &super_, sym("b")), Some(Act::Browser));
        // The Task Manager (M8.109), Ctrl+Shift+Escape.
        let ctrl_shift = held(false, true, false, true);
        assert_eq!(
            find(&bindings, &ctrl_shift, sym("Escape")),
            Some(Act::TaskManager)
        );
        let super_shift = held(true, false, false, true);
        assert_eq!(find(&bindings, &super_shift, sym("b")), Some(Act::Tray));
        // The tiling styles' menu, with the keyboard on it (M6.9).
        assert_eq!(find(&bindings, &super_shift, sym("y")), Some(Act::Styles));
        // Ctrl+Alt+T is no default any more; it is free for anyone to bind.
        let ctrl_alt = held(false, true, true, false);
        assert_eq!(find(&bindings, &ctrl_alt, sym("t")), None);
        // Other modifiers, or none, leave the key to the app.
        assert_eq!(
            find(&bindings, &held(true, false, false, true), sym("q")),
            None
        );
        assert_eq!(
            find(&bindings, &held(false, false, false, false), sym("q")),
            None
        );
        // Super+N goes to workspace N, Super+Shift+N takes the window.
        assert_eq!(find(&bindings, &super_, sym("1")), Some(Act::Workspace(0)));
        assert_eq!(find(&bindings, &super_, sym("9")), Some(Act::Workspace(8)));
        let super_shift = held(true, false, false, true);
        assert_eq!(
            find(&bindings, &super_shift, sym("2")),
            Some(Act::MoveTo(1))
        );
        // Alt+Tab steps the switcher, with Shift back; Alt alone holds it.
        let alt = held(false, false, true, false);
        assert_eq!(find(&bindings, &alt, sym("Tab")), Some(Act::Switcher));
        assert_eq!(
            find(&bindings, &held(false, false, true, true), sym("Tab")),
            Some(Act::SwitcherBack)
        );
        assert_eq!(
            find(&bindings, &held(false, true, true, false), sym("Tab")),
            None
        );
        assert!(holds_switcher(&bindings, &alt));
        assert!(!holds_switcher(&bindings, &held(false, false, false, true)));
    }

    #[test]
    fn super_tapped_alone_opens_the_launcher() {
        let (bindings, _) = bind(&Written::default());
        let tap = |name: &str| tapped(&bindings, xkb::keysym_from_name(name, 0));
        assert_eq!(tap("Super_L"), Some(Act::Launcher));
        assert_eq!(tap("Super_R"), Some(Act::Launcher));
        assert_eq!(tap("Alt_L"), None);
        assert_eq!(tap("q"), None);
        assert!(is_tap_key(xkb::keysym_from_name("Super_L", 0)));
        assert!(!is_tap_key(xkb::keysym_from_name("a", 0)));
        // Moved to Super+A, it is a key like any other; two modifiers
        // alone cannot be tapped.
        let file = Written::from(BTreeMap::from([(
            "open_launcher".to_string(),
            "Super+A".to_string(),
        )]));
        let (moved, notes) = bind(&file);
        assert!(notes.is_empty(), "{notes:?}");
        let super_ = held(true, false, false, false);
        assert_eq!(find(&moved, &super_, sym("a")), Some(Act::Launcher));
        assert_eq!(tapped(&moved, xkb::keysym_from_name("Super_L", 0)), None);
        let file = Written::from(BTreeMap::from([(
            "open_launcher".to_string(),
            "Ctrl+Alt".to_string(),
        )]));
        let (_, notes) = bind(&file);
        assert!(
            notes.iter().any(|n| n.contains("only one modifier")),
            "{notes:?}"
        );
    }

    #[test]
    fn an_app_binds_its_keys_finds_them_and_the_log_says_so() {
        let super_ = held(true, false, false, false);
        let app = |keys: &str| Written {
            apps: Some(BTreeMap::from([(
                "org.gnome.Calculator".to_string(),
                keys.to_string(),
            )])),
            ..Default::default()
        };
        let (old, _) = bind(&Written::default());
        let (bound, notes) = bind(&app("Super+C"));
        assert!(notes.is_empty(), "{notes:?}");
        let calc = Act::App("org.gnome.Calculator".into());
        assert_eq!(find(&bound, &super_, sym("c")), Some(calc));
        assert_eq!(
            changes(&old, &bound),
            ["shortcut for app org.gnome.Calculator is Super+C"]
        );
        // Given up for keys a way out holds, the app has none and the log says so.
        let (unbound, _) = bind(&app("Super+Q"));
        assert_eq!(find(&unbound, &super_, sym("c")), None);
        assert_eq!(
            changes(&bound, &unbound),
            ["shortcut for app org.gnome.Calculator has no keys"]
        );
    }

    #[test]
    fn a_rebound_close_moves_and_the_log_says_so() {
        let (old, _) = bind(&Written::default());
        let file = Written::from(BTreeMap::from([(
            "close_window".to_string(),
            "Super+X".to_string(),
        )]));
        let (new, notes) = bind(&file);
        assert!(notes.is_empty(), "{notes:?}");
        let super_ = held(true, false, false, false);
        assert_eq!(find(&new, &super_, sym("x")), Some(Act::Close));
        assert_eq!(
            find(&new, &super_, sym("q")),
            None,
            "Super+Q no longer closes"
        );
        assert_eq!(changes(&old, &new), ["shortcut close_window is Super+X"]);
        assert!(changes(&new, &new).is_empty());
        let unbound = Written::from(BTreeMap::from([(
            "open_terminal".to_string(),
            String::new(),
        )]));
        assert_eq!(
            changes(&old, &bind(&unbound).0),
            ["shortcut open_terminal has no keys"]
        );
    }
}

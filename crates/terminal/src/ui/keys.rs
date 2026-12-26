//! What a person can do in the window, and the key for each. The menu, the
//! right click and the keyboard all come here. The engine lets these keys
//! pass by the list in `session.rs`; a test holds the two together.

use cpui::{Key, KeyCode, Shortcut, Ui};

use crate::panes::{Side, Way};

/// One thing to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    NewTab,
    NewWindow,
    /// The pane, and with its last pane the tab.
    Close,
    Split(Way),
    /// To the tab beside this one.
    Beside(bool),
    /// To the tab with this place, from 0.
    Tab(usize),
    /// To the pane on this side.
    Pane(Side),
    Find,
    Settings,
    /// The font of every app that shows code, in the Settings app.
    Font,
    Copy,
    Paste,
    SelectAll,
    /// What the newest command that ended printed.
    CopyOutput,
    /// To the command after or before.
    Command(bool),
    OpenFolder,
    /// The text this much larger; 0 is back to the desktop's.
    TextSize(i32),
    /// The background this much more solid, in percent.
    Opacity(i32),
    Colours(String),
    /// The folder and branch at the bottom, shown or not.
    StatusLine(bool),
}

/// The key the menu shows for something to do.
pub fn key(what: &Do) -> Option<Shortcut> {
    let both = |key: KeyCode| Shortcut::new(key).ctrl().shift();
    Some(match what {
        Do::NewTab => both('t'.into()),
        Do::NewWindow => both('n'.into()),
        Do::Close => both('w'.into()),
        Do::Split(Way::Right) => both('d'.into()),
        Do::Split(Way::Down) => both('e'.into()),
        Do::Find => both('f'.into()),
        Do::Settings => Shortcut::new(',').ctrl(),
        Do::Copy => both('c'.into()),
        Do::Paste => both('v'.into()),
        Do::SelectAll => both('a'.into()),
        Do::Command(false) => both(Key::Up.into()),
        Do::Command(true) => both(Key::Down.into()),
        _ => return None,
    })
}

/// What the keys pressed now ask of the window. Those the engine answers
/// itself (copying, pasting, going from command to command) are not here.
pub fn pressed(ui: &Ui<'_>) -> Option<Do> {
    // As they came in: the terminal claims the arrows and pages with every
    // modifier, and lets those of its list pass all the same.
    let on = |shortcut: Shortcut| ui.input().shortcuts.contains(&shortcut);
    let named = [
        Do::NewTab,
        Do::NewWindow,
        Do::Close,
        Do::Split(Way::Right),
        Do::Split(Way::Down),
        Do::Find,
        Do::Settings,
    ];
    if let Some(what) = named.into_iter().find(|what| key(what).is_some_and(on)) {
        return Some(what);
    }
    let ctrl = |key: KeyCode| Shortcut::new(key).ctrl();
    let sides = [
        (Key::Left, Side::Left),
        (Key::Right, Side::Right),
        (Key::Up, Side::Up),
        (Key::Down, Side::Down),
    ];
    if let Some((_, side)) =
        (sides.into_iter()).find(|(key, _)| on(Shortcut::new(KeyCode::from(*key)).alt().shift()))
    {
        return Some(Do::Pane(side));
    }
    if let Some(place) = (0..9).find(|n| on(Shortcut::new((b'1' + n) as char).alt())) {
        return Some(Do::Tab(usize::from(place)));
    }
    if on(ctrl(Key::Tab.into())) || on(ctrl(Key::PageDown.into())) {
        return Some(Do::Beside(true));
    }
    if on(ctrl(Key::Tab.into()).shift()) || on(ctrl(Key::PageUp.into())) {
        return Some(Do::Beside(false));
    }
    let larger = [ctrl('+'.into()), ctrl('+'.into()).shift(), ctrl('='.into())];
    if larger.into_iter().any(on) {
        return Some(Do::TextSize(1));
    }
    if on(ctrl('-'.into())) {
        return Some(Do::TextSize(-1));
    }
    on(ctrl('0'.into())).then_some(Do::TextSize(0))
}

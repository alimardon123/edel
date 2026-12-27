//! What a person can do in the window, and the key for each, the same keys
//! as in Files today.

use cpui::{Key, KeyCode, Shortcut, Ui};

use crate::folder::By;

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    NewTab,
    NewWindow,
    CloseTab,
    Beside(bool),
    Back,
    Forward,
    Up,
    /// The path as text, to type one.
    Path,
    Find,
    SideList,
    Preview,
    Hidden,
    Grid,
    List,
    Sort(By),
    /// The icons this much bigger; 0 is back to the first size.
    Zoom(i32),
    /// Every folder as this one, or this one as every other.
    ViewForAll,
    UsualView,
    SelectAll,
    Open,
    OpenInTab,
    OpenWith,
    /// Of what is chosen, or of the folder itself.
    Details,
    CopyPath,
    NewFolder,
    NewFile,
    Cut,
    Copy,
    Paste,
    Rename,
    /// Into a zip file, and out of an archive.
    Pack,
    Unpack,
    ToTrash,
    /// For good, after a question.
    Delete,
    PutBack,
    EmptyTrash,
    Undo,
    Terminal,
    Again,
}

pub fn key(what: &Do) -> Option<Shortcut> {
    let ctrl = |key: KeyCode| Shortcut::new(key).ctrl();
    let alt = |key: Key| Shortcut::new(KeyCode::from(key)).alt();
    let plain = |key: Key| Shortcut::new(KeyCode::from(key));
    Some(match what {
        Do::NewTab => ctrl('t'.into()),
        Do::NewWindow => ctrl('n'.into()),
        Do::CloseTab => ctrl('w'.into()),
        Do::Beside(true) => ctrl(Key::Tab.into()),
        Do::Beside(false) => ctrl(Key::Tab.into()).shift(),
        Do::Back => alt(Key::Left),
        Do::Forward => alt(Key::Right),
        Do::Up => alt(Key::Up),
        Do::Path => ctrl('l'.into()),
        Do::Find => ctrl('f'.into()),
        Do::SideList => plain(Key::F9),
        Do::Preview => plain(Key::F7),
        Do::Hidden => ctrl('h'.into()),
        Do::Grid => ctrl('1'.into()),
        Do::List => ctrl('2'.into()),
        Do::Zoom(1) => ctrl('+'.into()),
        Do::Zoom(-1) => ctrl('-'.into()),
        Do::Zoom(0) => ctrl('0'.into()),
        Do::SelectAll => ctrl('a'.into()),
        Do::Open => ctrl('o'.into()),
        Do::OpenInTab => ctrl('t'.into()).shift(),
        Do::Details => alt(Key::Enter),
        Do::CopyPath => ctrl('c'.into()).shift(),
        Do::NewFolder => ctrl('n'.into()).shift(),
        Do::Cut => ctrl('x'.into()),
        Do::Copy => ctrl('c'.into()),
        Do::Paste => ctrl('v'.into()),
        Do::Rename => plain(Key::F2),
        Do::ToTrash => plain(Key::Delete),
        Do::Delete => plain(Key::Delete).shift(),
        Do::Undo => ctrl('z'.into()),
        Do::Again => plain(Key::F5),
        _ => return None,
    })
}

pub fn pressed(ui: &Ui<'_>) -> Option<Do> {
    let on = |shortcut: Shortcut| ui.input().shortcuts.contains(&shortcut);
    let all = [
        Do::NewTab,
        Do::NewWindow,
        Do::CloseTab,
        Do::Beside(true),
        Do::Beside(false),
        Do::Back,
        Do::Forward,
        Do::Up,
        Do::Path,
        Do::Find,
        Do::SideList,
        Do::Preview,
        Do::Hidden,
        Do::Grid,
        Do::List,
        Do::Zoom(1),
        Do::Zoom(-1),
        Do::Zoom(0),
        Do::Open,
        Do::OpenInTab,
        Do::Details,
        Do::CopyPath,
        Do::Again,
    ];
    if let Some(what) = all.into_iter().find(|what| key(what).is_some_and(on)) {
        return Some(what);
    }
    if on(Shortcut::new('=').ctrl()) || on(Shortcut::new('+').ctrl().shift()) {
        return Some(Do::Zoom(1));
    }
    if ui.input().back {
        return Some(Do::Back);
    }
    ui.input().forward.then_some(Do::Forward)
}

/// What changes files or uses letters a field needs too, so only while no
/// field has the keyboard.
pub fn pressed_on_files(ui: &Ui<'_>) -> Option<Do> {
    let on = |shortcut: Shortcut| ui.input().shortcuts.contains(&shortcut);
    let all = [
        Do::NewFolder,
        Do::Rename,
        Do::Delete,
        Do::ToTrash,
        Do::Cut,
        Do::Copy,
        Do::Paste,
        Do::Undo,
        Do::SelectAll,
    ];
    let found = all.into_iter().find(|what| key(what).is_some_and(on));
    // The toolkit hands the editing keys on by what they mean.
    found.or_else(|| {
        let keys = &ui.input().keys;
        let means = [
            (Key::SelectAll, Do::SelectAll),
            (Key::Copy, Do::Copy),
            (Key::Undo, Do::Undo),
        ];
        means
            .into_iter()
            .find(|(key, _)| keys.contains(key))
            .map(|(_, what)| what)
    })
}

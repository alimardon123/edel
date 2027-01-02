//! What a person can do in the window, and the key for each, the same keys
//! as in Files today.

use cpui::{Key, KeyCode, Shortcut, Ui};

use crate::folder::By;
use crate::front::Part;
use crate::tags::Tag;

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
    /// Files that are there twice.
    Twice,
    SideList,
    Preview,
    Hidden,
    /// A part of the home page shown or hidden.
    Front(Part),
    Grid,
    List,
    Compact,
    Columns,
    Sort(By),
    /// The icons this much bigger; 0 is back to the first size.
    Zoom(i32),
    /// Whether a folder says how much is in it.
    Weigh,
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
    /// The chosen pictures, right or left.
    Turn(bool),
    /// Copies of them, no longer than this many pixels.
    Shrink(u32),
    /// The chosen PDF files into one.
    Join,
    /// What another app offers, by its place in the list.
    Act(usize),
    ToTrash,
    /// For good, after a question.
    Delete,
    PutBack,
    EmptyTrash,
    Undo,
    Redo,
    /// Into the side list, or out of it.
    Pin,
    /// A link to it in the Desktop folder, or that link away.
    Desktop,
    /// This tag on what is chosen, or off where all of it has it.
    Tag(Tag),
    /// What a search found, in the folder it is in.
    ShowThere,
    Terminal,
    /// Two folders side by side, or one again.
    Halves,
    /// The keyboard to the other of the two.
    OtherHalf,
    /// To a folder on another computer.
    Connect,
    Cloud,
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
        Do::Halves => plain(Key::F3),
        Do::OtherHalf => plain(Key::F6),
        Do::Hidden => ctrl('h'.into()),
        Do::Grid => ctrl('1'.into()),
        Do::List => ctrl('2'.into()),
        Do::Compact => ctrl('3'.into()),
        Do::Columns => ctrl('4'.into()),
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
        Do::Redo => ctrl('z'.into()).shift(),
        Do::Again => plain(Key::F5),
        _ => return None,
    })
}

/// What the keys ask for, in the order they were pressed: a slow frame may
/// hold several. What changes files or uses letters a field needs too counts
/// only with `on_files`, while no field has the keyboard.
pub fn pressed(ui: &Ui<'_>, on_files: bool) -> Vec<Do> {
    let input = ui.input();
    let mut out = meant(&input.shortcuts, on_files);
    if out.is_empty() && on_files {
        // The toolkit may hand the editing keys on only by what they mean.
        out.extend(input.keys.iter().filter_map(|key| match key {
            Key::SelectAll => Some(Do::SelectAll),
            Key::Copy => Some(Do::Copy),
            Key::Undo => Some(Do::Undo),
            Key::Redo => Some(Do::Redo),
            _ => None,
        }));
    }
    if input.back {
        out.push(Do::Back);
    }
    if input.forward {
        out.push(Do::Forward);
    }
    out
}

fn meant(pressed: &[Shortcut], on_files: bool) -> Vec<Do> {
    let window = [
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
        Do::Compact,
        Do::Columns,
        Do::Halves,
        Do::OtherHalf,
        Do::Zoom(1),
        Do::Zoom(-1),
        Do::Zoom(0),
        Do::Open,
        Do::OpenInTab,
        Do::Details,
        Do::CopyPath,
        Do::Again,
    ];
    let files = [
        Do::NewFolder,
        Do::Rename,
        Do::Delete,
        Do::ToTrash,
        Do::Cut,
        Do::Copy,
        Do::Paste,
        Do::Undo,
        Do::Redo,
        Do::SelectAll,
    ];
    let bigger = [Shortcut::new('=').ctrl(), Shortcut::new('+').ctrl().shift()];
    let means = |pressed: &Shortcut| {
        if bigger.contains(pressed) {
            return Some(Do::Zoom(1));
        }
        if on_files && *pressed == Shortcut::new('y').ctrl() {
            return Some(Do::Redo);
        }
        let files = files.iter().filter(|_| on_files);
        let mut all = window.iter().chain(files);
        all.find(|what| key(what).as_ref() == Some(pressed))
            .cloned()
    };
    pressed.iter().filter_map(means).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_shortcuts_in_one_slow_frame_both_count() {
        let ctrl = |key: char| Shortcut::new(key).ctrl();
        let pressed = [ctrl('a'), ctrl('c'), ctrl('=')];
        assert_eq!(
            meant(&pressed, true),
            [Do::SelectAll, Do::Copy, Do::Zoom(1)]
        );
        assert_eq!(meant(&pressed, false), [Do::Zoom(1)]);
    }
}

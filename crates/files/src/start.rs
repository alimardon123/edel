//! What the app is started with: folders, files and addresses, from a
//! person's Terminal, another app or the desktop.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use crate::places;
use crate::servers::Address;

#[derive(Debug, Clone, PartialEq)]
pub enum First {
    Folder(PathBuf),
    /// The files opened last.
    /// The page to start from.
    Home,
    Recent,
    /// A folder with some of its files chosen.
    Shown(PathBuf, Vec<OsString>),
    /// An archive, to be opened as what is in it.
    Archive(PathBuf),
    /// The details of these.
    Details(Vec<PathBuf>),
    Server(Address),
}

/// What to do with the files named.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum How {
    Open,
    /// Only the folders; nothing is unpacked.
    Folders,
    /// Only choose them in their folder, whatever they are. For other apps,
    /// which may be asked by a web page.
    Show,
    Details,
}

/// What `word` names: a path, or an address on this computer.
pub fn path(word: &OsStr) -> Option<PathBuf> {
    match word.to_str() {
        Some(word) if word.starts_with("file:") => places::from_address(word),
        Some(word) if word.starts_with("trash:") => Some(places::trash()),
        Some(word) if word.contains("://") => None,
        _ => Some(std::path::absolute(word).unwrap_or_else(|_| word.into())),
    }
}

pub fn read(how: How, words: &[OsString]) -> Vec<First> {
    let mut out: Vec<First> = Vec::new();
    if how == How::Details {
        let all: Vec<_> = words.iter().filter_map(|word| path(word)).collect();
        return if all.is_empty() {
            out
        } else {
            vec![First::Details(all)]
        };
    }
    for word in words {
        let Some(path) = path(word) else {
            let word = word.to_string_lossy();
            match Address::read(&word) {
                Some(address) if how == How::Open => out.push(First::Server(address)),
                _ if word.starts_with("recent:") => out.push(First::Recent),
                _ => eprintln!("edel-files: nothing can be shown for {word}"),
            }
            continue;
        };
        let (Some(over), Some(name)) = (path.parent(), path.file_name()) else {
            out.push(First::Folder(path));
            continue;
        };
        let file = std::fs::symlink_metadata(&path).is_ok() && !path.is_dir();
        if how != How::Show && !file {
            // One that is not there says so in the window.
            out.push(First::Folder(path));
        } else if how == How::Open && crate::pack::unpacks(name) {
            out.push(First::Archive(path));
        } else {
            choose(&mut out, over, name);
        }
    }
    out
}

/// Files of one folder are chosen in one tab.
fn choose(out: &mut Vec<First>, over: &Path, name: &OsStr) {
    for one in out.iter_mut() {
        if let First::Shown(at, names) = one
            && at == over
        {
            return names.push(name.to_owned());
        }
    }
    out.push(First::Shown(over.to_owned(), vec![name.to_owned()]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_other_apps_hand_over_is_understood() {
        let at = std::env::temp_dir().join(format!("edel-files-start-{}", std::process::id()));
        std::fs::create_dir_all(at.join("My photos")).unwrap();
        for name in ["a b.txt", "c.txt", "d.zip"] {
            std::fs::write(at.join(name), "").unwrap();
        }
        let of = |name: &str| OsString::from(format!("file://{}/{name}", at.display()));
        let all = [
            of("a%20b.txt"),
            of("c.txt"),
            of("d.zip"),
            of("My%20photos"),
            "sftp://ann@box/srv".into(),
            "trash:///".into(),
            "http://example.org/x".into(),
        ];
        let photos = at.join("My photos");
        assert_eq!(
            read(How::Open, &all),
            [
                First::Shown(at.clone(), vec!["a b.txt".into(), "c.txt".into()]),
                First::Archive(at.join("d.zip")),
                First::Folder(photos.clone()),
                First::Server(Address::read("sftp://ann@box/srv").unwrap()),
                First::Folder(places::trash()),
            ]
        );
        // Another app neither unpacks nor connects anything.
        assert_eq!(
            read(How::Show, &all[2..5]),
            [First::Shown(
                at.clone(),
                vec!["d.zip".into(), "My photos".into()]
            )]
        );
        assert_eq!(
            read(How::Details, &all[3..4]),
            [First::Details(vec![photos])]
        );
        std::fs::remove_dir_all(&at).unwrap();
    }
}

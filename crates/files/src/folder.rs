//! A folder read on a thread of its own, twice: first the names alone, so a
//! huge folder shows at once, then each file's size and date. Also the order
//! files are shown in.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::kinds::Kind;
use crate::tags::Tags;

/// One thing in a folder. A search's find is named by its path from the
/// folder searched, and a recent file by its whole path.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
    /// None until the second reading, or where it could not be read.
    pub facts: Option<Facts>,
    /// The number of its set, where files that are there twice were looked
    /// for; 0 is none.
    pub set: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Facts {
    pub size: u64,
    /// Seconds since 1970.
    pub changed: i64,
    pub tags: Tags,
}

impl Entry {
    pub fn of(name: OsString, folder: bool) -> Entry {
        let kind = if folder {
            Kind::Folder
        } else {
            Kind::of(Path::new(&name))
        };
        Entry {
            name,
            kind,
            facts: None,
            set: 0,
        }
    }

    pub fn is_folder(&self) -> bool {
        self.kind == Kind::Folder
    }

    /// The name alone, as shown.
    pub fn shown(&self) -> String {
        let name = Path::new(&self.name).file_name().unwrap_or(&self.name);
        name.to_string_lossy().into_owned()
    }

    pub fn hidden(&self) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let name = Path::new(&self.name).file_name().unwrap_or(&self.name);
        name.as_bytes().first() == Some(&b'.')
    }
}

/// What a reading says, with the number it was asked under.
pub enum News {
    /// The names, in the order of [`by_name`].
    Names(u64, Vec<Entry>),
    /// The facts of those names, in the same order.
    Facts(u64, Vec<Option<Facts>>),
    /// More finds of a search; the last one says so.
    Found(u64, Vec<Entry>, bool),
    /// It could not be read, and why.
    Failed(u64, std::io::ErrorKind),
}

/// Something that wakes the window.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// Reads `at` and tells `out`.
pub fn read(number: u64, at: PathBuf, out: Sender<News>, wake: Wake) {
    std::thread::spawn(move || {
        let trash = at == crate::places::trash();
        let names = match names(&at) {
            Ok(mut names) if trash => {
                names.extend(on_disks());
                settle(&mut names);
                names
            }
            Ok(names) => names,
            // The home's is made when the first file goes into it.
            Err(error) if trash && error.kind() == std::io::ErrorKind::NotFound => {
                let mut names = on_disks();
                settle(&mut names);
                names
            }
            Err(error) => {
                let _ = out.send(News::Failed(number, error.kind()));
                return wake();
            }
        };
        let paths: Vec<OsString> = names.iter().map(|one| one.name.clone()).collect();
        if out.send(News::Names(number, names)).is_err() {
            return;
        }
        wake();
        let facts = paths.iter().map(|name| facts(&at.join(name))).collect();
        let _ = out.send(News::Facts(number, facts));
        wake();
    });
}

fn names(at: &Path) -> std::io::Result<Vec<Entry>> {
    let mut all: Vec<Entry> = std::fs::read_dir(at)?
        .flatten()
        .map(|one| Entry::of(one.file_name(), leads_to_folder(&one)))
        .collect();
    all.sort_by_cached_key(by_name);
    Ok(all)
}

/// What is in the Trash of other disks, named by whole paths.
fn on_disks() -> Vec<Entry> {
    let all = crate::trash::on_disks().into_iter();
    all.map(|path| {
        let folder = std::fs::symlink_metadata(&path).is_ok_and(|of| of.is_dir());
        Entry::of(path.into_os_string(), folder)
    })
    .collect()
}

/// Also a link to a folder is one.
fn leads_to_folder(one: &std::fs::DirEntry) -> bool {
    one.file_type().is_ok_and(|kind| {
        kind.is_dir()
            || (kind.is_symlink() && std::fs::metadata(one.path()).is_ok_and(|m| m.is_dir()))
    })
}

pub fn facts(path: &Path) -> Option<Facts> {
    let of = std::fs::metadata(path)
        .or_else(|_| std::fs::symlink_metadata(path))
        .ok()?;
    let changed = of.modified().ok()?;
    let changed = match changed.duration_since(UNIX_EPOCH) {
        Ok(after) => after.as_secs() as i64,
        Err(before) => -(before.duration().as_secs() as i64),
    };
    Some(Facts {
        // A folder's own is only that of its list of names.
        size: if of.is_dir() { 0 } else { of.len() },
        changed,
        tags: Tags::of(path),
    })
}

/// The files used last, as a folder; for the home page with when that was
/// in place of when they changed.
pub fn read_recent(number: u64, used: bool, out: Sender<News>, wake: Wake) {
    std::thread::spawn(move || {
        let all = crate::places::recent().into_iter().map(|(path, when)| {
            let mut one = Entry::of(path.clone().into_os_string(), path.is_dir());
            one.facts = facts(&path);
            if let Some(facts) = one.facts.as_mut().filter(|_| used) {
                facts.changed = when;
            }
            one
        });
        let _ = out.send(News::Found(number, all.collect(), true));
        wake();
    });
}

/// Folders first, then by name as people count: 2 before 10, and no
/// difference between big and small letters.
fn by_name(one: &Entry) -> (bool, Vec<u8>) {
    let name = one.name.to_string_lossy().to_lowercase();
    let mut key = Vec::with_capacity(name.len() + 4);
    let bytes = name.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at].is_ascii_digit() {
            let end = bytes[at..]
                .iter()
                .position(|b| !b.is_ascii_digit())
                .map_or(bytes.len(), |n| at + n);
            let digits = &bytes[at..end];
            let digits = &digits[digits.iter().take_while(|b| **b == b'0').count()..];
            // The number's length first, so a longer number comes later.
            key.extend([b'0', digits.len().min(255) as u8]);
            key.extend_from_slice(digits);
            at = end;
        } else {
            key.push(bytes[at]);
            at += 1;
        }
    }
    (!one.is_folder(), key)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Name,
    Size,
    Kind,
    Changed,
}

/// Which files are shown, and in what order. `all` is in the order of
/// [`by_name`], which is what two alike files keep; `weights` are those of
/// the folders that were weighed.
pub fn order(
    all: &[Entry],
    by: By,
    down: bool,
    hidden: bool,
    weights: &HashMap<OsString, u64>,
) -> Vec<u32> {
    let mut out: Vec<u32> = (0..all.len() as u32)
        .filter(|at| hidden || !all[*at as usize].hidden())
        .collect();
    let facts = |one: &Entry| one.facts.unwrap_or_default();
    let size = |one: &Entry| match one.is_folder() {
        true => weights.get(&one.name).copied().unwrap_or(0),
        false => facts(one).size,
    };
    if by == By::Name && !down {
        return out;
    }
    out.sort_by(|a, b| {
        let (x, y) = (&all[*a as usize], &all[*b as usize]);
        // Folders stay first, whichever way.
        let first = y.is_folder().cmp(&x.is_folder());
        let own = match by {
            By::Name => a.cmp(b),
            By::Size => size(x).cmp(&size(y)),
            By::Kind => x.kind.words().cmp(y.kind.words()),
            By::Changed => facts(x).changed.cmp(&facts(y).changed),
        };
        let own = if down { own.reverse() } else { own };
        first.then(own).then(Ordering::Equal)
    });
    out
}

/// Puts a search's finds in the order of the names.
pub fn settle(all: &mut [Entry]) {
    all.sort_by_cached_key(by_name);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(names: &[&str]) -> Vec<Entry> {
        let mut all: Vec<Entry> = names
            .iter()
            .map(|name| Entry::of(name.trim_end_matches('/').into(), name.ends_with('/')))
            .collect();
        settle(&mut all);
        all
    }

    fn shown(all: &[Entry], order: &[u32]) -> Vec<String> {
        order.iter().map(|at| all[*at as usize].shown()).collect()
    }

    #[test]
    fn names_are_in_the_order_people_count() {
        let all = made(&["Photo 10", "photo 2", "b/", "Photo 01", "A", ".git/", "c/"]);
        assert_eq!(
            shown(&all, &order(&all, By::Name, false, false, &HashMap::new())),
            ["b", "c", "A", "Photo 01", "photo 2", "Photo 10"]
        );
        assert_eq!(
            shown(&all, &order(&all, By::Name, true, true, &HashMap::new())),
            ["c", "b", ".git", "Photo 10", "photo 2", "Photo 01", "A"]
        );
    }

    #[test]
    fn the_biggest_first_keeps_folders_on_top() {
        let mut all = made(&["a", "b", "c/"]);
        for (one, size) in all.iter_mut().zip([0, 5, 9]) {
            one.facts = Some(Facts {
                size,
                ..Facts::default()
            });
        }
        assert_eq!(
            shown(&all, &order(&all, By::Size, true, false, &HashMap::new())),
            ["c", "b", "a"]
        );
    }
}

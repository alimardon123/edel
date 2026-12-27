//! A folder read on a thread of its own, twice: first the names alone, so a
//! huge folder shows at once, then each file's size and date. Also the
//! search, which walks the folders inside, and the order files are shown in.

use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering as Seen};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::kinds::Kind;

/// One thing in a folder. A search's find is named by its path from the
/// folder searched, and a recent file by its whole path.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
    /// None until the second reading, or where it could not be read.
    pub facts: Option<Facts>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    pub size: u64,
    /// Seconds since 1970.
    pub changed: i64,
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
        size: of.len(),
        changed,
    })
}

/// The files opened last, as a folder.
pub fn read_recent(number: u64, out: Sender<News>, wake: Wake) {
    std::thread::spawn(move || {
        let all = crate::places::recent().into_iter().map(|path| {
            let mut one = Entry::of(path.clone().into_os_string(), path.is_dir());
            one.facts = facts(&path);
            one
        });
        let _ = out.send(News::Found(number, all.collect(), true));
        wake();
    });
}

/// The most a search finds.
pub const MOST: usize = 5000;

/// Finds what has `words` in its name, in `at` and every folder inside,
/// until `stop`. Links are not followed, so a loop of them ends.
pub fn search(
    number: u64,
    at: PathBuf,
    words: &str,
    hidden: bool,
    stop: Arc<AtomicBool>,
    out: Sender<News>,
    wake: Wake,
) {
    let words = words.to_lowercase();
    std::thread::spawn(move || {
        let mut left = std::collections::VecDeque::from([PathBuf::new()]);
        let (mut found, mut total, mut told) = (Vec::new(), 0, Instant::now());
        while let Some(inside) = left.pop_front() {
            let Ok(all) = std::fs::read_dir(at.join(&inside)) else {
                continue;
            };
            for one in all.flatten() {
                if stop.load(Seen::Relaxed) {
                    return;
                }
                let name = one.file_name();
                let shown = name.to_string_lossy();
                if !hidden && shown.starts_with('.') {
                    continue;
                }
                let folder = one.file_type().is_ok_and(|kind| kind.is_dir());
                let path = inside.join(&name);
                if shown.to_lowercase().contains(&words) {
                    let mut entry = Entry::of(path.clone().into_os_string(), folder);
                    entry.facts = facts(&one.path());
                    found.push(entry);
                    total += 1;
                }
                if folder {
                    left.push_back(path);
                }
            }
            if total >= MOST {
                break;
            }
            if !found.is_empty() && told.elapsed() > Duration::from_millis(120) {
                if out
                    .send(News::Found(number, std::mem::take(&mut found), false))
                    .is_err()
                {
                    return;
                }
                wake();
                told = Instant::now();
            }
        }
        let _ = out.send(News::Found(number, found, true));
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
/// [`by_name`], which is what two alike files keep.
pub fn order(all: &[Entry], by: By, down: bool, hidden: bool) -> Vec<u32> {
    let mut out: Vec<u32> = (0..all.len() as u32)
        .filter(|at| hidden || !all[*at as usize].hidden())
        .collect();
    let facts = |one: &Entry| {
        one.facts.unwrap_or(Facts {
            size: 0,
            changed: 0,
        })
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
            By::Size => facts(x).size.cmp(&facts(y).size),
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
            shown(&all, &order(&all, By::Name, false, false)),
            ["b", "c", "A", "Photo 01", "photo 2", "Photo 10"]
        );
        assert_eq!(
            shown(&all, &order(&all, By::Name, true, true)),
            ["c", "b", ".git", "Photo 10", "photo 2", "Photo 01", "A"]
        );
    }

    #[test]
    fn the_biggest_first_keeps_folders_on_top() {
        let mut all = made(&["a", "b", "c/"]);
        for (one, size) in all.iter_mut().zip([0, 5, 9]) {
            one.facts = Some(Facts { size, changed: 0 });
        }
        assert_eq!(
            shown(&all, &order(&all, By::Size, true, false)),
            ["c", "b", "a"]
        );
    }

    #[test]
    fn a_search_finds_names_in_folders_inside_and_stays_out_of_links() {
        let at = std::env::temp_dir().join(format!("edel-files-search-{}", std::process::id()));
        std::fs::create_dir_all(at.join("a/b")).unwrap();
        std::fs::write(at.join("a/b/Rose garden.txt"), "x").unwrap();
        std::fs::write(at.join("a/tulip"), "x").unwrap();
        std::os::unix::fs::symlink(&at, at.join("a/loop")).unwrap();
        let (out, news) = std::sync::mpsc::channel();
        search(
            1,
            at.clone(),
            "rose",
            false,
            Arc::default(),
            out,
            Arc::new(|| {}),
        );
        let mut found = Vec::new();
        while let Ok(News::Found(1, more, last)) = news.recv() {
            found.extend(more.into_iter().map(|one| one.name));
            if last {
                break;
            }
        }
        std::fs::remove_dir_all(&at).unwrap();
        assert_eq!(found, ["a/b/Rose garden.txt"]);
    }
}

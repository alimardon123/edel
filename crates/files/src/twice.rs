//! Finds files that are there twice: the same bytes under two names. What is
//! alone in its size is never read, and at the end every byte was compared,
//! as a person will throw one of the two away.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::folder::Entry;

/// Read at the beginning and at the end of each before the whole.
const ENDS: usize = 4 << 10;
const PIECE: usize = 256 << 10;

/// Gives `tell` each set of files with the same bytes, the biggest files
/// first, and in a set the one to keep first: the oldest, then the one
/// nearest to `at`. It ends where `tell` says so.
pub fn find(
    at: &Path,
    files: Vec<Entry>,
    stop: &AtomicBool,
    mut tell: impl FnMut(Vec<Entry>) -> bool,
) {
    let size = |one: &Entry| one.facts.map_or(0, |facts| facts.size);
    let mut sizes: HashMap<u64, Vec<Entry>> = HashMap::new();
    for one in files.into_iter().filter(|one| size(one) > 0) {
        sizes.entry(size(&one)).or_default().push(one);
    }
    let mut sizes: Vec<_> = sizes.into_iter().filter(|(_, all)| all.len() > 1).collect();
    sizes.sort_by_key(|(size, _)| std::cmp::Reverse(*size));
    for (size, mut all) in sizes {
        all.sort_by(|a, b| before(a).cmp(&before(b)));
        // Two names of one file take no room of their own.
        let mut seen = HashSet::new();
        all.retain(|one| {
            let same = at.join(&one.name).metadata();
            same.is_ok_and(|stat| seen.insert((stat.dev(), stat.ino())))
        });
        let (mut ends, mut places) = (Vec::<Vec<Entry>>::new(), HashMap::new());
        for one in all {
            if stop.load(Relaxed) {
                return;
            }
            let Some(end) = look(&at.join(&one.name), size) else {
                continue;
            };
            let place = *places.entry(end).or_insert(ends.len());
            match ends.get_mut(place) {
                Some(set) => set.push(one),
                None => ends.push(vec![one]),
            }
        }
        for like in ends.into_iter().filter(|set| set.len() > 1) {
            let mut sets: Vec<Vec<Entry>> = Vec::new();
            for one in like {
                let path = at.join(&one.name);
                let is = |set: &&mut Vec<Entry>| same(&at.join(&set[0].name), &path, stop);
                match sets.iter_mut().find(is) {
                    Some(set) => set.push(one),
                    None => sets.push(vec![one]),
                }
                if stop.load(Relaxed) {
                    return;
                }
            }
            for set in sets.into_iter().filter(|set| set.len() > 1) {
                if !tell(set) {
                    return;
                }
            }
        }
    }
}

/// What puts a file before its copies.
fn before(one: &Entry) -> (i64, usize, usize, &Path) {
    let path = Path::new(&one.name);
    let changed = one.facts.map_or(0, |facts| facts.changed);
    (changed, path.components().count(), one.name.len(), path)
}

/// The two ends of a file as a number; None where it cannot be read.
fn look(path: &PathBuf, size: u64) -> Option<u64> {
    let mut file = File::open(path).ok()?;
    let mut words = DefaultHasher::new();
    let mut some = Vec::with_capacity(ENDS);
    let ends = [0, size.saturating_sub(ENDS as u64)];
    for from in ends {
        file.seek(SeekFrom::Start(from)).ok()?;
        some.clear();
        file.by_ref()
            .take(ENDS as u64)
            .read_to_end(&mut some)
            .ok()?;
        words.write(&some);
    }
    Some(words.finish())
}

/// Whether both hold the same bytes to their ends; false where one cannot
/// be read, or it is to stop.
fn same(a: &Path, b: &Path, stop: &AtomicBool) -> bool {
    let (Ok(mut a), Ok(mut b)) = (File::open(a), File::open(b)) else {
        return false;
    };
    let (mut of_a, mut of_b) = (Vec::with_capacity(PIECE), Vec::with_capacity(PIECE));
    loop {
        for (file, piece) in [(&mut a, &mut of_a), (&mut b, &mut of_b)] {
            piece.clear();
            let read = file.by_ref().take(PIECE as u64).read_to_end(piece);
            if read.is_err() || stop.load(Relaxed) {
                return false;
            }
        }
        if of_a != of_b {
            return false;
        }
        if of_a.is_empty() {
            return true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_with_the_same_bytes_are_a_set() {
        let at = std::env::temp_dir().join(format!("edel-files-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(at.join("Old")).unwrap();
        let big = vec![7; 3 * PIECE];
        // The same size, the same ends, one byte in the middle.
        let mut other = big.clone();
        other[PIECE + 9] = 8;
        for (name, bytes) in [
            ("film", &big[..]),
            ("film (2)", &big),
            ("Old/film", &big),
            ("almost", &other),
            ("letter", b"Dear Ann"),
            ("letter 2", b"Dear Ann"),
            ("note", b"Dear Bob"),
            ("alone", b"one"),
            ("empty", b""),
            ("empty 2", b""),
        ] {
            std::fs::write(at.join(name), bytes).unwrap();
        }
        std::fs::hard_link(at.join("film"), at.join("film's other name")).unwrap();
        let names = [
            "Old/film",
            "film (2)",
            "film's other name",
            "almost",
            "film",
            "note",
            "letter 2",
            "alone",
            "letter",
            "empty",
            "empty 2",
        ];
        let files = || {
            let entry = |name: &str| {
                let mut one = Entry::of(name.into(), false);
                one.facts = crate::folder::facts(&at.join(name));
                one.facts.as_mut().unwrap().changed = 0;
                one
            };
            names.iter().map(|name| entry(name)).collect::<Vec<_>>()
        };
        let mut sets = Vec::new();
        find(&at, files(), &AtomicBool::new(false), |set| {
            let names = set
                .iter()
                .map(|one| one.name.to_string_lossy().into_owned());
            sets.push(names.collect::<Vec<_>>());
            true
        });
        let film = ["film", "film (2)", "Old/film"];
        assert_eq!(sets, [&film[..], &["letter", "letter 2"]]);
        // Told to stop, it says nothing any more.
        find(&at, files(), &AtomicBool::new(true), |_| panic!("stopped"));
        std::fs::remove_dir_all(&at).unwrap();
    }
}

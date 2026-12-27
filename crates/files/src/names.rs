//! New names for many files at once: what they become, and what is wrong
//! with that. The renames themselves are [`crate::jobs::Job::RenameAll`].

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use crate::disk::ending;
use crate::jobs::good_name;

/// How the names are made.
#[derive(Debug, Clone, PartialEq)]
pub struct How {
    /// Name and number, not find and replace.
    pub number: bool,
    pub find: String,
    pub with: String,
    pub name: String,
    pub first: u32,
}

impl How {
    pub fn new() -> How {
        How {
            number: false,
            find: String::new(),
            with: String::new(),
            name: String::new(),
            first: 1,
        }
    }

    /// The new name of each, in the same order. `folders` keep no ending.
    pub fn names(&self, old: &[(PathBuf, bool)]) -> Vec<OsString> {
        let last = u64::from(self.first) + old.len().saturating_sub(1) as u64;
        let digits = last.to_string().len();
        let one = |(n, (path, folder)): (usize, &(PathBuf, bool))| {
            let name = path.file_name().unwrap_or_default();
            if !self.number {
                return replaced(name, &self.find, &self.with);
            }
            let end = if *folder { &[][..] } else { ending(name) };
            let number = u64::from(self.first) + n as u64;
            let space = if self.name.is_empty() { "" } else { " " };
            let mut new = format!("{}{space}{number:0digits$}", self.name).into_bytes();
            new.extend_from_slice(end);
            OsString::from_vec(new)
        };
        old.iter().enumerate().map(one).collect()
    }
}

/// By bytes, so that a name that is no text keeps the rest of itself.
fn replaced(name: &OsStr, find: &str, with: &str) -> OsString {
    if find.is_empty() {
        return name.to_owned();
    }
    let (mut rest, find) = (name.as_bytes(), find.as_bytes());
    let mut new = Vec::with_capacity(rest.len());
    while let Some(at) = rest.windows(find.len()).position(|part| part == find) {
        new.extend_from_slice(&rest[..at]);
        new.extend_from_slice(with.as_bytes());
        rest = &rest[at + find.len()..];
    }
    new.extend_from_slice(rest);
    OsString::from_vec(new)
}

/// Why names cannot be given, with the name it is about.
#[derive(Debug, Clone, PartialEq)]
pub enum Wrong {
    Empty,
    Bad(OsString),
    Long,
    Twice(OsString),
    Taken(OsString),
    /// A folder and something in it.
    Nested,
}

/// What is wrong first, and with which file. `there` holds the names in
/// each folder.
pub fn wrong(
    old: &[(PathBuf, bool)],
    new: &[OsString],
    there: &HashMap<PathBuf, HashSet<OsString>>,
) -> Option<(usize, Wrong)> {
    let chosen: HashSet<&Path> = old.iter().map(|(path, _)| path.as_path()).collect();
    let mut looked = HashSet::new();
    for (n, (path, _)) in old.iter().enumerate() {
        let over = path.parent()?;
        if looked.insert(over) && over.ancestors().any(|above| chosen.contains(above)) {
            return Some((n, Wrong::Nested));
        }
    }
    // The names that are given up.
    let mut away: HashSet<&Path> = HashSet::new();
    for ((path, _), new) in old.iter().zip(new) {
        if path.file_name() != Some(new) {
            away.insert(path);
        }
    }
    let mut given = HashSet::new();
    for (n, ((path, _), new)) in old.iter().zip(new).enumerate() {
        let over = path.parent()?;
        let to = over.join(new);
        let same = path.file_name() == Some(new);
        let why = if new.is_empty() {
            Wrong::Empty
        } else if new.len() > 255 {
            Wrong::Long
        } else if good_name(new).is_err() {
            Wrong::Bad(new.clone())
        } else if there.get(over).is_some_and(|names| names.contains(new))
            && !same
            && !away.contains(to.as_path())
        {
            Wrong::Taken(new.clone())
        } else if !given.insert(to) {
            Wrong::Twice(new.clone())
        } else {
            continue;
        };
        return Some((n, why));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(names: &[&str]) -> Vec<(PathBuf, bool)> {
        let one = |name: &&str| (Path::new("/x").join(name), name.ends_with(".d"));
        names.iter().map(one).collect()
    }

    fn shown(names: Vec<OsString>) -> Vec<String> {
        let one = |name: OsString| name.into_string().unwrap();
        names.into_iter().map(one).collect()
    }

    fn replace(find: &str, with: &str) -> How {
        How {
            find: find.into(),
            with: with.into(),
            ..How::new()
        }
    }

    #[test]
    fn every_place_is_replaced_and_letters_match_exactly() {
        let old = all(&["a cat.txt", "Cat", "cats cat"]);
        let new = |how: How| shown(how.names(&old));
        assert_eq!(new(replace("cat", "dog")), ["a dog.txt", "Cat", "dogs dog"]);
        assert_eq!(new(replace("cat", "")), ["a .txt", "Cat", "s "]);
        assert_eq!(new(replace("", "dog")), ["a cat.txt", "Cat", "cats cat"]);
        // What is put in is not looked at again.
        assert_eq!(new(replace("a", "aa"))[0], "aa caat.txt");
    }

    #[test]
    fn numbers_are_as_long_as_the_longest_and_endings_stay() {
        let old = all(&["a.jpg", "b.tar.gz", "c", "photos.d", ".hidden"]);
        let mut how = How {
            number: true,
            name: "Beach".into(),
            first: 8,
            ..How::new()
        };
        let new = shown(how.names(&old));
        let want = [
            "Beach 08.jpg",
            "Beach 09.tar.gz",
            "Beach 10",
            "Beach 11",
            "Beach 12",
        ];
        assert_eq!(new, want);
        how.name.clear();
        assert_eq!(shown(how.names(&old))[0], "08.jpg");
    }

    #[test]
    fn what_cannot_be_is_told_before() {
        let old = all(&["1", "2", "3"]);
        let names = ["1", "2", "3", "4"].map(OsString::from);
        let there = HashMap::from([(PathBuf::from("/x"), HashSet::from(names))]);
        let ask = |new: [&str; 3]| wrong(&old, &new.map(OsString::from), &there);
        assert_eq!(ask(["2", "3", "1"]), None);
        assert_eq!(ask(["2", "3", "5"]), None);
        assert_eq!(ask(["5", "4", "3"]), Some((1, Wrong::Taken("4".into()))));
        assert_eq!(ask(["5", "5", "3"]), Some((1, Wrong::Twice("5".into()))));
        assert_eq!(ask(["5", "3", "3"]), Some((1, Wrong::Taken("3".into()))));
        assert_eq!(ask(["", "2", "3"]), Some((0, Wrong::Empty)));
        assert_eq!(ask(["a/b", "2", "3"]), Some((0, Wrong::Bad("a/b".into()))));
        assert_eq!(ask([&"x".repeat(256), "2", "3"]), Some((0, Wrong::Long)));
        let nested = all(&["a", "a/b"]);
        let new = ["c", "d"].map(OsString::from);
        assert_eq!(wrong(&nested, &new, &there), Some((1, Wrong::Nested)));
    }
}

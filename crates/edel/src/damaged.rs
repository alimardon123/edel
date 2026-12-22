//! What the damage check found (roadmap M8.85, ADR-013): the record in
//! [`places::CHECKS`] that `edel backup check` writes and `edel status`,
//! `edel backup list`, Settings and shell-ui read, so all of them say the
//! same. `state.toml` is everyone's to read and names no file; the names are
//! in `damaged/UID`, which only that person (and root) can read.
//!
//! A line keeps the file's size and times beside its path, and counts only
//! while the file still has them: one that was deleted, changed or healed
//! leaves the list by itself, with nobody to tell.

use std::fs;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use crate::i18n::{tr, trf};
use crate::places;

/// A damaged file: its path as people see it, and the size and times it had
/// when it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Damaged {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: (i64, i64),
    pub ctime: (i64, i64),
}

impl Damaged {
    /// The file at `path` with what `meta` says of it.
    pub fn of(path: &Path, meta: &fs::Metadata) -> Damaged {
        Damaged {
            path: path.to_path_buf(),
            size: meta.len(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    /// Whether `meta` is the same file, unchanged since it was found.
    pub fn is(&self, meta: &fs::Metadata) -> bool {
        meta.is_file() && *self == Damaged::of(&self.path, meta)
    }

    /// Its line in the record. A path is any bytes, so all but plain ASCII is
    /// written as `%XX`, and a line is always one line of text.
    pub fn line(&self) -> String {
        let mut line = format!(
            "{} {}.{:09} {}.{:09} ",
            self.size, self.mtime.0, self.mtime.1, self.ctime.0, self.ctime.1
        );
        for byte in self.path.as_os_str().as_bytes() {
            if byte.is_ascii_graphic() && *byte != b'%' {
                line.push(char::from(*byte));
            } else {
                line.push_str(&format!("%{byte:02X}"));
            }
        }
        line
    }

    /// The file a line of the record names; none for a line that is not one.
    pub fn parse(line: &str) -> Option<Damaged> {
        let mut words = line.split(' ');
        let size = words.next()?.parse().ok()?;
        let time = |word: &str| {
            let (seconds, nanos) = word.split_once('.')?;
            Some((seconds.parse().ok()?, nanos.parse().ok()?))
        };
        let mtime = time(words.next()?)?;
        let ctime = time(words.next()?)?;
        let mut rest = words.next()?.bytes();
        let mut path = Vec::new();
        while let Some(byte) = rest.next() {
            if byte == b'%' {
                let hex = [rest.next()?, rest.next()?];
                path.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
            } else {
                path.push(byte);
            }
        }
        Some(Damaged {
            path: PathBuf::from(std::ffi::OsString::from_vec(path)),
            size,
            mtime,
            ctime,
        })
    }

    /// The path as text for a terminal or a window: no control character.
    pub fn shown(&self) -> String {
        plain(self.path.as_os_str())
    }

    /// The file's own name, as [`shown`](Damaged::shown) has the path.
    pub fn name(&self) -> String {
        plain(self.path.file_name().unwrap_or(self.path.as_os_str()))
    }

    /// What a person is told of it.
    pub fn sentence(&self) -> String {
        trf(
            "{path} is damaged, as the disk changed what it holds; the backup disk heals it if it has the same copy, or restore an older one and delete this",
            &[("path", &self.shown())],
        )
    }
}

fn plain(text: &std::ffi::OsStr) -> String {
    text.to_string_lossy().replace(char::is_control, "?")
}

/// The file with the damaged files of the user id `uid`; 0 for the files in
/// nobody's home.
pub fn list_path(uid: u32) -> PathBuf {
    Path::new(places::CHECKS)
        .join("damaged")
        .join(uid.to_string())
}

/// The damaged files of `uid` that are still as they were found: what this
/// person, or root, may read.
pub fn of(uid: u32) -> Vec<Damaged> {
    let text = fs::read_to_string(list_path(uid)).unwrap_or_default();
    text.lines()
        .filter_map(Damaged::parse)
        .filter(|file| fs::symlink_metadata(&file.path).is_ok_and(|meta| file.is(&meta)))
        .collect()
}

/// What root is told of the files in nobody's home: the backup has none.
pub fn elsewhere_sentence(file: &Damaged) -> String {
    trf(
        "{path} is damaged; it is in nobody's home, so no backup holds it",
        &[("path", &file.shown())],
    )
}

/// The check's state, which needs the history's times, so only the system's
/// own parts read it, not shell-ui.
#[cfg(feature = "os")]
pub use state::{FORMAT, State};

#[cfg(feature = "os")]
mod state {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde::{Deserialize, Serialize};

    use crate::history::point_time;
    use crate::i18n::trf;
    use crate::places;

    /// The record's format.
    pub const FORMAT: i64 = 1;

    /// The state of the damage check, `state.toml`. Times are written as a
    /// point's name is (`history::point_name`), empty for never.
    #[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(default)]
    pub struct State {
        pub format: i64,
        /// When the check under way, or the last one, began.
        pub started: String,
        /// When the last whole check ended.
        pub finished: String,
        /// The check under way is past the disk and reads the files.
        pub reading: bool,
        /// The places the last whole check found damaged that did not heal.
        pub places: u64,
        /// The places that healed from the file system's own second copy.
        pub healed: u64,
        /// The files it named, in all the homes and outside them.
        pub files: u64,
    }

    impl State {
        /// The folder's `state.toml`.
        pub fn path() -> PathBuf {
            Path::new(places::CHECKS).join("state.toml")
        }

        /// This machine's; an unreadable or missing one is no check yet.
        pub fn read() -> State {
            fs::read_to_string(State::path())
                .ok()
                .and_then(|text| toml::from_str::<State>(&text).ok())
                .filter(|state| state.format == FORMAT)
                .unwrap_or_default()
        }

        /// Whether a check began and has not ended.
        pub fn under_way(&self) -> bool {
            match (point_time(&self.started), point_time(&self.finished)) {
                (Some(started), Some(finished)) => started > finished,
                (Some(_), None) => true,
                _ => false,
            }
        }

        /// The day the last whole check ended; none before the first.
        pub fn day(&self) -> Option<&str> {
            point_time(&self.finished)?;
            self.finished.get(..10)
        }

        /// What the last whole check found, for everyone; none before the first.
        pub fn line(&self) -> Option<String> {
            let day = self.day()?;
            Some(if self.files > 0 {
                trf(
                    "checked {day}, {count} damaged; edel backup list names yours",
                    &[("day", day), ("count", &self.files.to_string())],
                )
            } else if self.places > 0 {
                trf(
                    "checked {day}, no file is damaged; {count} damaged places are only in older points of the history, or in space no file uses any more",
                    &[("day", day), ("count", &self.places.to_string())],
                )
            } else {
                trf("checked {day}, no damage", &[("day", day)])
            })
        }
    }
}

/// The words when a check cannot run: on ext4 nothing notices damage.
pub fn not_checked() -> String {
    tr("this machine cannot check its files for damage: that needs Protect your files, which is chosen when Edel OS is installed (edel install --protect-files)").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_any_path_on_one_line_of_text() {
        for name in [
            &b"/home/ali/a photo.jpg"[..],
            b"/home/ali/x\n100%\xff\xc3\xa9",
        ] {
            let file = Damaged {
                path: PathBuf::from(std::ffi::OsString::from_vec(name.to_vec())),
                size: 5,
                mtime: (1_797_761_700, 7),
                ctime: (1_797_761_701, 120_000_000),
            };
            let line = file.line();
            assert!(line.is_ascii() && !line.contains('\n'), "{line}");
            assert_eq!(Damaged::parse(&line), Some(file.clone()));
            assert!(!file.shown().contains('\n'));
        }
        assert_eq!(Damaged::parse(""), None);
        assert_eq!(Damaged::parse("5 1.0 1.0 /a%Z"), None);
    }

    #[test]
    fn a_file_counts_only_while_it_is_as_it_was_found() {
        let dir = std::env::temp_dir().join(format!("edel-damaged-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a");
        fs::write(&path, "one").unwrap();
        let found = Damaged::of(&path, &fs::symlink_metadata(&path).unwrap());
        assert!(found.is(&fs::symlink_metadata(&path).unwrap()));
        fs::write(&path, "other").unwrap();
        assert!(!found.is(&fs::symlink_metadata(&path).unwrap()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "os")]
    #[test]
    fn the_state_says_what_was_found_and_never_a_name() {
        let mut state = State::default();
        assert_eq!(state.line(), None);
        assert!(!state.under_way());
        state.started = "2026-12-22T101500Z".into();
        assert!(state.under_way());
        assert_eq!(state.line(), None);
        state.finished = "2026-12-22T111500Z".into();
        assert!(!state.under_way());
        assert_eq!(
            state.line().as_deref(),
            Some("checked 2026-12-22, no damage")
        );
        state.places = 2;
        assert!(state.line().unwrap().contains("only in older points"));
        state.files = 1;
        assert!(state.line().unwrap().contains("1 damaged"));
        state.started = "2027-01-21T101500Z".into();
        assert!(state.under_way() && state.line().is_some());
    }
}

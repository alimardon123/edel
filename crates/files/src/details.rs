//! What there is to know about a file: all it holds, whose it is, and who
//! may read and change it.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Acquire, Relaxed, Release},
};
use std::time::{Duration, Instant};

use crate::folder::Wake;

/// How often the window hears of a sum that is still growing.
const NEWS: Duration = Duration::from_millis(120);

/// What one of the three (the owner, the group, everyone) may do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum May {
    Nothing,
    Read,
    Change,
    /// What only a terminal sets, such as writing without reading.
    Other,
}

/// The owner's place in the mode; the group's and everyone's follow.
pub const WHO: [u32; 3] = [6, 3, 0];

pub fn may(mode: u32, who: u32, folder: bool) -> May {
    // Whether a file runs is its own question; a folder without it is shut.
    let bits = (mode >> who) & if folder { 7 } else { 6 };
    match (bits, folder) {
        (0, _) => May::Nothing,
        (4, false) | (5, true) => May::Read,
        (6, false) | (7, true) => May::Change,
        _ => May::Other,
    }
}

/// The mode with one of the three changed, and all the rest as it was.
pub fn with(mode: u32, who: u32, may: May, folder: bool) -> u32 {
    let runs = mode & 0o111 != 0 && !folder;
    let bits = match may {
        May::Nothing => 0,
        May::Read => 4,
        May::Change => 6,
        May::Other => return mode,
    };
    let bits = bits | u32::from(bits != 0 && (folder || runs));
    mode & !(7 << who) | (bits << who)
}

/// The mode of a file that can be run, or not, by whoever may read it.
pub fn running(mode: u32, on: bool) -> u32 {
    if on {
        mode | ((mode & 0o444) >> 2)
    } else {
        mode & !0o111
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct About {
    pub mode: u32,
    pub owner: String,
    pub group: String,
    /// Whether this person may say who may do what.
    pub ours: bool,
    pub folder: bool,
    pub file: bool,
    pub made: Option<i64>,
    pub changed: i64,
    pub opened: i64,
    /// Where a link leads.
    pub link: Option<PathBuf>,
}

impl About {
    pub fn of(path: &Path) -> Option<About> {
        let of = std::fs::symlink_metadata(path).ok()?;
        let name = |list: &str, id: u32| {
            let list = std::fs::read_to_string(list).unwrap_or_default();
            named(&list, id).unwrap_or_else(|| id.to_string())
        };
        let made = of.created().ok();
        let made = made.and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok());
        let me = rustix::process::geteuid();
        Some(About {
            mode: of.mode() & 0o7777,
            owner: name("/etc/passwd", of.uid()),
            group: name("/etc/group", of.gid()),
            ours: me.is_root() || me.as_raw() == of.uid(),
            folder: of.is_dir(),
            file: of.is_file(),
            made: made.map(|at| at.as_secs() as i64),
            changed: of.mtime(),
            opened: of.atime(),
            link: std::fs::read_link(path).ok(),
        })
    }
}

/// The name that has this number in the system's list of people or groups.
fn named(list: &str, id: u32) -> Option<String> {
    list.lines().find_map(|line| {
        let mut parts = line.split(':');
        let name = parts.next()?;
        (parts.nth(1)?.parse() == Ok(id)).then(|| name.to_owned())
    })
}

/// Sets who may do what. Never through a link, whose file is another one.
pub fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    let flags = OFlags::PATH | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let held = openat(CWD, path, flags, Mode::empty())?;
    let held = std::fs::File::from(held);
    if held.metadata()?.file_type().is_symlink() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    // A file held only by its place takes no mode itself; its name in /proc does.
    let held = format!("/proc/self/fd/{}", std::os::fd::AsRawFd::as_raw_fd(&held));
    std::fs::set_permissions(held, PermissionsExt::from_mode(mode))
}

#[derive(Default)]
struct Sums {
    files: AtomicU64,
    folders: AtomicU64,
    bytes: AtomicU64,
    shut: AtomicBool,
    done: AtomicBool,
    stop: AtomicBool,
}

/// Counts all that is in files and folders, until it is dropped.
pub struct Total(Arc<Sums>);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sum {
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    /// Some folder could not be read.
    pub shut: bool,
    pub done: bool,
}

impl Total {
    pub fn start(paths: Vec<PathBuf>, wake: Wake) -> Total {
        let sums = Arc::new(Sums::default());
        let ours = sums.clone();
        std::thread::spawn(move || {
            let mut told = Instant::now();
            add(paths, &ours, || {
                if told.elapsed() > NEWS {
                    told = Instant::now();
                    wake();
                }
                !ours.stop.load(Relaxed)
            });
            ours.done.store(true, Release);
            wake();
        });
        Total(sums)
    }

    pub fn now(&self) -> Sum {
        let sums = &self.0;
        // First, so that "done" is never said with older numbers.
        let done = sums.done.load(Acquire);
        Sum {
            files: sums.files.load(Relaxed),
            folders: sums.folders.load(Relaxed),
            bytes: sums.bytes.load(Relaxed),
            shut: sums.shut.load(Relaxed),
            done,
        }
    }
}

impl Drop for Total {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

/// All the bytes in one folder and whether some of it could not be read;
/// none where `on` ends it.
pub fn weigh(folder: &Path, on: impl FnMut() -> bool) -> Option<(u64, bool)> {
    let sums = Sums::default();
    add(vec![folder.to_owned()], &sums, on)
        .then(|| (sums.bytes.load(Relaxed), sums.shut.load(Relaxed)))
}

/// Links are not followed, and other disks inside a folder are left out.
/// It goes `on` until that says no; whether it came to its end.
fn add(paths: Vec<PathBuf>, sums: &Sums, mut on: impl FnMut() -> bool) -> bool {
    let look = |path: &Path| std::fs::symlink_metadata(path).ok();
    let mut left: Vec<(PathBuf, Option<u64>)> = paths.into_iter().map(|one| (one, None)).collect();
    while let Some((path, disk)) = left.pop() {
        if !on() {
            return false;
        }
        let Some(of) = look(&path) else { continue };
        if disk.is_some_and(|disk| disk != of.dev()) {
            continue;
        }
        if of.is_dir() {
            // Those chosen are not in themselves.
            sums.folders.fetch_add(u64::from(disk.is_some()), Relaxed);
            match std::fs::read_dir(&path) {
                Ok(all) => left.extend(all.flatten().map(|one| (one.path(), Some(of.dev())))),
                Err(_) => sums.shut.store(true, Relaxed),
            }
        } else {
            sums.files.fetch_add(1, Relaxed);
            sums.bytes.fetch_add(of.len(), Relaxed);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_may_do_what_changes_only_that() {
        assert_eq!(may(0o644, 6, false), May::Change);
        assert_eq!(may(0o644, 0, false), May::Read);
        assert_eq!(may(0o750, 3, true), May::Read);
        assert_eq!(may(0o740, 3, true), May::Other);
        assert_eq!(with(0o644, 0, May::Nothing, false), 0o640);
        assert_eq!(with(0o755, 3, May::Change, false), 0o775);
        assert_eq!(with(0o2700, 3, May::Read, true), 0o2750);
        assert_eq!(with(0o740, 3, May::Other, true), 0o740);
        assert_eq!(running(0o640, true), 0o750);
        assert_eq!(running(0o4755, false), 0o4644);
    }

    #[test]
    fn a_mode_is_set_and_never_through_a_link() {
        let at = std::env::temp_dir().join(format!("edel-files-mode-{}", std::process::id()));
        std::fs::create_dir_all(at.join("in/deep")).unwrap();
        let (file, link) = (at.join("in/deep/a"), at.join("in/link"));
        std::fs::write(&file, "12345").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        set_mode(&file, 0o600).unwrap();
        assert!(set_mode(&link, 0o644).is_err());
        assert_eq!(About::of(&file).unwrap().mode, 0o600);
        assert_eq!(About::of(&link).unwrap().link, Some(file.clone()));
        let total = Total::start(vec![at.join("in")], Arc::new(|| {}));
        while !total.now().done {
            std::thread::sleep(Duration::from_millis(5));
        }
        let sum = total.now();
        // The link is a small file of its own.
        assert_eq!((sum.files, sum.folders, sum.shut), (2, 1, false));
        assert_eq!(sum.bytes, 5 + file.as_os_str().len() as u64);
        for one in [&link, &file] {
            std::fs::remove_file(one).unwrap();
        }
        for one in ["in/deep", "in", ""] {
            std::fs::remove_dir(at.join(one)).unwrap();
        }
    }

    #[test]
    fn a_number_has_a_name() {
        let list = "root:x:0:0:root:/root:/bin/sh\nann:x:1000:1000::/home/ann:/bin/sh\n";
        assert_eq!(named(list, 1000).as_deref(), Some("ann"));
        assert_eq!(named(list, 7), None);
    }
}

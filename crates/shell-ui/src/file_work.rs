//! What the desktop does to a person's files (roadmap M8.51): new, rename,
//! the trash and putting back, copying and moving. The rule of the whole
//! module is that no file is ever lost: nothing is overwritten (every
//! rename is the kernel's `RENAME_NOREPLACE`, every new file is
//! `create_new`, a name that is taken gets a number), nothing is deleted
//! that the person did not have a whole copy of first, and what cannot go
//! to the trash stays where it is.
//!
//! The trash is the freedesktop.org one every files app reads
//! (`~/.local/share/Trash`), so what goes there from the desktop is found
//! and put back in the Files app too.
//!
//! A copy is made under a hidden name beside its place and gets its own
//! name only when it is whole and on the disk, so a cut, a full disk or a
//! pulled USB stick leaves no half file that looks like a good one. Copies
//! may take minutes: callers run them on a thread, with a flag that stops
//! them. Plain files, tested without a display.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, FileTimes, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::SystemTime;

use rustix::fs::{CWD, RenameFlags, renameat_with};

/// The longest name a file system takes, in bytes.
const NAME_MOST: usize = 255;
/// How much is copied between two looks at the stop flag.
const CHUNK: usize = 1 << 20;

/// Why a name cannot be given to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadName {
    Empty,
    /// It has a slash, or is `.` or `..`.
    Slash,
    TooLong,
}

/// Whether `name` can be a file's name.
pub fn check_name(name: &str) -> Result<(), BadName> {
    match name {
        n if n.trim().is_empty() => Err(BadName::Empty),
        "." | ".." => Err(BadName::Slash),
        n if n.contains(['/', '\0']) => Err(BadName::Slash),
        n if n.len() > NAME_MOST => Err(BadName::TooLong),
        _ => Ok(()),
    }
}

/// `name` with the number `n` before its ending: `Letter 2.txt`. A folder's
/// name is numbered at its end, dots or not.
fn numbered(name: &OsStr, n: u32, folder: bool) -> OsString {
    if n < 2 {
        return name.to_owned();
    }
    let path = Path::new(name);
    let (stem, ending) = match (path.file_stem(), path.extension()) {
        (Some(stem), Some(ending)) if !folder => (stem, Some(ending)),
        _ => (name, None),
    };
    let tail = ending.map_or(0, |e| e.len() + 1) + format!(" {n}").len();
    let room = NAME_MOST.saturating_sub(tail);
    let mut out = cut(stem, room);
    out.push(format!(" {n}"));
    if let Some(ending) = ending {
        out.push(".");
        out.push(ending);
    }
    out
}

/// The first `room` bytes of `name`, never half a letter.
fn cut(name: &OsStr, room: usize) -> OsString {
    let bytes = name.as_bytes();
    let mut end = bytes.len().min(room);
    while end > 0 && end < bytes.len() && bytes[end] & 0xc0 == 0x80 {
        end -= 1;
    }
    OsString::from_vec(bytes[..end].to_vec())
}

/// Tries `make` with `dir`/`name`, then with each number after it, until
/// one is not taken; the path that was made.
fn first_free(
    dir: &Path,
    name: &OsStr,
    folder: bool,
    mut make: impl FnMut(&Path) -> io::Result<()>,
) -> io::Result<PathBuf> {
    let mut n = 1;
    loop {
        let path = dir.join(numbered(name, n, folder));
        match make(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Renames `from` to `to`, refused (`AlreadyExists`) when anything is there.
fn rename_free(from: &Path, to: &Path) -> io::Result<()> {
    Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
}

/// A new empty folder in `dir`, which is made if it is not there.
pub fn new_folder(dir: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    first_free(dir, OsStr::new(name), true, |path| fs::create_dir(path))
}

/// A new empty file in `dir`, which is made if it is not there.
pub fn new_file(dir: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    first_free(dir, OsStr::new(name), false, |path| {
        File::create_new(path).map(drop)
    })
}

/// Makes the folder `dir`, or closes one that is there, to everybody but its
/// owner. The Trash portal moves nothing into a Trash whose folders others
/// may read, so with ours open no app in a sandbox, Files among them, could
/// use it (M8.113).
fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)?;
    if fs::metadata(dir)?.mode() & 0o7777 != 0o700 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A new link in `dir` to `target`.
pub fn new_link(target: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    first_free(dir, OsStr::new(name), false, |path| symlink(target, path))
}

/// Gives `path` the name `name`, already checked by [`check_name`]; a name
/// that is taken is refused, as the person typed it.
pub fn rename(path: &Path, name: &str) -> io::Result<PathBuf> {
    if check_name(name).is_err() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let to = path.with_file_name(name);
    if to != path {
        rename_free(path, &to)?;
    }
    Ok(to)
}

/// One thing in the trash, enough to put it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Trashed {
    pub from: PathBuf,
    stored: PathBuf,
    info: PathBuf,
}

/// Moves `path` into the trash folder `trash`, `when` being the local time
/// as `2026-12-24T21:05:09`. The note that says where it came from is
/// written first, and its name is what keeps two programs apart, as the
/// trash specification asks. On another disk than the trash the move is
/// refused (`CrossesDevices`) and the file stays.
pub fn to_trash(path: &Path, trash: &Path, when: &str) -> io::Result<Trashed> {
    let path = std::path::absolute(path)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let meta = fs::symlink_metadata(&path)?;
    let (files, infos) = (trash.join("files"), trash.join("info"));
    for dir in [&files, &infos] {
        private_dir(dir)?;
    }
    let note = format!(
        "[Trash Info]\nPath={}\nDeletionDate={when}\n",
        encode(path.as_os_str())
    );
    let mut info = PathBuf::new();
    // The note's name is the stored name and `.trashinfo`, so both fit.
    let short = cut(name, NAME_MOST - ".trashinfo".len() - 6);
    let stored = first_free(&files, &short, meta.is_dir(), |stored| {
        let mut note_name = stored.file_name().unwrap_or_default().to_owned();
        note_name.push(".trashinfo");
        info = infos.join(note_name);
        let mut file = File::create_new(&info)?;
        let moved = file
            .write_all(note.as_bytes())
            .and_then(|()| file.sync_all())
            .and_then(|()| rename_free(&path, stored));
        if moved.is_err() {
            let _ = fs::remove_file(&info);
        }
        moved
    })?;
    Ok(Trashed {
        from: path,
        stored,
        info,
    })
}

/// Puts `gone` back where it was, under a numbered name when its own is
/// taken by now; where it is.
pub fn put_back(gone: &Trashed) -> io::Result<PathBuf> {
    let dir = gone.from.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let name = gone.from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = fs::symlink_metadata(&gone.stored)?.is_dir();
    fs::create_dir_all(dir)?;
    let back = first_free(dir, name, folder, |to| rename_free(&gone.stored, to))?;
    let _ = fs::remove_file(&gone.info);
    Ok(back)
}

/// One thing a copy took, as it was then.
struct Taken {
    path: PathBuf,
    folder: bool,
    size: u64,
    changed: (i64, i64),
}

impl Taken {
    fn of(path: &Path, meta: &fs::Metadata) -> Taken {
        Taken {
            path: path.to_owned(),
            folder: meta.is_dir(),
            size: meta.len(),
            changed: (meta.mtime(), meta.mtime_nsec()),
        }
    }

    /// Whether it is still what was copied.
    fn same(&self) -> bool {
        fs::symlink_metadata(&self.path).is_ok_and(|now| {
            now.is_dir() == self.folder
                && now.len() == self.size
                && (now.mtime(), now.mtime_nsec()) == self.changed
        })
    }
}

/// Copies `from`, a file, a link or a folder with all in it, into `dir`;
/// where the copy is. `stop` ends it early (`Interrupted`) and `copied` is
/// told each time how many bytes more are done.
pub fn copy_into(
    from: &Path,
    dir: &Path,
    stop: &AtomicBool,
    copied: &mut dyn FnMut(u64),
) -> io::Result<PathBuf> {
    copy_whole(from, dir, stop, copied).map(|(to, _)| to)
}

fn copy_whole(
    from: &Path,
    dir: &Path,
    stop: &AtomicBool,
    copied: &mut dyn FnMut(u64),
) -> io::Result<(PathBuf, Vec<Taken>)> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let name = from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = fs::symlink_metadata(from)?.is_dir();
    fs::create_dir_all(dir)?;
    if folder && inside(dir, from)? {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a folder cannot go into itself",
        ));
    }
    let hidden = dir.join(format!(
        ".edel-copy-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut taken = Vec::new();
    let done = copy_tree(from, &hidden, stop, copied, &mut taken)
        .and_then(|()| first_free(dir, name, folder, |to| rename_free(&hidden, to)))
        .and_then(|to| File::open(dir)?.sync_all().map(|()| to));
    match done {
        Ok(to) => Ok((to, taken)),
        Err(e) => {
            // Only what this copy made itself is under the hidden name.
            let _ = if folder {
                fs::remove_dir_all(&hidden)
            } else {
                fs::remove_file(&hidden)
            };
            Err(e)
        }
    }
}

/// Whether `dir` is `folder` or lies in it, links followed.
fn inside(dir: &Path, folder: &Path) -> io::Result<bool> {
    Ok(fs::canonicalize(dir)?.starts_with(fs::canonicalize(folder)?))
}

fn copy_tree(
    from: &Path,
    to: &Path,
    stop: &AtomicBool,
    copied: &mut dyn FnMut(u64),
    taken: &mut Vec<Taken>,
) -> io::Result<()> {
    let meta = fs::symlink_metadata(from)?;
    if stop.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    taken.push(Taken::of(from, &meta));
    if meta.is_symlink() {
        return symlink(fs::read_link(from)?, to);
    }
    if meta.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let into = to.join(entry.file_name());
            copy_tree(&entry.path(), &into, stop, copied, taken)?;
        }
    } else if meta.is_file() {
        copy_file(from, to, stop, copied)?;
    } else {
        // A pipe or a socket has nothing to copy, and reading one waits.
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            format!("{} is not a file or a folder", from.display()),
        ));
    }
    // After a folder's files, so a read-only folder can be filled. FAT
    // keeps no modes, and a copy with the usual ones is still whole.
    let _ = fs::set_permissions(to, meta.permissions());
    let times =
        FileTimes::new().set_modified(meta.modified().unwrap_or_else(|_| SystemTime::now()));
    let _ = File::open(to).and_then(|f| f.set_times(times));
    Ok(())
}

fn copy_file(
    from: &Path,
    to: &Path,
    stop: &AtomicBool,
    copied: &mut dyn FnMut(u64),
) -> io::Result<()> {
    let mut source = File::open(from)?;
    let mut copy = OpenOptions::new().write(true).create_new(true).open(to)?;
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // `io::copy` lets the kernel share or copy the bytes by itself.
        let bytes = io::copy(&mut (&mut source).take(CHUNK as u64), &mut copy)?;
        if bytes == 0 {
            break;
        }
        copied(bytes);
    }
    copy.sync_all()
}

/// Moves `from` into `dir`; where it is. On the same disk that is one
/// rename. To another disk it is copied whole first, and only then is each
/// thing that was copied, and has not changed since, taken from its old
/// place: a file someone added or changed meanwhile stays there.
pub fn move_into(
    from: &Path,
    dir: &Path,
    stop: &AtomicBool,
    copied: &mut dyn FnMut(u64),
) -> io::Result<PathBuf> {
    let name = from.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let folder = fs::symlink_metadata(from)?.is_dir();
    fs::create_dir_all(dir)?;
    let parent = from.parent().ok_or(io::ErrorKind::InvalidInput)?;
    if fs::canonicalize(parent)? == fs::canonicalize(dir)? {
        return Ok(from.to_owned());
    }
    match first_free(dir, name, folder, |to| rename_free(from, to)) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        done => return done,
    }
    let (to, taken) = copy_whole(from, dir, stop, copied)?;
    let mut changed = false;
    // The files before the folders they lie in; a folder that still holds
    // something is refused by the kernel and stays.
    for old in taken.iter().rev() {
        let gone = match old.folder {
            true => fs::remove_dir(&old.path),
            false if old.same() => fs::remove_file(&old.path),
            false => Err(io::ErrorKind::Other.into()),
        };
        changed |= gone.is_err();
    }
    if changed {
        eprintln!(
            "edel-shell-ui: {} is copied, and what could not be taken from its old place stays there",
            from.display()
        );
    }
    Ok(to)
}

/// `path` with every byte a web address cannot hold as `%XX`, as the trash
/// and the clipboard write paths.
fn encode(path: &OsStr) -> String {
    let mut out = String::new();
    for &b in path.as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn decode(text: &str) -> Option<OsString> {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let digit = |b: Option<u8>| (b? as char).to_digit(16);
            let (high, low) = (digit(bytes.next())?, digit(bytes.next())?);
            out.push((high * 16 + low) as u8);
        } else {
            out.push(b);
        }
    }
    (!out.contains(&0)).then(|| OsString::from_vec(out))
}

/// `paths` as the clipboard's `text/uri-list`.
pub fn uri_list(paths: &[PathBuf]) -> String {
    let line = |p: &PathBuf| format!("file://{}\r\n", encode(p.as_os_str()));
    paths.iter().map(line).collect()
}

/// This computer's files in a `text/uri-list`; other lines are left out,
/// and so is a path that climbs with `..`.
pub fn from_uri_list(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let rest = line.trim_end().strip_prefix("file://")?;
            let rest = rest.strip_prefix("localhost").unwrap_or(rest);
            let path = PathBuf::from(decode(rest)?);
            let plain = path.is_absolute() && !path.components().any(|c| c == Component::ParentDir);
            plain.then_some(path)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHEN: &str = "2026-12-24T21:05:09";

    /// A folder of a test's own, gone when the test is over.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir =
                std::env::temp_dir().join(format!("edel-files-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }
        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }
        fn read(&self, name: &str) -> String {
            fs::read_to_string(self.0.join(name)).unwrap()
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    static GO: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_new_thing_never_takes_a_taken_name() {
        let d = Dir::new("new");
        for name in ["Letter.txt", "Letter 2.txt", "Letter 3.txt"] {
            assert_eq!(new_file(&d.0, "Letter.txt").unwrap(), d.0.join(name));
        }
        new_folder(&d.0, "v1.2").unwrap();
        assert_eq!(new_folder(&d.0, "v1.2").unwrap(), d.0.join("v1.2 2"));
        let long = "é".repeat(127);
        new_file(&d.0, &long).unwrap();
        let second = new_file(&d.0, &long).unwrap();
        assert!(second.to_str().unwrap().ends_with("é 2"));
    }

    #[test]
    fn a_name_that_is_taken_or_bad_is_refused() {
        let d = Dir::new("rename");
        let a = d.write("a", "one");
        d.write("b", "two");
        let taken = rename(&a, "b").unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!((d.read("a"), d.read("b")), ("one".into(), "two".into()));
        assert!(rename(&a, "../c").is_err());
        assert_eq!(rename(&a, "a").unwrap(), a);
        assert_eq!(rename(&a, "c").unwrap(), d.0.join("c"));
        for (name, why) in [
            (" ", BadName::Empty),
            ("..", BadName::Slash),
            ("a/b", BadName::Slash),
            (&"x".repeat(256), BadName::TooLong),
        ] {
            assert_eq!(check_name(name), Err(why));
        }
    }

    #[test]
    fn the_trash_keeps_both_of_two_same_names_and_gives_them_back() {
        let d = Dir::new("trash");
        let trash = d.0.join("Trash");
        let one = to_trash(&d.write("50% done.txt", "one"), &trash, WHEN).unwrap();
        let two = to_trash(&d.write("50% done.txt", "two"), &trash, WHEN).unwrap();
        let note = d.read("Trash/info/50% done.txt.trashinfo");
        assert!(note.starts_with("[Trash Info]\nPath=/"), "{note}");
        assert!(note.contains("/50%25%20done.txt\nDeletionDate=2026-12-24T21:05:09\n"));
        assert_eq!(d.read("Trash/files/50% done 2.txt"), "two");
        assert_eq!(put_back(&two).unwrap(), d.0.join("50% done.txt"));
        assert_eq!(put_back(&one).unwrap(), d.0.join("50% done 2.txt"));
        assert_eq!(d.read("50% done.txt"), "two");
        assert_eq!(d.read("50% done 2.txt"), "one");
        assert_eq!(fs::read_dir(trash.join("info")).unwrap().count(), 0);
        assert!(put_back(&one).is_err(), "put back twice");
    }

    #[test]
    fn a_note_left_without_its_file_takes_the_name_too() {
        let d = Dir::new("note");
        d.write("Trash/info/a.trashinfo", "someone's");
        let gone = to_trash(&d.write("a", "mine"), &d.0.join("Trash"), WHEN).unwrap();
        assert_eq!(gone.stored, d.0.join("Trash/files/a 2"));
        assert_eq!(d.read("Trash/info/a.trashinfo"), "someone's");
    }

    #[test]
    fn the_trash_is_the_persons_alone_as_the_portal_asks() {
        let d = Dir::new("closed");
        let trash = d.0.join("Trash");
        let mode = |dir: &str| fs::metadata(trash.join(dir)).unwrap().mode() & 0o7777;
        to_trash(&d.write("a", "a"), &trash, WHEN).unwrap();
        assert_eq!((mode("files"), mode("info")), (0o700, 0o700));
        // one left open by an earlier version is closed
        fs::set_permissions(trash.join("info"), fs::Permissions::from_mode(0o755)).unwrap();
        to_trash(&d.write("b", "b"), &trash, WHEN).unwrap();
        assert_eq!(mode("info"), 0o700);
    }

    #[test]
    fn a_file_the_trash_cannot_take_stays() {
        let d = Dir::new("stays");
        let file = d.write("a", "mine");
        d.write("Trash", "not a folder");
        assert!(to_trash(&file, &d.0.join("Trash"), WHEN).is_err());
        assert_eq!(d.read("a"), "mine");
    }

    #[test]
    fn a_copy_is_whole_and_beside_what_was_there() {
        let d = Dir::new("copy");
        d.write("in/tree/x/deep.txt", "deep");
        let run = d.write("in/tree/run", "#!/bin/sh");
        fs::set_permissions(&run, fs::Permissions::from_mode(0o755)).unwrap();
        symlink("nowhere", d.0.join("in/tree/link")).unwrap();
        d.write("out/tree/kept", "kept");
        let mut bytes = 0;
        let to = copy_into(&d.0.join("in/tree"), &d.0.join("out"), &GO, &mut |n| {
            bytes += n
        });
        assert_eq!(to.unwrap(), d.0.join("out/tree 2"));
        assert_eq!(bytes, 13);
        assert_eq!(d.read("out/tree 2/x/deep.txt"), "deep");
        assert_eq!(d.read("out/tree/kept"), "kept");
        let mode = |p: &str| fs::metadata(d.0.join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode("out/tree 2/run"), 0o755);
        let link = fs::read_link(d.0.join("out/tree 2/link")).unwrap();
        assert_eq!(link, Path::new("nowhere"));
        assert!(run.exists());
    }

    #[test]
    fn a_stopped_or_failed_copy_leaves_nothing() {
        let d = Dir::new("stop");
        let file = d.write("in/a", "a");
        let out = Dir::new("stop-out");
        let stop = AtomicBool::new(true);
        let end = copy_into(&file, &out.0, &stop, &mut |_| {}).unwrap_err();
        assert_eq!(end.kind(), io::ErrorKind::Interrupted);
        let _socket = std::os::unix::net::UnixListener::bind(d.0.join("in/socket")).unwrap();
        assert!(copy_into(&d.0.join("in"), &out.0, &GO, &mut |_| {}).is_err());
        assert!(out.names().is_empty(), "{:?}", out.names());
    }

    #[test]
    fn a_folder_never_goes_into_itself() {
        let d = Dir::new("itself");
        d.write("a/b/c", "c");
        let (a, b) = (d.0.join("a"), d.0.join("a/b"));
        assert!(copy_into(&a, &b, &GO, &mut |_| {}).is_err());
        assert!(move_into(&a, &b, &GO, &mut |_| {}).is_err());
        assert_eq!(d.read("a/b/c"), "c");
        assert_eq!(fs::read_dir(&b).unwrap().count(), 1);
    }

    #[test]
    fn a_move_keeps_both_names_and_stays_put_in_its_own_folder() {
        let d = Dir::new("move");
        let a = d.write("in/a.txt", "new");
        d.write("out/a.txt", "old");
        let stays = move_into(&a, &d.0.join("in"), &GO, &mut |_| {}).unwrap();
        assert_eq!(stays, a);
        let to = move_into(&a, &d.0.join("out"), &GO, &mut |_| {}).unwrap();
        assert_eq!(to, d.0.join("out/a 2.txt"));
        assert_eq!((d.read("out/a.txt"), a.exists()), ("old".into(), false));
    }

    /// `/dev/shm` is another file system than the temporary folder on the
    /// machines the tests run on; where it is not, the plain move is tested
    /// twice.
    #[test]
    fn a_move_to_another_disk_takes_the_old_one_away_last() {
        let d = Dir::new("disk");
        let other = PathBuf::from(format!("/dev/shm/edel-files-{}", std::process::id()));
        if fs::create_dir_all(&other).is_err() {
            return;
        }
        d.write("tree/x/a", "a");
        let trash = to_trash(&d.0.join("tree/x/a"), &other.join("Trash"), WHEN);
        if let Ok(gone) = &trash {
            put_back(gone).unwrap();
        }
        assert_eq!(d.read("tree/x/a"), "a", "the trash of another disk");
        let to = move_into(&d.0.join("tree"), &other.join("out"), &GO, &mut |_| {}).unwrap();
        let moved = fs::read_to_string(to.join("x/a"));
        let _ = fs::remove_dir_all(&other);
        assert_eq!(moved.unwrap(), "a");
        assert!(d.names().is_empty(), "{:?}", d.names());
    }

    #[test]
    fn the_clipboard_list_reads_back() {
        let paths = vec![PathBuf::from("/home/a/é 1%.txt"), PathBuf::from("/b")];
        let text = uri_list(&paths);
        assert_eq!(text, "file:///home/a/%C3%A9%201%25.txt\r\nfile:///b\r\n");
        assert_eq!(from_uri_list(&text), paths);
        let odd = "# note\r\nhttps://a/b\nfile:///a/%2E%2E/b\nfile:///a%0\nfile:///a%00b\n";
        assert!(from_uri_list(odd).is_empty());
    }
}

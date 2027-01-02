//! The careful steps every change of files is made of. Their promises, after
//! those of Strata's file work (docs/SPIKE-files-app.md):
//!
//! - nothing that is at a name is ever overwritten: [`place`] refuses, and
//!   only [`rewrite`] puts a picture in its own place, turned;
//! - a copy has its name only once it is whole: it grows under a hidden name;
//! - what was moved to another disk is deleted only where the copy is on that
//!   disk, and only while it still is what was copied.
//!
//! Folders are walked by open handles and never through links, so a folder
//! swapped for a link in the middle leads nowhere.

use std::collections::BTreeSet;
use std::ffi::{CString, OsStr, OsString};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use rustix::fs::{self, AtFlags, FileType, Mode, OFlags, RenameFlags, Stat};
use rustix::io::Errno;

/// Why something stayed as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    System(Errno),
    /// The person said stop.
    Stopped,
    /// Something else has the name.
    Taken,
    /// It is not what it was a moment ago.
    Changed,
    /// Neither a file, a folder nor a link.
    Special,
    /// A link, where no links can be kept.
    NoLinks,
    IntoItself,
    /// Two names of one file.
    SameFile,
    /// This disk has no Trash of the person's.
    NoTrash,
    NoRoom,
    BadName,
    /// The folder holds files that were not moved.
    NotEmpty,
    /// It wants a password, or another one.
    Locked,
    /// It is locked in a way we cannot open.
    LockedForUs,
    /// An archive that cannot be read to its end.
    Broken,
    /// The program for archives is not on this machine.
    NoTool,
    /// The disk keeps no tags.
    NoTags,
    /// A picture of a kind we cannot change.
    NoPicture,
    /// It is no bigger than what it was to be made.
    SmallAlready,
}

impl From<Errno> for Why {
    fn from(error: Errno) -> Why {
        match error {
            Errno::EXIST | Errno::NOTEMPTY => Why::Taken,
            Errno::NOSPC | Errno::DQUOT => Why::NoRoom,
            Errno::NAMETOOLONG | Errno::ILSEQ => Why::BadName,
            other => Why::System(other),
        }
    }
}

impl Why {
    /// Nothing after this can go better.
    pub fn ends_all(self) -> bool {
        matches!(
            self,
            Why::Stopped
                | Why::NoRoom
                | Why::System(Errno::ROFS | Errno::NODEV | Errno::NXIO | Errno::NOTCONN)
        )
    }
}

type Done<T = ()> = Result<T, Why>;

/// How far a job is, and the person's word to stop or to wait.
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
    pub stop: AtomicBool,
    pub pause: AtomicBool,
    /// For a job that takes turns with others, and its number.
    pub turn: Option<(Arc<Turns>, u64)>,
}

/// Stands still in the middle, for a picture.
#[cfg(test)]
pub static HOLD: AtomicBool = AtomicBool::new(false);

/// Long jobs go one at a time, the oldest first. One that is paused or asks
/// lets the next go on.
#[derive(Debug, Default)]
pub struct Turns {
    /// Whose turn it is, and who waits.
    state: Mutex<(Option<u64>, BTreeSet<u64>)>,
    free: Condvar,
}

impl Turns {
    fn state(&self) -> MutexGuard<'_, (Option<u64>, BTreeSet<u64>)> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before its thread starts, so that the order is the person's.
    pub fn line_up(&self, number: u64) {
        self.state().1.insert(number);
    }
}

impl Progress {
    /// Waits for its turn, or until it is stopped.
    pub fn take_turn(&self) {
        let Some((turns, me)) = &self.turn else {
            return;
        };
        let mut state = turns.state();
        state.1.insert(*me);
        while !self.stop.load(Relaxed) {
            if state.0.is_none() && state.1.first() == Some(me) {
                state.0 = Some(*me);
                break;
            }
            // Not for ever: nobody wakes it when it is stopped.
            let wait = std::time::Duration::from_millis(100);
            let woken = turns.free.wait_timeout(state, wait);
            state = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        state.1.remove(me);
        turns.free.notify_all();
    }

    pub fn give_turn(&self) {
        let Some((turns, me)) = &self.turn else {
            return;
        };
        let mut state = turns.state();
        if state.0 == Some(*me) {
            state.0 = None;
            turns.free.notify_all();
        }
    }

    /// Whether another job is before it.
    pub fn waits(&self) -> bool {
        let me = self.turn.as_ref();
        me.is_some_and(|(turns, me)| turns.state().0.is_some_and(|now| now != *me))
    }

    pub fn check(&self) -> Done {
        #[cfg(test)]
        while HOLD.load(Relaxed) && !self.stop.load(Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if self.pause.load(Relaxed) {
            self.give_turn();
            while self.pause.load(Relaxed) && !self.stop.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            self.take_turn();
        }
        if self.stop.load(Relaxed) {
            Err(Why::Stopped)
        } else {
            Ok(())
        }
    }

    pub fn set(&self, bytes: u64) {
        self.done.store(bytes, Relaxed);
    }

    fn add(&self, bytes: u64) {
        self.done.fetch_add(bytes, Relaxed);
    }
}

/// What tells one file from another, and from itself after a change. A
/// folder is itself whatever is put into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Same {
    dev: u64,
    ino: u64,
    kind: u32,
    size: u64,
    changed: (i64, i64),
}

impl Same {
    // The kernel's types differ from one processor to another.
    #[allow(clippy::unnecessary_cast)]
    pub fn of(stat: &Stat) -> Same {
        let folder = is_folder(stat);
        Same {
            dev: stat.st_dev as u64,
            ino: stat.st_ino as u64,
            kind: stat.st_mode as u32 & 0o170000,
            size: if folder { 0 } else { stat.st_size as u64 },
            changed: if folder {
                (0, 0)
            } else {
                (stat.st_mtime as i64, stat.st_mtime_nsec as i64)
            },
        }
    }

    pub fn at(path: &Path) -> Done<Same> {
        let (dir, name) = Dir::over(path)?;
        Ok(Same::of(&dir.look(&name)?))
    }

    /// The same file, whatever was written into it.
    pub fn is_file_of(&self, other: &Same) -> bool {
        (self.dev, self.ino, self.kind) == (other.dev, other.ino, other.kind)
    }
}

pub fn is_folder(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::Directory
}

/// An open folder.
pub struct Dir(OwnedFd);

impl AsFd for Dir {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

const FOLDER: OFlags = OFlags::RDONLY
    .union(OFlags::DIRECTORY)
    .union(OFlags::CLOEXEC);

impl Dir {
    pub fn open(path: &Path) -> Done<Dir> {
        Ok(Dir(fs::open(path, FOLDER, Mode::empty())?))
    }

    /// The folder `path` is in, and its name there.
    pub fn over(path: &Path) -> Done<(Dir, OsString)> {
        let name = path.file_name().ok_or(Why::BadName)?;
        let over = path.parent().filter(|over| !over.as_os_str().is_empty());
        Ok((
            Dir::open(over.unwrap_or(Path::new(".")))?,
            name.to_os_string(),
        ))
    }

    /// A folder inside, never through a link.
    pub fn inside(&self, name: &OsStr) -> Done<Dir> {
        Ok(Dir(fs::openat(
            &self.0,
            name,
            FOLDER | OFlags::NOFOLLOW,
            Mode::empty(),
        )?))
    }

    pub fn look(&self, name: &OsStr) -> Done<Stat> {
        Ok(fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?)
    }

    pub fn stat(&self) -> Done<Stat> {
        Ok(fs::fstat(&self.0)?)
    }

    pub fn names(&self) -> Done<Vec<OsString>> {
        let mut names = Vec::new();
        for one in fs::Dir::read_from(&self.0)? {
            let one = one?;
            let name = one.file_name().to_bytes();
            if name != b"." && name != b".." {
                names.push(OsString::from_vec(name.to_vec()));
            }
        }
        Ok(names)
    }

    pub fn make(&self, name: &OsStr, mode: u32) -> Done {
        Ok(fs::mkdirat(&self.0, name, Mode::from_raw_mode(mode))?)
    }

    /// Makes an empty file, or refuses where the name is taken.
    pub fn make_file(&self, name: &OsStr, mode: u32) -> Done<OwnedFd> {
        let how =
            OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
        Ok(fs::openat(&self.0, name, how, Mode::from_raw_mode(mode))?)
    }

    /// Takes the name off one file, link or empty folder.
    fn unlink(&self, name: &OsStr, folder: bool) -> Done {
        let how = if folder {
            AtFlags::REMOVEDIR
        } else {
            AtFlags::empty()
        };
        Ok(fs::unlinkat(&self.0, name, how)?)
    }

    /// All that was written to this disk is on it. An error of an earlier
    /// write is told here, which is why the folder is opened before.
    pub fn sync(&self) -> Done {
        fs::syncfs(&self.0)?;
        // FAT and exFAT have only handed it to the disk by now, which may
        // keep it in its own memory: a USB disk pulled out would lose it.
        // Asked for a folder they tell the disk to write it down too.
        match fs::fsync(&self.0) {
            Err(error @ (Errno::IO | Errno::NOSPC | Errno::DQUOT)) => Err(error.into()),
            // Not every server can be asked.
            _ => Ok(()),
        }
    }

    /// Whether another computer or a program keeps the files, where a
    /// write's error comes only when each file is asked.
    fn is_far(&self) -> bool {
        // FUSE, NFS, CIFS, SMB2.
        let far = [0x6573_5546, 0x6969, 0xff53_4d42, 0xfe53_4d42];
        fs::fstatfs(&self.0).is_ok_and(|of| far.contains(&(of.f_type as u64 & 0xffff_ffff)))
    }
}

/// Gives what is at `name` the name `to` in the folder `over`, and never
/// overwrites: [`Why::Taken`] where something has it. On another disk it is
/// `System(XDEV)`, and nothing happened.
pub fn place(dir: &Dir, name: &OsStr, over: &Dir, to: &OsStr) -> Done {
    match fs::renameat_with(dir, name, over, to, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(()),
        // Not every disk or server knows "but do not replace".
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => place_by_hand(dir, name, over, to),
        Err(error) => Err(error.into()),
    }
}

/// The same with older means: a second name for a file, and for a folder a
/// plain rename, which replaces nothing but an empty folder.
fn place_by_hand(dir: &Dir, name: &OsStr, over: &Dir, to: &OsStr) -> Done {
    if is_folder(&dir.look(name)?) {
        if over.look(to).is_ok() {
            return Err(Why::Taken);
        }
        return Ok(fs::renameat(dir, name, over, to)?);
    }
    match fs::linkat(dir, name, over, to, AtFlags::empty()) {
        Ok(()) => {
            let there = Same::of(&over.look(to)?);
            if !there.is_file_of(&Same::of(&dir.look(name)?)) {
                return Err(Why::Changed);
            }
            return dir.unlink(name, false);
        }
        Err(error @ (Errno::EXIST | Errno::XDEV)) => return Err(error.into()),
        Err(_) => {}
    }
    // No second names either (a server's folder). The name is taken with an
    // empty file of ours, and only that is renamed over. Between the look
    // and the rename another program could still write into it.
    let mine = fs::fstat(&over.make_file(to, 0o600)?)?;
    let there = over.look(to)?;
    if there.st_size != 0 || !Same::of(&there).is_file_of(&Same::of(&mine)) {
        return Err(Why::Taken);
    }
    fs::renameat(dir, name, over, to).map_err(|error| {
        let _ = over.unlink(to, false);
        error.into()
    })
}

/// What was copied, to delete just that after a move.
#[derive(Debug)]
pub struct Copied {
    name: OsString,
    same: Same,
    inside: Vec<Copied>,
}

/// One copying: what it could not do, by the path it had.
pub struct Copying<'p> {
    pub progress: &'p Progress,
    /// A move: what changes under the reading may not count as copied.
    pub strict: bool,
    pub left: Vec<(PathBuf, Why)>,
}

impl Copying<'_> {
    /// Copies `name` with all inside to `to`, a new name in `over`. `at` is
    /// its path, for the person. What cannot be read is noted and left out;
    /// an error means that nothing whole came of it.
    pub fn copy(
        &mut self,
        dir: &Dir,
        name: &OsStr,
        over: &Dir,
        to: &OsStr,
        at: &Path,
    ) -> Done<Copied> {
        self.progress.check()?;
        let stat = dir.look(name)?;
        let (same, mut inside) = (Same::of(&stat), Vec::new());
        match FileType::from_raw_mode(stat.st_mode) {
            FileType::RegularFile => self.copy_file(dir, name, &same, over, to)?,
            FileType::Symlink => {
                let target =
                    fs::readlinkat(dir, name, Vec::new()).map_err(|error| match error {
                        Errno::NOSYS | Errno::NOTSUP => Why::NoLinks,
                        other => other.into(),
                    })?;
                match fs::symlinkat(target.as_c_str(), over, to) {
                    // Some servers make it and then fail to say so.
                    Err(Errno::IO) if over.is_far() => {
                        over.look(to).map_err(|_| Why::NoLinks)?;
                    }
                    // A camera's card says "not allowed".
                    Err(Errno::PERM | Errno::NOTSUP | Errno::NOSYS) => return Err(Why::NoLinks),
                    done => done?,
                }
                let _ = fs::utimensat(over, to, &times(&stat), AtFlags::SYMLINK_NOFOLLOW);
            }
            FileType::Directory => {
                let from = dir.inside(name)?;
                if Same::of(&from.stat()?) != same {
                    return Err(Why::Changed);
                }
                over.make(to, 0o700)?;
                let into = over.inside(to)?;
                for one in from.names()? {
                    let path = at.join(&one);
                    match self.copy(&from, &one, &into, &one, &path) {
                        Ok(copied) => inside.push(copied),
                        Err(why) if why.ends_all() => return Err(why),
                        Err(why) => self.left.push((path, why)),
                    }
                }
                // Last, as a folder may be one that allows no new files.
                dress(&from, &into, &stat);
            }
            _ => return Err(Why::Special),
        }
        Ok(Copied {
            name: name.to_os_string(),
            same,
            inside,
        })
    }

    fn copy_file(&self, dir: &Dir, name: &OsStr, same: &Same, over: &Dir, to: &OsStr) -> Done {
        // Never waits, should it have become a pipe.
        let how = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let from = fs::openat(dir, name, how, Mode::empty())?;
        let stat = fs::fstat(&from)?;
        if !Same::of(&stat).is_file_of(same) {
            return Err(Why::Changed);
        }
        let into = over.make_file(to, 0o600)?;
        let written = self.fill(&from, &into, stat.st_size as u64).and_then(|()| {
            let now = fs::fstat(&from)?;
            if self.strict && Same::of(&now) != *same {
                return Err(Why::Changed);
            }
            if fs::fstat(&into)?.st_size != stat.st_size {
                return Err(Why::Changed);
            }
            dress(&from, &into, &stat);
            if over.is_far() {
                fs::fsync(&into)?;
            }
            Ok(())
        });
        if written.is_err() {
            // Half a file is worse than none; the name is ours.
            let _ = over.unlink(to, false);
        }
        written
    }

    /// The bytes, as the disk can do it best: shared where it can share
    /// them, and holes stay holes.
    fn fill(&self, from: &OwnedFd, into: &OwnedFd, size: u64) -> Done {
        if fs::ioctl_ficlone(into, from).is_ok() {
            self.progress.add(size);
            return Ok(());
        }
        let (mut at, mut written, mut buffer) = (0, 0, Vec::new());
        while at < size {
            let start = match fs::seek(from, fs::SeekFrom::Data(at)) {
                Ok(start) => start.min(size),
                // Nothing but a hole from here.
                Err(Errno::NXIO) => size,
                Err(_) => at,
            };
            let end = match fs::seek(from, fs::SeekFrom::Hole(start)) {
                Ok(end) if end > start => end.min(size),
                _ => size,
            };
            self.progress.add(start - at);
            at = start;
            while at < end {
                self.progress.check()?;
                let some = self.some(from, into, at, end - at, &mut buffer)?;
                if some == 0 {
                    // It became shorter.
                    return Err(Why::Changed);
                }
                at += some;
                written = at;
                self.progress.add(some);
            }
        }
        if written < size {
            fs::ftruncate(into, size)?;
        }
        Ok(())
    }

    fn some(
        &self,
        from: &OwnedFd,
        into: &OwnedFd,
        at: u64,
        most: u64,
        buffer: &mut Vec<u8>,
    ) -> Done<u64> {
        if buffer.is_empty() {
            let (mut read, mut write) = (at, at);
            let most = most.min(8 << 20) as usize;
            match fs::copy_file_range(from, Some(&mut read), into, Some(&mut write), most) {
                Ok(some) if some > 0 => return Ok(some as u64),
                Err(error @ (Errno::NOSPC | Errno::DQUOT | Errno::IO | Errno::FBIG)) => {
                    return Err(error.into());
                }
                // By hand then, for the rest of this file.
                _ => buffer.resize(1 << 20, 0),
            }
        }
        let most = buffer.len().min(most as usize);
        // A file on some servers can only be read, or written, from its start
        // to its end, so where in it cannot be said, and needs no saying.
        let read = retry(|| match rustix::io::pread(from, &mut buffer[..most], at) {
            Err(Errno::SPIPE) => rustix::io::read(from, &mut buffer[..most]),
            done => done,
        })?;
        let mut done = 0;
        while done < read {
            let (rest, at) = (&buffer[done..read], at + done as u64);
            done += retry(|| match rustix::io::pwrite(into, rest, at) {
                Err(Errno::SPIPE) => rustix::io::write(into, rest),
                done => done,
            })?;
        }
        Ok(read as u64)
    }
}

fn retry<T>(mut what: impl FnMut() -> rustix::io::Result<T>) -> Done<T> {
    loop {
        match what() {
            Err(Errno::INTR) => {}
            done => return Ok(done?),
        }
    }
}

fn times(stat: &Stat) -> fs::Timestamps {
    let time = |sec, nsec| fs::Timespec {
        tv_sec: sec as _,
        tv_nsec: nsec as _,
    };
    fs::Timestamps {
        last_access: time(stat.st_atime, stat.st_atime_nsec),
        last_modification: time(stat.st_mtime, stat.st_mtime_nsec),
    }
}

/// Permissions, a person's own marks and the dates, as far as the disk
/// keeps them: a USB stick knows no permissions, and that stops no copy.
fn dress(from: &impl AsFd, into: &impl AsFd, stat: &Stat) {
    let mut list = vec![0; 64 << 10];
    if let Ok(length) = fs::flistxattr(from, &mut list[..]) {
        for name in list[..length].split(|b| *b == 0) {
            let kept = name.starts_with(b"user.") || name == b"system.posix_acl_access";
            let Some(name) = CString::new(name).ok().filter(|_| kept) else {
                continue;
            };
            let mut value = vec![0; 64 << 10];
            if let Ok(length) = fs::fgetxattr(from, &name, &mut value[..]) {
                let _ = fs::fsetxattr(into, &name, &value[..length], fs::XattrFlags::empty());
            }
        }
    }
    // Never the right to act as another person.
    let _ = fs::fchmod(into, Mode::from_raw_mode(stat.st_mode & 0o777));
    let _ = fs::futimens(into, &times(stat));
}

/// Writes `bytes` as the new file `name`, which is `like`'s in all else, and
/// is on the disk once this is done.
pub fn write_like(
    dir: &Dir,
    like: &OsStr,
    over: &Dir,
    name: &OsStr,
    bytes: &[u8],
) -> Done<OwnedFd> {
    use std::io::Write;
    let from = fs::openat(dir, like, OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())?;
    let mut into = std::fs::File::from(over.make_file(name, 0o600)?);
    into.write_all(bytes)
        .map_err(|error| Why::from(crate::trash::errno(&error)))?;
    dress(&from, &into, &fs::fstat(&from)?);
    fs::fsync(&into)?;
    Ok(into.into())
}

/// Puts `bytes` in the place of `was` in the file `name`, whole or not at
/// all: written beside as `way`, and on the disk before it has the name. The
/// one place where a name's file is replaced, and only by the same picture
/// turned.
pub fn rewrite(dir: &Dir, name: &OsStr, was: &Same, way: &OsStr, bytes: &[u8]) -> Done {
    // A file nobody may write is not changed, though its folder would let us.
    fs::accessat(dir, name, fs::Access::WRITE_OK, AtFlags::empty())?;
    let new = write_like(dir, name, dir, way, bytes)?;
    // It changed now, which who shows it small goes by.
    let now = fs::Timespec {
        tv_sec: 0,
        tv_nsec: fs::UTIME_NOW,
    };
    let _ = fs::futimens(
        &new,
        &fs::Timestamps {
            last_access: now,
            last_modification: now,
        },
    );
    drop(new);
    if Same::of(&dir.look(name)?) != *was {
        return Err(Why::Changed);
    }
    Ok(fs::renameat(dir, way, dir, name)?)
}

/// Deletes what was copied and nothing else: what changed, or came since,
/// stays and is noted.
pub fn remove_copied(dir: &Dir, copied: &Copied, at: &Path, left: &mut Vec<(PathBuf, Why)>) {
    let mut one = || -> Done {
        let stat = dir.look(&copied.name)?;
        if Same::of(&stat) != copied.same {
            return Err(Why::Changed);
        }
        if !is_folder(&stat) {
            return dir.unlink(&copied.name, false);
        }
        let inside = dir.inside(&copied.name)?;
        for one in &copied.inside {
            remove_copied(&inside, one, &at.join(&one.name), left);
        }
        dir.unlink(&copied.name, true).map_err(|why| {
            if why == Why::Taken {
                Why::NotEmpty
            } else {
                why
            }
        })
    };
    if let Err(why) = one() {
        left.push((at.to_path_buf(), why));
    }
}

/// Deletes for good, with all inside, on this disk only. `ours` are copies
/// that were never finished: their folders may be closed to us by now.
pub fn remove_all(dir: &Dir, name: &OsStr, ours: bool, progress: Option<&Progress>) -> Done {
    if let Some(progress) = progress {
        progress.check()?;
    }
    let stat = dir.look(name)?;
    if !is_folder(&stat) {
        return dir.unlink(name, false);
    }
    if stat.st_dev != dir.stat()?.st_dev {
        return Err(Why::System(Errno::BUSY));
    }
    if ours {
        let _ = fs::chmodat(dir, name, Mode::RWXU, AtFlags::empty());
    }
    let inside = dir.inside(name)?;
    let mut first = Ok(());
    for one in inside.names()? {
        match remove_all(&inside, &one, ours, progress) {
            Err(Why::Stopped) => return Err(Why::Stopped),
            done => first = first.and(done),
        }
    }
    first?;
    dir.unlink(name, true)
}

/// How many bytes a copy of these takes.
pub fn weigh(dir: &Dir, name: &OsStr, progress: &Progress) -> Done<u64> {
    progress.check()?;
    let stat = dir.look(name)?;
    if !is_folder(&stat) {
        return Ok(stat.st_size as u64);
    }
    let mut bytes = 0;
    if let Ok(inside) = dir.inside(name) {
        for one in inside.names()? {
            match weigh(&inside, &one, progress) {
                Err(Why::Stopped) => return Err(Why::Stopped),
                more => bytes += more.unwrap_or(0),
            }
        }
    }
    Ok(bytes)
}

/// Another spelling of a name's case on a disk that sees no difference
/// (a USB stick): the one rename whose target is taken, by itself. The
/// folder's list says so, as some disks number each spelling anew. It goes
/// by the free name `way`, because a disk may take the straight one for nothing
/// to do and say it is done.
pub fn respell(dir: &Dir, name: &OsStr, to: &OsStr, way: &OsStr) -> Done {
    let low = |name: &OsStr| name.to_string_lossy().to_lowercase();
    let alike = dir.names()?.into_iter().filter(|one| low(one) == low(to));
    if alike.collect::<Vec<_>>() != [name] {
        return Err(Why::Taken);
    }
    place(dir, name, dir, way)?;
    place(dir, way, dir, to).inspect_err(|_| {
        let _ = place(dir, way, dir, name);
    })
}

/// The ending of a file's name with its dot, ".tar.gz" whole; empty where it
/// has none.
pub fn ending(name: &OsStr) -> &[u8] {
    let bytes = name.as_bytes();
    let dot = |bytes: &[u8]| bytes.iter().rposition(|b| *b == b'.').filter(|at| *at > 0);
    let Some(at) = dot(bytes).filter(|at| bytes.len() - at <= 12) else {
        return &[];
    };
    let packed = [&b".gz"[..], b".xz", b".bz2", b".zst"].contains(&&bytes[at..]);
    let tar = packed && at > 4 && bytes[..at].ends_with(b".tar");
    &bytes[if tar { at - 4 } else { at }..]
}

/// `name` with a number before its ending, short enough for every disk.
pub fn numbered(name: &OsStr, number: u32) -> OsString {
    let bytes = name.as_bytes();
    let ending = ending(name);
    let stem = &bytes[..bytes.len() - ending.len()];
    let more = format!(" ({number})");
    let mut room = stem.len().min(255 - more.len() - ending.len());
    // Never half a letter.
    while room < stem.len() && room > 0 && stem[room] & 0xc0 == 0x80 {
        room -= 1;
    }
    OsString::from_vec([&stem[..room], more.as_bytes(), ending].concat())
}

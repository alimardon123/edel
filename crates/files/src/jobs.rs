//! What a person does with files, each as one job that runs beside the
//! window: it asks where a name is taken, says what stayed as it was, and
//! remembers every change, so that Undo is the same steps backwards.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use rustix::io::Errno;

use crate::disk::{self, Copying, Dir, Progress, Same, Why, is_folder, numbered, place};
use crate::trash::{self, Trashed};

#[derive(Debug, Clone, PartialEq)]
pub enum Job {
    Copy {
        what: Vec<PathBuf>,
        to: PathBuf,
    },
    Move {
        what: Vec<PathBuf>,
        to: PathBuf,
    },
    Rename {
        what: PathBuf,
        name: OsString,
    },
    NewFolder(PathBuf),
    NewFile(PathBuf),
    Trash(Vec<PathBuf>),
    /// From the Trash to where they were.
    Restore(Vec<PathBuf>),
    /// For good. Only ever after a question.
    Delete(Vec<PathBuf>),
    Undo(Vec<Change>),
}

/// One change that was made.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Made(PathBuf, Same),
    Moved { from: PathBuf, to: PathBuf },
    Trashed(Trashed),
}

/// The name is taken: `new` would come where `old` is.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub new: PathBuf,
    pub old: PathBuf,
    /// Two folders, which can become one.
    pub folders: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    KeepBoth,
    /// The old one goes to the Trash; of two folders one is made, and each
    /// file in both is asked about.
    Replace,
    Skip,
    Stop,
}

#[derive(Debug, Default)]
pub struct Report {
    /// In the order they were made.
    pub changes: Vec<Change>,
    pub left: Vec<(PathBuf, Why)>,
    pub stopped: bool,
}

type Ask<'a> = &'a mut dyn FnMut(&Question) -> Answer;
type Done<T = ()> = Result<T, Why>;

struct Work<'a> {
    progress: &'a Progress,
    ask: Ask<'a>,
    report: Report,
}

pub fn run(job: Job, progress: &Progress, ask: Ask<'_>) -> Report {
    let mut work = Work {
        progress,
        ask,
        report: Report::default(),
    };
    match job {
        Job::Copy { what, to } => work.bring(what, &to, false),
        Job::Move { what, to } => work.bring(what, &to, true),
        Job::Rename { what, name } => work.each(vec![what], |work, what| work.rename(what, &name)),
        Job::NewFolder(at) => work.each(vec![at], |work, at| work.create(at, true)),
        Job::NewFile(at) => work.each(vec![at], |work, at| work.create(at, false)),
        Job::Trash(what) => work.each(what, |work, what| {
            work.report.changes.push(Change::Trashed(trash::put(what)?));
            Ok(())
        }),
        Job::Restore(what) => work.each(what, |work, what| {
            let one = trash::from_item(what).ok_or(Why::Changed)?;
            trash::restore(&one)?;
            work.report.changes.push(Change::Moved {
                from: one.item,
                to: one.from,
            });
            Ok(())
        }),
        Job::Delete(what) => work.each(what, |work, what| match trash::from_item(what) {
            Some(one) => trash::forget(&one, work.progress),
            None => {
                let (dir, name) = Dir::over(what)?;
                disk::remove_all(&dir, &name, false, Some(work.progress))
            }
        }),
        Job::Undo(changes) => work.undo(changes),
    }
    work.report
}

impl Work<'_> {
    /// Each on its own: what one cannot do stops the others only where they
    /// could do no better.
    fn each(&mut self, what: Vec<PathBuf>, mut one: impl FnMut(&mut Self, &Path) -> Done) {
        let bytes = self.progress.total.load(Relaxed) > 0;
        if !bytes {
            self.progress.total.store(what.len() as u64, Relaxed);
        }
        for what in what {
            let done = self.progress.check().and_then(|()| one(self, &what));
            if !bytes {
                self.progress.done.fetch_add(1, Relaxed);
            }
            match done {
                Ok(()) => {}
                Err(Why::Stopped) => {
                    self.report.stopped = true;
                    return;
                }
                Err(why) => {
                    self.report.left.push((what, why));
                    if why.ends_all() {
                        self.report.stopped = true;
                        return;
                    }
                }
            }
        }
    }

    /// Copies or moves all of `what` into the folder `to`.
    fn bring(&mut self, what: Vec<PathBuf>, to: &Path, moving: bool) {
        let over = match Dir::open(to) {
            Ok(over) => over,
            Err(why) => return self.report.left.push((to.to_path_buf(), why)),
        };
        clean(&over);
        if let Err(why) = self.weigh(&what, to, &over, moving) {
            match why {
                Why::Stopped => self.report.stopped = true,
                why => self.report.left.push((to.to_path_buf(), why)),
            }
            return;
        }
        self.each(what, |work, what| {
            let (dir, name) = Dir::over(what)?;
            work.transfer(&dir, &name, what, &over, to, moving)
        });
        // A stick may be pulled out once the job says it is done.
        let far = |change: &Change| matches!(change, Change::Made(..));
        if self.report.changes.iter().any(far)
            && let Err(why) = over.sync()
        {
            self.report.left.push((to.to_path_buf(), why));
        }
    }

    /// Whether there is room, before a long copy starts.
    fn weigh(&mut self, what: &[PathBuf], to: &Path, over: &Dir, moving: bool) -> Done {
        let disk = over.stat()?.st_dev;
        let (mut all, mut new) = (0, 0);
        for what in what {
            let Ok((dir, name)) = Dir::over(what) else {
                continue;
            };
            let Ok(stat) = dir.look(&name) else { continue };
            if moving && stat.st_dev == disk {
                continue;
            }
            let bytes = match disk::weigh(&dir, &name, self.progress) {
                Err(Why::Stopped) => return Err(Why::Stopped),
                bytes => bytes.unwrap_or(0),
            };
            all += bytes;
            // On one disk the bytes may be shared, and take no room.
            new += if stat.st_dev == disk { 0 } else { bytes };
        }
        self.progress.total.store(all, Relaxed);
        match crate::places::room(to) {
            // A server that tells nothing says 0 of 0.
            Some((free, size)) if size > 0 && new > free => Err(Why::NoRoom),
            _ => Ok(()),
        }
    }

    /// One file or folder, to its name in `over`, whose path is `to`.
    fn transfer(
        &mut self,
        dir: &Dir,
        name: &OsStr,
        at: &Path,
        over: &Dir,
        to: &Path,
        moving: bool,
    ) -> Done {
        let stat = dir.look(name)?;
        let same = Same::of(&stat);
        let here = Same::of(&dir.stat()?) == Same::of(&over.stat()?);
        if here && moving {
            return Ok(());
        }
        if is_folder(&stat) {
            let whole = |path: &Path| {
                path.canonicalize()
                    .map_err(|error| Why::System(trash::errno(&error)))
            };
            if whole(to)?.starts_with(whole(at)?) {
                return Err(Why::IntoItself);
            }
        }
        let mut target = if here {
            free_name(over, name)?
        } else {
            name.to_os_string()
        };
        let replace = loop {
            let Ok(there) = over.look(&target) else {
                break None;
            };
            if Same::of(&there).is_file_of(&same) {
                return Err(Why::SameFile);
            }
            let folders = is_folder(&there) && is_folder(&stat);
            let question = Question {
                new: at.to_path_buf(),
                old: to.join(&target),
                folders,
            };
            match (self.ask)(&question) {
                Answer::KeepBoth => target = free_name(over, &target)?,
                Answer::Skip => return Ok(()),
                Answer::Stop => return Err(Why::Stopped),
                Answer::Replace if folders => {
                    return self.merge(dir, name, at, over, &question.old, moving);
                }
                Answer::Replace => break Some(Same::of(&there)),
            }
        };
        let new = to.join(&target);
        if moving {
            match self.put(dir, name, over, &new, replace) {
                Err(Why::System(Errno::XDEV)) => {}
                done => {
                    done?;
                    self.report.changes.push(Change::Moved {
                        from: at.to_path_buf(),
                        to: new,
                    });
                    return Ok(());
                }
            }
        }
        let own = Staged {
            over,
            name: hidden_name(),
        };
        let mut copying = Copying {
            progress: self.progress,
            strict: moving,
            left: Vec::new(),
        };
        let copied = copying.copy(dir, name, over, &own.name, at)?;
        self.report.left.append(&mut copying.left);
        self.progress.check()?;
        if stat.st_dev != over.stat()?.st_dev {
            // Whole on the disk before it has its name, should the plug be
            // pulled. On one disk that would only make a copy slower.
            over.sync()?;
        }
        match self.put(over, &own.name, over, &new, replace) {
            // Somebody took the name while the copy grew: both stay.
            Err(Why::Taken) => loop {
                target = free_name(over, &target)?;
                match place(over, &own.name, over, &target) {
                    Err(Why::Taken) => {}
                    done => {
                        done?;
                        return self.placed(dir, at, over, &to.join(&target), &copied, moving);
                    }
                }
            },
            done => done?,
        }
        self.placed(dir, at, over, &new, &copied, moving)
    }

    /// The copy has its name. A move now deletes what was copied, once the
    /// copy is on its disk for good.
    fn placed(
        &mut self,
        dir: &Dir,
        at: &Path,
        over: &Dir,
        new: &Path,
        copied: &disk::Copied,
        moving: bool,
    ) -> Done {
        let made = Change::Made(new.to_path_buf(), Same::at(new)?);
        if !moving {
            self.report.changes.push(made);
            return Ok(());
        }
        if let Err(why) = over.sync() {
            // Both stay.
            self.report.changes.push(made);
            return Err(why);
        }
        disk::remove_copied(dir, copied, at, &mut self.report.left);
        let from = at.to_path_buf();
        self.report.changes.push(Change::Moved {
            from,
            to: new.to_path_buf(),
        });
        Ok(())
    }

    /// Gives it the name `new` in `over`; what has it now, and is still what
    /// the person was asked about, goes to the Trash first and comes back
    /// where this fails. `System(XDEV)` where only a copy helps.
    fn put(
        &mut self,
        dir: &Dir,
        name: &OsStr,
        over: &Dir,
        new: &Path,
        replace: Option<Same>,
    ) -> Done {
        let target = new.file_name().ok_or(Why::BadName)?;
        let Some(same) = replace else {
            return place(dir, name, over, target);
        };
        if dir.look(name)?.st_dev != over.stat()?.st_dev {
            return Err(Why::System(Errno::XDEV));
        }
        if Same::of(&over.look(target)?) != same {
            return Err(Why::Changed);
        }
        let gone = trash::put(new)?;
        let done = place(dir, name, over, target);
        if done.is_ok() || trash::restore(&gone).is_err() {
            self.report.changes.push(Change::Trashed(gone));
        }
        done
    }

    /// Two folders become one: what only the new one has comes in, and what
    /// both have is asked about.
    fn merge(
        &mut self,
        dir: &Dir,
        name: &OsStr,
        at: &Path,
        over: &Dir,
        to: &Path,
        moving: bool,
    ) -> Done {
        let from = dir.inside(name)?;
        let into = over.inside(to.file_name().ok_or(Why::BadName)?)?;
        for one in from.names()? {
            let path = at.join(&one);
            match self.transfer(&from, &one, &path, &into, to, moving) {
                Err(why) if why.ends_all() => return Err(why),
                Err(why) => self.report.left.push((path, why)),
                Ok(()) => {}
            }
        }
        if moving {
            // Refuses while anything is in it.
            let _ = rustix::fs::unlinkat(dir, name, rustix::fs::AtFlags::REMOVEDIR);
        }
        Ok(())
    }

    fn rename(&mut self, what: &Path, name: &OsStr) -> Done {
        good_name(name)?;
        let (dir, old) = Dir::over(what)?;
        if old == name {
            return Ok(());
        }
        let done = place(&dir, &old, &dir, name);
        if done == Err(Why::Taken) {
            disk::respell(&dir, &old, name, &hidden_name())?
        } else {
            done?
        }
        let (from, to) = (what.to_path_buf(), what.with_file_name(name));
        self.report.changes.push(Change::Moved { from, to });
        Ok(())
    }

    fn create(&mut self, at: &Path, folder: bool) -> Done {
        let (dir, name) = Dir::over(at)?;
        good_name(&name)?;
        match folder {
            true => dir.make(&name, 0o777)?,
            false => drop(dir.make_file(&name, 0o666)?),
        }
        let same = Same::of(&dir.look(&name)?);
        self.report
            .changes
            .push(Change::Made(at.to_path_buf(), same));
        Ok(())
    }

    /// The last change first. What was made goes to the Trash rather than
    /// away, and what changed since stays.
    fn undo(&mut self, changes: Vec<Change>) {
        self.progress.total.store(changes.len() as u64, Relaxed);
        for change in changes.into_iter().rev() {
            let (at, done) = match change {
                Change::Made(at, same) => {
                    let done = Same::at(&at).and_then(|now| match now == same {
                        true => trash::put(&at).map(drop),
                        false => Err(Why::Changed),
                    });
                    (at, done)
                }
                Change::Moved { from, to } => (to.clone(), self.back(&to, &from)),
                Change::Trashed(one) => (one.from.clone(), trash::restore(&one)),
            };
            self.progress.done.fetch_add(1, Relaxed);
            match done {
                Ok(()) => {}
                Err(Why::Stopped) => {
                    self.report.stopped = true;
                    return;
                }
                Err(why) => self.report.left.push((at, why)),
            }
        }
        // An undone change is not itself one to undo.
        self.report.changes.clear();
    }

    /// Moves `at` back to `from`, to another disk by a copy where it must.
    fn back(&mut self, at: &Path, from: &Path) -> Done {
        if let Some(over) = from.parent() {
            // Its folder may have gone with it, in a merge.
            std::fs::create_dir_all(over).map_err(|error| Why::System(trash::errno(&error)))?;
        }
        let ((dir, name), (over, old)) = (Dir::over(at)?, Dir::over(from)?);
        let copied = match place(&dir, &name, &over, &old) {
            Err(Why::Taken) if at.parent() == from.parent() => {
                return disk::respell(&dir, &name, &old, &hidden_name());
            }
            Err(Why::System(Errno::XDEV)) => {
                let mut copying = Copying {
                    progress: self.progress,
                    strict: true,
                    left: Vec::new(),
                };
                let own = Staged {
                    over: &over,
                    name: hidden_name(),
                };
                let copied = copying.copy(&dir, &name, &over, &own.name, at)?;
                self.report.left.append(&mut copying.left);
                place(&over, &own.name, &over, &old)?;
                copied
            }
            done => return done,
        };
        over.sync()?;
        disk::remove_copied(&dir, &copied, at, &mut self.report.left);
        Ok(())
    }
}

/// A copy that has no name yet. Whatever happens, it does not stay.
struct Staged<'d> {
    over: &'d Dir,
    name: OsString,
}

impl Drop for Staged<'_> {
    fn drop(&mut self) {
        // Once it has its name there is nothing here any more.
        if self.over.look(&self.name).is_ok() {
            let _ = disk::remove_all(self.over, &self.name, true, None);
        }
    }
}

/// How a copy that is not whole yet is called.
pub const UNFINISHED: &str = ".edel-files-unfinished-";

/// How old such a copy is before it is taken for forgotten, in seconds.
const FORGOTTEN: i64 = 24 * 60 * 60;

/// Takes away what a copy left in `over` when the power went or the app was
/// ended: never one that an app still writes, nor a young one.
fn clean(over: &Dir) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs() as i64);
    for name in over.names().unwrap_or_default() {
        let Some(rest) = name.to_str().and_then(|name| name.strip_prefix(UNFINISHED)) else {
            continue;
        };
        let process = rest
            .split('-')
            .next()
            .and_then(|id| u32::from_str_radix(id, 16).ok());
        let Some(process) = process else { continue };
        let runs = Path::new("/proc").join(process.to_string()).exists();
        let old = over
            .look(&name)
            .is_ok_and(|stat| now - stat.st_ctime > FORGOTTEN);
        if !runs && old {
            let _ = disk::remove_all(over, &name, true, None);
        }
    }
}

fn hidden_name() -> OsString {
    use std::sync::atomic::AtomicU64;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_nanos() as u64);
    let next = NEXT.fetch_add(1, Relaxed);
    format!("{UNFINISHED}{:x}-{now:x}-{next}", std::process::id()).into()
}

fn free_name(over: &Dir, name: &OsStr) -> Done<OsString> {
    (2..)
        .map(|number| numbered(name, number))
        .find(|name| over.look(name).is_err())
        .ok_or(Why::Taken)
}

pub fn good_name(name: &OsStr) -> Done {
    let bytes = name.as_encoded_bytes();
    let bad = bytes.is_empty() || bytes == b"." || bytes == b".." || bytes.len() > 255;
    if bad || bytes.contains(&b'/') || bytes.contains(&0) {
        Err(Why::BadName)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests;

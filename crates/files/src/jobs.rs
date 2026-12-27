//! What a person does with files, each as one job that runs beside the
//! window: it asks where a name is taken, says what stayed as it was, and
//! remembers every change, so that Undo is the same steps backwards.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;

use rustix::io::Errno;

use crate::disk::{self, Copying, Dir, Progress, Same, Why, is_folder, numbered, place};
use crate::pack;
use crate::pdf;
use crate::photo;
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
    /// All or none.
    RenameAll(Vec<(PathBuf, OsString)>),
    /// Into a new zip file in the folder `to`.
    Pack {
        what: Vec<PathBuf>,
        to: PathBuf,
    },
    /// Beside the archive: the one thing in it, or a folder of its name.
    Unpack {
        what: PathBuf,
        password: Option<String>,
    },
    /// Each picture a quarter round.
    Turn {
        what: Vec<PathBuf>,
        right: bool,
    },
    /// A copy of each picture beside it, no longer than this many pixels.
    Shrink {
        what: Vec<PathBuf>,
        side: u32,
    },
    /// All their pages in this order, in a new file `to`.
    Join {
        what: Vec<PathBuf>,
        to: PathBuf,
    },
    NewFolder(PathBuf),
    NewFile(PathBuf),
    /// A link to `to` in the folder `over`, under its name.
    Link {
        over: PathBuf,
        to: PathBuf,
    },
    /// The link at `at` away, never what it points to.
    Unlink {
        at: PathBuf,
        to: PathBuf,
    },
    Trash(Vec<PathBuf>),
    /// From the Trash to where they were.
    Restore(Vec<PathBuf>),
    /// For good. Only ever after a question.
    Delete(Vec<PathBuf>),
    /// What it did can be undone in turn, which does it all again.
    Undo(Vec<Change>),
    /// An undo undone.
    Redo(Vec<Change>),
}

/// One change that was made.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Made(PathBuf, Same),
    Moved {
        from: PathBuf,
        to: PathBuf,
    },
    Trashed(Trashed),
    /// A picture, and what it is now.
    Turned {
        at: PathBuf,
        right: bool,
        now: Same,
    },
    /// A folder that was made again only for what came back into it.
    Reopened(PathBuf),
    Linked {
        at: PathBuf,
        to: PathBuf,
    },
    Unlinked {
        at: PathBuf,
        to: PathBuf,
    },
}

/// The name is taken: `new` would come where `old` is.
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub new: PathBuf,
    pub old: PathBuf,
    /// Two folders, which can become one.
    pub folders: bool,
    /// There is no Trash there, so the old one would be gone for good.
    pub for_good: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    KeepBoth,
    /// The old one goes to the Trash, or away where the question said so; of two folders one is made, and each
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
    /// Folders where a replaced file may go for good, as the person was told.
    for_good: HashSet<PathBuf>,
}

pub fn run(job: Job, progress: &Progress, ask: Ask<'_>) -> Report {
    let mut work = Work {
        progress,
        ask,
        report: Report::default(),
        for_good: HashSet::new(),
    };
    match job {
        Job::Copy { what, to } => work.bring(what, &to, false),
        Job::Move { what, to } => work.bring(what, &to, true),
        Job::Rename { what, name } => work.each(vec![what], |work, what| work.rename(what, &name)),
        Job::RenameAll(all) => work.rename_all(all),
        Job::Pack { what, to } => {
            let first = what.first().cloned().unwrap_or_default();
            work.each(vec![first], |work, _| work.pack(&what, &to));
        }
        Job::Unpack { what, password } => {
            work.each(vec![what], |work, what| {
                work.unpack(what, password.as_deref())
            });
        }
        Job::Turn { what, right } => work.each(what, |work, what| {
            // The picture a link leads to is turned, and the link stays.
            let at = what
                .canonicalize()
                .map_err(|error| Why::System(trash::errno(&error)))?;
            let was = Same::at(&at)?;
            work.turn(&at, right, was)
        }),
        Job::Shrink { what, side } => work.each(what, |work, what| work.shrink(what, side)),
        Job::Join { what, to } => work.each(vec![to], |work, to| work.join(&what, to)),
        Job::NewFolder(at) => work.each(vec![at], |work, at| work.create(at, true)),
        Job::NewFile(at) => work.each(vec![at], |work, at| work.create(at, false)),
        Job::Link { over, to } => work.each(vec![to], |work, to| {
            let (over_dir, name) = (Dir::open(&over)?, name_in(to)?);
            let name = match over_dir.look(name) {
                Ok(_) => free_name(&over_dir, name)?,
                Err(_) => name.to_os_string(),
            };
            work.link(&over.join(name), to)
        }),
        Job::Unlink { at, to } => work.each(vec![at], |work, at| work.unlink(at, &to)),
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
        Job::Undo(changes) | Job::Redo(changes) => work.undo(changes),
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
            let old = to.join(&target);
            let question = Question {
                new: at.to_path_buf(),
                for_good: !folders && !trash::there(&old),
                old,
                folders,
            };
            if question.for_good {
                self.for_good.insert(to.to_path_buf());
            }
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
        let gone = match trash::put(new) {
            Err(Why::NoTrash)
                if new
                    .parent()
                    .is_some_and(|over| self.for_good.contains(over)) =>
            {
                return replace_for_good(dir, name, over, target);
            }
            gone => gone?,
        };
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
            disk::respell(&dir, &old, name, &free_name(&dir, &old)?)?
        } else {
            done?
        }
        let (from, to) = (what.to_path_buf(), what.with_file_name(name));
        self.report.changes.push(Change::Moved { from, to });
        Ok(())
    }

    /// Where one has the name another wants, that one goes first; where they
    /// want each other's, one steps aside.
    fn rename_all(&mut self, all: Vec<(PathBuf, OsString)>) {
        let all: Vec<_> = all
            .into_iter()
            .filter(|(path, name)| path.file_name() != Some(name))
            .collect();
        self.progress.total.store(all.len() as u64, Relaxed);
        let mut now: Vec<PathBuf> = all.iter().map(|(path, _)| path.clone()).collect();
        let mut held: HashMap<PathBuf, usize> = now.iter().cloned().zip(0..).collect();
        let mut done = vec![false; all.len()];
        for first in 0..all.len() {
            let mut line = vec![first];
            while let Some(one) = line.last().copied() {
                if done[one] {
                    line.pop();
                    continue;
                }
                let to = all[one].0.with_file_name(&all[one].1);
                let ahead = held.get(&to).copied().filter(|other| *other != one);
                let result = match ahead {
                    Some(other) if !line.contains(&other) => {
                        line.push(other);
                        continue;
                    }
                    Some(other) => self.step_aside(&now[other]).map(|at| (other, at)),
                    None => self
                        .progress
                        .check()
                        .and_then(|()| self.rename(&now[one], &all[one].1))
                        .map(|()| (one, to)),
                };
                match result {
                    Ok((moved, at)) => {
                        held.remove(&now[moved]);
                        if ahead.is_none() {
                            done[one] = true;
                            line.pop();
                            self.progress.done.fetch_add(1, Relaxed);
                        }
                        now[moved] = at;
                    }
                    Err(why) => {
                        self.report.stopped = why == Why::Stopped;
                        // All that was done goes back, the last first.
                        for change in std::mem::take(&mut self.report.changes).into_iter().rev() {
                            if let Change::Moved { from, to } = change
                                && let Err(why) = self.back(&to, &from)
                            {
                                self.report.left.push((to, why));
                            }
                        }
                        if why != Why::Stopped {
                            self.report.left.push((all[one].0.clone(), why));
                        }
                        return;
                    }
                }
            }
        }
    }

    /// Gives `at` a free name, one a person can read should the power go.
    fn step_aside(&mut self, at: &Path) -> Done<PathBuf> {
        let (dir, name) = Dir::over(at)?;
        let free = free_name(&dir, &name)?;
        self.rename(at, &free)?;
        Ok(at.with_file_name(free))
    }

    fn pack(&mut self, what: &[PathBuf], to: &Path) -> Done {
        let first = what.first().ok_or(Why::Changed)?;
        // The folder all of them are in; found by a search, that may be far up.
        let from = first
            .ancestors()
            .skip(1)
            .find(|at| what.iter().all(|one| one.starts_with(at)))
            .ok_or(Why::Changed)?;
        let mut whole = 0;
        for one in what {
            let (dir, name) = Dir::over(one)?;
            whole += disk::weigh(&dir, &name, self.progress)?;
        }
        self.progress.total.store(whole, Relaxed);
        let over = Dir::open(to)?;
        let own = Staged {
            over: &over,
            name: hidden_name(),
        };
        pack::pack(from, what, &to.join(&own.name), self.progress)?;
        let mut name = match what {
            [one] if one.is_dir() => name_in(one)?.to_owned(),
            [one] => pack::stem(name_in(one)?),
            _ => from.file_name().unwrap_or(OsStr::new("Archive")).to_owned(),
        };
        name.push(".zip");
        self.settle(&over, &own.name, &over, to, name)
    }

    fn unpack(&mut self, what: &Path, password: Option<&str>) -> Done {
        let to = what.parent().ok_or(Why::Changed)?;
        let (over, archive) = Dir::over(what)?;
        let size = over.look(&archive)?.st_size as u64;
        self.progress.total.store(size, Relaxed);
        let own = Staged {
            over: &over,
            name: hidden_name(),
        };
        over.make(&own.name, 0o777)?;
        let without = pack::unpack(what, &to.join(&own.name), password, self.progress)?;
        let left = without
            .into_iter()
            .map(|name| (what.join(name), Why::NoLinks));
        self.report.left.extend(left);
        let inside = over.inside(&own.name)?;
        if let [one] = &inside.names()?[..] {
            match self.settle(&inside, one, &over, to, one.clone()) {
                // A folder nobody may write stays in the one we made.
                Err(Why::System(Errno::ACCESS)) => {}
                done => return done,
            }
        }
        self.settle(&over, &own.name, &over, to, pack::stem(&archive))
    }

    /// Gives what is whole its name in `to`, or one with a number.
    fn settle(&mut self, dir: &Dir, name: &OsStr, over: &Dir, to: &Path, new: OsString) -> Done {
        // A stick is often pulled out as soon as the work is done.
        over.sync()?;
        let mut free = new.clone();
        while let Err(why) = place(dir, name, over, &free) {
            if why != Why::Taken {
                return Err(why);
            }
            free = free_name(over, &new)?;
        }
        let at = to.join(free);
        let same = Same::at(&at)?;
        self.report.changes.push(Change::Made(at, same));
        Ok(())
    }

    fn turn(&mut self, at: &Path, right: bool, was: Same) -> Done {
        let (dir, name) = Dir::over(at)?;
        let own = Staged {
            over: &dir,
            name: hidden_name(),
        };
        let new = photo::turned(&photo::read(at)?, right)?;
        self.progress.check()?;
        disk::rewrite(&dir, &name, &was, &own.name, &new)?;
        let now = Same::of(&dir.look(&name)?);
        let at = at.to_path_buf();
        self.report.changes.push(Change::Turned { at, right, now });
        Ok(())
    }

    fn shrink(&mut self, what: &Path, side: u32) -> Done {
        let to = what.parent().ok_or(Why::Changed)?;
        let (over, name) = Dir::over(what)?;
        let own = Staged {
            over: &over,
            name: hidden_name(),
        };
        let small = photo::smaller(what, side)?;
        self.progress.check()?;
        disk::write_like(&over, &name, &over, &own.name, &small)?;
        let mut new = pack::stem(&name);
        new.push(format!(" {side}"));
        new.push(OsStr::from_bytes(disk::ending(&name)));
        self.settle(&over, &own.name, &over, to, new)
    }

    fn join(&mut self, what: &[PathBuf], new: &Path) -> Done {
        let to = new.parent().ok_or(Why::Changed)?;
        let over = Dir::open(to)?;
        let own = Staged {
            over: &over,
            name: hidden_name(),
        };
        let file = over.make_file(&own.name, 0o666)?;
        pdf::join(what, file.into(), self.progress)?;
        self.settle(&over, &own.name, &over, to, name_in(new)?.to_owned())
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
        let mut back = Vec::new();
        for change in changes.into_iter().rev() {
            let (at, done) = match change {
                Change::Made(at, same) => {
                    let done = Same::at(&at).and_then(|now| match now == same {
                        true => match trash::put(&at) {
                            // With nothing in it, nothing can be lost.
                            Err(Why::NoTrash) if is_empty(&at) => {
                                let (dir, name) = Dir::over(&at)?;
                                disk::remove_all(&dir, &name, false, None)
                            }
                            done => done.map(|one| back.push(Change::Trashed(one))),
                        },
                        false => Err(Why::Changed),
                    });
                    (at, done)
                }
                Change::Moved { from, to } => {
                    let gone = from.ancestors().skip(1).take_while(|over| !over.exists());
                    let mut gone: Vec<_> = gone.map(Path::to_path_buf).collect();
                    let done = self.back(&to, &from).map(|()| {
                        gone.reverse();
                        back.extend(gone.into_iter().map(Change::Reopened));
                        let (from, to) = (to.clone(), from);
                        back.push(Change::Moved { from, to });
                    });
                    (to, done)
                }
                Change::Turned { at, right, now } => {
                    let done = self.turn(&at, !right, now);
                    back.append(&mut self.report.changes);
                    (at, done)
                }
                Change::Reopened(at) => {
                    // One with something new in it stays.
                    let _ = std::fs::remove_dir(&at);
                    (at, Ok(()))
                }
                Change::Linked { at, to } => {
                    let done = self.unlink(&at, &to);
                    back.append(&mut self.report.changes);
                    (at, done)
                }
                Change::Unlinked { at, to } => {
                    let done = self.link(&at, &to);
                    back.append(&mut self.report.changes);
                    (at, done)
                }
                Change::Trashed(one) => {
                    let done = trash::restore(&one).and_then(|()| Same::at(&one.from));
                    let done = done.map(|same| back.push(Change::Made(one.from.clone(), same)));
                    (one.from, done)
                }
            };
            self.progress.done.fetch_add(1, Relaxed);
            match done {
                Ok(()) => {}
                Err(Why::Stopped) => {
                    self.report.stopped = true;
                    break;
                }
                Err(why) => self.report.left.push((at, why)),
            }
        }
        self.report.changes = back;
    }

    /// A name that is taken stays what it is: a link is never made over it.
    fn link(&mut self, at: &Path, to: &Path) -> Done {
        std::os::unix::fs::symlink(to, at).map_err(|error| Why::System(trash::errno(&error)))?;
        let (at, to) = (at.to_path_buf(), to.to_path_buf());
        self.report.changes.push(Change::Linked { at, to });
        Ok(())
    }

    fn unlink(&mut self, at: &Path, to: &Path) -> Done {
        if !std::fs::read_link(at).is_ok_and(|now| now == to) {
            return Err(Why::Changed);
        }
        std::fs::remove_file(at).map_err(|error| Why::System(trash::errno(&error)))?;
        let (at, to) = (at.to_path_buf(), to.to_path_buf());
        self.report.changes.push(Change::Unlinked { at, to });
        Ok(())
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
                let way = free_name(&dir, &name)?;
                return disk::respell(&dir, &name, &old, &way);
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

fn is_empty(at: &Path) -> bool {
    let of = std::fs::symlink_metadata(at);
    of.is_ok_and(|of| match of.is_dir() {
        true => std::fs::read_dir(at).is_ok_and(|mut all| all.next().is_none()),
        false => of.is_file() && of.len() == 0,
    })
}

/// The old one steps aside under a name a person can read, should this be cut
/// off, and is deleted once the new one has its place.
fn replace_for_good(dir: &Dir, name: &OsStr, over: &Dir, target: &OsStr) -> Done {
    let aside = free_name(over, target)?;
    place(over, target, over, &aside)?;
    if let Err(why) = place(dir, name, over, target) {
        let _ = place(over, &aside, over, target);
        return Err(why);
    }
    disk::remove_all(over, &aside, false, None)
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

/// How a copy that is not whole yet is called. Never what is only on its way
/// to a new name: [`clean`] takes such names away.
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

fn name_in(path: &Path) -> Done<&OsStr> {
    path.file_name().ok_or(Why::BadName)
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

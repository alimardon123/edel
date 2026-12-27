//! The Trash all Linux desktops share (freedesktop.org's Trash
//! specification 1.0): the home's for what is on its disk, one folder of the
//! person's at the top of every other disk. Nothing is ever copied into it,
//! so it is instant, and a disk without one says so instead of deleting.

use std::ffi::OsString;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType};

use crate::disk::{Dir, Same, Why, place};
use crate::places;

/// Something in the Trash.
#[derive(Debug, Clone, PartialEq)]
pub struct Trashed {
    /// Where it was.
    pub from: PathBuf,
    /// Where it is, and the note about it.
    pub item: PathBuf,
    note: PathBuf,
    same: Same,
}

/// A Trash folder; `top` is the disk's, whose notes hold paths from there.
struct Bin {
    at: PathBuf,
    top: Option<PathBuf>,
}

impl Bin {
    fn home() -> Bin {
        Bin {
            at: places::trash_folder(),
            top: None,
        }
    }

    /// The Trash at the top of the disk `path` is on.
    fn of_disk(path: &Path) -> Result<Bin, Why> {
        let over = path
            .parent()
            .ok_or(Why::NoTrash)?
            .canonicalize()
            .map_err(|_| Why::NoTrash)?;
        let disk = |at: &Path| rustix::fs::stat(at).map(|stat| stat.st_dev).ok();
        let mine = disk(&over);
        let top = over.ancestors().take_while(|at| disk(at) == mine).last();
        Ok(Bin::at_top(top.ok_or(Why::NoTrash)?))
    }

    /// The Trash of the disk whose top is `top`, there or not.
    fn at_top(top: &Path) -> Bin {
        let me = rustix::process::getuid().as_raw();
        // One an administrator made for everyone counts only where nobody
        // can take another's files out of it.
        let shared = top.join(".Trash");
        let safe = rustix::fs::lstat(&shared).is_ok_and(|stat| {
            FileType::from_raw_mode(stat.st_mode) == FileType::Directory
                && stat.st_mode & 0o1000 != 0
        });
        let at = match safe {
            true => shared.join(me.to_string()),
            false => top.join(format!(".Trash-{me}")),
        };
        let top = Some(top.to_path_buf());
        Bin { at, top }
    }

    /// Its two folders, made where they are not there yet.
    fn open(&self) -> Result<(Dir, Dir), Why> {
        use std::os::unix::fs::DirBuilderExt;
        let mut make = std::fs::DirBuilder::new();
        make.recursive(true).mode(0o700);
        for name in ["files", "info"] {
            make.create(self.at.join(name)).map_err(|_| Why::NoTrash)?;
        }
        if !self.is_ours() {
            return Err(Why::NoTrash);
        }
        Ok((
            Dir::open(&self.at.join("files"))?,
            Dir::open(&self.at.join("info"))?,
        ))
    }

    /// Another person's, or a link somewhere else, is no Trash of ours. The
    /// home's own may be a link its person made.
    fn is_ours(&self) -> bool {
        self.top.is_none()
            || rustix::fs::lstat(&self.at).is_ok_and(|stat| {
                FileType::from_raw_mode(stat.st_mode) == FileType::Directory
                    && stat.st_uid == rustix::process::getuid().as_raw()
            })
    }

    fn put(&self, path: &Path) -> Result<Trashed, Why> {
        let (files, info) = self.open()?;
        let (dir, name) = Dir::over(path)?;
        let same = Same::of(&dir.look(&name)?);
        let from = match &self.top {
            None => path.to_path_buf(),
            Some(top) => {
                let over = path
                    .parent()
                    .ok_or(Why::NoTrash)?
                    .canonicalize()
                    .map_err(|_| Why::NoTrash)?;
                over.join(&name)
                    .strip_prefix(top)
                    .map_err(|_| Why::NoTrash)?
                    .to_path_buf()
            }
        };
        let date = jiff::Zoned::now().strftime("%Y-%m-%dT%H:%M:%S");
        let note = format!(
            "[Trash Info]\nPath={}\nDeletionDate={date}\n",
            escaped(&from)
        );
        for number in 1.. {
            let own = match number {
                1 if name.len() < 240 => name.clone(),
                _ => short(&name, number),
            };
            let mut about = own.clone();
            about.push(".trashinfo");
            // The note first: its name is what keeps two programs apart.
            let file = match info.make_file(&about, 0o600) {
                Err(Why::Taken) => continue,
                file => file?,
            };
            let mut file = std::fs::File::from(file);
            let done = file.write_all(note.as_bytes()).map_err(|_| Why::NoRoom);
            let done = done.and_then(|()| place(&dir, &name, &files, &own));
            if let Err(why) = done {
                let _ = rustix::fs::unlinkat(&info, &about, AtFlags::empty());
                match why {
                    Why::Taken => continue,
                    why => return Err(why),
                }
            }
            return Ok(Trashed {
                from: path.to_path_buf(),
                item: self.at.join("files").join(&own),
                note: self.at.join("info").join(about),
                same,
            });
        }
        Err(Why::NoTrash)
    }
}

/// A shorter name with a number, so that the note's name fits too.
fn short(name: &std::ffi::OsStr, number: u32) -> OsString {
    let cut = name.to_string_lossy();
    let mut end = cut.len().min(200);
    while !cut.is_char_boundary(end) {
        end -= 1;
    }
    // A long name keeps its beginning; the note has it whole.
    let name = if name.len() < 240 {
        name.to_os_string()
    } else {
        OsString::from(&cut[..end])
    };
    if number == 1 {
        name
    } else {
        crate::disk::numbered(&name, number)
    }
}

/// Puts it into the Trash of its disk.
pub fn put(path: &Path) -> Result<Trashed, Why> {
    // What is in the Trash can only be deleted.
    if from_item(path).is_some() {
        return Err(Why::NoTrash);
    }
    match Bin::home().put(path) {
        // The same number of a disk does not promise the same disk, so the
        // rename itself says it.
        Err(Why::System(rustix::io::Errno::XDEV) | Why::NoTrash) => {}
        done => return done,
    }
    match Bin::of_disk(path)?.put(path) {
        Err(Why::System(rustix::io::Errno::XDEV)) => Err(Why::NoTrash),
        done => done,
    }
}

/// What is in the Trash of each disk but the home's, by whole paths.
pub fn on_disks() -> Vec<PathBuf> {
    in_tops(&places::tops())
}

fn in_tops(tops: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    // Where the home's Trash is itself the one at a disk's top.
    seen.extend(rustix::fs::stat(places::trash()).map(|stat| (stat.st_dev, stat.st_ino)));
    let mut out = Vec::new();
    for bin in tops.iter().map(|top| Bin::at_top(top)) {
        let files = bin.at.join("files");
        let Ok(stat) = rustix::fs::lstat(&files) else {
            continue;
        };
        // One disk can be seen at two places.
        let it = (stat.st_dev, stat.st_ino);
        let folder = FileType::from_raw_mode(stat.st_mode) == FileType::Directory;
        if !folder || !bin.is_ours() || seen.contains(&it) {
            continue;
        }
        seen.push(it);
        let all = std::fs::read_dir(files).into_iter().flatten().flatten();
        out.extend(all.map(|one| one.path()));
    }
    out
}

/// Whether it is in a Trash, by its path alone.
pub fn holds(path: &Path) -> bool {
    if path.starts_with(places::trash()) {
        return true;
    }
    let me = rustix::process::getuid().as_raw().to_string();
    let own = format!(".Trash-{me}");
    let parts: Vec<_> = path.iter().collect();
    parts
        .windows(2)
        .any(|two| two[0] == own.as_str() && two[1] == "files")
        || parts
            .windows(3)
            .any(|three| three[0] == ".Trash" && three[1] == me.as_str() && three[2] == "files")
}

/// Whether what is at `path` could go into a Trash.
pub fn there(path: &Path) -> bool {
    let disk = |at: Option<&Path>| at.and_then(|at| rustix::fs::stat(at).ok().map(|of| of.st_dev));
    let own = places::trash_folder();
    let mine = own.ancestors().find(|at| at.is_dir());
    disk(path.parent()) == disk(mine) || Bin::of_disk(path).is_ok_and(|bin| bin.open().is_ok())
}

/// Back to where it was, never over what is there now.
pub fn restore(one: &Trashed) -> Result<(), Why> {
    let (files, name) = Dir::over(&one.item)?;
    if Same::of(&files.look(&name)?) != one.same {
        return Err(Why::Changed);
    }
    if let Some(over) = one.from.parent() {
        std::fs::create_dir_all(over).map_err(|error| Why::System(errno(&error)))?;
    }
    let (over, to) = Dir::over(&one.from)?;
    place(&files, &name, &over, &to)?;
    let _ = std::fs::remove_file(&one.note);
    Ok(())
}

/// What the note says about a file in a Trash folder.
pub fn from_item(item: &Path) -> Option<Trashed> {
    let (files, name) = (item.parent()?, item.file_name()?);
    let bin = files
        .parent()
        .filter(|_| files.file_name() == Some("files".as_ref()))?;
    let mut about = name.to_os_string();
    about.push(".trashinfo");
    let note = bin.join("info").join(about);
    // Never a pipe, whose reading might not end.
    let small =
        std::fs::symlink_metadata(&note).is_ok_and(|of| of.is_file() && of.len() < 64 << 10);
    let text = small
        .then(|| std::fs::read_to_string(&note).ok())
        .flatten()?;
    let path = text.lines().find_map(|line| line.strip_prefix("Path="))?;
    let path = places::unescaped(path);
    let from = if path.is_absolute() {
        path
    } else {
        // From the top of the disk; `.Trash/1000` is one folder deeper.
        let own = bin.file_name()?.to_string_lossy().starts_with(".Trash-");
        let top = if own {
            bin.parent()?
        } else {
            bin.parent()?.parent()?
        };
        // A note that leads out of its disk is not one to follow.
        if path
            .components()
            .any(|part| part == std::path::Component::ParentDir)
        {
            return None;
        }
        top.join(path)
    };
    Some(Trashed {
        from,
        item: item.to_path_buf(),
        same: Same::at(item).ok()?,
        note,
    })
}

/// Deletes one in the Trash for good, its note after it.
pub fn forget(one: &Trashed, progress: &crate::disk::Progress) -> Result<(), Why> {
    let (files, name) = Dir::over(&one.item)?;
    crate::disk::remove_all(&files, &name, false, Some(progress))?;
    let _ = std::fs::remove_file(&one.note);
    Ok(())
}

pub fn errno(error: &std::io::Error) -> rustix::io::Errno {
    rustix::io::Errno::from_io_error(error).unwrap_or(rustix::io::Errno::IO)
}

fn escaped(path: &Path) -> String {
    let mut out = String::new();
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_other_disks_have_in_their_trash_is_found_once() {
        let top = std::env::temp_dir().join(format!("edel-files-top-{}", std::process::id()));
        std::fs::create_dir_all(&top).unwrap();
        let top = top.canonicalize().unwrap();
        assert_eq!(in_tops(std::slice::from_ref(&top)), Vec::<PathBuf>::new());
        let file = top.join("letter");
        std::fs::write(&file, "x").unwrap();
        let bin = Bin::at_top(&top);
        let gone = bin.put(&file).unwrap();
        assert!(!file.exists());
        let twice = [top.clone(), top.clone()];
        let found = in_tops(&twice);
        assert!(found.len() == 1 && found[0] == gone.item);
        assert!(holds(&gone.item) && !holds(&file));
        // Only the path and the note say where it goes back to.
        restore(&from_item(&gone.item).unwrap()).unwrap();
        assert!(file.exists() && in_tops(std::slice::from_ref(&top)).is_empty());
        std::fs::remove_file(&file).unwrap();
        for one in [&bin.at.join("files"), &bin.at.join("info"), &bin.at, &top] {
            std::fs::remove_dir(one).unwrap();
        }
    }
}

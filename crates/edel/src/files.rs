//! One way to replace a file whole (the architecture review of
//! 2026-10-31): the new bytes go to a file of this process's own beside
//! it, are flushed to the disk, and are renamed over it, then the folder
//! is flushed, so a power cut leaves the old file or the new one, never
//! an empty or half one. A file that is there keeps its mode and owner
//! (an account file stays `0640 root:shadow`), and the new file is never
//! more open than it while it is written. A failed write, a full disk
//! say, takes the half-written file out again. Std only, so every part
//! can use it, the desktop's too.
//!
//! A program that stays, Settings or shell-ui, calls [`flush_behind`] when
//! it starts: a file replaced on ext4 is then there for everyone at once
//! and flushed right after, on a thread. On a slow USB stick each flush
//! can take a tenth of a second or more, and a switch to dark mode waited
//! for several, one after another, before anything could change
//! (2026-12-24). The promise above holds: ext4 writes a new file's bytes
//! out before the rename that puts it over an old one (its
//! `auto_da_alloc`, on unless turned off), so what a power cut in that
//! moment can lose is the change, never the file.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

/// The mode of a file made new, before the umask, as `fs::write` makes it.
const NEW_MODE: u32 = 0o666;

/// Whether this program flushes behind, as this module says.
static BEHIND: AtomicBool = AtomicBool::new(false);

/// From now on this program's files are there at once and flushed after,
/// where that is safe. Never for a command, which ends when it is done.
pub fn flush_behind() {
    BEHIND.store(true, Ordering::Relaxed);
}

/// How many files are still being flushed behind, and who waits for them.
static FLUSHES: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

fn count_flushes(change: impl FnOnce(&mut usize)) {
    change(&mut FLUSHES.0.lock().unwrap_or_else(|e| e.into_inner()));
    FLUSHES.1.notify_all();
}

/// Waits until every file flushed behind is on the disk, for a program that
/// is about to end.
pub fn flushed() {
    let count = FLUSHES.0.lock().unwrap_or_else(|e| e.into_inner());
    drop(FLUSHES.1.wait_while(count, |count| *count > 0));
}

/// Replaces `path` with `bytes` as this module says, making its folder
/// first when it is not there. A link at `path` is replaced by the file;
/// a writer that keeps links passes where the link points.
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let old = fs::metadata(path).ok();
    let new = beside(path);
    let behind = BEHIND.load(Ordering::Relaxed)
        && old.as_ref().is_some_and(|old| {
            fs::read_to_string("/proc/self/mountinfo")
                .is_ok_and(|mounts| on_ext4(&mounts, old.dev()))
        });
    let written = write_new(&new, bytes, old.as_ref()).and_then(|file| {
        if !behind {
            file.sync_all()?;
        }
        fs::rename(&new, path)?;
        let dir = File::open(dir)?;
        let flush = move || file.sync_all().and_then(|()| dir.sync_all());
        if !behind {
            return flush();
        }
        let name = path.display().to_string();
        // Without a thread the kernel writes it out by itself in seconds.
        count_flushes(|count| *count += 1);
        let started = std::thread::Builder::new()
            .name("flush".into())
            .spawn(move || {
                if let Err(e) = flush() {
                    eprintln!("edel: {name} is changed, but not safe on the disk yet: {e}");
                }
                count_flushes(|count| *count -= 1);
            });
        if started.is_err() {
            count_flushes(|count| *count -= 1);
        }
        Ok(())
    });
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    written
}

/// Whether the file system with the device number `dev` is ext4, by the
/// text of `/proc/self/mountinfo`.
fn on_ext4(mounts: &str, dev: u64) -> bool {
    mounts.lines().any(|line| {
        let mut fields = line.split(' ');
        let numbers = fields
            .nth(2)
            .and_then(|n| n.split_once(':'))
            .and_then(|(major, minor)| Some((major.parse().ok()?, minor.parse().ok()?)));
        numbers.is_some_and(|(major, minor)| device(major, minor) == dev)
            && fields.skip_while(|f| *f != "-").nth(1) == Some("ext4")
    })
}

/// A device's number as `stat` gives it, from its two parts.
fn device(major: u64, minor: u64) -> u64 {
    (minor & 0xff) | (major & 0xfff) << 8 | (minor & !0xff) << 12 | (major & !0xfff) << 32
}

/// The new file's name: `PATH.edel-new-PID`, this process's own, so two
/// writers never write into one file.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".edel-new-{}", std::process::id()));
    PathBuf::from(name)
}

fn write_new(new: &Path, bytes: &[u8], old: Option<&fs::Metadata>) -> io::Result<File> {
    // One a cut left is made again, so it starts with the mode below.
    let _ = fs::remove_file(new);
    let mode = old.map_or(NEW_MODE, |meta| meta.permissions().mode() & 0o7777);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(new)?;
    file.write_all(bytes)?;
    if let Some(meta) = old {
        let made = file.metadata()?;
        // Only root may give a file away: a person's own write of a file
        // root once made becomes theirs, as with any editor.
        if (made.uid(), made.gid()) != (meta.uid(), meta.gid()) {
            match std::os::unix::fs::chown(new, Some(meta.uid()), Some(meta.gid())) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {}
                other => other?,
            }
        }
        // The umask may have taken bits the old file had.
        fs::set_permissions(new, meta.permissions())?;
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("edel-files-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_is_replaced_whole_and_keeps_its_mode() {
        let dir = dir("mode");
        let path = dir.join("shadow");
        fs::write(&path, "old").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        replace(&path, b"new").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new");
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing left beside it"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_is_flushed_behind_on_ext4_alone() {
        let mounts = "29 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw\n\
                      31 29 0:27 / /tmp rw shared:4 master:2 - tmpfs tmpfs rw\n\
                      40 29 259:70000 /home /home rw - ext4 /dev/nvme0n1p3 rw\n\
                      41 29 0:41 / /data rw - btrfs /dev/sdb1 rw\n";
        assert!(on_ext4(mounts, device(8, 2)));
        assert!(on_ext4(mounts, device(259, 70000)));
        assert!(!on_ext4(mounts, device(0, 27)));
        assert!(!on_ext4(mounts, device(0, 41)));
        assert!(!on_ext4(mounts, device(8, 3)));
        assert_eq!(device(8, 2), 0x802);
    }

    #[test]
    fn a_new_file_gets_its_folder_and_a_failed_write_leaves_nothing() {
        let dir = dir("new");
        let path = dir.join("a/b/file.toml");
        replace(&path, b"text").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "text");
        // A folder where the file should go: the rename fails, the old
        // folder stays and the new file is taken out.
        let blocked = dir.join("blocked");
        fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(replace(&blocked, b"text").is_err());
        assert!(blocked.join("inside").is_dir());
        assert!(!beside(&blocked).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}

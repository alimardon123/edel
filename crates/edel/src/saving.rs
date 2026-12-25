//! Settings saved away from the drawing (2026-12-24). A settings file is
//! small, but a disk that is busy, a USB stick with apps downloading to it
//! say, can keep its writer waiting for seconds, and a switch in Settings
//! stood still, half drawn, for as long. A program with a window calls
//! [`start`]; [`save`] then checks a change, keeps it, and gives the saving
//! to one thread, in the order asked. [`read`] gives the file's text with
//! the changes still on their way in it, so what the program shows is what
//! was chosen. A change that could not be saved is told to the function
//! given to [`start`], and is no longer in what [`read`] gives.
//!
//! Nothing else changes: the thread writes with `settings::write_all`,
//! which holds the file's lock and reads the file again, so what another
//! program wrote meanwhile stays. Without [`start`], as in a command, `save`
//! writes at once.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};

/// Why a change was not saved, for programs that name it.
pub use anyhow::Error;
use anyhow::Result;

use crate::settings;

/// The keys of one change, each set or taken out, written in one go.
pub type Edits = Vec<(String, Option<String>)>;

struct Change {
    path: PathBuf,
    edits: Edits,
    /// It could not be saved, which is being told.
    failed: bool,
}

struct Queue {
    /// Whether the thread runs.
    started: bool,
    /// The changes on their way, the one being written included.
    changes: Vec<Change>,
}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    started: false,
    changes: Vec::new(),
});
/// Told when a change is added and when one is done.
static CHANGED: Condvar = Condvar::new();

fn queue() -> MutexGuard<'static, Queue> {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner())
}

fn write(path: &Path, edits: &Edits) -> Result<()> {
    let pairs: Vec<_> = (edits.iter())
        .map(|(key, value)| (key.as_str(), value.as_deref()))
        .collect();
    settings::write_all(path, &pairs)
}

/// Saves on a thread from now on, and calls `failed` there with the file
/// and why, for a change that could not be saved.
pub fn start(failed: impl Fn(&Path, Error) + Send + 'static) {
    let thread = std::thread::Builder::new()
        .name("saving".into())
        .spawn(move || {
            loop {
                let mut now = queue();
                while now.changes.is_empty() {
                    now = CHANGED.wait(now).unwrap_or_else(|e| e.into_inner());
                }
                let first = &now.changes[0];
                let (path, edits) = (first.path.clone(), first.edits.clone());
                drop(now);
                let written = write(&path, &edits);
                // Told before it goes, so no wait of `written` ends before.
                if let Err(why) = written {
                    queue().changes[0].failed = true;
                    failed(&path, why);
                }
                queue().changes.remove(0);
                CHANGED.notify_all();
            }
        });
    match thread {
        Ok(_) => queue().started = true,
        Err(e) => eprintln!("edel: settings are saved while the window waits: {e}"),
    }
}

/// Changes `edits` in the settings file at `path`: refused at once when a
/// value is, else saved soon after.
pub fn save(path: &Path, edits: Edits) -> Result<()> {
    let mut now = queue();
    if !now.started {
        drop(now);
        return write(path, &edits);
    }
    let text = with(&now, path, settings::text_to_edit(path)?);
    changed(&text, &edits)?;
    now.changes.push(Change {
        path: path.to_path_buf(),
        edits,
        failed: false,
    });
    CHANGED.notify_all();
    Ok(())
}

/// The text of the settings file at `path` with the changes on their way in
/// it; none when there is no file and no change, or it cannot be read.
pub fn read(path: &Path) -> Option<String> {
    let now = queue();
    if now
        .changes
        .iter()
        .all(|change| change.path != path || change.failed)
    {
        drop(now);
        return std::fs::read_to_string(path).ok();
    }
    Some(with(&now, path, settings::text_to_edit(path).ok()?))
}

/// Waits until every change is written and is safe on the disk: before the
/// program ends.
pub fn finish() {
    written();
    crate::files::flushed();
}

/// Waits until every change is in its file: before another program is to
/// read it, or this one writes it whole.
pub fn written() {
    let mut now = queue();
    while !now.changes.is_empty() {
        now = CHANGED.wait(now).unwrap_or_else(|e| e.into_inner());
    }
}

/// `text` with the changes on their way to `path` in it. One already in the
/// file changes nothing, and one the file no longer takes is left out, as
/// the thread will find too.
fn with(now: &Queue, path: &Path, text: String) -> String {
    (now.changes.iter())
        .filter(|change| change.path == path && !change.failed)
        .fold(text, |text, change| {
            changed(&text, &change.edits).unwrap_or(text)
        })
}

fn changed(text: &str, edits: &Edits) -> Result<String> {
    let mut text = text.to_string();
    for (key, value) in edits {
        text = settings::with_key(&text, key, value.as_deref())?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_change_shows_at_once_and_is_saved_after() {
        let dir = std::env::temp_dir().join(format!("edel-saving-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("person.toml");
        let on_disk = || std::fs::read_to_string(&path).unwrap();
        let tiling = |value: &str| vec![("layout.tiling".to_string(), Some(value.to_string()))];
        // A command writes at once.
        save(&path, tiling("true")).unwrap();
        assert!(on_disk().contains("tiling = true"));

        let (tell, told) = mpsc::channel();
        start(move |path, why| tell.send((path.to_path_buf(), why.to_string())).unwrap());
        // Another program holds the file, so nothing is written yet.
        let lock = dir.join("person.toml.edel-lock");
        std::fs::write(&lock, "").unwrap();
        save(&path, tiling("false")).unwrap();
        save(&path, vec![("appearance.mode".into(), Some("dark".into()))]).unwrap();
        assert!(save(&path, tiling("maybe")).is_err(), "refused at once");
        assert!(on_disk().contains("tiling = true"));
        let shown = read(&path).unwrap();
        assert!(shown.contains("tiling = false") && shown.contains("dark"));
        // What it wrote stays, and so do both changes.
        std::fs::write(&path, "format = 1\n# theirs\n[layout]\ntiling = true\n").unwrap();
        std::fs::remove_file(&lock).unwrap();
        finish();
        let saved = on_disk();
        assert!(saved.contains("# theirs") && saved.contains("tiling = false"));
        assert!(saved.contains("dark"));
        assert_eq!(read(&path).unwrap(), saved);
        assert!(told.try_recv().is_err());

        // A change that cannot be saved is told, and shows no more: its
        // folder is a link to nowhere.
        let folder = dir.join("nowhere");
        std::os::unix::fs::symlink("/proc/no/such/folder", &folder).unwrap();
        let blocked = folder.join("person.toml");
        save(&blocked, tiling("true")).unwrap();
        finish();
        assert_eq!(told.try_recv().unwrap().0, blocked);
        assert_eq!(read(&blocked), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

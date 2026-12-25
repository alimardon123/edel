//! Add to desktop and Remove from desktop (M8.51, Alimardon's ask of
//! 2026-12-24), the one place every menu calls: an app is put on the desktop
//! as a plain link in the Desktop folder, so taking it away takes away only
//! the link. A file or a folder gets such a link from its own menu's Make a
//! link.
//!
//! An app's link names the installed app's own desktop file. A double click
//! starts the installed app with that id and never what the link's file
//! says, and only a link into a folder where apps are installed counts as
//! an app (`app_of`), so a desktop file someone downloaded starts nothing.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};

use edel::apps;
use edel::i18n::tr;

use crate::desktop_files::Entry;
use crate::desktop_files_do::Change;
use crate::file_work;
use crate::{Shell, messages};

/// The id of the app a link to `target` starts: only a desktop file in one
/// of `dirs`, where apps are installed, is one.
pub fn app_of(target: &Path, dirs: &[PathBuf]) -> Option<String> {
    let dir = target.parent()?;
    let own = target.extension() == Some(OsStr::new("desktop")) && dirs.iter().any(|d| d == dir);
    own.then(|| target.file_stem()?.to_str().map(str::to_string))?
}

/// Where the link to the app `id` points and what it is called; none when
/// the app is not installed.
fn link_of(id: &str, dirs: &[PathBuf]) -> Option<(PathBuf, String)> {
    let file = |dir: &PathBuf| dir.join(format!("{id}.desktop"));
    let to = dirs.iter().map(file).find(|path| path.is_file())?;
    let name = apps::parse(&std::fs::read_to_string(&to).ok()?)?.name;
    // A name with a slash is no file's name.
    Some((to, name.replace('/', " ")))
}

impl Shell {
    /// Whether the app `id` is on the desktop, for its row's words; none
    /// where there is no row to show, as the desktop shows no files. Reads
    /// no disk.
    pub(crate) fn on_desktop(&self, id: &str) -> Option<bool> {
        self.files.on.then(|| self.desktop_link(id).is_some())
    }

    /// The link to the app `id` on the desktop.
    fn desktop_link(&self, id: &str) -> Option<PathBuf> {
        let is = |e: &&Entry| e.app.as_ref().is_some_and(|app| app.id == id);
        let entry = self.files.entries.iter().find(is)?;
        Some(self.files.dir.join(&entry.name))
    }

    /// Puts the app `id` on the desktop, at the point `at` in the global
    /// logical space or in the first free place. One that is there already
    /// stays as it is.
    pub(crate) fn desktop_add(&mut self, id: &str, at: Option<(i32, i32)>) {
        if self.on_desktop(id) != Some(false) {
            return;
        }
        let id = id.to_string();
        self.desktop_put(at, move || link_of(&id, &apps::dirs()));
    }

    /// The link on the desktop to the file or folder `path`.
    fn desktop_link_to(&self, path: &Path) -> Option<PathBuf> {
        let is = |e: &&Entry| e.to.as_deref() == Some(path);
        let entry = self.files.entries.iter().find(is)?;
        Some(self.files.dir.join(&entry.name))
    }

    /// Whether the file `path` has a link on the desktop; none where there
    /// is none to make, as the desktop shows no files or the file itself
    /// lies there.
    pub(crate) fn file_on_desktop(&self, path: &Path) -> Option<bool> {
        let there = path.parent() == Some(&self.files.dir);
        (self.files.on && !there).then(|| self.desktop_link_to(path).is_some())
    }

    /// Puts a link to the file or folder `path` on the desktop, or takes it
    /// away, whichever its row says.
    pub(crate) fn desktop_toggle_file(&mut self, path: PathBuf) {
        match self.file_on_desktop(&path) {
            Some(true) => {
                if let Some(link) = self.desktop_link_to(&path) {
                    self.files_trash(vec![link], tr("Removed from desktop"));
                }
            }
            Some(false) => self.desktop_put(None, move || {
                let name = path.file_name()?.to_string_lossy().into_owned();
                path.exists().then_some((path, name))
            }),
            None => {}
        }
    }

    /// Makes the link `what` says on the desktop, where it points and its
    /// name, at the point `at` in the global logical space or in the first
    /// free place.
    fn desktop_put(
        &mut self,
        at: Option<(i32, i32)>,
        what: impl FnOnce() -> Option<(PathBuf, String)> + Send + 'static,
    ) {
        let dir = self.files.dir.clone();
        let slot = at.and_then(|at| self.files_slot_at(at));
        self.files_work(
            move || {
                let (to, name) = what().ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
                file_work::new_link(&to, &dir, &name)
            },
            move |shell, made| match made {
                Ok(path) => {
                    let name = path.file_name().unwrap_or_default().to_owned();
                    shell.files.choose_next = vec![name.clone()];
                    if let Some(slot) = slot {
                        shell.files_place(&name, slot);
                        shell.files_keep_state();
                    }
                    eprintln!("edel-shell-ui: added to the desktop");
                    shell.files_keep(Change::Made(vec![path]));
                    shell.files_read();
                }
                Err(e) => {
                    eprintln!("edel-shell-ui: {}", messages::not_added(&e));
                    let what = tr("It could not be added to the desktop").to_string();
                    shell.files_tell(what, crate::desktop_files_do::why(&e));
                }
            },
        );
    }

    /// Takes the app `id` off the desktop, with Undo; the app itself stays
    /// installed.
    pub(crate) fn desktop_remove(&mut self, id: &str) {
        if let Some(link) = self.desktop_link(id) {
            self.files_trash(vec![link], tr("Removed from desktop"));
        }
    }

    /// Adds the app `id` to the desktop or removes it, whichever its row
    /// says.
    pub(crate) fn desktop_toggle(&mut self, id: &str) {
        match self.on_desktop(id) {
            Some(true) => self.desktop_remove(id),
            Some(false) => self.desktop_add(id, None),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_installed_apps_file_starts_an_app() {
        let dirs = [PathBuf::from("/usr/share/applications")];
        let of = |path: &str| app_of(Path::new(path), &dirs);
        assert_eq!(
            of("/usr/share/applications/foot.desktop").as_deref(),
            Some("foot")
        );
        for other in [
            "/home/a/Downloads/evil.desktop",
            "/usr/share/applications/../../tmp/evil.desktop",
            "/usr/share/applications/deep/evil.desktop",
            "/usr/share/applications/mimeinfo.cache",
            "foot.desktop",
        ] {
            assert_eq!(of(other), None, "{other}");
        }
    }

    #[test]
    fn a_link_has_the_apps_name() {
        let dir = std::env::temp_dir().join(format!("edel-add-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = "[Desktop Entry]\nType=Application\nName=Music/Video\nExec=x\n";
        std::fs::write(dir.join("a.b.desktop"), text).unwrap();
        let dirs = [dir.clone()];
        let app = link_of("a.b", &dirs).unwrap();
        assert_eq!(app, (dir.join("a.b.desktop"), "Music Video".to_string()));
        assert_eq!(link_of("gone", &dirs), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

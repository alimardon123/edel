//! What the desktop's menus and keys do to its files (M8.51). Everything
//! that touches a disk or asks another program runs on a short thread
//! (`Shell::files_work`), through `file_work.rs`, which never overwrites a
//! file; what changed comes back through the folder's own news. What was
//! done is kept, so Ctrl+Z or the Undo bar puts it back, and a failure is
//! told in a notification.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use edel::apps;
use edel::desktop_settings::{self, IconSize};
use edel::i18n::{n_, tr, trf};
use edel::presets::Edge;
use edel::settings;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::desktop_files::{self as model, Entry, Kind, Slot};
use crate::desktop_files_card::person_folder;
use crate::desktop_menu::{self, Sort};
use crate::editor_card::Undo;
use crate::file_work::{self, Trashed};
use crate::menu::{self, Row};
use crate::notify::Reason;
use crate::{PointMenuKind, Shell, messages, settings_texts, telling};

/// The most files one press of Open opens, so a whole desktop selected by
/// mistake does not start a hundred apps.
const OPEN_MOST: usize = 15;
/// How many changes can be put back, the latest first.
const KEPT: usize = 20;
/// How long a copy runs before a notice tells how far it is.
const TELL_AFTER: Duration = Duration::from_millis(1500);
/// How often that notice's words follow the copy.
const TELL_EACH: Duration = Duration::from_secs(1);

/// The setting a file sets as the wallpaper, and the one for dark mode.
const WALLPAPER: &str = "appearance.wallpaper";
const WALLPAPER_DARK: &str = "appearance.wallpaper_dark";

/// One change, enough to put it back.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Trashed(Vec<Trashed>),
    /// A file has another name or place now: from, to.
    Moved(Vec<(PathBuf, PathBuf)>),
    /// Files that were not there before.
    Made(Vec<PathBuf>),
    /// A new folder and the files moved into it.
    Folded(PathBuf, Vec<(PathBuf, PathBuf)>),
}

/// A copy or a move under way.
pub struct Copying {
    stop: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    count: usize,
    /// Whether the notice shows.
    told: bool,
}

/// The time as the trash writes it.
fn now_text() -> String {
    edel::timezones::now()
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

/// The person's trash folder.
fn trash_dir() -> io::Result<PathBuf> {
    edel::places::person_applications_dir()
        .and_then(|apps| Some(apps.parent()?.join("Trash")))
        .ok_or_else(|| io::Error::other("there is no home folder"))
}

/// Why a file could not be changed, in a person's words.
pub fn why(e: &io::Error) -> String {
    use io::ErrorKind::*;
    tr(match e.kind() {
        PermissionDenied => n_("You may not change it."),
        ReadOnlyFilesystem => n_("The disk it is on cannot be written."),
        StorageFull | QuotaExceeded => n_("The disk is full."),
        NotFound => n_("It is not there any more."),
        AlreadyExists => n_("Another file has that name."),
        CrossesDevices => n_("It is on another disk than the Trash."),
        InvalidInput => n_("A folder cannot go into itself."),
        Unsupported => n_("It is not a file or a folder."),
        _ => return e.to_string(),
    })
    .to_string()
}

/// The first failure of `results` in words, and what worked.
fn sorted_out<T>(results: Vec<(PathBuf, io::Result<T>)>) -> (Vec<T>, Option<(String, String)>) {
    let (mut good, mut bad) = (Vec::new(), None);
    for (path, result) in results {
        match result {
            Ok(done) => good.push(done),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                bad.get_or_insert((name.into_owned(), why(&e)));
            }
        }
    }
    (good, bad)
}

/// Puts `change` back, and says what could not be.
fn put_back(change: Change) -> Option<(String, String)> {
    let back = |moves: Vec<(PathBuf, PathBuf)>| {
        let results = moves.into_iter().rev().map(|(from, to)| {
            let done = from
                .file_name()
                .and_then(OsStr::to_str)
                .filter(|_| from.parent() == to.parent())
                .map(|name| file_work::rename(&to, name));
            let done = done.unwrap_or_else(|| match from.parent() {
                Some(dir) => file_work::move_into(&to, dir, &AtomicBool::new(false), &mut |_| {}),
                None => Err(io::ErrorKind::InvalidInput.into()),
            });
            (to, done)
        });
        sorted_out(results.collect()).1
    };
    let away = |made: Vec<PathBuf>| {
        let results = made.into_iter().map(|path| {
            let done = trash_dir().and_then(|t| file_work::to_trash(&path, &t, &now_text()));
            (path, done)
        });
        sorted_out(results.collect()).1
    };
    match change {
        Change::Trashed(gone) => {
            let results = gone
                .into_iter()
                .map(|one| (one.from.clone(), file_work::put_back(&one)));
            sorted_out(results.collect()).1
        }
        Change::Moved(moves) => back(moves),
        Change::Made(made) => away(made),
        Change::Folded(folder, moves) => back(moves).or_else(|| away(vec![folder])),
    }
}

/// How many bytes `paths` hold, for how far a copy is.
fn weigh(paths: &[PathBuf]) -> u64 {
    paths
        .iter()
        .map(|path| match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => {
                let inside = std::fs::read_dir(path).into_iter().flatten().flatten();
                weigh(&inside.map(|e| e.path()).collect::<Vec<_>>())
            }
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Opens `path` with the app the person's system has for it; without one,
/// the portal asks which.
fn open(path: &Path, connection: Option<&zbus::blocking::Connection>) -> Result<(), String> {
    let opened = std::process::Command::new("gio")
        .arg("open")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match opened {
        Ok(status) if status.success() => Ok(()),
        _ => open_with(path, connection),
    }
}

/// The portal's window that asks which app opens `path`.
fn open_with(path: &Path, connection: Option<&zbus::blocking::Connection>) -> Result<(), String> {
    use zbus::zvariant::{Fd, Value};
    let connection = connection.ok_or("the session's D-Bus is not there")?;
    let file = std::fs::File::open(path).map_err(|e| why(&e))?;
    let options = std::collections::HashMap::from([("ask", Value::from(true))]);
    connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            "OpenFile",
            &("", Fd::from(&file), options),
        )
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Shows `path` in the Files app, selected where the app can; else opens
/// the folder it is in.
fn show(path: &Path, connection: Option<&zbus::blocking::Connection>) -> Result<(), String> {
    let uris = file_work::uri_list(&[path.to_owned()]);
    let uris: Vec<&str> = uris.lines().collect();
    let shown = connection.is_some_and(|connection| {
        connection
            .call_method(
                Some("org.freedesktop.FileManager1"),
                "/org/freedesktop/FileManager1",
                Some("org.freedesktop.FileManager1"),
                "ShowItems",
                &(uris, ""),
            )
            .is_ok()
    });
    match path.parent() {
        Some(dir) if !shown => open(dir, connection),
        _ => Ok(()),
    }
}

/// The rows of Properties for `entries` in `dir`, `inside` being how many
/// files a single folder holds.
fn facts(entries: &[Entry], inside: Option<usize>) -> Vec<Row> {
    let size = |entries: &[Entry]| model::size_words(entries.iter().map(|e| e.size).sum());
    let [one] = entries else {
        let count = trf("{n} files", &[("n", &entries.len().to_string())]);
        return vec![
            Row::fact(count, ""),
            Row::fact(tr("Size"), size(entries)).group(),
        ];
    };
    let changed = jiff::Timestamp::try_from(one.changed)
        .map(|t| t.to_zoned(edel::timezones::now().time_zone().clone()))
        .map(|t| t.strftime("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default();
    let mut rows = vec![
        Row::fact(one.label(), ""),
        Row::fact(tr("Kind"), one.kind.words()).group(),
    ];
    rows.push(match inside {
        Some(n) => Row::fact(tr("Files in it"), n.to_string()),
        None => Row::fact(tr("Size"), size(entries)),
    });
    rows.push(Row::fact(tr("Changed"), changed));
    if let (Some(to), None) = (&one.to, &one.app) {
        rows.push(Row::fact(tr("Link to"), to.display().to_string()));
    }
    rows
}

impl Shell {
    // ---- The menus ----

    /// What the desktop's menu shows now.
    pub(crate) fn desktop_now(&self) -> desktop_menu::Now {
        let stem = |name: &OsString| {
            let stem = Path::new(name).file_stem().unwrap_or(name);
            stem.to_string_lossy().into_owned()
        };
        desktop_menu::Now {
            files: self.files.on,
            size: self.files.size,
            sort: Some(self.files.state.sorted()),
            paste: self.clipboard.has_files(),
            templates: self.files.templates.iter().map(stem).collect(),
        }
    }

    /// Opens the selection's menu at `x`, `y` in the global logical space.
    pub(crate) fn files_menu(&mut self, x: i32, y: i32) {
        let chosen = &self.files.chosen.names;
        let one = |e: &&Entry| chosen.contains(&e.name);
        let list: Vec<&Entry> = self.files.entries.iter().filter(one).collect();
        let Some(first) = list.first() else {
            return;
        };
        let what = desktop_menu::Files {
            count: list.len(),
            picture: edel::pictures::reads(Path::new(&first.name)),
            folder: first.kind == Kind::Folder,
            app: list.iter().all(|e| e.app.is_some()),
            links: list.iter().all(|e| e.to.is_some()),
        };
        self.files.menu_at = (x, y);
        self.open_point_menu(PointMenuKind::File, desktop_menu::file_view(&what), x, y);
    }

    /// Does the row `id` of the desktop's menu that is about files; whether
    /// it was one.
    pub(crate) fn files_chosen(&mut self, id: &str) -> bool {
        if let Some(sort) = id.strip_prefix("sort-").and_then(Sort::named) {
            // Choosing an order lines the files up, the dragged ones too.
            self.files.state.sort = Some(sort.name().to_string());
            self.files.state.places.clear();
            self.files_line_up();
            self.files_keep_state();
            return true;
        }
        if let Some(size) = id.strip_prefix("size-").and_then(IconSize::named) {
            let without = desktop_settings::chosen(settings_texts().0.as_deref(), None);
            let value = (size != without.icon_size).then(|| size.name());
            self.files_set(settings::DESKTOP_ICON_SIZE, value);
            return true;
        }
        match id {
            "files" => {
                let (machine, person) = settings_texts();
                let without = desktop_settings::files_without_the_person(
                    machine.as_deref(),
                    person.as_deref(),
                );
                let on = !self.files.on;
                let value = if on { "true" } else { "false" };
                self.files_set(settings::DESKTOP_FILES, (on != without).then_some(value));
            }
            "refresh" => self.files_refresh(),
            "paste" => self.files_paste(),
            _ if id.starts_with("new-") || id.starts_with(desktop_menu::TEMPLATE) => {
                self.files_new(id);
            }
            _ => return false,
        }
        true
    }

    /// Writes one of the person's settings; the settings watch then shows it.
    fn files_set(&mut self, key: &str, value: Option<&str>) {
        let written = match edel::places::person_settings() {
            Some(path) => settings::write(&edel::places::found(&path), key, value)
                .map_err(|e| format!("{e:#}")),
            None => Err("there is no home folder".to_string()),
        };
        if let Err(e) = written {
            eprintln!("edel-shell-ui: {}", messages::setting_not_kept(key, &e));
            self.files_tell(tr("The setting could not be kept").to_string(), e);
        }
    }

    /// Reads the folder again and lines the files up, those the person
    /// dragged staying where they are.
    pub(crate) fn files_refresh(&mut self) {
        self.files_forget_shown();
        self.files_read();
    }

    /// Does `id` to the selected files: a row of their menu, or its key.
    pub(crate) fn files_do(&mut self, id: &str) {
        let paths = self.files.chosen_paths();
        let Some(first) = paths.first().cloned() else {
            return;
        };
        let connection = self._portal.clone();
        match id {
            "open" => self.files_open(),
            "open-with" => self.files_ask(first, move |path| open_with(path, connection.as_ref())),
            "show" => self.files_ask(first, move |path| show(path, connection.as_ref())),
            "rename" => {
                let lead = self.files.chosen.lead.clone();
                let lead = lead.filter(|n| self.files.chosen.names.contains(n));
                let name = lead.or_else(|| first.file_name().map(OsStr::to_owned));
                if let Some(name) = name {
                    self.files_name(&name);
                }
            }
            "wallpaper-this" => {
                let path = first.display().to_string();
                // A picture set for dark mode would hide this one there.
                let (machine, _) = settings_texts();
                let dark = settings::chosen(WALLPAPER_DARK, machine.as_deref(), None);
                self.files_set(WALLPAPER_DARK, dark.map(|_| path.as_str()));
                self.files_set(WALLPAPER, Some(&path));
            }
            "trash" => {
                let files = &self.files;
                let mut chosen = files
                    .entries
                    .iter()
                    .filter(|e| files.chosen.names.contains(&e.name));
                let words = match chosen.all(|e| e.to.is_some()) {
                    true => tr("Removed from desktop"),
                    false => tr("Moved to Trash"),
                };
                self.files_trash(paths, words);
            }
            "cut" | "copy" => {
                let cut = id == "cut";
                self.files.cut = if cut {
                    self.files.chosen.names.clone()
                } else {
                    BTreeSet::new()
                };
                self.clipboard_set_files(&paths, cut);
                self.files.changed();
                self.draw_files();
            }
            "copy-path" => {
                let text = first.display().to_string();
                self.clipboard_set_text(text);
            }
            "duplicate" => self.files_put(paths, false, None),
            "link" => {
                let dir = self.files.dir.clone();
                let name = first.file_name().unwrap_or_default().to_string_lossy();
                let name = trf("Link to {name}", &[("name", &name)]);
                self.files_make(first.clone(), move || {
                    file_work::new_link(&first, &dir, &name)
                });
            }
            "folder-with" => self.files_fold(paths),
            "properties" => self.files_properties(),
            _ => {}
        }
    }

    // ---- Opening ----

    /// Opens the selected files.
    pub(crate) fn files_open(&mut self) {
        for path in self.files.chosen_paths().into_iter().take(OPEN_MOST) {
            let entry = path.file_name().and_then(|n| self.files.entry(n));
            if let Some(app) = entry.and_then(|e| e.app.clone()) {
                self.files_start(app.id);
                continue;
            }
            let connection = self._portal.clone();
            self.files_ask(path, move |path| open(path, connection.as_ref()));
        }
    }

    /// Starts the installed app `id`, as the launcher does.
    fn files_start(&mut self, id: String) {
        self.files_work(
            move || {
                let installed = apps::read_all(&apps::dirs());
                installed.into_iter().find(|app| app.id == id)
            },
            |shell, app| {
                let started = app.is_some_and(|app| shell.launcher.run(&app));
                if !started {
                    let what = tr("The app could not be started").to_string();
                    shell.files_tell(what, tr("It may not be installed any more.").to_string());
                }
                shell.answer_to_come();
            },
        );
    }

    /// Runs `ask`, which has another program do something with `path`, and
    /// tells the person when it fails.
    fn files_ask(
        &mut self,
        path: PathBuf,
        ask: impl FnOnce(&Path) -> Result<(), String> + Send + 'static,
    ) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let name = name.into_owned();
        self.files_work(
            move || ask(&path),
            move |shell, done| {
                if let Err(e) = done {
                    eprintln!("edel-shell-ui: {}", messages::file_not_opened(&e));
                    let what = trf("{name} could not be opened", &[("name", &name)]);
                    shell.files_tell(what, e);
                }
            },
        );
    }

    // ---- New files and names ----

    /// A new folder, an empty file or a copy of a template, whose name is
    /// then typed.
    pub(crate) fn files_new(&mut self, id: &str) {
        let dir = self.files.dir.clone();
        let template = id
            .strip_prefix(desktop_menu::TEMPLATE)
            .and_then(|n| self.files.templates.get(n.parse::<usize>().ok()?))
            .cloned();
        if let Some(name) = template {
            let from = person_folder("XDG_TEMPLATES_DIR", "Templates")
                .unwrap_or_default()
                .join(name);
            return self.files_make(from.clone(), move || {
                file_work::copy_into(&from, &dir, &AtomicBool::new(false), &mut |_| {})
            });
        }
        let (name, folder) = match id {
            "new-folder" => (tr("New folder").to_string(), true),
            "new-text" => (format!("{}.txt", tr("New text document")), false),
            _ => (tr("New file").to_string(), false),
        };
        self.files_make(PathBuf::from(&name), move || match folder {
            true => file_work::new_folder(&dir, &name),
            false => file_work::new_file(&dir, &name),
        });
    }

    /// Runs `make` and has the person type the new file's name; `what` names
    /// it when it fails.
    fn files_make(
        &mut self,
        what: PathBuf,
        make: impl FnOnce() -> io::Result<PathBuf> + Send + 'static,
    ) {
        self.files_work(make, move |shell, made| match made {
            Ok(path) => {
                shell.files.name_next = path.file_name().map(OsStr::to_owned);
                shell.files_keep(Change::Made(vec![path]));
                shell.files_read();
            }
            Err(e) => shell.files_failed(&what, &why(&e)),
        });
    }

    /// The name typed is done: the file gets it. A name no file can have,
    /// or that is taken, stays in the line, ringed red, while `stay`; else
    /// the file keeps the name it had.
    pub(crate) fn files_named(&mut self, stay: bool) {
        let Some(naming) = &mut self.files.naming else {
            return;
        };
        let (old, new) = (naming.name.clone(), naming.field.text.trim().to_string());
        let same = old.to_str() == Some(new.as_str());
        if !same && file_work::check_name(&new).is_err() && stay {
            naming.wrong = true;
            self.files.changed();
            return self.draw_files();
        }
        if same || file_work::check_name(&new).is_err() {
            self.files.naming = None;
            self.files.changed();
            return self.draw_files();
        }
        if !stay {
            self.files.naming = None;
        }
        let from = self.files.path(&old);
        self.files_work(
            move || {
                let done = file_work::rename(&from, &new);
                (from, new, done)
            },
            move |shell, (from, new, done)| match done {
                Ok(to) => {
                    shell.files.naming.take_if(|n| n.name == old);
                    shell.files_renamed(&old, OsStr::new(&new));
                    shell.files_keep(Change::Moved(vec![(from, to)]));
                }
                Err(e) => match &mut shell.files.naming {
                    Some(naming) if e.kind() == io::ErrorKind::AlreadyExists => {
                        naming.wrong = true;
                        shell.files.changed();
                        shell.draw_files();
                    }
                    _ => {
                        shell.files.naming = None;
                        shell.files.changed();
                        shell.draw_files();
                        shell.files_failed(&from, &why(&e));
                    }
                },
            },
        );
    }

    /// Moves the selected files into a new folder, whose name is then typed.
    fn files_fold(&mut self, paths: Vec<PathBuf>) {
        let dir = self.files.dir.clone();
        let name = tr("New folder").to_string();
        self.files_work(
            move || {
                let folder = file_work::new_folder(&dir, &name)?;
                let moved = paths.into_iter().map(|from| {
                    let still = AtomicBool::new(false);
                    let done = file_work::move_into(&from, &folder, &still, &mut |_| {});
                    (from.clone(), done.map(|to| (from, to)))
                });
                let (moved, bad) = sorted_out(moved.collect());
                Ok::<_, io::Error>((folder, moved, bad))
            },
            |shell, done| match done {
                Ok((folder, moved, bad)) => {
                    shell.files.name_next = folder.file_name().map(OsStr::to_owned);
                    shell.files_keep(Change::Folded(folder, moved));
                    shell.files_read();
                    if let Some((name, why)) = bad {
                        shell.files_failed(Path::new(&name), &why);
                    }
                }
                Err(e) => {
                    let what = tr("New folder");
                    shell.files_failed(Path::new(what), &why(&e));
                }
            },
        );
    }

    // ---- Trash, copy, paste and Undo ----

    /// Moves `paths` to the Trash, and says `words` with Undo.
    pub(crate) fn files_trash(&mut self, paths: Vec<PathBuf>, words: &'static str) {
        self.files_work(
            move || {
                let when = now_text();
                let gone = paths.into_iter().map(|path| {
                    let done = trash_dir().and_then(|t| file_work::to_trash(&path, &t, &when));
                    (path, done)
                });
                sorted_out(gone.collect())
            },
            move |shell, (gone, bad)| {
                if !gone.is_empty() {
                    eprintln!("edel-shell-ui: desktop files moved to Trash {}", gone.len());
                    shell.files_keep(Change::Trashed(gone));
                    shell.files_offer_undo(words);
                    shell.files_read();
                }
                if let Some((name, why)) = bad {
                    shell.files_failed(Path::new(&name), &why);
                }
            },
        );
    }

    /// Puts what the clipboard holds on the desktop: copies, or the files
    /// themselves when they were cut.
    pub(crate) fn files_paste(&mut self) {
        if !self.files.on {
            return;
        }
        let Some(read) = self.clipboard.read_files() else {
            return;
        };
        self.files_work(read, |shell, (paths, cut)| {
            if !paths.is_empty() {
                shell.files_put(paths, cut, None);
            }
        });
    }

    /// Copies `paths` to the desktop, or moves them there; the first of them
    /// to the slot `at`.
    pub(crate) fn files_put(&mut self, paths: Vec<PathBuf>, moved: bool, at: Option<Slot>) {
        let dir = self.files.dir.clone();
        self.files_put_into(paths, dir, moved, at);
    }

    /// Copies `paths` into `into`, or moves them there. One that takes a
    /// while is told in a notice with how far it is and a button to stop.
    pub(crate) fn files_put_into(
        &mut self,
        paths: Vec<PathBuf>,
        into: PathBuf,
        moved: bool,
        at: Option<Slot>,
    ) {
        let copying = Copying {
            stop: Arc::default(),
            done: Arc::default(),
            total: Arc::default(),
            count: paths.len(),
            told: false,
        };
        let (stop, done, total) = (
            copying.stop.clone(),
            copying.done.clone(),
            copying.total.clone(),
        );
        self.files.copy_id += 1;
        let id = self.files.copy_id;
        self.files.copying.insert(id, copying);
        self.files_tell_copying(id);
        let shown = into == self.files.dir;
        self.files_work(
            move || {
                total.store(weigh(&paths), Ordering::Relaxed);
                let mut more = |bytes| {
                    done.fetch_add(bytes, Ordering::Relaxed);
                };
                let mut results = Vec::new();
                for from in paths {
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let put = match moved {
                        true => file_work::move_into(&from, &into, &stop, &mut more),
                        false => file_work::copy_into(&from, &into, &stop, &mut more),
                    };
                    results.push((from.clone(), put.map(|to| (from, to))));
                }
                sorted_out(results)
            },
            move |shell, (put, bad)| {
                if shell.files.copying.remove(&id).is_some_and(|c| c.told) {
                    shell.dismiss(telling::FILES_ID, Reason::Undefined);
                }
                let put: Vec<_> = put.into_iter().filter(|(from, to)| from != to).collect();
                if moved {
                    shell.files.cut.clear();
                    shell.clipboard_files_moved();
                }
                if !put.is_empty() {
                    let what = if moved { "moved" } else { "copied" };
                    eprintln!("edel-shell-ui: desktop files {what} {}", put.len());
                    if shown {
                        let name = |(_, to): &(_, PathBuf)| to.file_name().map(OsStr::to_owned);
                        shell.files.choose_next = put.iter().filter_map(name).collect();
                        if let (Some(at), Some(first)) = (at, put.first().and_then(name)) {
                            shell.files_place(&first, at);
                            shell.files_keep_state();
                        }
                    }
                    shell.files_keep(match moved {
                        true => Change::Moved(put),
                        false => Change::Made(put.into_iter().map(|(_, to)| to).collect()),
                    });
                }
                shell.files.changed();
                shell.files_read();
                if let Some((name, why)) = bad {
                    shell.files_failed(Path::new(&name), &why);
                }
            },
        );
    }

    /// Follows copy `id` in a notice once it has run a while.
    fn files_tell_copying(&mut self, id: u32) {
        let timer = Timer::from_duration(TELL_AFTER);
        let _ = self
            .handle
            .insert_source(timer, move |_, _, shell: &mut Shell| {
                let Some(copying) = shell.files.copying.get_mut(&id) else {
                    return TimeoutAction::Drop;
                };
                let (done, total) = (
                    copying.done.load(Ordering::Relaxed),
                    copying.total.load(Ordering::Relaxed),
                );
                let first = !std::mem::replace(&mut copying.told, true);
                let part = (done * 100).checked_div(total).unwrap_or(0).min(99);
                let notice = telling::copying(copying.count, part as u32);
                if first {
                    shell.notified(notice);
                } else if shell.notifications.change(notice) {
                    shell.draw_centre();
                }
                TimeoutAction::ToDuration(TELL_EACH)
            });
    }

    /// Stops every copy under way; what is copied whole stays.
    pub(crate) fn files_stop_copying(&mut self) {
        for copying in self.files.copying.values() {
            copying.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Keeps `change` so it can be put back. The Undo bar of an earlier one
    /// goes, as its Undo would put this one back.
    pub(crate) fn files_keep(&mut self, change: Change) {
        if self
            .undo_bar
            .as_ref()
            .is_some_and(|bar| matches!(bar.undo, Undo::Files(_)))
        {
            self.hide_undo_bar();
        }
        self.files.changes.push(change);
        if self.files.changes.len() > KEPT {
            self.files.changes.remove(0);
        }
    }

    /// Shows the Undo bar with `words` for the last change.
    pub(crate) fn files_offer_undo(&mut self, words: &'static str) {
        self.hide_undo_bar();
        let above = self.lock_bar_above();
        let scale = self.files.scale().max(1) as u32;
        self.open_undo_bar(Edge::Bottom, above, scale, Undo::Files(words));
    }

    /// Puts the last change back.
    pub(crate) fn files_undo(&mut self) {
        self.hide_undo_bar();
        let Some(change) = self.files.changes.pop() else {
            return;
        };
        // What comes back is selected, so it is seen.
        let back: Vec<&Path> = match &change {
            Change::Trashed(gone) => gone.iter().map(|one| one.from.as_path()).collect(),
            Change::Moved(moves) | Change::Folded(_, moves) => {
                moves.iter().map(|(from, _)| from.as_path()).collect()
            }
            Change::Made(_) => Vec::new(),
        };
        let here = |path: &&Path| path.parent() == Some(&self.files.dir);
        let back = back.into_iter().filter(here);
        self.files.choose_next = back
            .filter_map(|p| Some(p.file_name()?.to_owned()))
            .collect();
        self.files_work(
            move || put_back(change),
            |shell, bad| {
                eprintln!("edel-shell-ui: desktop files undone");
                shell.files_read();
                if let Some((name, why)) = bad {
                    shell.files_failed(Path::new(&name), &why);
                }
            },
        );
    }

    // ---- Properties and what is told ----

    /// Shows what the selected files are, in a card where their menu was.
    fn files_properties(&mut self) {
        let chosen = &self.files.chosen.names;
        let one = |e: &&Entry| chosen.contains(&e.name);
        let list: Vec<Entry> = self.files.entries.iter().filter(one).cloned().collect();
        let dir = self.files.dir.clone();
        self.files_work(
            move || {
                let folder = match list.as_slice() {
                    [one] if one.kind == Kind::Folder => Some(dir.join(&one.name)),
                    _ => None,
                };
                let inside = folder.map(|f| std::fs::read_dir(f).map_or(0, Iterator::count));
                facts(&list, inside)
            },
            |shell, rows| {
                let (x, y) = shell.files.menu_at;
                shell.open_point_menu(PointMenuKind::Facts, menu::View::new(rows), x, y);
            },
        );
    }

    /// Tells that `path` could not be changed, and `why`.
    fn files_failed(&mut self, path: &Path, why: &str) {
        eprintln!("edel-shell-ui: {}", messages::file_not_changed(why));
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        let what = trf("{name} could not be changed", &[("name", &name)]);
        self.files_tell(what, why.to_string());
    }

    pub(crate) fn files_tell(&mut self, summary: String, body: String) {
        self.notified(telling::file_trouble(summary, body));
    }

    /// Writes the order and the dragged places to the person's state folder,
    /// those of files that are gone left out.
    pub(crate) fn files_keep_state(&mut self) {
        let Some(dir) = edel::places::person_state_dir() else {
            return;
        };
        // Files just put there are read a moment later.
        let coming = self.files.choose_next.iter();
        let coming = coming.map(|n| n.to_string_lossy().into_owned());
        let there = self.files.entries.iter().map(Entry::label);
        let there: BTreeSet<String> = there.chain(coming).collect();
        self.files.state.places.retain(|n, _| there.contains(n));
        let state = self.files.state.clone();
        self.files_work(
            move || state.save(&dir),
            |_, saved| {
                if let Err(e) = saved {
                    eprintln!("edel-shell-ui: {}", messages::desktop_places_not_kept(e));
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("edel-do-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_rename_and_a_move_go_back_where_they_were() {
        let d = dir("back");
        std::fs::write(d.join("new.txt"), "x").unwrap();
        let renamed = Change::Moved(vec![(d.join("old.txt"), d.join("new.txt"))]);
        assert_eq!(put_back(renamed), None);
        assert!(d.join("old.txt").is_file());
        std::fs::create_dir(d.join("in")).unwrap();
        std::fs::rename(d.join("old.txt"), d.join("in/old.txt")).unwrap();
        let moved = Change::Moved(vec![(d.join("old.txt"), d.join("in/old.txt"))]);
        assert_eq!(put_back(moved), None);
        assert_eq!(std::fs::read(d.join("old.txt")).unwrap(), b"x");
        // Its name is taken by now: both files stay, and it is told.
        std::fs::write(d.join("other.txt"), "y").unwrap();
        let taken = Change::Moved(vec![(d.join("other.txt"), d.join("old.txt"))]);
        let (name, _) = put_back(taken).unwrap();
        assert_eq!(name, "old.txt");
        assert_eq!(std::fs::read(d.join("other.txt")).unwrap(), b"y");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_copys_weight_counts_what_folders_hold() {
        let d = dir("weigh");
        std::fs::create_dir(d.join("in")).unwrap();
        std::fs::write(d.join("in/a"), "12345").unwrap();
        std::fs::write(d.join("b"), "123").unwrap();
        assert_eq!(weigh(&[d.join("in"), d.join("b"), d.join("gone")]), 8);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn properties_say_what_one_file_is_and_what_several_hold() {
        let one = Entry {
            name: "Work".into(),
            kind: Kind::Folder,
            to: None,
            app: None,
            size: 0,
            changed: SystemTime::UNIX_EPOCH,
        };
        let rows = facts(std::slice::from_ref(&one), Some(3));
        let words: Vec<&str> = rows.iter().map(|r| r.words.as_str()).collect();
        assert_eq!(words, ["Work", "Kind", "Files in it", "Changed"]);
        assert_eq!(rows[2].keys.as_deref(), Some("3"));
        let two = Entry { size: 1500, ..one };
        let rows = facts(&[two.clone(), two], None);
        assert_eq!(rows[0].words, "2 files");
        assert_eq!(rows[1].keys.as_deref(), Some("3.0 kB"));
    }
}

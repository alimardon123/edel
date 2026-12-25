//! The Backup page (roadmap M8.83, ADR-013): your files' history, read
//! through `edel backup` as the person. When the page is shown it reads the
//! points and draws the newest one, the points by local day and time, and
//! Restore: a file or a folder picked in the point itself, in GTK's chooser,
//! copied back beside the one you have now by `edel backup restore`. Below
//! it, the free space history shares, with the rule that keeps it. On an
//! install that keeps no history the page says so, in edel's own words, and
//! offers nothing else. Nothing runs in the background: each showing reads
//! the list once, and each restore runs on a thread of its own (`cmd.rs`).

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::damaged;
use edel::history;
use edel::i18n::{n_, tr, trf};
use edel::install;
use edel::places;
use edel::settings;
use edel::users;

use crate::ask;
use crate::{actions, cmd, computer, rows, status, system, widgets};

/// The settings key that names this machine's backup disk (`edel::settings`).
const DISK_KEY: &str = "backup.disk";
/// Where udev names a disk by its file system's UUID, present while it is.
const BY_UUID: &str = "/dev/disk/by-uuid";
/// The dialog that asks the administrator's password before a disk is erased,
/// as `edel backup disk make` (M8.84, review fix 1).
static ERASE: ask::Ask = ask::Ask {
    title: n_("Erase the backup disk"),
    prompt: n_("Type your password to erase the disk and make its first backup."),
    button: n_("Erase and back up"),
    args: &["backup", "disk", "make"],
    detail: &[],
    note: None,
    name: false,
    danger: true,
    long: false,
};

const INTRO: &str = n_("Bring back a file or folder as it was earlier.");

/// What the page says where nothing keeps history: on a stick, and on a
/// computer installed without Protect your files (the installer's switch).
const STICK_KEEPS_NOTHING: &str = n_(
    "You're trying Edel OS from a stick, which keeps nothing. When you install it, turn on Protect your files to be able to bring back earlier versions of them.",
);
const NOT_PROTECTED: &str = n_(
    "This computer was installed without Protect your files, which keeps earlier versions of them. It is chosen when Edel OS is installed.",
);

/// The points of one local day, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Day {
    /// The day's name in the Day row: Today, Yesterday, or the weekday and
    /// the day and month, with the year when it is another year.
    pub label: String,
    /// The points of the day, as their names, newest first.
    pub points: Vec<String>,
}

/// Where a point's day stands against today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relative {
    Today,
    Yesterday,
    Other,
}

/// The local time of the UTC `second` in `tz`.
fn local(second: i64, tz: &glib::TimeZone) -> Option<glib::DateTime> {
    glib::DateTime::from_unix_utc(second)
        .ok()?
        .to_timezone(tz)
        .ok()
}

/// The local time of a point in `tz`; `None` for a name that is no point.
fn point_local(point: &str, tz: &glib::TimeZone) -> Option<glib::DateTime> {
    local(history::point_time(point)?, tz)
}

fn relative(at: &glib::DateTime, now: &glib::DateTime) -> Relative {
    if at.ymd() == now.ymd() {
        Relative::Today
    } else if now.add_days(-1).is_ok_and(|day| day.ymd() == at.ymd()) {
        Relative::Yesterday
    } else {
        Relative::Other
    }
}

/// A day as a person reads it when it is not today or yesterday: the
/// weekday, the day and the month, with the year when it is another year.
fn dated(at: &glib::DateTime, now: &glib::DateTime) -> String {
    let format = if at.year() == now.year() {
        "%A %-d %B"
    } else {
        "%A %-d %B %Y"
    };
    at.format(format).map(|s| s.to_string()).unwrap_or_default()
}

/// The points of `points` by local day in `tz`, newest day first, each day's
/// points newest first. `now` says which day is Today and which Yesterday.
pub fn days(points: &[String], now: i64, tz: &glib::TimeZone) -> Vec<Day> {
    let Some(now_at) = local(now, tz) else {
        return Vec::new();
    };
    // A day's first point's local time, and its points with their UTC times.
    type Bucket = (glib::DateTime, Vec<(i64, String)>);
    let mut by_day: BTreeMap<(i32, i32, i32), Bucket> = BTreeMap::new();
    for point in points {
        let Some(second) = history::point_time(point) else {
            continue;
        };
        let Some(at) = local(second, tz) else {
            continue;
        };
        by_day
            .entry(at.ymd())
            .or_insert_with(|| (at.clone(), Vec::new()))
            .1
            .push((second, point.clone()));
    }
    by_day
        .into_values()
        .rev()
        .map(|(at, mut list)| {
            list.sort();
            list.reverse();
            let label = match relative(&at, &now_at) {
                Relative::Today => tr("Today").to_string(),
                Relative::Yesterday => tr("Yesterday").to_string(),
                Relative::Other => dated(&at, &now_at),
            };
            Day {
                label,
                points: list.into_iter().map(|(_, point)| point).collect(),
            }
        })
        .collect()
}

/// The clock times of `points` (one day's, in the order given) as the Time
/// row shows them: `10:15`, or `10:15:30` for all of them when two share a
/// minute.
pub fn times(points: &[String], tz: &glib::TimeZone) -> Vec<String> {
    let at: Vec<glib::DateTime> = points
        .iter()
        .filter_map(|point| point_local(point, tz))
        .collect();
    let minutes: Vec<String> = at
        .iter()
        .filter_map(|t| t.format("%H:%M").ok())
        .map(|s| s.to_string())
        .collect();
    let shared = minutes
        .iter()
        .enumerate()
        .any(|(i, minute)| minutes[..i].contains(minute));
    let format = if shared { "%H:%M:%S" } else { "%H:%M" };
    at.iter()
        .filter_map(|t| t.format(format).ok())
        .map(|s| s.to_string())
        .collect()
}

/// A point's day and time as a phrase after a word, as the chooser's title
/// reads it: `today at 10:15`, `yesterday at 10:15` or `Monday 14 December
/// at 10:15`. Empty for a name that is no point.
pub fn when_words(point: &str, now: i64, tz: &glib::TimeZone) -> String {
    let Some((at, now_at)) = point_local(point, tz).zip(local(now, tz)) else {
        return String::new();
    };
    let time = at
        .format("%H:%M")
        .map(|s| s.to_string())
        .unwrap_or_default();
    match relative(&at, &now_at) {
        Relative::Today => trf("today at {time}", &[("time", &time)]),
        Relative::Yesterday => trf("yesterday at {time}", &[("time", &time)]),
        Relative::Other => trf(
            "{day} at {time}",
            &[("day", &dated(&at, &now_at)), ("time", &time)],
        ),
    }
}

/// What Restore says when it brought `path` back from `point`, in the
/// page's words for the point (`today at 10:15`), as whole sentences for
/// translators: under its own name, or beside the one there now.
pub fn restored_words(
    path: &str,
    point: &str,
    beside: bool,
    now: i64,
    tz: &glib::TimeZone,
) -> String {
    let name = Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    let when = when_words(point, now, tz);
    if beside {
        trf(
            "{name} as it was {when} is back, beside the one you have now.",
            &[("name", &name), ("when", &when)],
        )
    } else {
        trf(
            "{name} is back as it was {when}.",
            &[("name", &name), ("when", &when)],
        )
    }
}

/// The newest point as the page's headline says it: `Newest point: today at
/// 10:15` and so on, as whole sentences for translators (M8.83).
pub fn newest_words(point: &str, now: i64, tz: &glib::TimeZone) -> String {
    let Some((at, now_at)) = point_local(point, tz).zip(local(now, tz)) else {
        return String::new();
    };
    let time = at
        .format("%H:%M")
        .map(|s| s.to_string())
        .unwrap_or_default();
    match relative(&at, &now_at) {
        Relative::Today => trf("Newest point: today at {time}", &[("time", &time)]),
        Relative::Yesterday => trf("Newest point: yesterday at {time}", &[("time", &time)]),
        Relative::Other => trf(
            "Newest point: {day} at {time}",
            &[("day", &dated(&at, &now_at)), ("time", &time)],
        ),
    }
}

/// When the files were checked for damage last, as the Last check row says
/// it (M8.85).
fn checked_words(state: &damaged::State, now: i64, tz: &glib::TimeZone) -> String {
    let Some((at, now_at)) = point_local(&state.finished, tz).zip(local(now, tz)) else {
        return if state.under_way() {
            tr("Under way").to_string()
        } else {
            tr("Not yet").to_string()
        };
    };
    match relative(&at, &now_at) {
        Relative::Today => tr("Today").to_string(),
        Relative::Yesterday => tr("Yesterday").to_string(),
        Relative::Other => dated(&at, &now_at),
    }
}

/// What `edel backup list` printed: its points, newest first, and every
/// other line, which is a sentence. A point is a name that
/// [`history::point_time`] reads; `lost+found` or a date that does not
/// exist is a sentence.
fn listing(text: &str) -> (Vec<String>, Vec<String>) {
    let mut points = Vec::new();
    let mut sentences = Vec::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if history::point_time(line).is_some() {
            points.push(line.to_string());
        } else {
            sentences.push(line.to_string());
        }
    }
    // The names sort as their times do.
    points.sort();
    points.reverse();
    (points, sentences)
}

/// The Day and Time of `point` in `days`, as indexes, if it is listed.
fn locate(days: &[Day], point: &str) -> Option<(usize, usize)> {
    days.iter().enumerate().find_map(|(day, d)| {
        d.points
            .iter()
            .position(|p| p == point)
            .map(|time| (day, time))
    })
}

/// The folder a restore's chooser opens in for `point`: the person's own
/// home inside the point when `holds` says the point has it, else the point.
fn point_folder(point: &str, home: &Path, holds: impl Fn(&Path) -> bool) -> PathBuf {
    let snapshot = Path::new(places::HISTORY).join(point);
    let Some(name) = home.file_name() else {
        return snapshot;
    };
    let inside = snapshot.join(name);
    if holds(&inside) { inside } else { snapshot }
}

/// The path and the point `edel backup restore` is given for a `picked`
/// file or folder: a path inside a point becomes the home's own path
/// (`/home/REST`) with the `chosen` point it was picked from; any other path
/// goes as it is, and `edel` refuses it in its own words.
pub fn restore_words(picked: &Path, chosen: &str) -> (String, String) {
    if let Ok(rest) = picked.strip_prefix(places::HISTORY) {
        let mut parts = rest.components();
        if matches!(parts.next(), Some(Component::Normal(_))) {
            let inside = parts.as_path();
            if !inside.as_os_str().is_empty() {
                let home = Path::new(places::HOMES).join(inside);
                return (home.display().to_string(), chosen.to_string());
            }
        }
    }
    (picked.display().to_string(), chosen.to_string())
}

/// The time now, in seconds since 1970 (UTC).
fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0)
}

/// The person's home, as the chooser opens in it.
fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

/// A row that changes no setting: no Reset and no Copy as command, as Apps'
/// rows of actions have.
fn plain(row: &widgets::Row) {
    row.reset.set_visible(false);
    row.copy.set_visible(false);
}

/// An exit status as the log shows it: its number, or `none`.
fn exit_text(code: Option<i32>) -> String {
    code.map_or_else(|| "none".to_string(), |code| code.to_string())
}

/// The page's widgets and what it needs to change them.
struct Ui {
    page: gtk::Widget,
    hero: widgets::Hero,
    /// The Restore part, rebuilt by each reading.
    restore: gtk::Box,
    /// What a restore said, outside the rebuilt part so it stays.
    result: gtk::Label,
    /// The free space part, rebuilt by each reading.
    space: gtk::Box,
    tz: glib::TimeZone,
    days: RefCell<Vec<Day>>,
    day: RefCell<Option<Rc<widgets::Choice>>>,
    time: RefCell<Option<Rc<widgets::Choice>>>,
    /// The points the Time row lists, newest first.
    times: RefCell<Vec<String>>,
    time_holder: RefCell<Option<gtk::Box>>,
    file: RefCell<Option<gtk::Button>>,
    folder: RefCell<Option<gtk::Button>>,
    /// The point chosen last, kept when the page is read again.
    chosen: RefCell<Option<String>>,
    /// Set while a restore runs: its buttons are insensitive then.
    running: Cell<bool>,
    /// Set once the Restore part is built, for the places log.
    laid: Cell<bool>,
    /// The Backup disk group, rebuilt by each reading of the disks (M8.84).
    disk: gtk::Box,
    /// What the last disk action said, under the group, outside it so it stays.
    disk_result: gtk::Label,
    /// Whether the history is kept: false on an ext4 install, where no group shows.
    protected: Cell<bool>,
    /// The parts the group's last reading built, for the actions and the places.
    disk_parts: RefCell<Option<DiskParts>>,
    /// Set while a disk action runs: its buttons are insensitive, and a reading
    /// keeps them so until it ends (review fix 9).
    disk_busy: Cell<bool>,
    /// The line under the group while a disk action runs.
    disk_doing: RefCell<String>,
    /// The file monitors on `/dev` and `/dev/disk/by-uuid`, held while the page
    /// is shown (review fix 6).
    disk_watch: RefCell<Vec<gio::FileMonitor>>,
}

/// The controls of the Backup disk group that a reading built (M8.84).
struct DiskParts {
    /// Where the person chooses: the Choice, or the label when none is offered.
    choose: Option<gtk::Widget>,
    /// Use this disk..., when no disk is chosen.
    use_disk: Option<gtk::Button>,
    /// Back up now, when a disk is chosen.
    now: Option<gtk::Button>,
}

/// The Backup page, read each time it is shown.
pub fn page() -> gtk::Widget {
    let (page, content, _) = widgets::page(tr("Backup"), tr(INTRO));
    let hero = widgets::Hero::new(&content);
    let restore = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    content.append(&restore);
    let result = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["edel-row", "edel-row-subtitle"])
        .build();
    content.append(&result);
    let disk = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    content.append(&disk);
    let disk_result = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["edel-row", "edel-row-subtitle"])
        .build();
    content.append(&disk_result);
    let space = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    content.append(&space);

    let ui = Rc::new(Ui {
        page: page.clone(),
        hero,
        restore,
        result,
        space,
        tz: glib::TimeZone::local(),
        days: RefCell::new(Vec::new()),
        day: RefCell::new(None),
        time: RefCell::new(None),
        times: RefCell::new(Vec::new()),
        time_holder: RefCell::new(None),
        file: RefCell::new(None),
        folder: RefCell::new(None),
        chosen: RefCell::new(None),
        running: Cell::new(false),
        laid: Cell::new(false),
        disk,
        disk_result,
        protected: Cell::new(false),
        disk_parts: RefCell::new(None),
        disk_busy: Cell::new(false),
        disk_doing: RefCell::new(String::new()),
        disk_watch: RefCell::new(Vec::new()),
    });

    // What the history holds is read when the page is shown, not on a timer.
    // This handler holds the page's state, as updates' does: the page lives as
    // long as the window, and with only weak holders it was gone at once.
    let shown = ui.clone();
    page.connect_map(move |_| shown.read());
    // The disks are watched only while the page is shown (review fix 6).
    let watched = ui.clone();
    page.connect_map(move |_| watched.watch_disks());
    let unwatched = ui.clone();
    page.connect_unmap(move |_| unwatched.unwatch_disks());

    // CI's places lines: once the Restore part is laid out, its controls'
    // places. Day takes the keyboard when the page was asked for by name.
    let watch = Rc::downgrade(&ui);
    let watch_taken = Rc::downgrade(&ui);
    let on_page = page.clone();
    log_places(
        &page,
        move |window| {
            let ui = watch.upgrade()?;
            if !ui.laid.get() {
                return None;
            }
            let day = ui.day.borrow().as_ref().map(|c| c.widget())?;
            let time = ui.time.borrow().as_ref().map(|c| c.widget())?;
            let file = ui.file.borrow().clone()?;
            let folder = ui.folder.borrow().clone()?;
            Some(format!(
                "edel-settings: backup group places day {}, time {}, file {}, folder {}",
                widgets::place(day.compute_bounds(window)),
                widgets::place(time.compute_bounds(window)),
                widgets::place(file.compute_bounds(window)),
                widgets::place(folder.compute_bounds(window)),
            ))
        },
        move || {
            if let Some(day) = watch_taken
                .upgrade()
                .and_then(|ui| ui.day.borrow().as_ref().map(|c| c.widget()))
            {
                widgets::take_asked(&on_page, &day);
            }
        },
    );
    // CI's places for the disk group (M8.84): the choice and Use this disk...,
    // or Back up now when a disk is chosen.
    let watch_disk = Rc::downgrade(&ui);
    log_places(
        &page,
        move |window| {
            let ui = watch_disk.upgrade()?;
            let parts = ui.disk_parts.borrow();
            let parts = parts.as_ref()?;
            if let Some(now) = &parts.now {
                return Some(format!(
                    "edel-settings: backup disk places now {}",
                    widgets::place(now.compute_bounds(window)),
                ));
            }
            let choose = parts.choose.as_ref()?;
            let use_disk = parts.use_disk.as_ref()?;
            Some(format!(
                "edel-settings: backup disk places choose {}, use {}",
                widgets::place(choose.compute_bounds(window)),
                widgets::place(use_disk.compute_bounds(window)),
            ))
        },
        || {},
    );
    page
}

/// Logs the line `ready` gives once it is the same in two frames, so CI reads
/// where the page's controls are (M8.83, M8.84). `ready` gives none until the
/// controls exist; `logged` runs once, after the line is out.
fn log_places(
    page: &gtk::Widget,
    ready: impl Fn(&gtk::Window) -> Option<String> + 'static,
    logged: impl Fn() + 'static,
) {
    let last = RefCell::new(String::new());
    page.add_tick_callback(move |page, _| {
        if !page.is_mapped() || page.width() == 0 {
            return glib::ControlFlow::Continue;
        }
        let Some(window) = page.root().and_downcast::<gtk::Window>() else {
            return glib::ControlFlow::Continue;
        };
        let Some(line) = ready(&window) else {
            return glib::ControlFlow::Continue;
        };
        if last.replace(line.clone()) != line {
            return glib::ControlFlow::Continue;
        }
        eprintln!("{line}");
        logged();
        glib::ControlFlow::Break
    });
}

/// Empties a box of its children.
fn clear_box(part: &gtk::Box) {
    while let Some(child) = part.first_child() {
        part.remove(&child);
    }
}

/// The disks a backup disk may be now, read from the running system's files
/// (`install::backup_choices`, with no root).
fn offered_now() -> Vec<install::DiskChoice> {
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let swaps = std::fs::read_to_string("/proc/swaps").unwrap_or_default();
    install::backup_choices(Path::new("/sys"), &mountinfo, &mounts, &swaps)
}

/// The last line of `text`, trimmed; empty when there is none.
fn last_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .unwrap_or_default()
        .to_string()
}

/// Whether a device name is a disk a backup disk can be: SCSI and USB sticks
/// (`sd`), NVMe and SD cards (`mmcblk`), which the monitor of `/dev` names.
fn disk_node(name: &str) -> bool {
    ["sd", "nvme", "mmcblk"].iter().any(|p| name.starts_with(p))
}

/// What a chosen disk's card says (M8.84, section 2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct Chosen {
    /// The last backup, under the disk's name.
    pub last: String,
    /// What the backups use and what is free, and the share of the disk used;
    /// none before the first backup.
    pub room: Option<(String, f64)>,
    /// Why the last backup did not finish, when it is newer than the last one
    /// that did.
    pub problem: Option<String>,
}

/// The chosen disk's card from its pin file's `text` (none when there is no
/// pin), at `now` in `tz`. What a failure was is said in Settings' own words
/// (review fix 15).
pub fn chosen_words(pin: Option<&str>, now: i64, tz: &glib::TimeZone) -> Chosen {
    let point = pin
        .and_then(history::pin_point)
        .filter(|point| history::point_time(point).is_some());
    let last = match &point {
        Some(point) => trf(
            "Last backup: {when}",
            &[("when", &when_words(point, now, tz))],
        ),
        None => tr("No backup yet").to_string(),
    };
    let at = point.as_deref().and_then(history::point_time);
    let problem = pin
        .and_then(history::pin_failure)
        .filter(|(time, ..)| {
            at.is_none_or(|at| history::point_time(time).is_some_and(|failed| failed > at))
        })
        // Worded here, in the person's language, not the sender's.
        .map(|(_, kind, why)| kind.sentence(None, &status::sentence(&why)));
    // How full the disk is, as its last backup left it.
    let room = pin.and_then(history::pin_space).map(|(used, free)| {
        let said = trf(
            "Backups use {used}, {free} free",
            &[
                ("used", &rows::bytes_text(used)),
                ("free", &rows::bytes_text(free)),
            ],
        );
        (said, used as f64 / used.saturating_add(free).max(1) as f64)
    });
    Chosen {
        last,
        room,
        problem,
    }
}

/// Whether the Erase button may run: the passphrase is typed, and the second
/// entry says the same (M8.84, section 2.1).
pub fn erase_ready(first: &str, again: &str) -> bool {
    !first.is_empty() && first == again
}

/// Whether the disk `now` lists is the one the person chose: the same name and
/// the same serial number, so a disk that was swapped is not erased (review
/// fix 7).
pub fn same_disk(chosen: &install::DiskChoice, now: &[install::DiskChoice]) -> bool {
    now.iter()
        .any(|disk| disk.name == chosen.name && disk.serial == chosen.serial)
}

/// Closes the confirm part and empties its entries.
fn close_confirm(confirm: &gtk::Box, first: &gtk::PasswordEntry, again: &gtk::PasswordEntry) {
    confirm.set_visible(false);
    first.set_text("");
    again.set_text("");
}

/// What `edel backup send` logs: its exit and the last line it said (review
/// fix 10).
fn log_send(out: &cmd::Outcome) {
    eprintln!(
        "edel-settings: backup disk send, exit {}, said {}",
        exit_text(out.code),
        last_line(&out.shown())
    );
}

/// What `edel backup disk forget` logs: its exit.
fn log_forget(out: &cmd::Outcome) {
    eprintln!(
        "edel-settings: backup disk forget, exit {}",
        exit_text(out.code)
    );
}

impl Ui {
    /// Shows the busy hero and reads `edel backup list` as the person, off
    /// the drawing thread.
    fn read(self: &Rc<Self>) {
        self.hero.show(
            "page-backup",
            true,
            false,
            tr("Reading your files' history"),
            "",
        );
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let Ok(run) = gio::spawn_blocking(|| cmd::edel(&["backup", "list"])).await else {
                return;
            };
            ui.show(&run);
        });
    }

    /// Empties the parts a reading rebuilds.
    fn clear(&self) {
        for part in [&self.restore, &self.space] {
            clear_box(part);
        }
        *self.day.borrow_mut() = None;
        *self.time.borrow_mut() = None;
        *self.time_holder.borrow_mut() = None;
        *self.file.borrow_mut() = None;
        *self.folder.borrow_mut() = None;
        self.times.borrow_mut().clear();
        self.laid.set(false);
    }

    /// Draws the page for what `edel backup list` said, then the Backup disk
    /// group (M8.84). An ext4 install shows only its one sentence and no group;
    /// a failed read keeps the group (review fix 13).
    fn show(self: &Rc<Self>, run: &cmd::Outcome) {
        self.clear();
        let on_ext4 = run.ok
            && listing(&run.out)
                .1
                .iter()
                .any(|line| *line == history::not_protected());
        self.protected.set(!on_ext4);
        self.show_history(run);
        self.read_disk();
    }

    /// The Restore and Space parts for what `edel backup list` said.
    fn show_history(self: &Rc<Self>, run: &cmd::Outcome) {
        let now = now_secs();
        if !run.ok {
            eprintln!(
                "edel-settings: backup page read edel backup list, exit {}, 0 points",
                exit_text(run.code)
            );
            self.hero.show(
                "status-problem",
                false,
                true,
                tr("Your files' history could not be read"),
                &status::said(&run.shown()),
            );
            return;
        }
        let (points, mut sentences) = listing(&run.out);
        // The disk's status line is the group's own, so it is no note here
        // (review fix 4: no raw point name on the page).
        let status = self.disk_status();
        sentences.retain(|line| status.as_deref() != Some(line.as_str()));
        // So are the damaged files, in the Damage check group (M8.85).
        let mine = users::current().map(damaged::of).unwrap_or_default();
        let named: Vec<(String, String)> = mine
            .iter()
            .map(|file| (file.name(), file.sentence()))
            .collect();
        sentences.retain(|line| !named.iter().any(|(_, said)| said == line));
        eprintln!(
            "edel-settings: backup page read edel backup list, exit {}, {} points",
            exit_text(run.code),
            points.len()
        );
        for line in &sentences {
            eprintln!("edel-settings: backup page says {}", status::sentence(line));
        }
        let mut notes = sentences.iter();
        if points.is_empty() {
            // Edel's sentence is the headline; the rest are read below it.
            let on_ext4 = sentences
                .iter()
                .any(|line| *line == history::not_protected());
            let (title, first) = if on_ext4 {
                // The command's sentence names its option; the page's own
                // words name the switch.
                notes.next();
                (tr("Earlier versions are not kept"), None)
            } else {
                (tr("No point yet"), notes.next())
            };
            let sub = match first {
                Some(line) => status::sentence(line),
                None if on_ext4 => tr(if edel::install::from_a_stick() {
                    STICK_KEEPS_NOTHING
                } else {
                    NOT_PROTECTED
                })
                .to_string(),
                None => String::new(),
            };
            self.hero.show("page-backup", false, false, title, &sub);
            let group = widgets::group(&self.restore);
            for line in notes {
                widgets::note_row(&group, &status::sentence(line));
            }
            return;
        }
        let (Some(newest), Some(oldest)) = (points.first(), points.last()) else {
            return;
        };
        let date = history::point_time(oldest)
            .and_then(|second| local(second, &self.tz))
            .and_then(|at| {
                let (y, m, d) = at.ymd();
                system::long_date(&format!("{y:04}-{m:02}-{d:02}"))
            })
            .unwrap_or_default();
        let newest = newest_words(newest, now, &self.tz);
        if named.is_empty() {
            self.hero.show(
                "status-ok",
                false,
                false,
                &newest,
                &trf("Kept back to {date}", &[("date", &date)]),
            );
        } else {
            // Damaged files come first, above everything the page offers.
            let title = if named.len() == 1 {
                tr("A file of yours is damaged").to_string()
            } else {
                trf(
                    "{count} of your files are damaged",
                    &[("count", &named.len().to_string())],
                )
            };
            self.hero
                .show("status-problem", false, true, &title, &newest);
            self.build_damage(&self.restore, &named, now);
        }
        let group = self.build_restore(&points, now);
        for line in notes {
            widgets::note_row(&group, &status::sentence(line));
        }
        if named.is_empty() {
            self.build_damage(&self.space, &named, now);
        }
        self.build_space();
    }

    /// The Damage check group (M8.85): when the files were checked last and
    /// what the check found, then each damaged file of this person's with
    /// what to do.
    fn build_damage(&self, part: &gtk::Box, named: &[(String, String)], now: i64) {
        widgets::heading(part, tr("Damage check"));
        let group = widgets::group(part);
        let checked = checked_words(&damaged::State::read(), now, &self.tz);
        eprintln!(
            "edel-settings: backup damage group shows {checked}, {} files",
            named.len()
        );
        widgets::fact_row(&group, tr("Last check"), &checked);
        for (name, line) in named {
            let row = widgets::row(&group, name, gtk::Box::builder().build().upcast_ref());
            plain(&row);
            row.subtitle.set_label(&status::sentence(line));
        }
        widgets::note_row(
            &group,
            tr(
                "Disks can change what they hold without a word. Once a month, on mains power, every file is checked, and the backup disk heals a damaged one when it has the same copy.",
            ),
        );
    }

    /// The Restore part for `points` (newest first): the Day and Time
    /// choices, the file and folder buttons, each with its line. Returns the
    /// group, which the caller adds the sentences to.
    fn build_restore(self: &Rc<Self>, points: &[String], now: i64) -> gtk::Box {
        let days = days(points, now, &self.tz);
        let keep = self.chosen.borrow().clone();
        let (day_at, time_at) = keep
            .as_deref()
            .and_then(|point| locate(&days, point))
            .unwrap_or((0, 0));
        let labels: Vec<String> = days.iter().map(|d| d.label.clone()).collect();
        *self.days.borrow_mut() = days;

        widgets::heading(&self.restore, tr("Restore"));
        let group = widgets::group(&self.restore);

        let day = widgets::Choice::new(labels);
        day.set_selected(day_at);
        let weak = Rc::downgrade(self);
        day.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                let at = ui.day.borrow().as_ref().map_or(0, |c| c.selected());
                ui.fill_times(at, 0);
            }
        });
        plain(&widgets::row(&group, tr("Day"), &day.widget()));
        *self.day.borrow_mut() = Some(day);

        let holder = gtk::Box::builder().build();
        plain(&widgets::row(&group, tr("Time"), holder.upcast_ref()));
        *self.time_holder.borrow_mut() = Some(holder);
        self.fill_times(day_at, time_at);

        let file = widgets::action(tr("Choose file..."), true);
        let row = widgets::row(&group, tr("A file"), file.upcast_ref());
        plain(&row);
        row.subtitle.set_label(tr(
            "Opens your home as it was then. The file comes back under its own name, or beside the one you have now, never over it.",
        ));
        self.connect_choose(&file, false);
        *self.file.borrow_mut() = Some(file);

        let folder = widgets::action(tr("Choose folder..."), false);
        let row = widgets::row(&group, tr("A folder"), folder.upcast_ref());
        plain(&row);
        row.subtitle.set_label(tr(
            "Opens your home as it was then. The folder comes back under its own name, or beside the one you have now, never over it.",
        ));
        self.connect_choose(&folder, true);
        *self.folder.borrow_mut() = Some(folder);

        self.laid.set(true);
        self.sync_buttons();
        group
    }

    /// Fills the Time choice with the points of day `at` (an index into
    /// the days), choosing time `time`, rebuilt in its holder.
    fn fill_times(self: &Rc<Self>, at: usize, time: usize) {
        let Some(points) = self.days.borrow().get(at).map(|d| d.points.clone()) else {
            return;
        };
        let Some(holder) = self.time_holder.borrow().clone() else {
            return;
        };
        while let Some(child) = holder.first_child() {
            holder.remove(&child);
        }
        let choice = widgets::Choice::new(times(&points, &self.tz));
        choice.set_selected(time);
        let weak = Rc::downgrade(self);
        choice.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.picked_time();
            }
        });
        // The holder is rebuilt, so the choice names its row itself.
        choice
            .widget()
            .update_property(&[gtk::accessible::Property::Label(tr("Time"))]);
        holder.append(&choice.widget());
        *self.chosen.borrow_mut() = points.get(time).cloned();
        *self.times.borrow_mut() = points;
        *self.time.borrow_mut() = Some(choice);
    }

    /// The Time choice was picked: the point it names is the one chosen.
    fn picked_time(&self) {
        let at = self.time.borrow().as_ref().map_or(0, |c| c.selected());
        *self.chosen.borrow_mut() = self.times.borrow().get(at).cloned();
    }

    /// Connects a file or folder button to the chooser.
    fn connect_choose(self: &Rc<Self>, button: &gtk::Button, folder: bool) {
        let weak = Rc::downgrade(self);
        button.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.choose(folder);
            }
        });
    }

    /// Asks for a file or a folder in the point chosen when Choose is
    /// clicked, opening in the person's home inside that point.
    fn choose(self: &Rc<Self>, folder: bool) {
        let at = self.time.borrow().as_ref().map_or(0, |c| c.selected());
        let Some(point) = self.times.borrow().get(at).cloned() else {
            return;
        };
        *self.chosen.borrow_mut() = Some(point.clone());
        let when = when_words(&point, now_secs(), &self.tz);
        let (title, kind, pick) = if folder {
            (
                trf("Restore a folder from {when}", &[("when", &when)]),
                "folder",
                widgets::Pick::Folder,
            )
        } else {
            (
                trf("Restore a file from {when}", &[("when", &when)]),
                "file",
                widgets::Pick::Open,
            )
        };
        let initial = point_folder(&point, &home(), |p| p.is_dir());
        eprintln!(
            "edel-settings: backup chooser opened at {} for a {kind}",
            initial.display()
        );
        let near = self.page.clone();
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let Some(picked) = widgets::pick_file(&near, &title, pick, Some(&initial)).await else {
                return;
            };
            let (path, from) = restore_words(&picked, &point);
            ui.restore(path, from);
        });
    }

    /// Runs `edel backup restore PATH --from POINT` as the person, off the
    /// drawing thread, with the buttons insensitive until it has said.
    fn restore(self: &Rc<Self>, path: String, from: String) {
        self.running.set(true);
        self.sync_buttons();
        let ui = self.clone();
        // Restore never writes over the file there now, so with one there the
        // copy comes back beside it.
        let beside = std::fs::symlink_metadata(&path).is_ok();
        glib::spawn_future_local(async move {
            let (p, f) = (path.clone(), from.clone());
            let done = gio::spawn_blocking(move || {
                let mut words: Vec<&str> = actions::RESTORE.args.to_vec();
                words.extend([p.as_str(), "--from", f.as_str()]);
                cmd::edel(&words)
            })
            .await;
            ui.running.set(false);
            let Ok(done) = done else {
                ui.sync_buttons();
                return;
            };
            eprintln!(
                "edel-settings: backup restore {path} from {from}, exit {}",
                exit_text(done.code)
            );
            let (text, failed) = if done.ok {
                (
                    restored_words(&path, &from, beside, now_secs(), &ui.tz),
                    false,
                )
            } else {
                (status::said(&done.shown()), true)
            };
            ui.result.set_label(&text);
            ui.result.set_visible(!text.is_empty());
            if failed {
                ui.result.add_css_class("edel-error");
            } else {
                ui.result.remove_css_class("edel-error");
            }
            ui.sync_buttons();
        });
    }

    /// The file and folder buttons are insensitive while a restore runs.
    fn sync_buttons(&self) {
        let on = !self.running.get();
        for button in [&self.file, &self.folder] {
            if let Some(button) = button.borrow().as_ref() {
                button.set_sensitive(on);
            }
        }
    }

    /// The status line of the chosen disk, as `edel backup list` ends with it;
    /// none when no disk is chosen.
    fn disk_status(&self) -> Option<String> {
        let uuid = settings::text_on_machine(DISK_KEY)?;
        let pin = std::fs::read_to_string(history::pin_path(&uuid)).ok();
        Some(history::status_line(pin.as_deref()))
    }

    /// Rebuilds the Backup disk group from the disks now (M8.84). Called when
    /// the page shows, when a disk action ends, and when `/dev` or the UUID
    /// links change while the page is shown. Only this group is rebuilt.
    fn read_disk(self: &Rc<Self>) {
        clear_box(&self.disk);
        *self.disk_parts.borrow_mut() = None;
        if !self.protected.get() {
            self.disk.set_visible(false);
            return;
        }
        self.disk.set_visible(true);
        widgets::heading(&self.disk, tr("Backup disk"));
        let group = widgets::group(&self.disk);
        let busy = self.disk_busy.get();
        let parts = match settings::text_on_machine(DISK_KEY) {
            Some(uuid) => self.build_chosen(&group, &uuid, busy),
            None => self.build_offer(&group, busy),
        };
        *self.disk_parts.borrow_mut() = Some(parts);
        if busy {
            let line = gtk::Box::builder().spacing(8).build();
            line.append(&gtk::Spinner::builder().spinning(true).build());
            line.append(
                &gtk::Label::builder()
                    .label(self.disk_doing.borrow().as_str())
                    .xalign(0.0)
                    .wrap(true)
                    .css_classes(["edel-row-subtitle"])
                    .build(),
            );
            self.disk.append(&line);
        }
    }

    /// The group with no disk chosen: the choice of the disks offered, Use this
    /// disk..., and the confirm part under it (sections 2.1 and review fix 7).
    fn build_offer(self: &Rc<Self>, group: &gtk::Box, busy: bool) -> DiskParts {
        let offers = offered_now();
        eprintln!(
            "edel-settings: backup disk group offers {} disks",
            offers.len()
        );
        let choice = (!offers.is_empty()).then(|| {
            widgets::Choice::new(offers.iter().map(|offer| offer.title.clone()).collect())
        });
        let choose: gtk::Widget = match &choice {
            // A disk's name is cut short, so the row fits a Compact window.
            Some(choice) => {
                choice.set_width(140);
                choice.widget()
            }
            None => gtk::Label::builder()
                .label(tr("Plug in a USB disk"))
                .xalign(1.0)
                .css_classes(["edel-row-subtitle"])
                .build()
                .upcast(),
        };
        let use_disk = widgets::action(tr("Use this disk..."), true);
        use_disk.set_sensitive(!offers.is_empty() && !busy);
        let controls = gtk::Box::builder()
            .spacing(12)
            .valign(gtk::Align::Center)
            .build();
        controls.append(&choose);
        controls.append(&use_disk);
        let row = widgets::row(group, tr("Back up to a disk"), controls.upcast_ref());
        plain(&row);
        row.subtitle.set_label(tr(
            "Erases a USB disk, then copies your files' history to it whenever it is plugged in, and once a day while it is.",
        ));

        // The confirm part, below the row and in the page's own look: the
        // warning, the passphrase twice, the note, then Cancel and Erase.
        let confirm = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(0)
            .visible(false)
            .build();
        group.append(&confirm);
        let warn = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .css_classes(["edel-error"])
            .accessible_role(gtk::AccessibleRole::Alert)
            .build();
        // The passphrase twice, each a row of the card with its entry as the
        // control, as every other row's: `widgets::row` names the entry for a
        // screen reader after the row's title.
        let first = widgets::password_entry("", widgets::CONTROL_WIDTH);
        let again = widgets::password_entry("", widgets::CONTROL_WIDTH);
        let note = gtk::Label::builder()
            .label(tr(
                "Write the passphrase down and keep it apart from the disk: it is needed to bring your files back on another computer. This one opens the disk by itself.",
            ))
            .xalign(0.0)
            .wrap(true)
            .css_classes(["edel-row-subtitle"])
            .build();
        let cancel = widgets::action(tr("Cancel"), false);
        // Red words on the plain button, as every other erase in Settings.
        let erase = widgets::action(tr("Erase and back up"), false);
        erase.add_css_class("edel-danger");
        erase.set_sensitive(false);
        let padded = |child: &gtk::Widget| {
            let line = gtk::Box::builder().css_classes(["edel-row"]).build();
            child.set_hexpand(true);
            line.append(child);
            confirm.append(&line);
        };
        padded(warn.upcast_ref());
        plain(&widgets::row(
            &confirm,
            tr("Passphrase"),
            first.upcast_ref(),
        ));
        plain(&widgets::row(&confirm, tr("Again"), again.upcast_ref()));
        padded(note.upcast_ref());
        padded(widgets::dialog_buttons(&[&cancel, &erase]).upcast_ref());
        {
            let (again, erase) = (again.clone(), erase.clone());
            first.connect_changed(move |first| {
                erase.set_sensitive(erase_ready(&first.text(), &again.text()));
            });
        }
        {
            let (first, erase) = (first.clone(), erase.clone());
            again.connect_changed(move |again| {
                erase.set_sensitive(erase_ready(&first.text(), &again.text()));
            });
        }
        // Escape closes the confirm part; Return in an entry never erases.
        let keys = gtk::EventControllerKey::new();
        {
            let (confirm, first, again, use_disk) = (
                confirm.clone(),
                first.clone(),
                again.clone(),
                use_disk.clone(),
            );
            keys.connect_key_pressed(move |_, key, _, _| {
                if key == gdk::Key::Escape {
                    close_confirm(&confirm, &first, &again);
                    use_disk.grab_focus();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            });
        }
        confirm.add_controller(keys);
        {
            let (confirm, first, again) = (confirm.clone(), first.clone(), again.clone());
            cancel.connect_clicked(move |_| {
                close_confirm(&confirm, &first, &again);
            });
        }
        // Use this disk...: the confirm names the disk's title and its device.
        {
            let (offers, choice, confirm, first, warn, erase) = (
                offers.clone(),
                choice.clone(),
                confirm.clone(),
                first.clone(),
                warn.clone(),
                erase.clone(),
            );
            use_disk.connect_clicked(move |_| {
                let at = choice.as_ref().map_or(0, |c| c.selected());
                let Some(offer) = offers.get(at) else {
                    return;
                };
                let disk = format!("{} (/dev/{})", offer.title, offer.name);
                let disk = [("disk", disk.as_str())];
                let sys = std::path::Path::new("/sys");
                // It may be the only backup of another computer.
                warn.set_label(&if edel::install::is_backup_disk(sys, &offer.name) {
                    trf(
                        "Everything on {disk} will be erased. It is a backup disk already: the backups on it, perhaps another computer's, go too.",
                        &disk,
                    )
                } else {
                    trf("Everything on {disk} will be erased.", &disk)
                });
                erase.set_label(&trf("Erase and use {disk}", &[("disk", &offer.title)]));
                confirm.set_visible(true);
                first.grab_focus();
            });
        }
        {
            let weak = Rc::downgrade(self);
            let (offers, choice, first, again) =
                (offers.clone(), choice.clone(), first.clone(), again.clone());
            erase.connect_clicked(move |_| {
                let at = choice.as_ref().map_or(0, |c| c.selected());
                let (Some(ui), Some(chosen)) = (weak.upgrade(), offers.get(at).cloned()) else {
                    return;
                };
                ui.disk_erase(chosen, first.clone(), again.clone());
            });
        }
        DiskParts {
            choose: Some(choose),
            use_disk: Some(use_disk),
            now: None,
        }
    }

    /// The group with a disk chosen: one card about that disk, with no lines
    /// across it. Its icon, name and last backup beside Back up now, faded
    /// with what to do under it while the disk is away; how full it is as a bar; and under the
    /// bar the same in words beside Stop using this disk, which asks first
    /// (section 2.2 and review fix 11).
    fn build_chosen(self: &Rc<Self>, group: &gtk::Box, uuid: &str, busy: bool) -> DiskParts {
        let pin = std::fs::read_to_string(history::pin_path(uuid)).ok();
        let plugged = Path::new(BY_UUID).join(uuid).exists();
        let words = chosen_words(pin.as_deref(), now_secs(), &self.tz);
        eprintln!(
            "edel-settings: backup disk group shows {uuid}, {}, last {}, plugged {}",
            pin.as_deref()
                .and_then(history::pin_disk)
                .unwrap_or_else(|| "no name".to_string()),
            pin.as_deref()
                .and_then(history::pin_point)
                .unwrap_or_else(|| "none".to_string()),
            if plugged { "yes" } else { "no" },
        );
        let now = widgets::action(tr("Back up now"), true);
        now.set_sensitive(plugged && !busy);
        // While the disk is away the button stays, faded, with what to do
        // under it, so people know it is there (Alimardon's choice).
        let away = gtk::Label::builder()
            .label(tr("Plug it in to back up"))
            .visible(!plugged)
            .css_classes(["edel-row-subtitle"])
            .build();
        now.set_halign(gtk::Align::End);
        let control = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .valign(gtk::Align::Center)
            .build();
        control.append(&now);
        control.append(&away);
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["edel-disk"])
            .build();
        group.append(&card);
        // The disk by the name people chose it by.
        let name = pin.as_deref().and_then(history::pin_disk);
        let row = widgets::row(
            &card,
            name.as_deref().unwrap_or(tr("Backup disk")),
            control.upcast_ref(),
        );
        plain(&row);
        row.set_icon("disk");
        row.subtitle.set_label(&words.last);
        {
            let weak = Rc::downgrade(self);
            now.connect_clicked(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.disk_action(
                        &["backup", "send"],
                        tr("Backing up your files to the backup disk"),
                        status::DiskDoing::Send,
                        log_send,
                    );
                }
            });
        }
        let line = |text: &str| {
            gtk::Label::builder()
                .label(text)
                .xalign(0.0)
                .hexpand(true)
                .wrap(true)
                .css_classes(["edel-row-subtitle"])
                .build()
        };
        if let Some(why) = &words.problem {
            let problem = line(&trf(
                "The last backup did not finish: {why}",
                &[("why", why)],
            ));
            problem.add_css_class("edel-error");
            card.append(&problem);
        }
        let forget = gtk::Button::builder()
            .label(tr("Stop using this disk"))
            .valign(gtk::Align::Center)
            .sensitive(!busy)
            .css_classes(["edel-link"])
            .build();
        if let Some((_, share)) = &words.room {
            card.append(&gtk::ProgressBar::builder().fraction(*share).build());
        }
        let foot = gtk::Box::builder()
            .spacing(10)
            .css_classes(["edel-row"])
            .build();
        foot.append(&line(words.room.as_ref().map_or("", |(said, _)| said)));
        foot.append(&forget);
        card.append(&foot);
        {
            let weak = Rc::downgrade(self);
            let page = self.page.clone();
            forget.connect_clicked(move |_| {
                let weak = weak.clone();
                widgets::confirm(
                    &page,
                    tr("Stop using this disk?"),
                    tr("To use it again, it is erased first. What is on it stays, and opens with its passphrase."),
                    tr("Stop using this disk"),
                    true,
                    move || {
                        if let Some(ui) = weak.upgrade() {
                            ui.disk_action(
                                &["backup", "disk", "forget"],
                                tr("Stopping the use of the backup disk"),
                                status::DiskDoing::Forget,
                                log_forget,
                            );
                        }
                    },
                );
            });
        }
        DiskParts {
            choose: None,
            use_disk: None,
            now: Some(now),
        }
    }

    /// Shows a disk action as busy, runs `edel ARGS` as root off the drawing
    /// thread, then reads the page again and says what it did (review fixes 8
    /// and 9).
    fn disk_action(
        self: &Rc<Self>,
        args: &'static [&'static str],
        doing: &str,
        what: status::DiskDoing,
        log: fn(&cmd::Outcome),
    ) {
        self.disk_running(true, doing);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let Ok(out) = gio::spawn_blocking(move || cmd::edel_as_root(args, None)).await else {
                ui.disk_busy.set(false);
                ui.read_disk();
                return;
            };
            log(&out);
            ui.disk_busy.set(false);
            ui.disk_said(&out, what);
            ui.read();
        });
    }

    /// Erases the chosen disk and makes its first backup, after the password
    /// dialog (review fix 1). The disk must still be the one the person chose
    /// (review fix 7). The passphrase is given to the dialog, and to nothing else.
    fn disk_erase(
        self: &Rc<Self>,
        chosen: install::DiskChoice,
        first: gtk::PasswordEntry,
        again: gtk::PasswordEntry,
    ) {
        if !same_disk(&chosen, &offered_now()) {
            self.disk_result_said(tr("The disk changed. Choose it again."), true);
            self.read_disk();
            return;
        }
        let dev = format!("/dev/{}", chosen.name);
        let doing = trf(
            "Erasing {disk} and making the first backup",
            &[("disk", &dev)],
        );
        let passphrase = first.text().to_string();
        let weak_run = Rc::downgrade(self);
        let weak_done = Rc::downgrade(self);
        let (first_run, again_run, doing_run) = (first.clone(), again.clone(), doing.clone());
        let running = move |on: bool| {
            if on {
                first_run.set_text("");
                again_run.set_text("");
            }
            if let Some(ui) = weak_run.upgrade() {
                ui.disk_running(on, &doing_run);
            }
        };
        let done = move |out: cmd::Outcome| {
            let Some(ui) = weak_done.upgrade() else {
                return;
            };
            eprintln!(
                "edel-settings: backup disk make {dev}, exit {}",
                exit_text(out.code)
            );
            ui.disk_busy.set(false);
            ui.disk_said(&out, status::DiskDoing::Choose);
            ui.read();
        };
        ask::ask_full(
            &self.page,
            &ERASE,
            vec![format!("/dev/{}", chosen.name), "--yes".to_string()],
            Some(passphrase),
            running,
            done,
        );
    }

    /// Sets the busy state, and the line under the group that says what runs.
    fn disk_running(self: &Rc<Self>, on: bool, doing: &str) {
        self.disk_busy.set(on);
        if on {
            *self.disk_doing.borrow_mut() = doing.to_string();
        }
        self.read_disk();
    }

    /// Says what a disk action did under the group: edel's last line on
    /// success, else the page's words for the failure.
    fn disk_said(&self, out: &cmd::Outcome, what: status::DiskDoing) {
        if out.ok {
            self.disk_result_said(&status::sentence(&last_line(&out.shown())), false);
        } else {
            let text = status::plain_disk_failure(what, &out.shown(), out.code, cmd::is_root());
            self.disk_result_said(&text, true);
        }
    }

    /// Shows `text` under the group, in the problem colour when `failed`.
    fn disk_result_said(&self, text: &str, failed: bool) {
        self.disk_result.set_label(text);
        self.disk_result.set_visible(!text.is_empty());
        if failed {
            self.disk_result.add_css_class("edel-error");
        } else {
            self.disk_result.remove_css_class("edel-error");
        }
    }

    /// Watches `/dev` for disks coming and going, and `/dev/disk/by-uuid` for
    /// their links (review fix 6). Held only while the page is shown.
    fn watch_disks(self: &Rc<Self>) {
        let mut held = Vec::new();
        for (dir, disks_only) in [("/dev", true), (BY_UUID, false)] {
            let Ok(monitor) = gio::File::for_path(dir)
                .monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            else {
                continue;
            };
            let weak = Rc::downgrade(self);
            monitor.connect_changed(move |_, file, _, _| {
                let name = file
                    .basename()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if disks_only && !disk_node(&name) {
                    return;
                }
                if let Some(ui) = weak.upgrade() {
                    ui.read_disk();
                }
            });
            held.push(monitor);
        }
        *self.disk_watch.borrow_mut() = held;
    }

    /// Lets go of the monitors when the page is hidden.
    fn unwatch_disks(&self) {
        for monitor in self.disk_watch.borrow_mut().drain(..) {
            let _ = monitor.cancel();
        }
    }

    /// The free space history shares, and the rule that keeps it.
    fn build_space(&self) {
        widgets::heading(&self.space, tr("Space"));
        let group = widgets::group(&self.space);
        widgets::value_row(&group, tr("Storage"), &computer::storage());
        let share = history::FREE_SHARE_PERCENT.to_string();
        widgets::note_row(
            &group,
            &trf(
                "History keeps only what changed, in this free space. When less than {share} percent of the disk is free, the oldest points are let go first, so history never fills it.",
                &[("share", &share)],
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-20 10:15:00 UTC, the example of the spec.
    const NOW: i64 = 1_797_761_700;

    /// Five hours east, as the test's local time (the spec's +05:00).
    fn east() -> glib::TimeZone {
        glib::TimeZone::from_offset(5 * 3600)
    }

    #[test]
    fn ext4_says_one_sentence() {
        let (points, sentences) = listing(&history::not_protected());
        assert!(points.is_empty());
        assert_eq!(sentences.len(), 1);
        assert!(sentences[0].contains("Protect your files"));
    }

    #[test]
    fn points_and_left_out_lines_part() {
        let text = "2026-12-20T101500Z\n2026-02-30T000000Z\nlost+found\n\n2026-12-19T090000Z\n/home/ci/big is not in the history\n";
        let (points, sentences) = listing(text);
        assert_eq!(points, ["2026-12-20T101500Z", "2026-12-19T090000Z"]);
        assert_eq!(
            sentences,
            [
                "2026-02-30T000000Z",
                "lost+found",
                "/home/ci/big is not in the history"
            ]
        );
    }

    #[test]
    fn points_group_by_local_day() {
        let zone = east();
        let a = "2026-12-20T101500Z".to_string();
        // 20:00 UTC on the 19th is 01:00 on the 20th at +05:00.
        let b = "2026-12-19T200000Z".to_string();
        // 18:00 UTC on the 19th is 23:00 on the 19th at +05:00.
        let c = "2026-12-19T180000Z".to_string();
        let d = "2025-12-12T090000Z".to_string();
        let days = days(&[c.clone(), d.clone(), b.clone(), a.clone()], NOW, &zone);
        assert_eq!(days.len(), 3);
        assert_eq!(days[0].label, "Today");
        assert_eq!(days[0].points, [a.clone(), b.clone()], "newest first");
        assert_eq!(days[1].label, "Yesterday");
        assert_eq!(days[1].points, [c]);
        assert!(days[2].label.contains("2025"), "another year names it");
        assert_eq!(days[2].points, [d]);
    }

    #[test]
    fn times_show_seconds_when_two_share_a_minute() {
        let zone = glib::TimeZone::utc();
        let two = ["2026-12-20T101530Z", "2026-12-20T101500Z"].map(str::to_string);
        assert_eq!(times(&two, &zone), ["10:15:30", "10:15:00"]);
        let apart = ["2026-12-20T101500Z", "2026-12-20T090000Z"].map(str::to_string);
        assert_eq!(times(&apart, &zone), ["10:15", "09:00"]);
    }

    #[test]
    fn the_last_check_reads_its_day() {
        let mut state = damaged::State::default();
        let words = |state: &damaged::State| checked_words(state, NOW, &east());
        assert_eq!(words(&state), "Not yet");
        state.started = "2026-12-20T090000Z".into();
        assert_eq!(words(&state), "Under way");
        state.finished = "2026-12-20T093000Z".into();
        assert_eq!(words(&state), "Today");
        state.finished = "2026-12-19T093000Z".into();
        assert_eq!(words(&state), "Yesterday");
    }

    #[test]
    fn when_words_read_the_day_and_the_local_time() {
        let zone = east();
        assert_eq!(
            when_words("2026-12-20T101500Z", NOW, &zone),
            "today at 15:15"
        );
        assert_eq!(
            when_words("2026-12-19T180000Z", NOW, &zone),
            "yesterday at 23:00"
        );
        assert_eq!(
            newest_words("2026-12-20T101500Z", NOW, &zone),
            "Newest point: today at 15:15"
        );
    }

    #[test]
    fn restore_says_where_the_copy_came_back_in_the_page_words() {
        let zone = east();
        let point = "2026-12-20T101500Z";
        assert_eq!(
            restored_words("/home/ci/notes.txt", point, false, NOW, &zone),
            "notes.txt is back as it was today at 15:15."
        );
        assert_eq!(
            restored_words("/home/ci/notes.txt", point, true, NOW, &zone),
            "notes.txt as it was today at 15:15 is back, beside the one you have now."
        );
    }

    #[test]
    fn restore_words_maps_a_point_path() {
        let chosen = "2026-12-20T090000Z";
        let inside = Path::new(places::HISTORY).join("2026-12-20T101500Z/ci/notes.txt");
        assert_eq!(
            restore_words(&inside, chosen),
            ("/home/ci/notes.txt".to_string(), chosen.to_string())
        );
        let other = Path::new("/home/ci/notes.txt");
        assert_eq!(
            restore_words(other, chosen),
            ("/home/ci/notes.txt".to_string(), chosen.to_string())
        );
        let point = Path::new(places::HISTORY).join("2026-12-20T101500Z");
        assert_eq!(
            restore_words(&point, chosen).0,
            point.display().to_string(),
            "the point itself goes as it is, and edel refuses it"
        );
    }

    #[test]
    fn point_folder_is_the_home_in_the_point() {
        let point = "2026-12-20T101500Z";
        let home = Path::new("/home/ci");
        assert_eq!(
            point_folder(point, home, |p| p.ends_with("ci")),
            Path::new(places::HISTORY).join(point).join("ci")
        );
        assert_eq!(
            point_folder(point, home, |_| false),
            Path::new(places::HISTORY).join(point)
        );
    }

    #[test]
    fn chosen_point_is_found_by_name() {
        let days = days(
            &[
                "2026-12-20T101500Z".to_string(),
                "2026-12-19T090000Z".to_string(),
            ],
            NOW,
            &glib::TimeZone::utc(),
        );
        assert_eq!(locate(&days, "2026-12-19T090000Z"), Some((1, 0)));
        assert_eq!(locate(&days, "2026-12-01T000000Z"), None);
    }

    #[test]
    fn a_chosen_disk_shows_its_last_backup_and_its_room() {
        let zone = east();
        let new = chosen_words(None, NOW, &zone);
        assert_eq!((new.last.as_str(), new.problem), ("No backup yet", None));
        assert_eq!(new.room, None);
        let pin = "2026-12-20T101500Z\ndisk SanDisk Ultra · 32 GB\nspace 12000000000 20000000000\n";
        assert_eq!(
            chosen_words(Some(pin), NOW, &zone),
            Chosen {
                last: "Last backup: today at 15:15".into(),
                room: Some(("Backups use 12 GB, 20 GB free".into(), 0.375)),
                problem: None
            }
        );
    }

    #[test]
    fn a_failure_newer_than_the_last_point_is_the_problem() {
        let problem = |pin| chosen_words(Some(pin), NOW, &east()).problem;
        let full = "2026-12-20T101500Z\nfailed 2026-12-20T111500Z full the backup disk is full\n";
        assert_eq!(problem(full).as_deref(), Some("the backup disk is full"));
        // An older failure is not one: the point after it is.
        let older = "2026-12-20T111500Z\nfailed 2026-12-20T101500Z full the backup disk is full\n";
        assert_eq!(problem(older), None);
        // A failure with no point yet is one.
        let pulled = problem("failed 2026-12-20T111500Z pulled x\n").unwrap();
        assert!(pulled.starts_with("the backup disk was taken out"));
        // An other failure says the sentence edel wrote, as it wrote it.
        let other = "2026-12-20T101500Z\nfailed 2026-12-20T111500Z other btrfs could not send it\n";
        assert_eq!(problem(other).as_deref(), Some("Btrfs could not send it."));
    }

    #[test]
    fn erase_waits_for_the_same_passphrase_typed_twice() {
        assert!(!erase_ready("", ""));
        assert!(!erase_ready("edel-ci-backup", ""));
        assert!(!erase_ready("edel-ci-backu", "edel-ci-backup"));
        assert!(erase_ready("edel-ci-backup", "edel-ci-backup"));
    }

    #[test]
    fn the_disk_erased_is_the_disk_chosen() {
        let disk = |serial: &str| install::DiskChoice {
            name: "sdb".into(),
            title: "SanDisk Ultra".into(),
            serial: Some(serial.into()),
        };
        let chosen = disk("A1");
        assert!(same_disk(&chosen, &[disk("A1")]));
        assert!(
            !same_disk(&chosen, &[disk("B2")]),
            "another stick under the same name"
        );
        assert!(!same_disk(&chosen, &[]), "the stick is gone");
    }

    #[test]
    fn the_monitor_names_only_disks() {
        assert!(disk_node("sdb") && disk_node("nvme0n1") && disk_node("mmcblk0"));
        assert!(!disk_node("tty0") && !disk_node("null") && !disk_node("disk"));
    }

    #[test]
    fn the_last_line_is_the_one_edel_said_last() {
        assert_eq!(last_line("first\n\nsent it\n"), "sent it");
        assert_eq!(last_line(""), "");
    }
}

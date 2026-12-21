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

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::history;
use edel::i18n::{n_, tr, trf};
use edel::places;

use crate::{about, actions, cmd, status, system, widgets};

const INTRO: &str = n_("Bring back a file or folder as it was earlier.");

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
    /// Set once the places are logged, so CI reads them once.
    placed: Cell<bool>,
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
        placed: Cell::new(false),
    });

    // What the history holds is read when the page is shown, not on a timer.
    // This handler holds the page's state, as updates' does: the page lives as
    // long as the window, and with only weak holders it was gone at once.
    let shown = ui.clone();
    page.connect_map(move |_| shown.read());

    // CI's places line: once the Restore part is laid out, its controls'
    // places, logged once two frames agree; Day takes the keyboard when the
    // page was asked for by name (`--page backup`).
    let watch = Rc::downgrade(&ui);
    let last = RefCell::new(String::new());
    page.add_tick_callback(move |page, _| {
        let Some(ui) = watch.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if ui.placed.get() {
            return glib::ControlFlow::Break;
        }
        if !ui.laid.get() || !page.is_mapped() || page.width() == 0 {
            return glib::ControlFlow::Continue;
        }
        let Some(window) = page.root().and_downcast::<gtk::Window>() else {
            return glib::ControlFlow::Continue;
        };
        let day = ui.day.borrow().as_ref().map(|c| c.widget());
        let time = ui.time.borrow().as_ref().map(|c| c.widget());
        let file = ui.file.borrow().clone();
        let folder = ui.folder.borrow().clone();
        let (Some(day), Some(time), Some(file), Some(folder)) = (day, time, file, folder) else {
            return glib::ControlFlow::Continue;
        };
        let line = format!(
            "edel-settings: backup group places day {}, time {}, file {}, folder {}",
            widgets::place(day.compute_bounds(&window)),
            widgets::place(time.compute_bounds(&window)),
            widgets::place(file.compute_bounds(&window)),
            widgets::place(folder.compute_bounds(&window)),
        );
        if last.replace(line.clone()) != line {
            return glib::ControlFlow::Continue;
        }
        eprintln!("{line}");
        ui.placed.set(true);
        widgets::take_asked(page, &day);
        glib::ControlFlow::Break
    });
    page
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
            while let Some(child) = part.first_child() {
                part.remove(&child);
            }
        }
        *self.day.borrow_mut() = None;
        *self.time.borrow_mut() = None;
        *self.time_holder.borrow_mut() = None;
        *self.file.borrow_mut() = None;
        *self.folder.borrow_mut() = None;
        self.times.borrow_mut().clear();
        self.laid.set(false);
    }

    /// Draws the page for what `edel backup list` said.
    fn show(self: &Rc<Self>, run: &cmd::Outcome) {
        self.clear();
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
        let (points, sentences) = listing(&run.out);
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
                (tr("No history on this machine"), notes.next())
            } else {
                (tr("No point yet"), notes.next())
            };
            let sub = first.map(|line| status::sentence(line)).unwrap_or_default();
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
        self.hero.show(
            "status-ok",
            false,
            false,
            &newest_words(newest, now, &self.tz),
            &trf("Kept back to {date}", &[("date", &date)]),
        );
        let group = self.build_restore(&points, now);
        for line in notes {
            widgets::note_row(&group, &status::sentence(line));
        }
        self.build_space();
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

    /// The free space history shares, and the rule that keeps it.
    fn build_space(&self) {
        widgets::heading(&self.space, tr("Space"));
        let group = widgets::group(&self.space);
        widgets::value_row(&group, tr("Storage"), &about::storage());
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
}

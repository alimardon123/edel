//! Changing files: starting the jobs, showing how far they are, the
//! questions before and during them, and what is said afterwards.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use cpui::{Align, Response, Theme, Ui};
use edel::i18n::{tr, trf};
use edel_look::board::Board;
use edel_look::buttons::{Round, Shades};
use edel_look::exchange::News;
use edel_look::{Look, colour, grown};
use rustix::io::Errno;

use super::about::{DETAILS, WITH};
use super::keys::Do;
use super::many::{Many, NAMES};
use super::tab::Where;
use super::view::{counted, icon_of, small_picture, when};
use super::{Go, Window};
use crate::disk::{Why, numbered};
use crate::disks::{self, Disk, Trouble};
use crate::doing::{self, Doing, Running};
use crate::folder::{self, Entry};
use crate::jobs::{Answer, Change, Job, Report};
use crate::kinds;
use crate::pack;
use crate::pdf;
use crate::photo;
use crate::places;
use crate::trash;

cpui::actions! {
    /// What a message at the bottom offers.
    pub enum Offer {
        Undo = "undo",
    }
}

/// How wide the buttons on the line are.
const TOOL: f32 = 22.0;
const TAKEN: &str = "taken";
const DELETE: &str = "delete";
const PASSWORD: &str = "password";
const TROUBLE: &str = "trouble";
/// How long a job runs before it shows, so that short ones never flash up.
const QUIET: Duration = Duration::from_millis(400);
/// The most changes that can be undone, one after the other.
const REMEMBERED: usize = 50;

/// A name that is being typed in place of the old one.
pub struct Renaming {
    pub path: PathBuf,
    pub words: String,
    /// Just begun, so it wants the keyboard.
    pub fresh: bool,
}

/// What a person is asked, or told, in the middle of the window.
#[derive(Default)]
pub struct Asked {
    /// The same answer for all the others.
    all: bool,
    /// To be deleted for good once they say yes.
    doomed: Vec<PathBuf>,
    /// Whether that is because the disk has no Trash.
    no_trash: bool,
    trouble: Vec<(PathBuf, Why)>,
    /// Archives that want a password.
    locked: Vec<Locked>,
}

/// What wants a password.
enum Shut {
    Archive(PathBuf),
    Disk(Disk),
}

pub struct Locked {
    what: Shut,
    /// One was given, and it was wrong.
    again: bool,
    words: String,
    fresh: bool,
}

/// Files on their way with the pointer.
#[derive(Default)]
pub struct Carried {
    pub paths: Vec<PathBuf>,
    /// The folder under the pointer.
    pub aim: Option<PathBuf>,
    /// The same in the frame before, which is drawn.
    pub aimed: Option<PathBuf>,
    /// Where files of another app are over the window, and which were let
    /// go there, in this frame.
    pub over: Option<(f32, f32)>,
    pub dropped: Option<((f32, f32), Vec<PathBuf>)>,
}

/// What the toolkit carries; the files are in `Carried`.
pub struct Load;

/// Files let go, over which folder, and whether they come from this window.
pub type Put = (Vec<PathBuf>, PathBuf, bool);

impl Carried {
    /// The same for a whole half, whose folders come first.
    pub fn onto_half(&mut self, ui: &mut Ui<'_>, on: &Response, to: &Path) -> Option<Put> {
        let aim = self.aim.take();
        let put = self.onto(ui, on, to);
        // Files let go in their own folder stay as they are.
        let own = self.paths.iter().any(|one| one.parent() == Some(to));
        self.aim = aim.or(self.aim.take().filter(|_| !own));
        put
    }

    /// Takes what is let go over `on`, which shows the folder `to`.
    pub fn onto(&mut self, ui: &mut Ui<'_>, on: &Response, to: &Path) -> Option<Put> {
        let inside = |at: (f32, f32)| on.rect().contains(at.0, at.1);
        if self.over.is_some_and(inside) {
            self.aim = Some(to.into());
        }
        if self.dropped.as_ref().is_some_and(|(at, _)| inside(*at)) {
            let (_, files) = self.dropped.take()?;
            return Some((files, to.into(), false));
        }
        if self.paths.is_empty() {
            return None;
        }
        let mut target = ui.drop_target::<Load>(on);
        if target.hovered() && !self.paths.iter().any(|one| one == to) {
            self.aim = Some(to.into());
        }
        target
            .drop()
            .map(|_| (std::mem::take(&mut self.paths), to.into(), true))
    }
}

impl Window {
    /// The folder shown, where files can be put into it.
    pub(super) fn open_to_change(&self) -> Option<PathBuf> {
        let Where::Folder(at) = &self.tab()?.at else {
            return None;
        };
        (!trash::holds(at)).then(|| at.clone())
    }

    pub(super) fn in_trash(&self) -> bool {
        self.tab()
            .is_some_and(|tab| tab.at == Where::Folder(places::trash()))
    }

    pub(super) fn chosen(&self) -> Vec<PathBuf> {
        let Some(tab) = self.tab() else {
            return Vec::new();
        };
        tab.chosen.iter().map(|one| tab.path(*one)).collect()
    }

    pub(super) fn can(&self, what: &Do) -> bool {
        let many = self.tab().map_or(0, |tab| tab.chosen.len());
        let trashed = self.tab().is_some_and(|tab| trash::holds(&tab.at.base()));
        match what {
            Do::Cut | Do::ToTrash => many > 0 && !trashed,
            Do::Copy => many > 0,
            Do::Rename => many > 0 && !trashed,
            Do::NewFolder | Do::NewFile => self.open_to_change().is_some(),
            Do::Paste => self.open_to_change().is_some() && self.has_files(),
            Do::Pack => many > 0 && !trashed && pack::there(),
            Do::Unpack => {
                let chosen = self.chosen();
                let packed = |one: &PathBuf| one.file_name().is_some_and(pack::unpacks);
                many > 0 && !trashed && pack::there() && chosen.iter().all(packed)
            }
            Do::Turn(_) | Do::Shrink(_) => {
                many > 0 && !trashed && self.chosen().iter().all(|one| photo::reads(one))
            }
            Do::Join => {
                many > 1 && !trashed && pdf::there() && self.chosen().iter().all(|one| pdf::is(one))
            }
            Do::OpenWith => self.tab().is_some_and(|tab| {
                let folder = |one: &u32| tab.all[*one as usize].is_folder();
                many > 0 && !trashed && !tab.chosen.iter().any(folder)
            }),
            Do::Tag(_) => many > 0 && !trashed,
            Do::Undo => !self.undo.is_empty(),
            Do::Redo => !self.redo.is_empty(),
            Do::PutBack => many > 0 && self.in_trash(),
            Do::Delete => many > 0 && (!trashed || self.in_trash()),
            Do::EmptyTrash => self.in_trash() && self.tab().is_some_and(|tab| !tab.all.is_empty()),
            _ => true,
        }
    }

    fn has_files(&self) -> bool {
        self.exchange
            .as_ref()
            .map_or(self.board.is_some(), |exchange| exchange.has_files())
    }

    pub(super) fn change(&mut self, what: &Do) {
        if !self.can(what) {
            return;
        }
        let chosen = self.chosen();
        match what {
            Do::Cut | Do::Copy => {
                let board = Board {
                    cut: *what == Do::Cut,
                    paths: chosen,
                };
                if let Some(exchange) = &self.exchange {
                    exchange.copy(board.clone());
                }
                self.board = Some(board);
            }
            Do::Paste => match self.board.clone() {
                Some(board) => self.paste(board),
                None => {
                    if let Some(exchange) = &self.exchange {
                        exchange.paste();
                    }
                }
            },
            Do::NewFolder | Do::NewFile => {
                let Some(at) = self.open_to_change() else {
                    return;
                };
                let folder = *what == Do::NewFolder;
                let name = if folder {
                    tr("New folder")
                } else {
                    tr("New file.txt")
                };
                let at = at.join(free(&at, name));
                self.start(if folder {
                    Job::NewFolder(at)
                } else {
                    Job::NewFile(at)
                });
            }
            Do::Rename => {
                if chosen.len() > 1 {
                    self.many = self.tab().map(Many::new);
                } else if let Some(path) = chosen.into_iter().next() {
                    self.rename(path);
                }
            }
            Do::Pack => {
                // Beside the first, as what a search found has no one folder.
                if let Some(to) = chosen.first().and_then(|one| one.parent()) {
                    let to = to.to_path_buf();
                    self.start(Job::Pack { what: chosen, to });
                }
            }
            Do::Unpack => {
                for what in chosen {
                    self.start(Job::Unpack {
                        what,
                        password: None,
                    });
                }
            }
            Do::Turn(right) => self.start(Job::Turn {
                what: chosen,
                right: *right,
            }),
            Do::Shrink(side) => self.start(Job::Shrink {
                what: chosen,
                side: *side,
            }),
            Do::Join => {
                // As they stand in the window, which a person can see.
                let Some(tab) = self.tab() else { return };
                let shown = tab.shown.iter().filter(|one| tab.chosen.contains(one));
                let what: Vec<_> = shown.map(|one| tab.path(*one)).collect();
                if let Some(over) = what.first().and_then(|one| one.parent()) {
                    let to = over.join(tr("All in one.pdf"));
                    self.start(Job::Join { what, to });
                }
            }
            Do::OpenWith => self.open_with(chosen, false),
            Do::Details => {
                let here = || self.tab().map(|tab| tab.at.base());
                let paths = match chosen.is_empty() {
                    true => here().into_iter().collect(),
                    false => chosen,
                };
                self.show_details(paths);
            }
            Do::ToTrash => self.start(Job::Trash(chosen)),
            Do::PutBack => self.start(Job::Restore(chosen)),
            Do::Delete => {
                self.asked.no_trash = false;
                self.asked.doomed = chosen;
            }
            Do::EmptyTrash => {
                let Some(tab) = self.tab() else { return };
                let all = (0..tab.all.len() as u32).map(|one| tab.path(one)).collect();
                self.asked.no_trash = false;
                self.asked.doomed = all;
            }
            Do::Undo => {
                if let Some(changes) = self.undo.pop() {
                    self.start(Job::Undo(changes));
                }
            }
            Do::Redo => {
                if let Some(changes) = self.redo.pop() {
                    self.start(Job::Redo(changes));
                }
            }
            _ => {}
        }
    }

    pub(super) fn start(&mut self, job: Job) {
        if let Some(doing) = &mut self.doing {
            doing.start(job);
        }
    }

    fn paste(&mut self, board: Board) {
        let Some(to) = self.open_to_change() else {
            return;
        };
        if board.paths.is_empty() {
            return;
        }
        let what = board.paths;
        if board.cut {
            // They are where they should be; a second paste has nothing left.
            if let Some(exchange) = &self.exchange {
                exchange.clear();
            }
            self.board = None;
            self.start(Job::Move { what, to });
        } else {
            self.start(Job::Copy { what, to });
        }
    }

    /// Files let go over `to`: moved on one disk, copied to another, and the
    /// other way round with Ctrl or Shift. Another app's files are copied.
    pub(super) fn put(&mut self, ui: &Ui<'_>, what: Vec<PathBuf>, to: PathBuf, own: bool) {
        let what: Vec<PathBuf> = what
            .into_iter()
            .filter(|one| one.parent() != Some(&to) && *one != to)
            .collect();
        let Some(first) = what.first() else { return };
        if to == places::trash() {
            return self.start(Job::Trash(what));
        }
        let input = ui.input();
        let moving = input.shift || (own && !input.command && doing::one_disk(first, &to));
        self.start(if moving {
            Job::Move { what, to }
        } else {
            Job::Copy { what, to }
        });
    }

    fn rename(&mut self, path: PathBuf) {
        let words = path
            .file_name()
            .map_or(String::new(), |name| name.to_string_lossy().into_owned());
        self.renaming = Some(Renaming {
            path,
            words,
            fresh: true,
        });
    }

    /// The field for the new name, over the old one.
    pub(super) fn name_field(
        ui: &mut Ui<'_>,
        renaming: &mut Renaming,
        folder: bool,
    ) -> Option<Renamed> {
        let theme = ui.theme();
        let small = Theme {
            control_height: grown(&theme, 26.0),
            ..theme
        };
        let field = ui.with_theme(small, |ui| {
            let field = ui.text_input(&mut renaming.words).w_fill();
            field.aria_label(tr("New name")).response()
        });
        if std::mem::take(&mut renaming.fresh) {
            ui.focus(&field);
            // Without the ending, which most people want to keep.
            let stem = match renaming.words.rfind('.') {
                Some(at) if at > 0 && !folder => at,
                _ => renaming.words.len(),
            };
            ui.select_text(&field, 0..stem);
            ui.request_repaint();
            return None;
        }
        if ui.input().keys.contains(&cpui::Key::Escape) {
            Some(Renamed::No)
        } else if field.submitted() || field.lost_focus() {
            Some(Renamed::Yes)
        } else {
            if !field.focused() {
                // Its row moved, as the folder was read again.
                ui.focus(&field);
            }
            None
        }
    }

    pub(super) fn renamed(&mut self, how: Renamed) {
        let Some(renaming) = self.renaming.take() else {
            return;
        };
        let old = renaming.path.file_name().map(OsStr::to_string_lossy);
        let same = old.is_some_and(|old| old == renaming.words);
        if how == Renamed::Yes && !same && !renaming.words.is_empty() {
            self.start(Job::Rename {
                what: renaming.path,
                name: renaming.words.into(),
            });
        }
    }

    /// What the jobs and the other apps say.
    pub(super) fn hear_changes(&mut self, ui: &mut Ui<'_>) {
        if let Some(exchange) = &self.exchange {
            let news = exchange.take();
            // Another app may have copied something since.
            self.board = exchange.own();
            for one in news {
                match one {
                    News::Over(at) => self.carried.over = Some(at),
                    News::Left => self.carried.over = None,
                    News::Dropped(at, files) => {
                        self.carried.over = None;
                        self.carried.dropped = Some((at, files));
                    }
                    News::Pasted(board) => self.paste(board),
                }
            }
        }
        let ended = self.doing.as_mut().map_or(Vec::new(), |doing| doing.hear());
        for (job, report) in ended {
            self.ended(ui, job, report);
        }
        if ui.action(Offer::Undo) {
            self.change(&Do::Undo);
        }
        // A new folder gets its name at once.
        if let Some(path) = self.name_next.take() {
            let there = self.tab().is_some_and(|tab| {
                tab.all
                    .iter()
                    .any(|one| tab.at.base().join(&one.name) == path)
            });
            match there {
                true => self.rename(path),
                false => self.name_next = Some(path),
            }
        }
    }

    fn ended(&mut self, ui: &mut Ui<'_>, job: Job, report: Report) {
        let mut troubles = doing::troubles(&report);
        if matches!(job, Job::Trash(_)) {
            let (without, other): (Vec<_>, Vec<_>) = troubles
                .into_iter()
                .partition(|(_, why)| *why == Why::NoTrash);
            troubles = other;
            if !without.is_empty() {
                self.asked.no_trash = true;
                self.asked.doomed = without.into_iter().map(|(path, _)| path).collect();
            }
        }
        if let (Job::Unpack { what, password }, [(_, Why::Locked)]) = (&job, &troubles[..]) {
            troubles.clear();
            let what = Shut::Archive(what.clone());
            self.asked
                .locked
                .push(Locked::new(what, password.is_some()));
        }
        self.asked.trouble.extend(troubles);
        // What is new here is chosen, so the eye finds it.
        let here = self.tab().map(|tab| tab.at.base());
        let new: Vec<OsString> = report
            .changes
            .iter()
            .filter_map(|change| match change {
                Change::Made(path, _) | Change::Moved { to: path, .. } => Some(path),
                Change::Linked { at, .. } | Change::Turned { at, .. } => Some(at),
                Change::Trashed(_) | Change::Reopened(_) | Change::Unlinked { .. } => None,
            })
            .filter(|path| path.parent() == here.as_deref())
            .filter_map(|path| path.file_name().map(Into::into))
            .collect();
        if !new.is_empty()
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.choose(new);
        }
        if let (Job::NewFolder(at) | Job::NewFile(at), false) = (&job, report.changes.is_empty()) {
            self.name_next = Some(at.clone());
        }
        // All in one file wants a name of its own, too.
        if let (Job::Join { .. }, [Change::Made(at, _)]) = (&job, &report.changes[..]) {
            self.name_next = Some(at.clone());
        }
        // What was put into a cloud is being sent now.
        if let Some(clouds) = &self.clouds {
            clouds.look();
        }
        // A search is not made anew for what a job took away.
        let (reader, hidden) = (&mut self.reader, self.hidden);
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.seeking().is_some()
        {
            match &job {
                Job::Trash(what) | Job::Delete(what) | Job::Move { what, .. } => {
                    tab.drop_gone(what, hidden);
                }
                _ if report.changes.is_empty() => {}
                _ => tab.read(reader, hidden),
            }
        }
        self.again();
        if report.changes.is_empty() || matches!(job, Job::Restore(_)) {
            return;
        }
        let n = report.changes.len();
        let words = match &job {
            Job::Trash(what) if n == 1 => {
                trf("“{name}” is in the Trash", &[("name", &name_of(&what[0]))])
            }
            Job::Trash(_) => counted(n, ("", tr("{n} files are in the Trash"))),
            Job::Link { to, .. } => trf("“{name}” is on the desktop", &[("name", &name_of(to))]),
            Job::Unlink { to, .. } => trf("“{name}” is off the desktop", &[("name", &name_of(to))]),
            Job::RenameAll(all) => counted(all.len(), ("", tr("{n} files have new names"))),
            Job::Move { to, .. } => {
                let folder = Where::Folder(to.clone()).name();
                trf("Moved to {folder}", &[("folder", &folder)])
            }
            _ => String::new(),
        };
        match &job {
            Job::Undo(_) => {
                self.redo.push(report.changes);
                return ui.close_toast("did");
            }
            Job::Redo(_) => {}
            _ => self.redo.clear(),
        }
        self.undo.push(report.changes);
        if self.undo.len() > REMEMBERED {
            self.undo.remove(0);
        }
        if words.is_empty() {
            // Its Undo would be about something older.
            ui.close_toast("did");
        } else {
            ui.toast(words).key("did").action(tr("Undo"), Offer::Undo);
        }
    }

    /// The jobs that take a moment: one line, however many they are, which
    /// opens to show each.
    pub(super) fn jobs_line(ui: &mut Ui<'_>, look: &mut Look, doing: &mut Option<Doing>) {
        let now = Instant::now();
        let Some(doing) = doing else { return };
        if let Some(wait) = doing
            .all
            .iter()
            .filter_map(|one| (one.since + QUIET).checked_duration_since(now))
            .min()
        {
            ui.request_repaint_after(wait);
        }
        let shown = doing.all.iter_mut().filter(|one| now >= one.since + QUIET);
        let mut shown: Vec<_> = shown.collect();
        let Some(first) = shown.first() else { return };
        ui.request_repaint_after(Duration::from_millis(120));
        let words = match shown.len() {
            _ if shown.iter().any(|one| one.question.is_some()) => tr("Asks").to_owned(),
            _ if shown.iter().all(|one| one.paused()) => tr("Paused").to_owned(),
            1 => verb(&first.job).to_owned(),
            n => trf("{n} tasks", &[("n", &n.to_string())]),
        };
        let part = shown.iter().map(|one| one.part()).sum::<f32>() / shown.len() as f32;
        // One alone is paused and stopped on the line itself.
        let alone = match &mut shown[..] {
            [one] => Some(&mut **one),
            _ => None,
        };
        let line = Window::jobs_button(ui, look, &words, part, alone);
        let wide = grown(&ui.theme(), 330.0);
        let panel = ui.popover(&line).side(cpui::Side::Top).w(wide);
        panel.children(|ui| {
            let line = Shades::of(look.tokens(ui.theme().is_dark())).line;
            let mut first = true;
            for one in &mut shown {
                if !std::mem::take(&mut first) {
                    ui.row().w_fill().h(1).my(6).bg(line).children(|_| {});
                }
                Window::job(ui, look, one, now);
            }
        });
    }

    /// As a place in the side list, with a ring for its icon.
    fn jobs_button(
        ui: &mut Ui<'_>,
        look: &mut Look,
        words: &str,
        part: f32,
        alone: Option<&mut Running>,
    ) -> Response {
        let theme = ui.theme();
        let shades = Shades::of(look.tokens(theme.is_dark()));
        let (tall, small) = (grown(&theme, 34.0), theme.font_size - 1.0);
        let end = format!("{}%", (part * 100.0) as u32);
        let tools = if alone.is_some() {
            2.0 * TOOL + 9.0
        } else {
            17.0
        };
        ui.stack().w_fill().h(tall).children(|ui| {
            let row = ui.row().fill().pl(17).pr(tools).gap(12).items_center();
            row.children(|ui| {
                ui.canvas(16, 16).paint(|p| ring(p, part, &shades));
                ui.row().w_fill().gap(4).items_center().children(|ui| {
                    ui.text(words).w_fill().truncate();
                    let end = ui.text(&end).text_size(small);
                    end.text_color(shades.quiet);
                });
            });
            let row = ui.canvas(cpui::Sizing::FILL, tall).focusable();
            let row = row.aria_role(cpui::accesskit::Role::Button);
            let line = row.aria_label(format!("{words}, {end}")).paint(|p| {
                let (w, h) = p.size();
                if p.response().hovered() {
                    p.rounded(cpui::Rect::new(0.0, 0.0, w, h), h / 2.0, shades.hover);
                }
            });
            if let Some(one) = alone {
                let row = ui.row().fill().pr(4).items_center().justify_end();
                row.children(|ui| Window::job_tools(ui, look, one, TOOL));
            }
            line
        })
    }

    /// Pause or go on, and stop.
    fn job_tools(ui: &mut Ui<'_>, look: &mut Look, one: &mut Running, size: f32) {
        let (icon, hint) = match one.paused() {
            true => ("media-play", tr("Go on")),
            false => ("media-pause", tr("Pause")),
        };
        if Round::new(icon, hint).size(size).show(ui, look).clicked() {
            one.pause();
        }
        if Round::new("close", tr("Stop"))
            .size(size)
            .show(ui, look)
            .clicked()
        {
            one.stop();
        }
    }

    /// One job in the panel.
    fn job(ui: &mut Ui<'_>, look: &mut Look, one: &mut Running, now: Instant) {
        let theme = ui.theme();
        let shades = Shades::of(look.tokens(theme.is_dark()));
        let small = theme.font_size - 1.0;
        let (far, left) = far_words(one, now);
        let part = one.part();
        // One that has not begun needs no bar and nothing to pause.
        let waits = one.progress.waits() && one.far().0 == 0 && !one.paused();
        ui.column().w_fill().p(6).gap(8).children(|ui| {
            ui.row().w_fill().gap(2).items_center().children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    let name = ui.text(what_of(&one.job)).w_fill();
                    name.font_weight(cpui::FontWeight(600)).truncate();
                    let way = match waits {
                        true => far.clone(),
                        false => way_of(&one.job),
                    };
                    let way = ui.text(way).text_size(small).w_fill();
                    way.text_color(shades.quiet).truncate();
                });
                match waits {
                    true if Round::new("close", tr("Stop"))
                        .size(26.0)
                        .show(ui, look)
                        .clicked() =>
                    {
                        one.stop();
                    }
                    true => {}
                    false => Window::job_tools(ui, look, one, 26.0),
                }
            });
            if waits {
                return;
            }
            ui.canvas(cpui::Sizing::FILL, 4).paint(|p| {
                let (w, h) = p.size();
                let bar = |w| cpui::Rect::new(0.0, 0.0, w, h);
                p.rounded(bar(w), h / 2.0, shades.press);
                if part > 0.0 {
                    p.rounded(bar((w * part).max(h)), h / 2.0, colour(shades.accent));
                }
            });
            ui.row().w_fill().gap(12).children(|ui| {
                let far = ui.text(far).text_size(small).w_fill();
                far.text_color(shades.quiet).truncate();
                let left = ui.text(left).text_size(small);
                left.text_color(shades.quiet);
            });
        });
    }

    /// The questions in the middle; whether one is open, so that no key
    /// reaches the files under it.
    pub(super) fn questions(&mut self, ui: &mut Ui<'_>) -> bool {
        self.ask_taken(ui);
        self.ask_delete(ui);
        self.ask_names(ui);
        self.ask_password(ui);
        self.details_page(ui);
        self.ask_with(ui);
        self.ask_server(ui);
        self.ask_cloud(ui);
        self.ask_name(ui);
        self.tell_trouble(ui);
        [
            TAKEN,
            DELETE,
            NAMES,
            PASSWORD,
            DETAILS,
            WITH,
            super::far::SERVER,
            super::cloud::CLOUD,
            TROUBLE,
        ]
        .iter()
        .any(|key| ui.is_dialog_open(key))
    }

    /// A name is taken: both files, side by side.
    fn ask_taken(&mut self, ui: &mut Ui<'_>) {
        let Some(doing) = &mut self.doing else { return };
        let Some(one) = doing.all.iter_mut().find(|one| one.question.is_some()) else {
            ui.close_dialog(TAKEN);
            return;
        };
        let Some(question) = one.question.clone() else {
            return;
        };
        ui.open_dialog(TAKEN);
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let corner = self.look.tokens(theme.is_dark()).radius_control;
        let small = theme.font_size - 1.0;
        let scale = ui.scale_factor();
        let folder = question
            .old
            .parent()
            .map_or(String::new(), |at| Where::Folder(at.into()).name());
        let name = name_of(&question.old);
        let title = trf(
            "“{name}” is already in {folder}",
            &[("name", &name), ("folder", &folder)],
        );
        let moving = matches!(one.job, Job::Move { .. });
        let several = one.several();
        let (known, wanted, files, all) = (
            &self.known,
            &mut self.wanted,
            &mut self.files,
            &mut self.asked.all,
        );
        let answer = ui
            .dialog(TAKEN)
            .title(title)
            .children(|ui| {
                let sides = [&question.new, &question.old].map(|path| (path, entry(path)));
                let facts = [0, 1].map(|n: usize| sides[n].1.facts);
                let labels = [
                    if moving {
                        tr("The one you move")
                    } else {
                        tr("The one you copy")
                    },
                    tr("The one already there"),
                ];
                if question.folders {
                    let words = tr(
                        "Both can become one folder. You are asked again where a file is in both.",
                    );
                    ui.text(words).w_fill().text_color(shades.quiet);
                } else {
                    ui.row().w_fill().gap(16).items_start().children(|ui| {
                        for (n, (path, one)) in sides.iter().enumerate() {
                            ui.column().w_fill().gap(4).children(|ui| {
                                let room = (180.0, 104.0);
                                ui.column()
                                    .w_fill()
                                    .h(room.1 + 8.0)
                                    .center()
                                    .children(|ui| {
                                        match small_picture(one, path, room, scale, known, wanted) {
                                            Some(picture) => {
                                                let (w, h) = picture.size();
                                                let (w, h) = (w as f32 / scale, h as f32 / scale);
                                                let frame = ui
                                                    .row()
                                                    .size(w, h)
                                                    .rounded(corner)
                                                    .overflow_hidden();
                                                frame.children(|ui| {
                                                    ui.image(picture).size(w, h);
                                                });
                                            }
                                            None => files.show(ui, icon_of(one), 72),
                                        }
                                    });
                                ui.text(labels[n])
                                    .font_weight(cpui::FontWeight(600))
                                    .w_fill()
                                    .truncate();
                                if let Some(facts) = one.facts {
                                    let words = [
                                        ("size", kinds::size(facts.size)),
                                        ("when", when(facts.changed)),
                                    ];
                                    let words = words
                                        .each_ref()
                                        .map(|(name, value)| (*name, value.as_str()));
                                    let words = trf("{size}. Changed: {when}", &words);
                                    ui.text(words)
                                        .text_size(small)
                                        .text_color(shades.quiet)
                                        .w_fill();
                                }
                                let more = beside(facts[n], facts[1 - n]);
                                if !more.is_empty() {
                                    ui.text(more)
                                        .text_size(small)
                                        .text_color(colour(shades.accent));
                                }
                            });
                        }
                    });
                }
                if several {
                    ui.row().h(4).children(|_| {});
                    ui.checkbox(all, tr("Do the same for all the others"));
                }
                if !question.folders {
                    let words = match question.for_good {
                        true => {
                            tr("There is no Trash there: Replace deletes the one already there.")
                        }
                        false => tr("Replace puts the one already there into the Trash."),
                    };
                    ui.text(words)
                        .text_size(small)
                        .text_color(shades.quiet)
                        .w_fill();
                }
                let mut answer = None;
                ui.row().w_fill().gap(8).pt(4).justify_end().children(|ui| {
                    let replace = if question.folders {
                        tr("Make one folder")
                    } else {
                        tr("Replace")
                    };
                    for (words, what) in [
                        (tr("Stop"), Answer::Stop),
                        (tr("Skip"), Answer::Skip),
                        (replace, Answer::Replace),
                        (tr("Keep both"), Answer::KeepBoth),
                    ] {
                        let button = ui.button(words);
                        let safe = what == Answer::KeepBoth;
                        if button.when(safe, |button| button.primary()).clicked() {
                            answer = Some(what);
                        }
                    }
                });
                answer
            })
            .flatten();
        // Escape changes nothing.
        let answer = answer.or(ui.dialog_dismissed(TAKEN).then_some(Answer::Skip));
        if let Some(answer) = answer {
            let all = std::mem::take(&mut self.asked.all);
            one.answer(answer, all);
            ui.close_dialog(TAKEN);
            ui.request_repaint();
        }
    }

    fn ask_delete(&mut self, ui: &mut Ui<'_>) {
        let doomed = &self.asked.doomed;
        let Some(first) = doomed.first() else { return };
        ui.open_dialog(DELETE);
        let title = match doomed.len() {
            1 => trf("Delete “{name}” for good?", &[("name", &name_of(first))]),
            many => counted(many, ("", tr("Delete {n} files for good?"))),
        };
        let why = match self.asked.no_trash {
            true => tr("There is no Trash there, so they cannot be brought back."),
            false => tr("This cannot be undone."),
        };
        let yes = ui.alert_dialog(DELETE, title).description(why);
        let yes = yes
            .cancel(tr("Cancel"))
            .confirm(tr("Delete"))
            .danger()
            .confirmed();
        if yes {
            let doomed = std::mem::take(&mut self.asked.doomed);
            self.start(Job::Delete(doomed));
        } else if ui.dialog_dismissed(DELETE) {
            self.asked.doomed.clear();
        }
    }

    /// The password of an archive that has one.
    fn ask_password(&mut self, ui: &mut Ui<'_>) {
        let Some(locked) = self.asked.locked.first_mut() else {
            return;
        };
        ui.open_dialog(PASSWORD);
        let theme = ui.theme();
        let (name, yes) = match &locked.what {
            Shut::Archive(path) => (name_of(path), tr("Extract")),
            Shut::Disk(disk) => (disk.name.clone(), tr("Open")),
        };
        let title = trf("“{name}” has a password", &[("name", &name)]);
        let answer = ui.dialog(PASSWORD).title(title).children(|ui| {
            let field = ui.text_input(&mut locked.words).password().w_fill();
            let field = field.aria_label(tr("Password")).response();
            if std::mem::take(&mut locked.fresh) {
                ui.focus(&field);
            }
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let words = if locked.again {
                    tr("That was not the password.")
                } else {
                    ""
                };
                let words = ui.text(words).text_size(theme.font_size - 1.0).w_fill();
                words.text_color(theme.danger);
                let no = ui.button(tr("Cancel")).clicked();
                let ready = !locked.words.is_empty();
                let yes = ui.button(yes).primary().disabled(!ready);
                let yes = yes.clicked() || (field.submitted() && ready);
                (no || yes).then_some(yes)
            })
        });
        let answer = answer.flatten();
        if answer.is_none() && !ui.dialog_dismissed(PASSWORD) {
            return;
        }
        ui.close_dialog(PASSWORD);
        let locked = self.asked.locked.remove(0);
        if answer != Some(true) {
            return;
        }
        let password = Some(locked.words);
        match locked.what {
            Shut::Archive(what) => self.start(Job::Unpack { what, password }),
            Shut::Disk(disk) => {
                if let Some(disks) = &mut self.disks {
                    disks.open(&disk, password);
                }
                self.opening = Some(disk);
            }
        }
    }

    /// A press on a disk: its files, once they can be reached.
    pub(super) fn open_disk(&mut self, disk: Disk) {
        if let Some(at) = &disk.at {
            return self.go(Go::Here(Where::Folder(at.clone())));
        }
        if disk.locked {
            self.asked.locked.push(Locked::new(Shut::Disk(disk), false));
        } else if let Some(disks) = &mut self.disks {
            disks.open(&disk, None);
            self.opening = Some(disk);
        }
    }

    pub(super) fn hear_disks(&mut self, ui: &mut Ui<'_>) {
        let Some(disks) = &mut self.disks else { return };
        let before = disks.all.clone();
        for news in disks.hear() {
            match news {
                disks::News::All(_) => {}
                disks::News::Opened(id, done) => {
                    let Some(disk) = self.opening.take_if(|one| one.id == id) else {
                        continue;
                    };
                    match done {
                        Ok(at) => self.go(Go::Here(Where::Folder(at))),
                        Err(Trouble::Password) => {
                            let locked = Locked::new(Shut::Disk(disk), true);
                            self.asked.locked.push(locked);
                        }
                        Err(why) => _ = ui.toast(no_disk(why, &disk.name)).key("disk"),
                    }
                }
                disks::News::Out(id, done) => {
                    let one = before.iter().find(|one| one.id == id);
                    let name = one.map_or(String::new(), |one| one.name.clone());
                    let words = match done {
                        Ok(()) => trf("You can take out “{name}” now", &[("name", &name)]),
                        Err(why) => no_disk(why, &name),
                    };
                    ui.toast(words).key("disk");
                }
            }
        }
        let Some(disks) = &self.disks else { return };
        let other = disks.all != before;
        let still = |at: &PathBuf| disks.all.iter().any(|one| one.at.as_ref() == Some(at));
        let gone: Vec<PathBuf> = before.into_iter().filter_map(|one| one.at).collect();
        let gone: Vec<PathBuf> = gone.into_iter().filter(|at| !still(at)).collect();
        self.leave(&gone);
        // The Trash shows what every disk has in its own.
        if other && self.in_trash() {
            self.again();
        }
    }

    /// Tabs in a disk or a server that is gone go home.
    pub(super) fn leave(&mut self, gone: &[PathBuf]) {
        for tab in &mut self.tabs {
            tab.sides.clear();
            tab.each(&mut |tab| {
                if gone.iter().any(|at| tab.at.base().starts_with(at)) {
                    tab.go(Where::Folder(places::home()));
                    tab.read(&mut self.reader, self.hidden);
                }
            });
        }
    }

    /// Tags that could not be put, and why.
    pub(super) fn untagged(&mut self, all: Vec<(PathBuf, Errno)>) {
        let all = all.into_iter().map(|(path, error)| match error {
            Errno::NOTSUP | Errno::NOSYS => (path, Why::NoTags),
            other => (path, other.into()),
        });
        self.asked.trouble.extend(all);
    }

    /// What stayed as it was, and why.
    fn tell_trouble(&mut self, ui: &mut Ui<'_>) {
        let trouble = &self.asked.trouble;
        if trouble.is_empty() {
            return;
        }
        ui.open_dialog(TROUBLE);
        let theme = ui.theme();
        let shades = Shades::of(self.look.tokens(theme.is_dark()));
        let title = match trouble.len() {
            1 => trf(
                "“{name}” stayed as it was",
                &[("name", &name_of(&trouble[0].0))],
            ),
            many => counted(many, ("", tr("{n} files stayed as they were"))),
        };
        let done = ui.dialog(TROUBLE).title(title).children(|ui| {
            let same = trouble.iter().all(|(_, why)| *why == trouble[0].1);
            if same {
                // One reason for all is said once.
                ui.text(reason(trouble[0].1)).w_fill();
            } else {
                for (path, why) in trouble.iter().take(6) {
                    ui.column().w_fill().gap(1).children(|ui| {
                        ui.text(name_of(path))
                            .font_weight(cpui::FontWeight(600))
                            .w_fill()
                            .truncate();
                        ui.text(reason(*why)).text_color(shades.quiet).w_fill();
                    });
                }
                if trouble.len() > 6 {
                    let more = counted(trouble.len() - 6, (tr("and 1 more"), tr("and {n} more")));
                    ui.text(more).text_color(shades.quiet);
                }
            }
            ui.row()
                .w_fill()
                .pt(4)
                .justify_end()
                .children(|ui| ui.button(tr("OK")).primary().clicked())
        });
        if done == Some(true) || ui.dialog_dismissed(TROUBLE) {
            ui.close_dialog(TROUBLE);
            self.asked.trouble.clear();
        }
    }

    /// What is carried, beside the pointer.
    pub(super) fn show_carried(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dragging() {
            self.carried.paths.clear();
            return;
        }
        if self.carried.paths.is_empty() {
            return;
        }
        if ui.drag_outside_window()
            && let Some(exchange) = &self.exchange
            && exchange.drag(self.carried.paths.clone())
        {
            // The system has them now; they come back as another app's would.
            self.carried.paths.clear();
            return;
        }
        let shades = Shades::of(self.look.tokens(ui.theme().is_dark()));
        let words = match &self.carried.paths[..] {
            [one] => name_of(one),
            many => counted(many.len(), ("", tr("{n} files"))),
        };
        let to = self
            .carried
            .aim
            .as_ref()
            .filter(|to| !self.carried.paths.contains(to));
        let how = to.map(|to| {
            let folder = Where::Folder(to.clone()).name();
            let input = ui.input();
            let moving =
                input.shift || (!input.command && doing::one_disk(&self.carried.paths[0], to));
            let words = if moving {
                tr("Move to {folder}")
            } else {
                tr("Copy to {folder}")
            };
            words.replace("{folder}", &folder)
        });
        ui.drag_preview(|ui| {
            ui.text(words);
            if let Some(how) = how {
                ui.text(how)
                    .text_color(shades.quiet)
                    .text_align(Align::Start);
            }
        });
    }
}

impl Locked {
    fn new(what: Shut, again: bool) -> Locked {
        Locked {
            what,
            again,
            words: String::new(),
            fresh: true,
        }
    }
}

/// Why a disk could not be opened or let go.
fn no_disk(why: Trouble, name: &str) -> String {
    let words = match why {
        Trouble::Busy => {
            tr("“{name}” is still in use. Close the files on it, then eject it again.")
        }
        Trouble::Password => tr("That was not the password of “{name}”."),
        Trouble::Unreadable => tr("“{name}” is damaged or of a kind that cannot be read here."),
        Trouble::Failed => tr("“{name}” did not answer. Take it out and put it in again."),
    };
    trf(words, &[("name", name)])
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Renamed {
    Yes,
    No,
}

impl Running {
    /// Whether another question may follow.
    fn several(&self) -> bool {
        let (Job::Copy { what, .. } | Job::Move { what, .. }) = &self.job else {
            return false;
        };
        what.len() > 1 || what.first().is_some_and(|one| one.is_dir())
    }
}

/// `name` where it is free in `at`, else the first free one with a number.
fn free(at: &Path, name: &str) -> OsString {
    let taken = |name: &OsString| at.join(name).symlink_metadata().is_ok();
    let all = std::iter::once(name.into()).chain((2..).map(|n| numbered(name.as_ref(), n)));
    all.into_iter()
        .find(|name| !taken(name))
        .unwrap_or_else(|| name.into())
}

pub fn name_of(path: &Path) -> String {
    path.file_name()
        .map_or(String::new(), |name| name.to_string_lossy().into_owned())
}

/// One file as a folder's list has it, read for a question.
pub fn entry(path: &Path) -> Entry {
    let one = Entry::of(path.file_name().unwrap_or_default().into(), path.is_dir());
    Entry {
        facts: folder::facts(path),
        ..one
    }
}

/// How this one differs from the other.
fn beside(this: Option<folder::Facts>, other: Option<folder::Facts>) -> String {
    let (Some(this), Some(other)) = (this, other) else {
        return String::new();
    };
    let words = [
        (this.changed > other.changed, tr("newer")),
        (this.size > other.size, tr("bigger")),
    ];
    let words = words.iter().filter(|(is, _)| *is).map(|(_, words)| *words);
    words.collect::<Vec<_>>().join(", ")
}

/// What a job does, in a word.
fn verb(job: &Job) -> &'static str {
    match job {
        Job::Copy { .. } => tr("Copying"),
        Job::Move { .. } => tr("Moving"),
        Job::Delete(_) => tr("Deleting"),
        Job::RenameAll(_) => tr("Renaming"),
        Job::Pack { .. } => tr("Compressing"),
        Job::Unpack { .. } => tr("Extracting"),
        Job::Turn { .. } => tr("Turning"),
        Job::Shrink { .. } => tr("Making smaller copies"),
        Job::Join { .. } => tr("Joining"),
        Job::Undo(_) => tr("Undoing"),
        Job::Redo(_) => tr("Doing it again"),
        _ => tr("Working"),
    }
}

/// The files a job is about.
fn what_of(job: &Job) -> String {
    match job {
        Job::Copy { what, .. } | Job::Move { what, .. } | Job::Pack { what, .. } => files_of(what),
        Job::Turn { what, .. } | Job::Shrink { what, .. } | Job::Join { what, .. } => {
            files_of(what)
        }
        Job::Unpack { what, .. } => name_of(what),
        Job::Delete(what) | Job::Trash(what) | Job::Restore(what) => files_of(what),
        _ => verb(job).into(),
    }
}

fn files_of(what: &[PathBuf]) -> String {
    match what {
        [one] => name_of(one),
        more => trf("{n} files", &[("n", &more.len().to_string())]),
    }
}

/// What happens to them, and where they go.
fn way_of(job: &Job) -> String {
    let (words, to) = match job {
        Job::Copy { to, .. } => (tr("Copying to {folder}"), to),
        Job::Move { to, .. } => (tr("Moving to {folder}"), to),
        _ => return verb(job).into(),
    };
    words.replace("{folder}", &Where::Folder(to.clone()).name())
}

/// How much of a job is done, `part` of a whole round from the top.
fn ring(p: &mut cpui::Painter<'_>, part: f32, shades: &Shades) {
    const WIDE: f32 = 2.5;
    let (w, h) = p.size();
    let (middle, radius) = ((w / 2.0, h / 2.0), (w.min(h) - WIDE) / 2.0);
    p.circle(middle, radius, WIDE, shades.press);
    if part <= 0.0 {
        return;
    }
    let at = |n: u32| {
        let turn = std::f32::consts::TAU * part * n as f32 / 48.0;
        (
            middle.0 + radius * turn.sin(),
            middle.1 - radius * turn.cos(),
        )
    };
    let mut path = cpui::Path::new();
    path.move_to(middle.0, middle.1 - radius);
    for n in 1..=48 {
        let (x, y) = at(n);
        path.line_to(x, y);
    }
    let style = cpui::StrokeStyle::new(WIDE).cap(cpui::LineCap::Round);
    p.stroke_path(&path, style, colour(shades.accent));
}

/// How much is done, and what goes on or how long it still takes.
fn far_words(one: &mut Running, now: Instant) -> (String, String) {
    let (done, total) = one.far();
    let left = one.left(now);
    if one.progress.waits() && !one.paused() && one.question.is_none() {
        return (tr("Waits for its turn").into(), String::new());
    }
    if total == 0 {
        return (tr("Getting ready").into(), String::new());
    }
    let bytes = matches!(
        one.job,
        Job::Copy { .. } | Job::Move { .. } | Job::Pack { .. } | Job::Unpack { .. }
    );
    let words = [done, total].map(|n| if bytes { kinds::size(n) } else { n.to_string() });
    let words = trf(
        "{done} of {total}",
        &[("done", &words[0]), ("total", &words[1])],
    );
    let now = if one.question.is_some() {
        tr("Waits for your answer").into()
    } else if one.paused() {
        tr("Paused").into()
    } else if done == total && bytes {
        // The bytes are given; the disk still writes them down.
        tr("Finishing on the disk").into()
    } else {
        left.map_or(String::new(), time_words)
    };
    (words, now)
}

/// About how long, without a precision nobody has.
fn time_words(left: Duration) -> String {
    let seconds = left.as_secs();
    match seconds {
        0..10 => tr("a few seconds left").into(),
        10..55 => trf(
            "{n} seconds left",
            &[("n", &(seconds.div_ceil(10) * 10).to_string())],
        ),
        55..5400 => counted(
            (seconds + 30) as usize / 60,
            (tr("1 minute left"), tr("{n} minutes left")),
        ),
        _ => counted(
            (seconds + 1800) as usize / 3600,
            (tr("1 hour left"), tr("{n} hours left")),
        ),
    }
}

fn reason(why: Why) -> String {
    let words = match why {
        Why::Taken => tr("Another file has this name."),
        Why::Changed => tr("It changed in the meantime, so it was left alone."),
        Why::Special => tr("It is not an ordinary file and cannot be copied."),
        Why::NoLinks => tr("It is a link to another file, which cannot be kept there."),
        Why::IntoItself => tr("A folder cannot go into itself."),
        Why::SameFile => tr("Both are the same file."),
        Why::NoTrash => tr("There is no Trash there. Delete it yourself if you do not need it."),
        Why::NoRoom => tr("There is not enough room on the disk."),
        Why::BadName => {
            tr("This name cannot be used here. A name has no / in it and is not too long.")
        }
        Why::NotEmpty => tr("Some files in it could not be moved."),
        Why::Locked => tr("The password is not right."),
        Why::LockedForUs => tr("It has a password of a kind that cannot be opened here."),
        Why::Broken => tr("It is damaged, or not what its name says. Try to get it once more."),
        Why::NoTool => tr("The program for this is missing on this computer."),
        Why::NoTags => tr("This disk or server cannot keep tags."),
        Why::NoPicture => tr("It is not a picture that can be changed here."),
        Why::SmallAlready => tr("It is no bigger than that already."),
        Why::Stopped => tr("It was stopped."),
        Why::System(Errno::ACCESS | Errno::PERM) => {
            tr("You may not do this here. The file or its folder belongs to another account.")
        }
        Why::System(Errno::NOENT) => tr("It is not there any more."),
        Why::System(Errno::ROFS) => tr("This disk can only be read."),
        Why::System(Errno::FBIG) => tr("It is too big for this disk."),
        Why::System(Errno::IO | Errno::NODEV | Errno::NXIO | Errno::NOTCONN) => {
            tr("The disk stopped answering. Look whether it is still plugged in.")
        }
        Why::System(Errno::BUSY | Errno::TXTBSY) => tr("An app is using it."),
        Why::System(other) => {
            let error = std::io::Error::from(other).to_string();
            return trf("The system said: {error}", &[("error", &error)]);
        }
    };
    words.into()
}

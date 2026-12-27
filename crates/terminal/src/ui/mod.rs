//! The window: the panes of the open tab, a line that says where the shell is
//! and holds the tools, and the tabs on top once there is more than one. Every call to the toolkit is in this folder and in
//! `session.rs`. Nothing here runs while nothing happens: the shells wake
//! the window when they print, and only a command whose time is shown is
//! looked at once a second.

mod drops;
mod keys;
mod menu;
mod pane;
#[cfg(test)]
mod pictures;
mod tabs;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use cpui::{App, AppControl, CursorIcon, FontSpec, Frame, Options, Rect, Theme, Ui};
use edel::i18n::{tr, trf};
use edel_look::{Look, grown};

use crate::folder;
use crate::panes::{Area, Closed, Divider, Pane, Tree, Way};
use crate::prefs::Prefs;
use crate::session::{Dress, Session, Start, always_dark};
use drops::{Drag, Drops};
use keys::Do;

/// Between two panes.
const GAP: f32 = 9.0;
/// The least a pane is made by dragging.
const LEAST: f32 = 120.0;
/// After a shell printed, how long until the window looks at what runs in
/// it: a program that just started has the terminal by then.
const SOON: Duration = Duration::from_millis(120);
const CLOSING: &str = "closing";

/// Opens the window and stays until it closes.
pub fn run(app_id: &'static str, start: Start) -> Result<(), String> {
    let window = Window::new(Look::read(), Prefs::read(), start);
    let (light, dark) = window.themes();
    let tokens = window.look.tokens(false);
    let options = Options::new(tr("Terminal"))
        .app_id(app_id)
        .size(900.0, 600.0)
        .min_size(360.0, 240.0)
        .themes(light, dark)
        // A window cannot become so later, and the opacity changes as it is
        // chosen.
        .transparent(true)
        .font(FontSpec::Name(tokens.font.clone()))
        .mono_font(FontSpec::Name(tokens.monospace.clone()));
    let ended = cpui::run(options, window).map_err(|error| error.to_string());
    // A choice made just before closing is still on its way to the disk.
    edel::saving::finish();
    ended
}

/// One tab: its panes and which of them has the keyboard.
struct Tab {
    id: u32,
    tree: Tree,
    focus: Pane,
    /// Something happened in it that the person has not seen.
    told: bool,
}

/// The search, in the pane that has the keyboard.
#[derive(Default)]
struct Find {
    words: String,
    found: (usize, Option<usize>),
    /// The pane it last looked in.
    pane: Option<Pane>,
    /// Just opened, so it wants the keyboard.
    fresh: bool,
    /// Whether it has the keyboard, so that Escape is its own.
    typing: bool,
    done: bool,
}

/// What a yes to the question closes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Closing {
    Pane(Pane),
    Tab(u32),
    Window,
}

struct Window {
    look: Look,
    prefs: Prefs,
    dress: Dress,
    home: Option<PathBuf>,
    /// The first shell, until the first frame starts it.
    first: Option<Start>,
    tabs: Vec<Tab>,
    active: usize,
    sessions: BTreeMap<Pane, Session>,
    /// The number for the next pane or tab.
    next: u32,
    /// The pane to give the keyboard to.
    wanted: Option<Pane>,
    find: Option<Find>,
    closing: Option<Closing>,
    /// The person said yes to closing the window.
    leave: bool,
    drag: Option<Divider>,
    /// Hears of files dragged here, from the first frame on.
    drops: Option<Drops>,
    /// Where files are over the window now, and those dropped there.
    over: Option<(f32, f32)>,
    dropped: Vec<PathBuf>,
    problem: Option<String>,
    /// When the window next looks at what runs.
    look_at: Option<Duration>,
    had_keyboard: bool,
    /// The window takes its colours anew at the next frame.
    restyled: bool,
    title: String,
    branch: Option<String>,
}

impl App for Window {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            // Before the toolkit closes the connection it listens on.
            self.drops = None;
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        if let Some(start) = self.first.take() {
            self.open_tab(&start);
            self.drops = Drops::listen(ui);
        }
        for drag in self.drops.iter().flat_map(Drops::take) {
            (self.over, self.dropped) = match drag {
                Drag::Over(at) => (Some(at), Vec::new()),
                Drag::Left => (None, Vec::new()),
                Drag::Dropped(at, files) => (Some(at), files),
            };
        }
        self.follow(ui);
        self.pump(ui);
        if self.tabs.is_empty() || self.leave {
            self.drops = None;
            ui.quit();
            return;
        }
        let mut todo = None;
        if self.closing.is_none() && !ui.is_dialog_open(menu::SETTINGS) {
            todo = keys::pressed(ui);
        }
        // One shell fills the window, on its own ground; panes side by side
        // are cards on the window's.
        let one = (self.tabs.get(self.active)).is_none_or(|tab| tab.tree.panes().len() == 1);
        let theme = ui.theme();
        let ground = match one {
            true => self.dress.background(theme.is_dark()),
            false => theme.background,
        };
        let ground = ground.alpha(self.opacity());
        ui.column().fill().bg(ground).children(|ui| {
            todo = self.bar(ui).or(todo.take());
            let room = ui.row().fill();
            let room = if one { room } else { room.px(10) };
            let room = if one || self.tabs.len() > 1 {
                room
            } else {
                room.pt(10)
            };
            todo = room.children(|ui| self.panes(ui)).or(todo.take());
            todo = self.foot(ui).or(todo.take());
        });
        todo = self.settings(ui).or(todo);
        self.question(ui);
        if let Some(what) = todo {
            self.act(ui, what);
            ui.request_repaint();
        }
        self.name_window(ui);
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if let Some(session) = self.sessions.get_mut(&tag) {
            session.paint(tag, frame, rect);
        }
    }

    fn close_requested(&mut self, _: cpui::Window) -> bool {
        if self.leave || !self.sessions.values().any(|s| s.running().is_some()) {
            return true;
        }
        self.closing = Some(Closing::Window);
        false
    }
}

impl Window {
    fn new(look: Look, prefs: Prefs, start: Start) -> Window {
        Window {
            dress: Dress::new(look.tokens(false), look.tokens(true), &prefs),
            look,
            prefs,
            home: std::env::home_dir(),
            first: Some(start),
            tabs: Vec::new(),
            active: 0,
            sessions: BTreeMap::new(),
            next: 1,
            wanted: None,
            find: None,
            closing: None,
            leave: false,
            drag: None,
            drops: None,
            over: None,
            dropped: Vec::new(),
            problem: None,
            look_at: Some(Duration::ZERO),
            had_keyboard: true,
            restyled: false,
            title: String::new(),
            branch: None,
        }
    }

    /// How solid the background is, from 0 to 1.
    fn opacity(&self) -> f32 {
        self.prefs.opacity as f32 / 100.0
    }

    /// The text's size now.
    fn size(&self) -> u32 {
        let own = self.look.tokens(false).text_size;
        self.prefs.text_size.unwrap_or(own)
    }

    fn session(&self) -> Option<&Session> {
        self.sessions.get(&self.tabs.get(self.active)?.focus)
    }

    fn session_mut(&mut self) -> Option<&mut Session> {
        self.sessions.get_mut(&self.tabs.get(self.active)?.focus)
    }

    /// Reads the look and the choices again when the person comes back to
    /// the window, which is when another window can have changed them.
    fn follow(&mut self, ui: &mut Ui<'_>) {
        let has = ui.window_focused();
        if has && !self.had_keyboard && !cfg!(test) {
            self.look = Look::read();
            self.prefs = Prefs::read();
            edel::i18n::follow("terminal");
            self.dress_all();
        }
        if std::mem::take(&mut self.restyled) {
            let (light, dark) = self.themes();
            ui.set_themes(light, dark);
        }
        self.had_keyboard = has;
    }

    /// The window's look on a light desktop and on a dark one.
    fn themes(&self) -> (Theme, Theme) {
        let (light, dark) = self.look.themes();
        match always_dark(&self.prefs.colours) {
            true => (dark, dark),
            false => (light, dark),
        }
    }

    fn dress_all(&mut self) {
        self.restyled = true;
        let (light, dark) = (self.look.tokens(false), self.look.tokens(true));
        self.dress = Dress::new(light, dark, &self.prefs);
        for session in self.sessions.values_mut() {
            session.dress(&self.dress);
        }
    }

    /// Takes what the shells printed, and lets those that ended go.
    fn pump(&mut self, ui: &mut Ui<'_>) {
        let now = ui.elapsed();
        let mut ended = Vec::new();
        let mut printed = false;
        for (pane, session) in &mut self.sessions {
            printed |= session.waiting();
            if !session.pump(ui) {
                ended.push(*pane);
            }
        }
        for pane in ended {
            self.close_pane(pane);
        }
        if printed && self.look_at.is_none() {
            self.look_at = Some(now + SOON);
        }
        let mut again = self.look_at.map(|at| at.saturating_sub(now));
        if again == Some(Duration::ZERO) {
            self.look_at = None;
            again = None;
            for session in self.sessions.values_mut() {
                session.look_around();
            }
            self.branch = self.session().and_then(|s| folder::branch(s.dir()?));
        }
        // The time of a running command, while a person can see it.
        let shown = self.tabs.get(self.active).map(|tab| tab.tree.panes());
        let counts = (shown.iter().flatten())
            .any(|pane| self.sessions.get(pane).is_some_and(Session::counting));
        if counts {
            let second = Duration::from_secs(1);
            again = Some(again.map_or(second, |again| again.min(second)));
        }
        if let Some(delay) = again {
            ui.request_repaint_after(delay);
        }
    }

    fn number(&mut self) -> u32 {
        self.next += 1;
        self.next
    }

    /// Starts a shell in a pane of its own number.
    fn shell(&mut self, start: &Start) -> Pane {
        let pane = self.number();
        let session = Session::start(pane, start, &self.dress);
        self.sessions.insert(pane, session);
        self.wanted = Some(pane);
        self.look_at = None;
        self.look_at = Some(Duration::ZERO);
        pane
    }

    fn open_tab(&mut self, start: &Start) {
        let pane = self.shell(start);
        let tab = Tab {
            id: self.number(),
            tree: Tree::Pane(pane),
            focus: pane,
            told: false,
        };
        let at = (self.active + 1).min(self.tabs.len());
        self.tabs.insert(at, tab);
        self.active = at;
    }

    /// Where a new shell starts: the folder the person is in.
    fn here(&self) -> Start {
        Start {
            dir: self.session().and_then(|s| s.dir().map(PathBuf::from)),
            command: Vec::new(),
        }
    }

    fn show_tab(&mut self, at: usize) {
        if let Some(tab) = self.tabs.get_mut(at) {
            tab.told = false;
            self.wanted = Some(tab.focus);
            self.active = at;
            self.look_at = Some(Duration::ZERO);
        }
    }

    fn focus_pane(&mut self, pane: Pane) {
        if let Some(tab) = self.tabs.get_mut(self.active)
            && tab.focus != pane
        {
            tab.focus = pane;
            self.look_at = Some(Duration::ZERO);
        }
    }

    /// Takes a pane away, and with its last one the tab.
    fn close_pane(&mut self, pane: Pane) {
        self.sessions.remove(&pane);
        let Some(at) = (self.tabs.iter()).position(|tab| tab.tree.panes().contains(&pane)) else {
            return;
        };
        let tab = &mut self.tabs[at];
        match tab.tree.close(pane) {
            Closed::Next(next) => {
                if tab.focus == pane {
                    tab.focus = next;
                }
                if at == self.active {
                    self.wanted = Some(self.tabs[at].focus);
                }
            }
            Closed::Last => {
                self.tabs.remove(at);
                if at < self.active || self.active >= self.tabs.len() {
                    self.active = self.active.saturating_sub(1);
                }
                self.show_tab(self.active);
            }
            Closed::NotHere => {}
        }
        self.look_at = Some(Duration::ZERO);
    }

    fn close_tab(&mut self, id: u32) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) else {
            return;
        };
        for pane in tab.tree.panes() {
            self.close_pane(pane);
        }
    }

    /// Closes a tab, or asks first when something runs in it.
    fn ask_tab(&mut self, id: u32) {
        let panes = self.tabs.iter().find(|tab| tab.id == id);
        let panes = panes.map_or(Vec::new(), |tab| tab.tree.panes());
        match self.busy(&panes) {
            Some(_) => self.closing = Some(Closing::Tab(id)),
            None => self.close_tab(id),
        }
    }

    /// The first program that runs in one of these panes.
    fn busy(&self, panes: &[Pane]) -> Option<&str> {
        panes
            .iter()
            .find_map(|pane| self.sessions.get(pane)?.running())
    }

    /// Takes the person's choices: every terminal has them at once, and the
    /// settings file soon after.
    fn choose(&mut self, prefs: Prefs) {
        if prefs == self.prefs {
            return;
        }
        if !cfg!(test)
            && let Err(why) = prefs.save(&self.prefs, |why| {
                eprintln!("edel-terminal: {why}");
            })
        {
            self.problem = Some(why);
        }
        self.prefs = prefs;
        self.dress_all();
    }

    fn act(&mut self, ui: &mut Ui<'_>, what: Do) {
        self.problem = None;
        let focus = self.tabs.get(self.active).map(|tab| tab.focus);
        match what {
            Do::NewTab => {
                let here = self.here();
                self.open_tab(&here);
            }
            Do::NewWindow => {
                let dir = self.here().dir;
                let program = std::env::current_exe().unwrap_or_else(|_| "edel-terminal".into());
                let mut command = Command::new(program);
                if let Some(dir) = dir {
                    command.arg("--working-directory").arg(dir);
                }
                self.started(command);
            }
            Do::Close => {
                let Some(pane) = focus else { return };
                match self.busy(&[pane]) {
                    Some(_) => self.closing = Some(Closing::Pane(pane)),
                    None => self.close_pane(pane),
                }
            }
            Do::Split(way) => {
                let (Some(from), here) = (focus, self.here()) else {
                    return;
                };
                let pane = self.shell(&here);
                let tab = &mut self.tabs[self.active];
                tab.tree.split(from, way, pane);
                tab.focus = pane;
            }
            Do::Beside(forward) => {
                let all = self.tabs.len();
                let step = if forward { 1 } else { all - 1 };
                self.show_tab((self.active + step) % all);
            }
            Do::Tab(at) => self.show_tab(at),
            Do::Pane(side) => {
                let beside = focus.and_then(|from| self.tabs[self.active].tree.beside(from, side));
                if let Some(pane) = beside {
                    self.focus_pane(pane);
                    self.wanted = Some(pane);
                }
            }
            Do::Find => match self.find.take() {
                Some(_) => {
                    if let Some(session) = self.session_mut() {
                        session.find_none();
                    }
                    self.wanted = focus;
                }
                None => {
                    self.find = Some(Find {
                        fresh: true,
                        ..Find::default()
                    });
                }
            },
            Do::Settings => ui.open_dialog(menu::SETTINGS),
            Do::Font => {
                let mut settings = Command::new("edel-settings");
                settings.args(["--page", edel::settings::MONOSPACE_FONT]);
                self.started(settings);
            }
            Do::Copy => {
                if let Some(text) = self.session().and_then(Session::selected) {
                    ui.copy_text(text);
                }
                self.wanted = focus;
            }
            Do::Paste => {
                let text = ui.clipboard_text();
                if let (Some(text), Some(session)) = (text, self.session_mut()) {
                    session.paste(&text);
                }
                self.wanted = focus;
            }
            Do::SelectAll => {
                if let Some(session) = self.session_mut() {
                    session.select_all();
                }
            }
            Do::CopyOutput => {
                let text = (self.session_mut()).and_then(|s| s.output(s.newest()?));
                if let Some(text) = text {
                    ui.copy_text(text);
                }
                self.wanted = focus;
            }
            Do::Command(forward) => {
                if let Some(session) = self.session_mut() {
                    session.go(forward);
                }
                self.wanted = focus;
            }
            Do::OpenFolder => {
                if let Some(dir) = self.here().dir {
                    self.open(&dir.display().to_string());
                }
            }
            Do::TextSize(by) => {
                let range = edel::settings::whole_range(edel::settings::TERMINAL_TEXT_SIZE);
                let (least, most) = range.unwrap_or((8, 32));
                let size = (i64::from(self.size()) + i64::from(by)).clamp(least, most);
                let own = self.look.tokens(false).text_size;
                let size = u32::try_from(size).ok().filter(|size| *size != own);
                self.choose(Prefs {
                    text_size: size.filter(|_| by != 0),
                    ..self.prefs.clone()
                });
            }
            Do::Opacity(by) => {
                let range = edel::settings::whole_range(edel::settings::TERMINAL_OPACITY);
                let (least, most) = range.unwrap_or((50, 100));
                let solid = (i64::from(self.prefs.opacity) + i64::from(by)).clamp(least, most);
                self.choose(Prefs {
                    opacity: u32::try_from(solid).unwrap_or(100),
                    ..self.prefs.clone()
                });
            }
            Do::StatusLine(status_line) => self.choose(Prefs {
                status_line,
                ..self.prefs.clone()
            }),
            Do::Colours(name) => self.choose(Prefs {
                colours: name,
                ..self.prefs.clone()
            }),
        }
    }

    /// Opens a link, a file or a folder with the app the person chose for it.
    fn open(&mut self, what: &str) {
        let mut command = Command::new("gio");
        command.args(["open", what]);
        self.started(command);
    }

    /// Starts a program of its own and waits for it on a thread, so that it
    /// leaves nothing behind when it ends.
    fn started(&mut self, mut command: Command) {
        let quiet = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match quiet.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
            }
            Err(why) => self.problem = Some(why.to_string()),
        }
    }

    /// The panes of the open tab.
    fn panes(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        let mut out = None;
        let known = ui.local("room", || Rect::new(0.0, 0.0, 0.0, 0.0));
        let whole = Area {
            x: 0.0,
            y: 0.0,
            w: known.w,
            h: known.h,
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return out;
        };
        let (areas, focus) = (tab.tree.areas(whole, GAP), tab.focus);
        let dividers = tab.tree.dividers(whole, GAP);
        let one = areas.len() == 1;
        // The toolkit's answers are the last frame's, so while the keyboard
        // is on its way to a pane they still name the one it leaves.
        let settled = self.wanted.is_none();
        let ((), room) = ui.stack().fill().children_with_response(|ui| {
            for (pane, area) in areas {
                let place = ui
                    .row()
                    .absolute()
                    .left(area.x)
                    .top(area.y)
                    .w(area.w)
                    .h(area.h);
                let pressed = place
                    .children(|ui| ui.key(pane, |ui| self.pane(ui, pane, (pane == focus, one))));
                let Some(pressed) = pressed else { continue };
                let area = &pressed.shown.area;
                let pointed = area.pressed() || area.secondary_clicked();
                if self.wanted == Some(pane) && (area.focused() || pointed) {
                    self.wanted = None;
                } else if self.wanted == Some(pane) && known.w > 0.0 {
                    ui.focus(area);
                }
                if settled && area.focused() || pointed {
                    self.focus_pane(pane);
                }
                self.pressed(ui, pane, &pressed);
                let place = area.rect();
                if self.over.is_some_and(|(x, y)| place.contains(x, y)) {
                    let place = Rect::new(place.x - known.x, place.y - known.y, place.w, place.h);
                    self.held(ui, pane, place);
                }
                out = self.context(ui, area).or(out.take());
            }
            self.dividers(ui, &dividers, known);
        });
        if !self.dropped.is_empty() {
            (self.over, self.dropped) = (None, Vec::new());
            ui.request_repaint();
        }
        let rect = room.rect();
        if rect != known {
            ui.local_mut("room", || rect, |kept| *kept = rect);
            ui.request_repaint();
        }
        if self.find.as_ref().is_some_and(|find| find.done) {
            self.find = None;
            self.wanted = Some(focus);
        }
        out
    }

    /// Files are over this pane, which shows it, or were let go there.
    fn held(&mut self, ui: &mut Ui<'_>, pane: Pane, place: Rect) {
        let (accent, bend) = (ui.theme().accent, ui.theme().radius_lg);
        let Some(session) = self.sessions.get_mut(&pane) else {
            return;
        };
        if self.dropped.is_empty() {
            let mark = ui.row().absolute().left(place.x).top(place.y);
            let mark = mark.w(place.w).h(place.h).rounded(bend);
            mark.border(2, accent)
                .bg(accent.alpha(0.08))
                .children(|_| {});
        } else {
            session.dropped(&self.dropped);
            self.wanted = Some(pane);
        }
    }

    fn pressed(&mut self, ui: &mut Ui<'_>, pane: Pane, pressed: &pane::Pressed) {
        if let Some(what) = &pressed.shown.opened {
            self.open(what);
        }
        if pressed.shown.bell && !ui.window_focused() {
            ui.request_attention(cpui::Attention::Informational);
        }
        let Some(session) = self.sessions.get_mut(&pane) else {
            return;
        };
        if let Some(text) = pressed.copy.and_then(|which| session.output(which)) {
            ui.copy_text(text);
            self.wanted = Some(pane);
        }
        if let Some(line) = pressed.again.and_then(|which| session.typed(which)) {
            session.run(&line);
            self.wanted = Some(pane);
        }
    }

    /// Lets the person drag the room between two panes.
    fn dividers(&mut self, ui: &mut Ui<'_>, all: &[Divider], room: Rect) {
        for divider in all {
            let area = divider.area;
            let place = ui
                .row()
                .absolute()
                .left(area.x)
                .top(area.y)
                .w(area.w)
                .h(area.h);
            let ((), grip) = place.children_with_response(|_| {});
            if grip.hovered() || self.drag.as_ref() == Some(divider) {
                ui.set_cursor(match divider.way {
                    Way::Right => CursorIcon::ResizeHorizontal,
                    Way::Down => CursorIcon::ResizeVertical,
                });
            }
            if grip.pressed() && self.drag.is_none() {
                self.drag = Some(divider.clone());
            }
            if grip.double_clicked() {
                self.tabs[self.active].tree.set_share(&divider.path, 0.5);
            }
        }
        let Some(drag) = &self.drag else {
            return;
        };
        if !ui.input().down {
            self.drag = None;
        } else if let Some((x, y)) = ui.pointer() {
            let share = drag.share_at((x - room.x, y - room.y), LEAST);
            if self.tabs[self.active].tree.set_share(&drag.path, share) {
                ui.request_repaint();
            }
        }
    }

    /// The line at the bottom: the tools, and, where the person has them
    /// shown, the folder, its branch and how the last command ended.
    fn foot(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        let mut out = None;
        let theme = ui.theme();
        let small = theme.font_size - 1.0;
        let tokens = self.look.tokens(theme.is_dark()).clone();
        let session = self.sessions.get(&self.tabs.get(self.active)?.focus)?;
        let below = self.prefs.status_line;
        let dir =
            (session.dir().filter(|_| below)).map(|dir| folder::short(dir, self.home.as_deref()));
        let failed = session.failed().filter(|_| below);
        let quiet = tokens.title_text_unfocused;
        let tall = grown(&theme, 42.0);
        let line = ui.row().w_fill().h(tall).pl(16).pr(8).gap(7).items_center();
        line.text_size(small).muted().children(|ui| {
            if let Some(problem) = &self.problem {
                self.look
                    .icon(ui, "status-problem", 14, tokens.terminal.red);
                ui.text(problem).text_size(small).truncate();
            } else if let Some(dir) = dir {
                let place = ui.row().gap(7).items_center();
                let ((), place) = place.children_with_response(|ui| {
                    self.look.icon(ui, "folder", 14, quiet);
                    ui.text(dir).text_size(small).muted().truncate();
                });
                ui.tooltip(&place, tr("Open folder in Files"));
                if place.clicked() {
                    out = Some(Do::OpenFolder);
                }
            }
            if let Some(branch) = self
                .branch
                .as_ref()
                .filter(|_| self.problem.is_none() && below)
            {
                ui.row().w(6).children(|_| {});
                self.look.icon(ui, "branch", 14, quiet);
                ui.text(branch).text_size(small).muted().truncate();
            }
            if let Some(code) = failed.filter(|_| self.problem.is_none()) {
                ui.row().w(6).children(|_| {});
                self.look.icon(ui, "info", 14, quiet);
                let words = trf(
                    "Last command failed ({code})",
                    &[("code", &code.to_string())],
                );
                ui.text(words).text_size(small).muted();
            }
            ui.spacer();
            out = self.tools(ui).or(out.take());
        });
        out
    }

    /// The question before something that still runs is closed.
    fn question(&mut self, ui: &mut Ui<'_>) {
        let Some(closing) = self.closing else {
            return;
        };
        let panes = match closing {
            Closing::Pane(pane) => vec![pane],
            Closing::Tab(id) => (self.tabs.iter().find(|tab| tab.id == id))
                .map_or(Vec::new(), |tab| tab.tree.panes()),
            Closing::Window => self.sessions.keys().copied().collect(),
        };
        let Some(program) = self.busy(&panes).map(String::from) else {
            // It ended meanwhile, so there is nothing to ask.
            ui.close_dialog(CLOSING);
            self.closing = None;
            return;
        };
        if ui.dialog_dismissed(CLOSING) {
            self.closing = None;
            self.wanted = self.tabs.get(self.active).map(|tab| tab.focus);
            return;
        }
        ui.open_dialog(CLOSING);
        let title = trf("Close while {program} runs?", &[("program", &program)]);
        let yes = ui
            .alert_dialog(CLOSING, title)
            .description(tr("It is ended, and what it has not saved is lost."))
            .cancel(tr("Cancel"))
            .confirm(tr("Close"))
            .danger()
            .confirmed();
        if yes {
            self.closing = None;
            match closing {
                Closing::Pane(pane) => self.close_pane(pane),
                Closing::Tab(id) => self.close_tab(id),
                Closing::Window => self.leave = true,
            }
            ui.request_repaint();
        }
    }

    fn name_window(&mut self, ui: &mut Ui<'_>) {
        let home = self.home.as_deref();
        let title = self.session().map_or(String::new(), |s| name(s, home));
        if title != self.title && !title.is_empty() {
            ui.set_title(&title);
            self.title = title;
        }
    }
}

/// A tab's name: what runs in it, or the folder it waits in.
fn name(session: &Session, home: Option<&std::path::Path>) -> String {
    if let Some(program) = session.running() {
        return session.title().unwrap_or(program).to_string();
    }
    match session.dir() {
        Some(dir) => folder::name(dir, home),
        None => tr("Terminal").into(),
    }
}

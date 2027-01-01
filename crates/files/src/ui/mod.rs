//! The window: places at the side, the bars, the files and the preview.
//! Every call to the toolkit is in this folder. Nothing runs while nothing
//! happens: a reading or a small picture wakes the window when it is ready,
//! and the system says when a folder in view changed.

mod about;
mod bars;
mod bits;
mod board;
mod change;
mod cloud;
mod columns;
mod exchange;
mod far;
mod find;
mod home;
mod keys;
mod many;
mod menu;
mod phone;
#[cfg(test)]
mod pictures;
mod side;
mod tab;
#[cfg(test)]
mod tests;
mod view;

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use cpui::{App, AppControl, Bitmap, FontSpec, Key, Options, Ui};
use edel::app_icons::Icons;
use edel::i18n::tr;
use edel_look::{Look, grown};

use crate::actions::{self, Action, On};
use crate::clouds::Clouds;
use crate::disks::{Disk, Disks};
use crate::doing::Doing;
use crate::folder::{By, News, Wake};
use crate::front::Front;
use crate::jobs::{Change, Job};
use crate::kept::{Kept, Search};
use crate::seek::{Reach, Want};
use crate::servers::{Address, Servers};
use crate::start::First;
use crate::tags::{self, Tag, Tags};
use crate::views::{Shown, View, Views};
use crate::work::{Answer, Ask, Workers};
use crate::{pack, places};
use about::{Details, With};
use board::Board;
use change::{Asked, Carried, Renaming};
use cloud::{Adding, Sky};
use exchange::Exchange;
use far::{Joining, Naming};
use keys::Do;
use many::Many;
use side::Side;
use tab::{Find, Reader, Tab, Where};

const APP_ID: &str = edel::places::FILES_APP;
/// How long the first frame waits for the folder, so that it opens filled.
const PATIENCE: Duration = Duration::from_millis(60);
/// The most small pictures and counts kept.
const KEPT: usize = 600;
/// From these widths there is room for the side list and for the preview.
const NARROW: f32 = 620.0;
const PREVIEWS: f32 = 760.0;
/// From this room for the files two folders fit side by side.
const HALVES: f32 = 560.0;
/// How long after a letter the next one still belongs to the same word.
const WORD: Duration = Duration::from_millis(900);

pub fn run(first: Vec<First>) -> Result<(), String> {
    let window = Window::new(Look::read(), first);
    let (light, dark) = window.look.themes();
    let tokens = window.look.tokens(false);
    let options = Options::new(tr("Files"))
        .app_id(APP_ID)
        .size(980.0, 640.0)
        .min_size(360.0, 300.0)
        .themes(light, dark)
        .font(FontSpec::Name(tokens.font.clone()))
        .mono_font(FontSpec::Name(tokens.monospace.clone()));
    cpui::run(options, window).map_err(|error| error.to_string())
}

/// Where a press leads.
enum Go {
    Here(Where),
    Beside(Where),
    /// The path becomes text to type in.
    Type,
    Typed(String),
    /// A file of the home page, in its app or in its folder.
    File(PathBuf),
    There(PathBuf),
    Open(usize),
    OpenBeside(usize),
}

/// What the workers found out.
enum Known {
    Picture(Bitmap),
    Count(usize),
    Text(String),
    Weight(u64, bool),
    Room(u64, u64),
    Nothing,
}

type Memory = HashMap<Ask, Known>;

/// The icons of kinds of files, and of apps.
struct Files {
    icons: Icons,
    apps: Icons,
    drawn: HashMap<(String, u32), Option<Bitmap>>,
}

impl Files {
    fn read() -> Files {
        let read = |place: PathBuf| std::fs::read_to_string(place).ok();
        let machine = read(edel::places::machine_settings());
        let person = edel::places::person_settings().and_then(read);
        let theme = edel::settings::icon_theme_in(machine.as_deref(), person.as_deref());
        Files {
            icons: Icons::of_files(edel::apps::data_dirs(), &theme),
            apps: Icons::new(edel::apps::data_dirs(), &theme),
            drawn: HashMap::new(),
        }
    }

    fn show(&mut self, ui: &mut Ui<'_>, name: &str, size: u32) {
        Files::draw(ui, &mut self.icons, &mut self.drawn, name, size);
    }

    /// An app's own icon, or our sign for an app that has none.
    fn show_app(&mut self, ui: &mut Ui<'_>, look: &mut Look, icon: Option<&str>, size: u32) {
        let px = (size as f32 * ui.scale_factor()).round() as u32;
        match icon.filter(|one| self.apps.find(one, px).is_some()) {
            Some(name) => Files::draw(ui, &mut self.apps, &mut self.drawn, name, size),
            None => {
                let ink = look.tokens(ui.theme().is_dark()).title_text;
                look.icon(ui, "app-generic", size, ink);
            }
        }
    }

    fn draw(
        ui: &mut Ui<'_>,
        icons: &mut Icons,
        drawn: &mut HashMap<(String, u32), Option<Bitmap>>,
        name: &str,
        size: u32,
    ) {
        let px = (size as f32 * ui.scale_factor()).round() as u32;
        let picture = drawn.entry((name.to_owned(), px)).or_insert_with(|| {
            let drawn = icons.get(name, px)?;
            let rgba = drawn.pixels().iter().flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            });
            Bitmap::from_rgba(drawn.width(), drawn.height(), rgba.collect::<Vec<u8>>())
        });
        match picture {
            Some(picture) => {
                ui.image(picture).size(size, size);
            }
            None => ui.row().size(size, size).children(|_| {}),
        }
    }
}

/// Hears from the system that a folder changed.
struct Watch {
    of: Option<Arc<OwnedFd>>,
    on: Vec<(PathBuf, i32)>,
    changed: Receiver<()>,
}

impl Watch {
    fn start(wake: Wake) -> Watch {
        use rustix::fs::inotify;
        let (out, changed) = channel();
        let of = inotify::init(inotify::CreateFlags::CLOEXEC)
            .ok()
            .map(Arc::new);
        if let Some(of) = of.clone() {
            std::thread::spawn(move || {
                let mut room = [std::mem::MaybeUninit::uninit(); 4096];
                loop {
                    let mut all = inotify::Reader::new(&*of, &mut room);
                    if all.next().is_err() || out.send(()).is_err() {
                        return;
                    }
                    wake();
                    // A copy of a thousand files is a few readings, not a thousand.
                    std::thread::sleep(Duration::from_millis(250));
                }
            });
        }
        Watch {
            of,
            on: Vec::new(),
            changed,
        }
    }

    fn follow(&mut self, all: &[PathBuf]) {
        use rustix::fs::inotify::{self, WatchFlags as On};
        let Some(of) = &self.of else { return };
        if self.on.iter().map(|one| &one.0).eq(all) {
            return;
        }
        for (_, old) in self.on.drain(..) {
            let _ = inotify::remove_watch(&**of, old);
        }
        let what =
            On::CREATE | On::DELETE | On::MOVED_FROM | On::MOVED_TO | On::CLOSE_WRITE | On::ONLYDIR;
        let on = |at: &PathBuf| Some((at.clone(), inotify::add_watch(&**of, at, what).ok()?));
        self.on = all.iter().filter_map(on).collect();
    }
}

/// What needs the window to be there, made at the first frame.
struct Engine {
    news: Receiver<News>,
    answers: Receiver<(Ask, Answer)>,
    workers: Workers,
    watch: Watch,
}

struct Window {
    look: Look,
    files: Files,
    side: Side,
    room: Option<(u64, u64)>,
    first: Vec<First>,
    engine: Option<Engine>,
    reader: Reader,
    tabs: Vec<Tab>,
    active: usize,
    hidden: bool,
    /// What the home page shows.
    front: Front,
    side_open: bool,
    preview: bool,
    known: Memory,
    /// What this frame shows and does not know yet.
    wanted: Vec<Ask>,
    /// The path as text while a person types one.
    typed: Option<String>,
    typed_new: bool,
    /// A field has the keyboard.
    typing: bool,
    /// The letters typed to jump to a name, and when the last one was.
    word: (String, Duration),
    /// Files in one line of the view, for the arrow keys.
    across: usize,
    menu_on_file: bool,
    /// Whether that file has a link on the desktop; none where it cannot.
    on_desktop: Option<bool>,
    /// What other apps offer for what the open menu is on.
    offers: Vec<Action>,
    context_did: Option<Do>,
    had_keyboard: bool,
    title: String,
    /// None where this is not Wayland; copying then stays in the window.
    exchange: Option<Exchange>,
    doing: Option<Doing>,
    disks: Option<Disks>,
    servers: Option<Servers>,
    clouds: Option<Clouds>,
    /// The server to connect to, while its dialog is open.
    joining: Option<Joining>,
    /// The cloud to sign in to, while its dialog is open.
    adding: Option<Adding>,
    naming: Option<Naming>,
    kept: Kept,
    /// The disk a press asked for, while it is made ready.
    opening: Option<Disk>,
    /// What was done, the last at the end.
    undo: Vec<Vec<Change>>,
    /// What was undone since the last change.
    redo: Vec<Vec<Change>>,
    /// How far a pinch, or Ctrl with the wheel, has come to the next size.
    pinched: f32,
    /// Something was pressed in the half that is drawn.
    pressed: bool,
    board: Option<Board>,
    renaming: Option<Renaming>,
    /// The column the menu was asked for in.
    asked_in: Option<PathBuf>,
    /// A new file, to be named once it shows.
    name_next: Option<PathBuf>,
    asked: Asked,
    /// New names for many files, while its dialog is open.
    many: Option<Many>,
    /// The app to open files with, while that is asked.
    with: Option<With>,
    details: Option<Details>,
    carried: Carried,
}

impl App for Window {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if app.windows().is_empty() {
            // Before the toolkit ends, whose connection it speaks on.
            self.exchange = None;
            // A copy goes on without the window: `doing::finish`.
            self.doing = None;
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.begin(ui);
        self.follow(ui);
        self.hear(ui);
        self.hear_changes(ui);
        self.hear_disks(ui);
        self.hear_servers(ui);
        self.hear_clouds(ui);
        if self.tabs.is_empty() {
            ui.quit();
            return;
        }
        let mut todo = None;
        self.typing = self.typed.is_some() || self.renaming.is_some();
        self.carried.aimed = self.carried.aim.take();
        self.wanted.clear();
        let (width, _) = ui.window_size();
        let theme = ui.theme();
        // A phone's window shows the files alone.
        let side = self.side_open && width >= NARROW;
        let (page, phone) = (self.on_page(), width < phone::PHONE);
        let preview = self.preview && width >= PREVIEWS && !page;
        let mut room = width;
        if side {
            room -= grown(&theme, side::WIDE) + 10.0;
        }
        if preview {
            room -= grown(&theme, view::PREVIEW) + 10.0;
        }
        let mut go = None;
        ui.row().fill().bg(theme.background).children(|ui| {
            if side {
                ui.column()
                    .h_fill()
                    .pl(10)
                    .py(10)
                    .children(|ui| go = self.side(ui));
            }
            // A note stays clear of a phone's bar at the bottom.
            let bottom = if phone { grown(&ui.theme(), 76.0) } else { 0.0 };
            ui.set_toast_insets(cpui::Edges {
                bottom,
                ..cpui::Edges::default()
            });
            ui.column().fill().children(|ui| {
                todo = self.tabs_bar(ui).or(todo.take());
                let (what, to) = match phone {
                    true => self.phone_head(ui),
                    false => self.top_bar(ui, room),
                };
                (todo, go) = (what.or(todo.take()), to.or(go.take()));
                self.find_bar(ui);
                if !page && !phone {
                    todo = self.tools(ui, room).or(todo.take());
                }
                let to = ui
                    .column()
                    .fill()
                    .pt(10)
                    .children(|ui| self.halves(ui, room));
                go = to.or(go.take());
                todo = self.context_did.take().or(todo.take());
                if !side {
                    ui.column()
                        .w_fill()
                        .px(14)
                        .children(|ui| Window::jobs_line(ui, &mut self.look, &mut self.doing));
                }
                if phone {
                    let (what, to) = self.phone_foot(ui);
                    (todo, go) = (what.or(todo.take()), to.or(go.take()));
                } else if !self.is_split(room) && !page {
                    self.foot(ui);
                }
            });
            if preview {
                ui.column().h_fill().pr(10).py(10).children(|ui| {
                    todo = self.preview_card(ui).or(todo.take());
                });
            }
        });
        self.carried.dropped = None;
        self.show_carried(ui);
        let asked = self.questions(ui);
        if asked {
            (todo, go) = (None, None);
        }
        let mut todo: Vec<Do> = todo.into_iter().collect();
        if todo.is_empty() && go.is_none() && !asked {
            todo = keys::pressed(ui, !self.typing);
        }
        if todo.is_empty() && go.is_none() && !self.typing && !asked {
            self.walk(ui);
            if ui.key_pressed(Key::Enter) {
                todo.push(Do::Open);
            } else if ui.key_pressed(Key::Backspace) {
                todo.push(Do::Up);
            }
        }
        if let Some(go) = go {
            self.go(go);
            ui.request_repaint();
        }
        for what in todo {
            self.act(ui, what);
            ui.request_repaint();
        }
        self.weigh_all();
        let wanted = std::mem::take(&mut self.wanted);
        if let Some(engine) = &self.engine {
            engine.workers.want(wanted);
        }
        let title = self.tab().map_or(String::new(), |tab| self.called(&tab.at));
        if title != self.title {
            ui.set_title(&title);
            self.title = title;
        }
    }
}

impl Window {
    fn new(look: Look, first: Vec<First>) -> Window {
        Window {
            look,
            files: Files::read(),
            side: Side::read(),
            room: places::room(&places::home()),
            first,
            engine: None,
            reader: Reader {
                views: Views::read(None),
                out: channel().0,
                wake: Arc::new(|| {}),
                next: 0,
            },
            tabs: Vec::new(),
            active: 0,
            hidden: false,
            front: Front::read(),
            side_open: true,
            preview: false,
            known: HashMap::new(),
            wanted: Vec::new(),
            typed: None,
            typed_new: false,
            typing: false,
            word: (String::new(), Duration::ZERO),
            across: 1,
            menu_on_file: false,
            on_desktop: None,
            offers: Vec::new(),
            context_did: None,
            had_keyboard: true,
            title: String::new(),
            exchange: None,
            doing: None,
            undo: Vec::new(),
            redo: Vec::new(),
            pinched: 0.0,
            pressed: false,
            board: None,
            renaming: None,
            asked_in: None,
            name_next: None,
            asked: Asked::default(),
            disks: None,
            servers: None,
            joining: None,
            adding: None,
            clouds: None,
            naming: None,
            kept: Kept::default(),
            opening: None,
            many: None,
            with: None,
            details: None,
            carried: Carried::default(),
        }
    }

    /// Whether the home page is what is to be seen.
    fn on_page(&self) -> bool {
        self.tab().is_some_and(Tab::on_page)
    }

    fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    /// Opens the first folders, once there is a window to wake.
    fn begin(&mut self, ui: &mut Ui<'_>) {
        if self.engine.is_some() {
            return;
        }
        let waker = ui.waker();
        let wake: Wake = Arc::new(move || waker.wake());
        // A test keeps nothing in the home of whoever runs it.
        let state = edel::places::person_state_dir().filter(|_| !cfg!(test));
        let views = state.as_ref().map(|at| at.join("files/folders.toml"));
        self.kept = Kept::read(state.map(|at| at.join("files/side.toml")));
        let (out, news) = channel();
        let (told, answers) = channel();
        self.reader = Reader {
            views: Views::read(views),
            out,
            wake: wake.clone(),
            next: 0,
        };
        let first = std::mem::take(&mut self.first);
        for one in &first {
            self.open_first(one);
        }
        if self.tabs.is_empty() {
            self.open_tab(Where::Home);
        }
        self.active = 0;
        // Most folders are read before a person could see an empty window.
        if let Ok(first) = news.recv_timeout(PATIENCE) {
            self.take(first);
        }
        self.doing = Some(Doing::new(wake.clone()));
        if !cfg!(test) {
            self.disks = Some(Disks::start(wake.clone()));
            let file = edel::places::person_state_dir().map(|at| at.join("files/servers"));
            self.servers = Some(Servers::start(wake.clone(), file));
            self.clouds = Some(Clouds::start(wake.clone()));
        }
        self.exchange = Exchange::start(ui);
        self.engine = Some(Engine {
            news,
            answers,
            workers: Workers::start(told, wake.clone()),
            watch: Watch::start(wake),
        });
        for one in first {
            match one {
                First::Archive(what) if pack::there() => {
                    let password = None;
                    self.start(Job::Unpack { what, password });
                }
                First::Details(paths) => self.show_details(paths),
                // The last of several, as there is one dialog.
                First::Server(address) => self.join(address),
                _ => {}
            }
        }
    }

    /// A tab for what the app was started with.
    fn open_first(&mut self, one: &First) {
        let (at, names) = match one {
            First::Folder(at) => (Where::Folder(at.clone()), Vec::new()),
            First::Home => (Where::Home, Vec::new()),
            First::Recent => (Where::Recent, Vec::new()),
            First::Shown(at, names) => (Where::Folder(at.clone()), names.clone()),
            First::Archive(path) => return self.open_beside(std::slice::from_ref(path)),
            First::Details(paths) => return self.open_beside(paths),
            First::Server(_) => return,
        };
        self.open_tab(at);
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.choose(names);
        }
    }

    /// The folder these are in, with them chosen.
    fn open_beside(&mut self, paths: &[PathBuf]) {
        let Some(over) = paths.first().and_then(|one| one.parent()) else {
            return self.open_tab(Where::Folder("/".into()));
        };
        let of = |one: &PathBuf| Some(one.file_name()?.to_owned());
        let names = paths.iter().filter(|one| one.parent() == Some(over));
        self.open_first(&First::Shown(
            over.to_owned(),
            names.filter_map(of).collect(),
        ));
    }

    /// Reads the look and the places again when the person comes back.
    fn follow(&mut self, ui: &mut Ui<'_>) {
        let has = ui.window_focused();
        if has && !self.had_keyboard && !cfg!(test) {
            self.look = Look::read();
            self.files = Files::read();
            self.side = Side::read();
            if let Err(error) = self.kept.again() {
                eprintln!("edel-files: the kept searches could not be read: {error}");
            }
            self.room = places::room(&places::home());
            self.again_page();
            if let Some(servers) = &self.servers {
                servers.look();
            }
            if let Some(clouds) = &self.clouds {
                clouds.look();
            }
            let (light, dark) = self.look.themes();
            ui.set_themes(light, dark);
        }
        self.had_keyboard = has;
    }

    fn hear(&mut self, _: &mut Ui<'_>) {
        let Some(engine) = &mut self.engine else {
            return;
        };
        let news: Vec<News> = engine.news.try_iter().collect();
        let answers: Vec<_> = engine.answers.try_iter().collect();
        let changed = engine.watch.changed.try_iter().count() > 0;
        if self.known.len() + answers.len() > KEPT {
            // What is in view is asked for again in this frame.
            self.known.clear();
        }
        for (ask, answer) in answers {
            let known = match answer {
                Answer::Picture(w, h, rgba) => {
                    Bitmap::from_rgba(w, h, rgba).map_or(Known::Nothing, Known::Picture)
                }
                Answer::Count(n) => Known::Count(n),
                Answer::Text(text) => Known::Text(text),
                Answer::Weight(bytes, shut) => {
                    self.weighed(ask.path(), bytes);
                    Known::Weight(bytes, shut)
                }
                Answer::Room(free, whole) => Known::Room(free, whole),
                Answer::Nothing => Known::Nothing,
            };
            self.known.insert(ask, known);
        }
        for one in news {
            self.take(one);
        }
        let mut all = Vec::new();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.each(&mut |tab| all.push(tab.at.base()));
        }
        // Always in one order, whichever half has the keyboard.
        all.retain(|at| at.is_absolute());
        all.sort();
        all.dedup();
        if let Some(engine) = &mut self.engine {
            engine.watch.follow(&all);
        }
        if changed {
            self.again();
        }
    }

    /// How much is in a folder, for the order of the tabs that show it.
    fn weighed(&mut self, folder: &Path, bytes: u64) {
        for tab in &mut self.tabs {
            tab.each(&mut |tab| {
                let Ok(name) = folder.strip_prefix(tab.at.base()) else {
                    return;
                };
                tab.weights.insert(name.into(), bytes);
                if tab.shown_as.weigh && tab.shown_as.sort == By::Size {
                    tab.arrange(self.hidden);
                }
            });
        }
    }

    /// Whether the folders of the tab in front are weighed; those on a
    /// server never, as each file would be asked for.
    fn weighs(&self) -> bool {
        self.tab()
            .is_some_and(|tab| tab.shown_as.weigh && !crate::servers::holds(&tab.at.base()))
    }

    /// In the order of size every folder counts, after those in view.
    fn weigh_all(&mut self) {
        if !self.weighs() || self.shown_as().sort != By::Size {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        for at in &tab.shown {
            if !tab.all[*at as usize].is_folder() {
                continue;
            }
            let ask = Ask::Weigh(tab.path(*at));
            if !self.known.contains_key(&ask) && !self.wanted.contains(&ask) {
                self.wanted.push(ask);
            }
        }
    }

    fn take(&mut self, news: News) {
        let number = match &news {
            News::Names(n, _) | News::Facts(n, _) | News::Found(n, ..) | News::Failed(n, _) => *n,
        };
        // What an older reading says came too late.
        let mut halves = self.tabs.iter_mut();
        let Some(tab) = halves.find_map(|tab| tab.half(number)) else {
            return;
        };
        // Pictures and counts stay while their file does, so that nothing
        // blinks when a folder is read again.
        match &news {
            News::Names(_, names) => {
                let names: HashSet<&OsStr> = names.iter().map(|one| one.name.as_os_str()).collect();
                let at = tab.at.base();
                let stays = |path: &Path| {
                    path.parent() != Some(&at)
                        || path.file_name().is_some_and(|name| names.contains(name))
                };
                self.known.retain(|ask, _| stays(ask.path()));
            }
            News::Facts(_, facts) => {
                let both = tab.all.iter().zip(facts);
                let changed = both.filter(|(one, now)| one.facts.is_some() && one.facts != **now);
                let changed: HashSet<PathBuf> = changed
                    .map(|(one, _)| tab.at.base().join(&one.name))
                    .collect();
                self.known.retain(|ask, _| !changed.contains(ask.path()));
            }
            _ => {}
        }
        tab.hear(news, self.hidden);
    }

    /// Reads the open folder again, but never starts a search anew.
    fn again(&mut self) {
        self.room = places::room(&places::home());
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        tab.each(&mut |tab| {
            if tab.seeking().is_none() {
                tab.read(reader, hidden);
            }
        });
    }

    /// Reads the home page again, whose files and rooms nothing tells of.
    fn again_page(&mut self) {
        if self.on_page() {
            self.known.retain(|ask, _| matches!(ask, Ask::Small(..)));
            self.front = Front::read();
            self.again();
        }
    }

    fn open_tab(&mut self, at: Where) {
        let mut tab = Tab::new(at);
        tab.read(&mut self.reader, self.hidden);
        let place = (self.active + 1).min(self.tabs.len());
        self.tabs.insert(place, tab);
        self.active = place;
    }

    fn close_tab(&mut self, at: usize) {
        if at < self.tabs.len() {
            self.tabs.remove(at).each(&mut Tab::stop);
            if self.active > at || self.active >= self.tabs.len() {
                self.active = self.active.saturating_sub(1);
            }
        }
    }

    fn show_tab(&mut self, at: usize) {
        self.active = at.min(self.tabs.len().saturating_sub(1));
        self.typed = None;
        self.again();
    }

    fn sort(&mut self, by: By) {
        self.show_as(|shown| {
            // Sizes and dates begin with the biggest and the newest.
            shown.down = match shown.sort == by {
                true => !shown.down,
                false => matches!(by, By::Size | By::Changed),
            };
            shown.sort = by;
        });
    }

    fn shown_as(&self) -> Shown {
        self.tab().map_or(Shown::default(), |tab| tab.shown_as)
    }

    /// Shows the open folder another way, now and the next time.
    fn show_as(&mut self, change: impl Fn(&mut Shown)) {
        if self.on_page() {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let (mut shown, at) = (tab.shown_as, tab.at.base());
        change(&mut shown);
        if shown != tab.shown_as {
            let seeking = tab.seeking().is_some();
            match tab.find.as_mut().filter(|_| seeking) {
                Some(find) => find.shown = Some(shown),
                None => {
                    let was = tab.columns;
                    tab.columns = shown.view == View::Columns;
                    if was && tab.columns {
                        // Only passed through, so its own view stays.
                        shown.view = self.reader.views.of(&at).view;
                    } else if was {
                        tab.sides.clear();
                    }
                    self.reader.views.set(&at, shown);
                }
            }
            self.view_again();
        }
    }

    /// Every tab as its folder is to be shown now.
    fn view_again(&mut self) {
        for tab in &mut self.tabs {
            tab.each(&mut |tab| {
                let shown = tab.view(&self.reader.views);
                let was = std::mem::replace(&mut tab.shown_as, shown);
                if (was.sort, was.down) != (shown.sort, shown.down) {
                    tab.arrange(self.hidden);
                }
            });
        }
    }

    fn go(&mut self, go: Go) {
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        match go {
            Go::Here(to) => {
                tab.go(to);
                tab.read(reader, hidden);
            }
            Go::Beside(to) => self.open_tab(to),
            Go::Type => {
                self.typed = Some(tab.at.base().to_string_lossy().into_owned());
                self.typed_new = true;
            }
            Go::Typed(words) => {
                if let Some(address) = Address::read(&words) {
                    return self.join(address);
                }
                let to = match words.strip_prefix('~') {
                    Some(rest) => places::home().join(rest.trim_start_matches('/')),
                    None => tab.at.base().join(&words),
                };
                if !words.is_empty() {
                    tab.go(Where::Folder(to));
                    tab.read(reader, hidden);
                }
            }
            // An archive is unpacked only where a person sees what comes of it.
            Go::File(path) if path.file_name().is_none_or(|name| !pack::unpacks(name)) => {
                run_app(Command::new("gio").arg("open").arg(path));
            }
            Go::File(path) | Go::There(path) => {
                let (Some(over), Some(name)) = (path.parent(), path.file_name()) else {
                    return;
                };
                tab.go(Where::Folder(over.to_owned()));
                tab.choose(vec![name.to_owned()]);
                tab.read(reader, hidden);
            }
            Go::Open(at) => {
                tab.press(at, false, false);
                self.open(false);
            }
            Go::OpenBeside(at) => {
                tab.press(at, false, false);
                self.open(true);
            }
        }
    }

    /// Opens what is chosen: one folder here, more in tabs, files in their
    /// apps.
    fn open(&mut self, beside: bool) {
        // An archive opens as what is in it.
        if self.can(&Do::Unpack) {
            return self.change(&Do::Unpack);
        }
        let Some(tab) = self.tab() else { return };
        let all: Vec<(PathBuf, bool)> = tab
            .chosen
            .iter()
            .map(|one| (tab.path(*one), tab.all[*one as usize].is_folder()))
            .collect();
        let one = all.len() == 1;
        for (path, folder) in all.into_iter().take(12) {
            match folder {
                true if one && !beside => self.go(Go::Here(Where::Folder(path))),
                true => self.open_tab(Where::Folder(path)),
                false => run_app(Command::new("gio").arg("open").arg(path)),
            }
        }
    }

    fn act(&mut self, ui: &mut Ui<'_>, what: Do) {
        let here = self.tab().map(|tab| tab.at.clone());
        let folder = here
            .as_ref()
            .map(Where::base)
            .filter(|at| at.is_absolute())
            .unwrap_or_else(places::home);
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        match what {
            Do::NewTab => self.open_tab(here.unwrap_or(Where::Recent)),
            Do::NewWindow => {
                if let Ok(me) = std::env::current_exe() {
                    let folder = (here != Some(Where::Home)).then_some(folder);
                    run_app(Command::new(me).args(folder));
                }
            }
            Do::CloseTab => self.close_tab(self.active),
            Do::Beside(next) => {
                let many = self.tabs.len();
                let by = if next { 1 } else { many - 1 };
                self.show_tab((self.active + by) % many);
            }
            Do::Back | Do::Forward => {
                if tab.step(what == Do::Forward) {
                    tab.read(reader, hidden);
                }
            }
            Do::Up => {
                if tab.up() {
                    tab.read(reader, hidden);
                }
            }
            Do::Path => self.go(Go::Type),
            Do::Find => {
                if tab.find.is_some() {
                    tab.stop();
                    tab.read(reader, hidden);
                } else {
                    let mut find = Find::default();
                    find.fresh = true;
                    tab.find = Some(find);
                }
            }
            Do::SideList => self.side_open = !self.side_open,
            Do::Preview => self.preview = !self.preview,
            Do::Front(part) => {
                if let Err(why) = self.front.turn(part) {
                    eprintln!("edel-files: {why}");
                }
            }
            Do::Hidden => {
                self.hidden = !hidden;
                for tab in &mut self.tabs {
                    tab.each(&mut |tab| tab.arrange(self.hidden));
                }
            }
            Do::Grid => self.show_as(|shown| shown.view = View::Grid),
            Do::List => self.show_as(|shown| shown.view = View::List),
            Do::Compact => self.show_as(|shown| shown.view = View::Compact),
            Do::Columns => self.show_as(|shown| shown.view = View::Columns),
            Do::Sort(by) => self.sort(by),
            Do::Zoom(by) => self.show_as(|shown| shown.zoom(by)),
            Do::Weigh => self.show_as(|shown| shown.weigh = !shown.weigh),
            Do::ViewForAll => {
                let shown = tab.shown_as;
                reader.views.set_all(shown);
                self.view_again();
            }
            Do::UsualView => {
                reader.views.reset(&tab.at.base());
                tab.columns = false;
                tab.sides.clear();
                self.view_again();
            }
            Do::Twice => {
                let mut find = Find::default();
                find.want.twice = true;
                tab.stop();
                tab.find = Some(find);
                tab.read(reader, hidden);
            }
            Do::SelectAll => tab.chosen = tab.shown.iter().copied().collect(),
            Do::Open => self.open(false),
            Do::OpenInTab => self.open(true),
            Do::CopyPath => {
                let all: Vec<String> = tab
                    .chosen
                    .iter()
                    .map(|one| tab.path(*one).display().to_string())
                    .collect();
                ui.copy_text(all.join("\n"));
            }
            Do::Terminal => run_app(
                Command::new("edel-terminal")
                    .arg("--working-directory")
                    .arg(folder),
            ),
            Do::Act(at) => self.start_offered(at),
            Do::Connect => self.new_server(),
            Do::Cloud => self.sky(ui, Sky::New),
            Do::Halves => match tab.beside.take() {
                Some(mut other) => {
                    other.stop();
                    tab.right = false;
                }
                None => {
                    // The new half has the keyboard, as it is to go elsewhere.
                    let mut other = Tab::new(tab.at.clone());
                    other.read(reader, hidden);
                    tab.beside = Some(Box::new(other));
                    tab.turn(true);
                }
            },
            Do::OtherHalf => tab.turn(!tab.right),
            Do::Pin => self.pin(),
            Do::Tag(tag) => self.tag(tag),
            Do::Desktop => {
                if let Some(job) = self.to_desktop() {
                    self.start(job);
                }
            }
            Do::ShowThere => {
                let chosen = tab.chosen.iter().next().map(|one| tab.path(*one));
                let Some(path) = chosen else { return };
                let (Some(over), Some(name)) = (path.parent(), path.file_name()) else {
                    return;
                };
                tab.stop();
                tab.go(Where::Folder(over.to_owned()));
                tab.choose(vec![name.to_owned()]);
                tab.read(reader, hidden);
            }
            Do::Again => {
                self.known.clear();
                self.again();
            }
            what => self.change(&what),
        }
    }

    /// The one folder chosen, and whether it is pinned.
    fn to_pin(&self) -> Option<(PathBuf, bool)> {
        let tab = self.tab()?;
        let one = tab.chosen.first().filter(|_| tab.chosen.len() == 1)?;
        let folder = tab.all.get(*one as usize)?.is_folder();
        let path = tab.path(*one);
        let pinned = self.side.pins(&path);
        (folder && !crate::trash::holds(&path)).then_some((path, pinned))
    }

    /// The files the menu is on, for what other apps offer.
    fn acted_on(&self) -> Option<(PathBuf, Vec<PathBuf>)> {
        let tab = self.tab()?;
        let files = match self.menu_on_file {
            true => self.chosen(),
            false => Vec::new(),
        };
        Some((tab.at.base(), files))
    }

    fn offered(&self) -> Vec<Action> {
        let on = self.acted_on().filter(|_| !self.in_trash());
        on.map_or(Vec::new(), |(over, files)| {
            actions::fitting(&On {
                over: &over,
                files: &files,
            })
        })
    }

    fn start_offered(&mut self, at: usize) {
        if let (Some(action), Some((over, files))) = (self.offers.get(at), self.acted_on()) {
            let on = On {
                over: &over,
                files: &files,
            };
            run_app(&mut action.command(&on));
        }
    }

    /// What adds the one chosen to the desktop, or takes its link away again.
    /// Nothing for what is there itself, in the Trash or on a server.
    fn to_desktop(&self) -> Option<Job> {
        let tab = self.tab()?;
        let one = tab.chosen.first().filter(|_| tab.chosen.len() == 1)?;
        let (path, desktop) = (tab.path(*one), places::desktop()?);
        let away = crate::trash::holds(&path) || crate::servers::holds(&path);
        if away || path == desktop || path.parent() == Some(&desktop) {
            return None;
        }
        Some(match places::link_to(&path, &desktop) {
            Some(link) => Job::Unlink { at: link, to: path },
            None => Job::Link {
                over: desktop,
                to: path,
            },
        })
    }

    /// The tags all that is chosen has.
    fn tags(&self) -> Tags {
        let Some(tab) = self.tab() else {
            return Tags::default();
        };
        let all = tab.chosen.iter().filter_map(|at| tab.all.get(*at as usize));
        let all = all.map(|one| one.facts.map_or(Tags::default(), |facts| facts.tags));
        all.reduce(Tags::both).unwrap_or_default()
    }

    fn tag(&mut self, tag: Tag) {
        if !self.can(&Do::Tag(tag)) {
            return;
        }
        let on = !self.tags().has(tag);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut trouble = Vec::new();
        for at in tab.chosen.clone() {
            let path = tab.path(at);
            match tags::put(&path, tag, on) {
                Ok(()) => {
                    if let Some(facts) = &mut tab.all[at as usize].facts {
                        facts.tags = Tags::of(&path);
                    }
                }
                Err(error) => trouble.push((path, error)),
            }
        }
        if on {
            self.kept.use_tags();
        }
        self.untagged(trouble);
    }

    /// The search under way as it is kept, once there is one.
    fn to_keep(&self) -> Option<Search> {
        let tab = self.tab()?;
        let want = tab.seeking()?.want.clone();
        let folder = match &tab.at {
            Where::Folder(path) if want.reach != Reach::Home => Some(path.clone()),
            _ => None,
        };
        let name = want.name();
        Some(Search { name, folder, want })
    }

    /// Whether the search under way is in the side list.
    fn is_kept(&self) -> Option<bool> {
        let search = self.to_keep()?;
        let found = self.kept.find(search.folder.as_ref(), &search.want);
        Some(found.is_some())
    }

    /// The search under way into the side list, or out of it.
    fn keep(&mut self) {
        let Some(search) = self.to_keep() else { return };
        match self.kept.find(search.folder.as_ref(), &search.want) {
            Some(at) => {
                let search = self.kept.searches()[at].clone();
                self.kept.remove(&search);
            }
            None => self.kept.add(search),
        }
    }

    /// Searches where and for what this one says.
    fn seek(&mut self, folder: Option<PathBuf>, mut want: Want) {
        let (reader, hidden) = (&mut self.reader, self.hidden);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if folder.is_none() {
            want.reach = Reach::Home;
        }
        tab.go(Where::Folder(folder.unwrap_or_else(places::home)));
        tab.stop();
        let mut find = Find::default();
        find.want = want;
        tab.find = Some(find);
        tab.read(reader, hidden);
    }

    fn pin(&mut self) {
        if let Some((path, pinned)) = self.to_pin() {
            self.side.pin(&path, !pinned);
        }
    }

    /// The arrows, a page, the ends, Space for the preview, and letters that
    /// jump to a name.
    fn walk(&mut self, ui: &mut Ui<'_>) {
        let columns = self.shown_as().view == View::Columns;
        for (key, right) in [(Key::Left, false), (Key::Right, true)] {
            if columns && ui.key_pressed(key) {
                self.walk_across(right);
                ui.request_repaint();
            }
        }
        let across = self.across as isize;
        let (view, beside) = (self.shown_as().view, across > 1);
        let grid = view == View::Grid;
        let range = ui.input().shift;
        let page = (ui.window_size().1 / 160.0) as isize * across * if grid { 1 } else { 4 };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let all = tab.shown.len() as isize;
        for (key, by) in [
            (Key::Left, if grid || beside { -1 } else { 0 }),
            (Key::Right, if grid || beside { 1 } else { 0 }),
            (Key::Up, -across),
            (Key::Down, across),
            (Key::PageUp, -page),
            (Key::PageDown, page),
            (Key::Home, -all),
            (Key::End, all),
        ] {
            if by != 0 && all > 0 && ui.key_pressed(key) {
                tab.walk(by, range);
                ui.request_repaint();
            }
        }
        if ui.key_pressed(Key::Escape) && !tab.chosen.is_empty() {
            tab.chosen.clear();
            ui.request_repaint();
        }
        let (typed, now) = (ui.input().text.clone(), ui.elapsed());
        if now > self.word.1 + WORD {
            self.word.0.clear();
        }
        if typed == " " && self.word.0.is_empty() {
            if ui.key_pressed(Key::Space) {
                self.preview = !self.preview;
                ui.request_repaint();
            }
        } else if !typed.is_empty() && !typed.chars().any(char::is_control) {
            self.word = (std::mem::take(&mut self.word.0) + &typed, now);
            tab.jump(&self.word.0);
            ui.request_repaint();
        }
    }
}

/// Starts a program and lets it go, waiting for it so it leaves no trace.
fn run_app(command: &mut Command) {
    let quiet = command.stdin(Stdio::null()).stdout(Stdio::null());
    match quiet.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(error) => eprintln!(
            "edel-files: {:?} could not start: {error}",
            command.get_program()
        ),
    }
}

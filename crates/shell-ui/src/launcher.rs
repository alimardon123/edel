//! The launcher, the app menu (M5.3b, M8.110): what it knows and does.
//! Super, tapped alone, or a panel's menu button opens it. With nothing
//! typed it shows the person's favourites and every app, and at the side a
//! page for each group that has one; what is typed goes to the search, whose
//! best match is lit, so Return starts it. The arrows, Page Up, Page Down,
//! Home and End choose, Tab goes to the next page, and a favourite dragged
//! is put where it is let go. A typed website (`host.tld` or an address)
//! puts "Install ... as an app" first, a web app (M6.4); typed words also
//! find the system's own actions, Lock, Suspend, Restart and Shut down, and
//! the pages and rows of Settings, and the switches of the control centre,
//! which it switches right there; and a sum typed (`sums.rs`) is answered,
//! ready to copy (M8.110b). Apps that are not installed come last
//! (`apps_to_get.rs`), and open in the store.
//!
//! [`Launcher::pick`] says what a part of it does and the shell does it, for
//! a click and for Return alike. It holds the app list only while open. How
//! it looks and where its parts lie is `launcher_look.rs`; its surface, the
//! keyboard and the pointer are `launcher_card.rs`. The apps it starts, and
//! those the rest of the shell starts through it, are its children until
//! they end.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use edel::app_folders::{self, Folder};
use edel::app_permissions::is_agent;
use edel::apps::{self, App, Group};
use edel::i18n::{tr, trf};
use edel::new_apps;
use edel::person_files::{self, File};
use edel::settings::Page as SettingsPage;
use edel::settings_rows::{self, Setting};
use edel::tokens::Tokens;
use smithay_client_toolkit::reexports::calloop::LoopHandle;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::seat::keyboard::Keysym;

use crate::apps_to_get::{self, ToGet};
use crate::calendar::weekday;
use crate::desktop_files::Kind;
use crate::launcher_look::{
    self as look, Drag, Entry, Form, Landing, Layout, OpenFolder, Page, Part, Picture, Section,
    Shape, View,
};
use crate::link::Link;
use crate::name_field::{NameField, Typed};
use crate::popup;
use crate::power;
use crate::quick::{Tile, TileView};
use crate::sums::{self, Sum};
use crate::tray_card::moved;
use crate::widgets::Task;

/// The id prefix of the system's own actions in the list (`edel-action:lock`),
/// which no desktop file has.
const ACTION: &str = "edel-action:";

/// One of the system's own actions the launcher finds by name (M5.3b): the
/// shell does it when the row is picked, and nothing is started from a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    /// Suspend, Restart or Shut down, as the power list does them.
    Power(power::Choice),
}

impl Action {
    /// The name the log line says: `lock`, or the choice's own name.
    pub fn name(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Power(choice) => choice.name(),
        }
    }

    /// The shell's icon for the row: the lock, or the choice's.
    fn glyph(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Power(choice) => choice.icon(),
        }
    }
}

/// The system's actions as entries of the list: Lock, then the power
/// choices, with the words the search finds them by, `;` apart.
fn system_actions() -> Vec<App> {
    let mut out = vec![apps::system_action(
        &format!("{ACTION}lock"),
        tr("Lock"),
        tr("lock screen"),
    )];
    for (choice, words) in [
        (power::Choice::Suspend, tr("sleep;standby")),
        (power::Choice::Restart, tr("reboot")),
        (power::Choice::ShutDown, tr("power off;turn off;shutdown")),
    ] {
        out.push(apps::system_action(
            &format!("{ACTION}{}", choice.name()),
            tr(choice.label()),
            words,
        ));
    }
    out
}

/// The action an entry of the list is, None for an app's file.
fn action_of(app: &App) -> Option<Action> {
    match app.id.strip_prefix(ACTION)? {
        "lock" => Some(Action::Lock),
        name => power::CHOICES
            .into_iter()
            .find(|choice| choice.name() == name)
            .map(Action::Power),
    }
}

/// From this many apps on the menu has its pages at the side and the
/// favourites over every app; with fewer it shows them all at once.
const MANY: usize = 12;

/// The most settings the search shows: more words find the one meant.
const MOST_SETTINGS: usize = 5;
/// The most files among the results.
const MOST_FILES: usize = 5;
/// The most recent files and new apps under the favourites, in a small menu
/// at its button and in the others, and on the page of their own.
const FEW_RECENT: usize = 4;
const MOST_RECENT: usize = 6;
const MOST_LATELY: usize = 40;

/// How far one notch of a wheel scrolls the apps, logical pixels.
const NOTCH: f32 = 60.0;

/// What a part of the menu does when it is clicked, or chosen with Return.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    /// A file, with the app the system has for it.
    Open(PathBuf),
    Start(App),
    /// Shows the app of this id, which is not installed, in the store.
    Get(String),
    /// Makes this address a web app (M6.4).
    Install(String),
    /// Puts this text, a sum's answer, on the clipboard.
    Copy(String),
    /// Opens Settings at the page or the row of this name.
    Setting(&'static str),
    /// Switches this on or off; the menu stays open.
    Switch(Tile, bool),
    Act(Action),
    Show(Page),
    /// Opens the folder at this entry (M8.110f).
    Folder(usize),
    /// Types a name for the open folder.
    Name,
    /// The person's own page in Settings.
    Person,
    Settings,
    /// The power list, as the control centre's button.
    Power,
}

/// An entry of the menu, as `sections` lists them: each stands for one tile
/// or row.
#[derive(Clone)]
enum What<'a> {
    App(&'a App),
    Install(String),
    Sum(&'a Sum),
    Found(&'a Found),
    File(&'a File),
    /// An app that is not installed (M8.110b).
    Get(&'a ToGet),
    /// An app installed lately, among the recent files.
    New(&'a App),
    /// The folder at this place of the favourites (M8.110f), with its name
    /// and those of its apps that are installed.
    Folder(usize, String, Vec<&'a App>),
}

/// Where `file` lies and which day it changed.
fn changed(file: &File, now: &jiff::Zoned) -> String {
    let there = jiff::Timestamp::try_from(file.changed).unwrap_or_default();
    let there = there.to_zoned(now.time_zone().clone());
    let days = there.date().until(now.date()).map_or(0, |d| d.get_days());
    let when = match days {
        0 => tr("today").to_string(),
        1 => tr("yesterday").to_string(),
        2..=6 => weekday(there.weekday().to_monday_one_offset()).to_string(),
        _ => there.strftime("%Y-%m-%d").to_string(),
    };
    trf(
        "{folder}, {when}",
        &[("folder", &file.place()), ("when", &when)],
    )
}

/// What the search finds of the system's settings.
#[derive(Debug, Clone, PartialEq)]
enum Found {
    Switch(TileView),
    Setting(Setting),
}

/// The folder that is open (M8.110f): its place among the favourites, the
/// line its name is typed in while it is, and how far it is scrolled.
#[derive(Debug, Clone)]
struct Opened {
    at: usize,
    field: Option<NameField>,
    scroll: f32,
}

/// What is being dragged: the app or folder as the favourites name it, and
/// how it shows.
#[derive(Debug, Clone)]
struct Held {
    text: String,
    folder: bool,
    look: Drag,
}

/// A press of the left button that has not been let go.
#[derive(Debug, Clone, Copy)]
struct Press {
    part: Part,
    from: (f32, f32),
}

/// What the launcher knows while open, and the apps it started, until
/// they end.
#[derive(Default)]
pub struct Launcher {
    form: Form,
    keys: String,
    apps: Vec<App>,
    query: String,
    /// What the query asks as a sum, and the settings it finds, each with how
    /// well: read once for each letter typed.
    sum: Option<Sum>,
    found: Vec<(u8, Found)>,
    /// The Settings pages this machine has; none without the Settings app.
    settings_pages: Vec<&'static SettingsPage>,
    switches: Vec<TileView>,
    /// The favourites as `panels.favourites` names them, and the ids of the
    /// apps with a window open.
    favourites: Vec<String>,
    windows: Vec<String>,
    /// The apps installed lately and not opened yet.
    new: Vec<String>,
    page: Option<Page>,
    /// How wide each page is as a chip.
    chips: Vec<(Page, f32)>,
    /// The person's files, once they are read, and those the query finds.
    files: Vec<File>,
    found_files: Vec<(u8, File)>,
    /// The apps to get that were found, for which words, and whether an
    /// answer is still to come.
    to_get: (String, Vec<ToGet>),
    asking: bool,
    /// Whether the files changed last are shown.
    recent: bool,
    /// What the keyboard is on, None for the search line, and whether the
    /// pointer put it there: it then goes when the pointer does.
    chosen: Option<Part>,
    by_pointer: bool,
    hover: Option<Part>,
    scroll: f32,
    size: (u32, u32),
    /// Whether the room it was fitted to is wide.
    roomy: bool,
    person: (String, f32),
    press: Option<Press>,
    drag: Option<Held>,
    folder: Option<Opened>,
    flat: bool,
    children: Vec<(Child, String)>,
    /// The link that tells the compositor an app is starting (M8.52c).
    pub link: Link,
    /// The apps started and not yet showing a window, by desktop file id,
    /// with when (M8.52c): their panel cells pulse.
    starting: Vec<(String, Instant)>,
    /// Where the pulse's timer runs, and whether it does.
    handle: Option<LoopHandle<'static, crate::Shell>>,
    pulsing: bool,
    /// The AI agents among the children, by process id and app id
    /// (M8.89), and those that ended since [`Launcher::take_ended_agents`].
    agents: Vec<(u32, String)>,
    ended_agents: Vec<String>,
    /// Whether a default app still to come was started and not yet answered
    /// ([`Launcher::take_to_come`]).
    to_come: bool,
}

/// What the shell tells the menu as it opens: its shape, the keys that open
/// the search bar (for the bar to show), the favourites, the open
/// windows, the pages of the Settings app where the machine has it, the switches the search offers, and the person's name
/// with its width as the foot draws it.
pub struct Opening {
    pub form: Form,
    pub keys: String,
    pub favourites: Vec<String>,
    pub windows: Vec<String>,
    pub settings_pages: Vec<&'static SettingsPage>,
    pub switches: Vec<TileView>,
    /// How wide each page is as a chip (`look::chips`).
    pub chips: Vec<(Page, f32)>,
    /// Whether the files changed last are shown (`layout.recent_files`).
    pub recent: bool,
    pub person: (String, f32),
    /// Whether cards cast no shadow, as on the Lite tier.
    pub flat: bool,
}

/// What letting the left button go did.
#[derive(Debug, Clone, PartialEq)]
pub enum Released {
    /// A click on this part.
    On(Part),
    /// An app or a folder was dropped among the favourites, or a folder
    /// named: they are now these.
    List(Vec<String>),
    Nothing,
}

/// How long an app's cell pulses when it shows no window.
pub const STARTING: Duration = Duration::from_secs(20);
/// How often the pulse steps.
const PULSE_STEP: Duration = Duration::from_millis(125);

impl Launcher {
    /// A launcher that tells the compositor through `link` when it starts an
    /// app (M8.52c).
    pub fn new(link: Link, handle: LoopHandle<'static, crate::Shell>) -> Launcher {
        Launcher {
            link,
            handle: Some(handle),
            ..Launcher::default()
        }
    }

    /// The apps still starting, by desktop file id: those whose window has
    /// not shown among `windows` and whose [`STARTING`] has not passed.
    pub fn starting(&mut self, windows: &[Task]) -> Vec<String> {
        self.starting.retain(|(id, since)| {
            since.elapsed() < STARTING && !windows.iter().any(|t| apps::belongs(&t.app_id, id))
        });
        self.starting.iter().map(|(id, _)| id.clone()).collect()
    }

    /// Steps the pulse every [`PULSE_STEP`] while an app is starting, by
    /// `Shell::pulse`, from the first start until none is.
    fn pulse(&mut self) {
        if self.pulsing {
            return;
        }
        let Some(handle) = &self.handle else {
            return;
        };
        self.pulsing = true;
        let _ = handle.insert_source(Timer::immediate(), |_, _, shell: &mut crate::Shell| {
            if shell.pulse() {
                TimeoutAction::ToDuration(PULSE_STEP)
            } else {
                shell.launcher.pulsing = false;
                TimeoutAction::Drop
            }
        });
    }

    /// Reads the apps afresh, so one just installed is there, and the
    /// system's actions beside them. The caller gives it its size next.
    pub fn open(&mut self, opening: Opening) {
        self.forget();
        self.apps = apps::read_all(&apps::dirs());
        self.apps.extend(system_actions());
        self.new = new_apps::read();
        self.form = opening.form;
        self.keys = opening.keys;
        self.favourites = opening.favourites;
        self.windows = opening.windows;
        self.settings_pages = opening.settings_pages;
        self.switches = opening.switches;
        self.chips = opening.chips;
        self.recent = opening.recent;
        self.person = opening.person;
        // A card of its own has the surface's shadow.
        self.flat = opening.flat || self.form == Form::Folder;
        self.folder = (self.form == Form::Folder).then_some(Opened {
            at: 0,
            field: None,
            scroll: 0.0,
        });
        self.reap();
    }

    /// Forgets the apps, to keep nothing while closed.
    pub fn close(&mut self) {
        self.forget();
        self.reap();
    }

    fn forget(&mut self) {
        self.apps = Vec::new();
        self.new = Vec::new();
        self.keys = String::new();
        self.query = String::new();
        self.sum = None;
        self.found = Vec::new();
        self.settings_pages = Vec::new();
        self.switches = Vec::new();
        self.chips = Vec::new();
        self.files = Vec::new();
        self.found_files = Vec::new();
        self.to_get = Default::default();
        self.favourites = Vec::new();
        self.windows = Vec::new();
        self.page = None;
        self.chosen = None;
        self.by_pointer = false;
        self.hover = None;
        self.scroll = 0.0;
        self.press = None;
        self.drag = None;
        self.folder = None;
    }

    /// How many apps it offers: the system's actions are not counted.
    pub fn count(&self) -> usize {
        self.listed().count()
    }

    /// Every app, by name, without the system's actions.
    fn listed(&self) -> impl Iterator<Item = &App> {
        self.apps.iter().filter(|app| action_of(app).is_none())
    }

    /// Gives the card its size, and the size it opens with when the person
    /// has not chosen one: smaller, and only as tall as its apps, on a
    /// machine with few. Never past `room`, nor under the least there is.
    /// The search bar is as tall as what it found.
    pub fn fit(&mut self, chosen: Option<(u32, u32)>, room: (u32, u32), tokens: &Tokens) {
        if self.form == Form::Bar {
            self.size = look::bar_size(&self.view(), room, tokens);
            return self.keep_scroll(tokens);
        }
        if self.form == Form::Folder {
            if let Some(folder) = self.open_folder() {
                self.size = look::folder_size(&folder, room, tokens);
            }
            return;
        }
        self.roomy = room.0 >= look::ROOMY;
        // The pages at the side are never cut off: as low as they allow.
        let pages = self.every_page().len();
        let least = (look::least(self.form, 0).0, look::least(self.form, pages).1);
        let within = |(w, h): (u32, u32)| {
            (
                w.max(least.0).min(room.0.max(1)),
                h.max(least.1).min(room.1.max(1)),
            )
        };
        self.size = within(chosen.unwrap_or(self.form.size(room)));
        if chosen.is_none() && self.count() < MANY && self.form != Form::Large {
            self.size = within((look::FEW_WIDTH, look::SIZE.1));
            let whole = look::whole_height(&self.view(), tokens);
            self.size = within((self.size.0, whole.min(look::SIZE.1)));
        }
        self.keep_scroll(tokens);
    }

    pub fn form(&self) -> Form {
        self.form
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// How large its tiles are.
    pub fn grid(&self, tokens: &Tokens) -> look::Grid {
        look::Grid::of(self.form, self.roomy, tokens)
    }

    /// The pages the apps make: the favourites, every app, and each group
    /// that has one; none with too few apps to need them, nor in the search
    /// bar.
    fn every_page(&self) -> Vec<Page> {
        if matches!(self.form, Form::Bar | Form::Folder) || self.count() < MANY {
            return Vec::new();
        }
        let mut pages = vec![Page::Favourites, Page::All];
        pages.extend(self.recent.then_some(Page::Recent));
        pages.extend(
            Group::ALL
                .into_iter()
                .filter(|g| self.listed().any(|app| apps::group(app) == *g))
                .map(Page::Group),
        );
        pages
    }

    /// The pages at the side: none in a menu too small for them, nor while
    /// something is typed.
    fn pages(&self) -> Vec<Page> {
        let pages = self.every_page();
        let least = look::least(self.form, pages.len());
        if self.searching() || self.size.0 < least.0 || self.size.1 < least.1 {
            return Vec::new();
        }
        pages
    }

    /// How wide each of the pages shown is as a chip.
    fn widths(&self) -> Vec<f32> {
        let wide = |page: Page| self.chips.iter().find(|(p, _)| *p == page);
        let pages = self.pages().into_iter();
        pages.map(|p| wide(p).map_or(100.0, |(_, w)| *w)).collect()
    }

    /// The page shown: the favourites first, and again where no page can be
    /// chosen.
    fn page(&self) -> Page {
        self.page
            .filter(|page| self.pages().contains(page))
            .unwrap_or(Page::Favourites)
    }

    fn searching(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// The address the first result installs: what was typed, when it is a
    /// website (M6.4), as the scheme it opens with.
    fn web(&self) -> Option<String> {
        let typed = self.query.trim();
        edel::web_apps::is_url(typed).then(|| edel::web_apps::normalise(typed))
    }

    /// The favourites that are installed, each with its place in the list; a
    /// folder shows while one of its apps is.
    fn favourites(&self) -> Vec<(usize, What<'_>)> {
        let shown = |(k, text): (usize, &String)| match Folder::parse(text) {
            Some(folder) => {
                let apps = self.installed(&folder);
                let apps: Vec<_> = apps.into_iter().map(|(_, app)| app).collect();
                let name = if folder.name.is_empty() {
                    tr("Folder").to_string()
                } else {
                    folder.name
                };
                (!apps.is_empty()).then_some((k, What::Folder(k, name, apps)))
            }
            None => apps::pinned(&self.apps, text).map(|app| (k, What::App(app))),
        };
        let texts = self.favourites.iter().enumerate();
        texts.filter_map(shown).collect()
    }

    /// The apps of `folder` that are installed, each with its place in it.
    fn installed(&self, folder: &Folder) -> Vec<(usize, &App)> {
        let names = folder.apps.iter().enumerate();
        names
            .filter_map(|(k, name)| apps::pinned(&self.apps, name).map(|app| (k, app)))
            .collect()
    }

    /// The open folder with its installed apps, each with its place in it.
    fn inside(&self) -> Option<(Folder, Vec<(usize, &App)>)> {
        let folder = Folder::parse(self.favourites.get(self.folder.as_ref()?.at)?)?;
        let apps = self.installed(&folder);
        Some((folder, apps))
    }

    /// The favourites' own name for `app`, else its id.
    fn text_of(&self, app: &App) -> String {
        let names = app_folders::apps(&self.favourites);
        let is = |name: &String| apps::pinned(&self.apps, name).is_some_and(|a| a.id == app.id);
        names.into_iter().find(is).unwrap_or(app.id.clone())
    }

    /// Whether the first section is the favourites, which can be dragged.
    fn shows_favourites(&self) -> bool {
        !self.searching()
            && self.page() == Page::Favourites
            && self.count() >= MANY
            && !self.favourites().is_empty()
    }

    /// What the menu shows now, section by section.
    fn sections(&self) -> Vec<(Option<&'static str>, Shape, Vec<What<'_>>)> {
        if self.searching() {
            return self.results();
        }
        if matches!(self.form, Form::Bar | Form::Folder) {
            return Vec::new();
        }
        let all = || self.listed().map(What::App).collect();
        if self.count() < MANY {
            return vec![(None, Shape::Tiles, all())];
        }
        let page = self.page();
        match page {
            Page::Favourites => {
                let favourites = self.favourites().into_iter().map(|(_, what)| what);
                let mut out = vec![(Some(page.title()), Shape::Tiles, favourites.collect())];
                // The large one has the room for every app at once; the
                // others stay calm, every app one page away.
                let most = match self.form {
                    Form::Large => 0,
                    Form::Classic if !self.roomy => FEW_RECENT,
                    _ => MOST_RECENT,
                };
                let recent = self.lately(most);
                out.push(if recent.is_empty() {
                    (Some(Page::All.title()), Shape::Tiles, all())
                } else {
                    (Some(Page::Recent.title()), Shape::Pairs, recent)
                });
                out
            }
            Page::All => vec![(Some(page.title()), Shape::Tiles, all())],
            Page::Recent => vec![(Some(page.title()), Shape::Pairs, self.lately(MOST_LATELY))],
            Page::Group(group) => {
                let mine = self.listed().filter(|app| apps::group(app) == group);
                let mine = mine.map(What::App).collect();
                vec![(Some(page.title()), Shape::Tiles, mine)]
            }
        }
    }

    /// The apps installed lately and the files changed last, `most` in all;
    /// the apps first, as there are few, and never more than half.
    fn lately(&self, most: usize) -> Vec<What<'_>> {
        if !self.recent || most == 0 {
            return Vec::new();
        }
        let new = self.listed().filter(|app| self.is_new(app));
        let mut out: Vec<What> = new.map(What::New).take(most / 2).collect();
        let files = person_files::recent(&self.files, most - out.len());
        out.extend(files.into_iter().map(What::File));
        out
    }

    fn is_new(&self, app: &App) -> bool {
        self.new.iter().any(|id| new_apps::is_of(id, &app.id))
    }

    /// The person's files were read, maybe while something is typed.
    pub fn set_files(&mut self, files: Vec<File>) {
        self.files = files;
        self.found_files = self.find_files();
        if self.chosen.is_none() {
            self.rest();
        }
    }

    /// The files whose names the query finds, the best first.
    fn find_files(&self) -> Vec<(u8, File)> {
        // One letter finds nearly every file, so none.
        if self.query.trim().chars().count() < 2 {
            return Vec::new();
        }
        let found = person_files::search(&self.files, &self.query, MOST_FILES);
        found.into_iter().map(|(r, f)| (r, f.clone())).collect()
    }

    /// The words to look for apps to get for, where they have no answer yet
    /// and none is being waited for.
    pub fn asks(&self) -> Option<String> {
        let words = self.query.trim();
        let new = !self.asking && self.sum.is_none() && self.to_get.0 != words;
        let asks = new && apps_to_get::worth(words) && apps_to_get::store(&self.apps).is_some();
        asks.then(|| words.to_string())
    }

    /// The apps to get for `words` are being looked for.
    pub fn asked(&mut self) {
        self.asking = true;
    }

    /// The apps to get for `words` are these; the menu may have closed or
    /// something else been typed since.
    pub fn answered(&mut self, words: String, found: Vec<ToGet>) {
        self.asking = false;
        if self.apps.is_empty() {
            return;
        }
        self.to_get = (words, found);
        if self.chosen.is_none() {
            self.rest();
        }
    }

    /// The apps to get for what is typed: those the last answer has while
    /// more of the same word is typed, so they do not come and go.
    fn gettable(&self) -> Vec<&ToGet> {
        let (words, found) = &self.to_get;
        let query = self.query.trim();
        if words.is_empty() || !query.starts_with(words.as_str()) || self.sum.is_some() {
            return Vec::new();
        }
        let typed = query.to_lowercase();
        let here = |app: &ToGet| self.apps.iter().any(|here| here.id == app.id);
        let named = |app: &ToGet| app.name.to_lowercase().contains(&typed);
        let fits = |app: &&ToGet| !here(app) && (query == words || named(app));
        found.iter().filter(fits).collect()
    }

    /// What the typed words find: a sum's answer or the best match first,
    /// then the apps and the settings.
    fn results(&self) -> Vec<(Option<&'static str>, Shape, Vec<What<'_>>)> {
        let mut found: Vec<What> = Vec::new();
        found.extend(self.web().map(What::Install));
        let query = self.query.trim().to_lowercase();
        let listed = apps::search(&self.apps, &self.query);
        // A setting comes before the apps only when no app is meant: typed
        // "terminal" is for the terminal, not for the setting that picks it.
        let app = listed.first().and_then(|app| apps::rank_of(app, &query));
        let setting = self.found.first().map(|(rank, _)| *rank);
        let settings_first = found.is_empty()
            && app.is_none_or(|rank| rank > 3)
            && setting.is_some_and(|rank| app.is_none_or(|app| rank < app));
        found.extend(listed.into_iter().map(What::App));
        let settings = self.found.iter().take(MOST_SETTINGS);
        let mut settings: Vec<What> = settings.map(|(_, s)| What::Found(s)).collect();
        let file = self.found_files.first().map(|(rank, _)| *rank);
        let mut files: Vec<What> = (self.found_files.iter())
            .map(|(_, file)| What::File(file))
            .collect();
        let mut get: Vec<What> = self.gettable().into_iter().map(What::Get).collect();
        // A file comes first only when it is meant and nothing else is.
        let meant = |rank: Option<u8>| rank.is_some_and(|rank| rank <= 3);
        let files_first = found.is_empty() && settings.is_empty()
            || meant(file) && !meant(app) && !meant(setting) && self.web().is_none();
        let (best, shape) = if let Some(sum) = &self.sum {
            (vec![What::Sum(sum)], Shape::Sum)
        } else {
            // An app to get comes first only where nothing else is found: it
            // comes a moment later, and Return must not change under a finger.
            let from = if files_first && files.is_empty() {
                &mut get
            } else if files_first {
                &mut files
            } else if settings_first {
                &mut settings
            } else {
                &mut found
            };
            let best = from.drain(..from.len().min(1)).collect();
            (best, Shape::Best)
        };
        vec![
            (None, shape, best),
            (Some(tr("Apps")), Shape::Rows, found),
            (Some(tr("Settings")), Shape::Rows, settings),
            (Some(tr("Files")), Shape::Rows, files),
            (Some(tr("Apps you can get")), Shape::Rows, get),
        ]
    }

    /// What entry `n` stands for, counted through every section.
    fn what(&self, n: usize) -> Option<What<'_>> {
        self.sections()
            .into_iter()
            .flat_map(|(_, _, entries)| entries)
            .nth(n)
    }

    /// How `what` is shown; `alone` with no heading over it to say what
    /// kind of thing it is.
    fn entry(&self, what: What<'_>, alone: bool) -> Entry {
        match what {
            What::Sum(sum) => Entry {
                name: sum.answer.clone(),
                about: sum.asked.clone(),
                picture: Picture::Shell("copy"),
                open: false,
                new: false,
            },
            What::Found(Found::Switch(switch)) => Entry {
                name: switch.tile.title().to_string(),
                about: if alone {
                    tr("Changes here, without opening Settings").to_string()
                } else {
                    switch.state.clone()
                },
                picture: Picture::Switch(switch.tile.icon(), switch.on),
                open: false,
                new: false,
            },
            What::Found(Found::Setting(setting)) => {
                let page = tr(setting.page.title);
                Entry {
                    name: setting.title().to_string(),
                    about: match (setting.key, alone) {
                        (Some(_), false) => page.to_string(),
                        (Some(_), true) => trf("{page} in Settings", &[("page", page)]),
                        (None, false) => settings_rows::capital(tr(setting.page.about)),
                        (None, true) => tr("Settings").to_string(),
                    },
                    picture: Picture::Setting(setting.page.icon.unwrap_or("gear")),
                    open: false,
                    new: false,
                }
            }
            What::Install(_) => Entry {
                name: trf("Install {url} as an app", &[("url", self.query.trim())]),
                about: tr("Web app").to_string(),
                picture: Picture::Shell("globe"),
                open: false,
                new: false,
            },
            What::File(file) => Entry {
                name: file.name(),
                about: changed(file, &edel::timezones::now()),
                picture: Picture::File(Kind::of(file.name().as_ref(), file.folder).icon()),
                open: false,
                new: false,
            },
            What::Get(app) => Entry {
                name: app.name.clone(),
                about: app.about.clone(),
                picture: Picture::ToGet(app.icon.clone().unwrap_or_default()),
                open: false,
                new: false,
            },
            What::Folder(_, name, apps) => {
                let within: Vec<Entry> = (apps.iter())
                    .map(|app| self.entry(What::App(app), alone))
                    .collect();
                let icon = |app: &Entry| match &app.picture {
                    Picture::App(name) => Some(name.clone()),
                    _ => None,
                };
                Entry {
                    name,
                    about: tr("Folder").to_string(),
                    picture: Picture::Folder(within.iter().take(4).filter_map(icon).collect()),
                    open: within.iter().any(|app| app.open),
                    new: within.iter().any(|app| app.new),
                }
            }
            What::New(app) => Entry {
                about: tr("Installed lately").to_string(),
                ..self.entry(What::App(app), alone)
            },
            What::App(app) => match action_of(app) {
                Some(action) => Entry {
                    name: app.name.clone(),
                    about: Group::System.title().to_string(),
                    picture: Picture::Shell(action.glyph()),
                    open: false,
                    new: false,
                },
                None => Entry {
                    name: app.name.clone(),
                    about: apps::group(app).title().to_string(),
                    picture: Picture::App(app.icon.clone().unwrap_or_else(|| app.id.clone())),
                    open: self.windows.iter().any(|w| apps::belongs(w, &app.id)),
                    new: self.is_new(app),
                },
            },
        }
    }

    /// What is shown now.
    pub fn view(&self) -> View {
        let sections = self
            .sections()
            .into_iter()
            .map(|(title, shape, entries)| Section {
                title,
                shape,
                entries: entries
                    .into_iter()
                    .map(|what| self.entry(what, title.is_none()))
                    .collect(),
            })
            .collect();
        View {
            form: self.form,
            keys: self.keys.clone(),
            size: self.size,
            roomy: self.roomy,
            query: self.query.clone(),
            page_widths: self.widths(),
            pages: self.pages(),
            page: self.page(),
            sections,
            focus: self.chosen.unwrap_or(Part::Search),
            hover: self.hover,
            scroll: self.scroll,
            person: self.person.clone(),
            settings: !self.settings_pages.is_empty(),
            drag: self.drag.as_ref().map(|held| held.look.clone()),
            folder: self.open_folder(),
            flat: self.flat,
        }
    }

    /// The open folder as it is shown.
    fn open_folder(&self) -> Option<OpenFolder> {
        let opened = self.folder.as_ref()?;
        let shown = self.favourites();
        let entry = shown.iter().position(|(k, _)| *k == opened.at)?;
        let What::Folder(_, name, apps) = &shown[entry].1 else {
            return None;
        };
        let apps = apps.iter().map(|app| self.entry(What::App(app), false));
        Some(OpenFolder {
            entry,
            name: name.clone(),
            field: opened.field.clone(),
            apps: apps.collect(),
            scroll: opened.scroll,
        })
    }

    fn layout(&self, tokens: &Tokens) -> Layout {
        look::layout(&self.view(), tokens)
    }

    /// The best match is chosen while something is typed, and nothing is
    /// while nothing is: Return never starts an app nobody asked for.
    fn rest(&mut self) {
        let found = self.searching() && self.what(0).is_some();
        self.chosen = found.then_some(Part::Entry(0));
        self.by_pointer = false;
    }

    /// The search changed: it starts again from the best match.
    fn searched(&mut self) {
        self.scroll = 0.0;
        self.hover = None;
        self.press = None;
        self.drag = None;
        self.folder = None;
        self.sum = sums::sum(&self.query);
        self.found = self.find();
        self.found_files = self.find_files();
        self.rest();
    }

    /// The switches and the settings the query finds, the best first.
    fn find(&self) -> Vec<(u8, Found)> {
        let query = self.query.trim().to_lowercase();
        // One letter finds nearly every setting, so none.
        if query.chars().count() < 2 {
            return Vec::new();
        }
        let switches = self.switches.iter().filter_map(|switch| {
            let words = switch.tile.words().split(';');
            let rank = apps::rank(&switch.tile.title().to_lowercase(), words, &query)?;
            Some((rank, Found::Switch(switch.clone())))
        });
        let settings = settings_rows::search(&self.settings_pages, &query);
        let settings = settings
            .into_iter()
            .map(|(rank, s)| (rank, Found::Setting(s)));
        let mut found: Vec<(u8, Found)> = switches.chain(settings).collect();
        // The shortcuts come last: there are many, named after what they do.
        found.sort_by_key(|(rank, found)| match found {
            Found::Switch(_) => (*rank, 0),
            Found::Setting(s) if s.page.section == "shortcuts" => (*rank, 2),
            Found::Setting(_) => (*rank, 1),
        });
        found
    }

    /// The switches as they stand after one was switched.
    pub fn set_switches(&mut self, switches: Vec<TileView>) {
        self.switches = switches;
        self.found = self.find();
    }

    /// What is typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn typed(&mut self, text: &str) {
        // A folder on the panel has nothing to search.
        if self.form == Form::Folder {
            return;
        }
        self.query.push_str(text);
        self.searched();
    }

    pub fn erase(&mut self) {
        if self.form == Form::Folder {
            return;
        }
        self.query.pop();
        self.searched();
    }

    /// Ctrl+Backspace: removes the trailing spaces, then the word before
    /// them, as a text field does.
    pub fn erase_word(&mut self) {
        if self.form == Form::Folder {
            return;
        }
        let kept = self.query.trim_end().len();
        self.query.truncate(kept);
        let kept = self
            .query
            .trim_end_matches(|c: char| !c.is_whitespace())
            .len();
        self.query.truncate(kept);
        self.searched();
    }

    /// Shows `page` from its top, the keyboard where it was.
    pub fn show(&mut self, page: Page) {
        if self.page() != page {
            eprintln!("edel-shell-ui: launcher page {}", page.name());
        }
        self.page = Some(page);
        self.folder = None;
        self.scroll = 0.0;
        if matches!(self.chosen, Some(Part::Entry(_))) {
            self.chosen = None;
        }
    }

    /// The keyboard goes to `part`, which is brought into sight.
    fn choose(&mut self, part: Option<Part>, tokens: &Tokens) {
        self.chosen = part;
        self.by_pointer = false;
        match part {
            Some(Part::Entry(n)) => {
                self.scroll = self.layout(tokens).scroll_to(n, self.scroll);
            }
            Some(Part::Inside(n)) => {
                let l = self.layout(tokens);
                let (tile, place) = (l.grid.tile, l.folder);
                if let (Some(place), Some(folder)) = (place, &mut self.folder) {
                    let row = (n / place.across) as f32;
                    let least = (row + 1.0 - place.rows as f32) * tile;
                    let scroll = folder.scroll.min(row * tile).max(least);
                    folder.scroll = scroll.clamp(0.0, place.most);
                }
            }
            _ => {}
        }
    }

    /// Opens the folder at entry `n`, over its tile, its first app chosen
    /// when the keyboard opened it.
    pub fn open_folder_at(&mut self, n: usize, keyboard: bool, tokens: &Tokens) {
        let Some(What::Folder(at, name, _)) = self.what(n) else {
            return;
        };
        eprintln!("edel-shell-ui: launcher folder {name} open");
        self.folder = Some(Opened {
            at,
            field: None,
            scroll: 0.0,
        });
        self.hover = None;
        self.choose(keyboard.then_some(Part::Inside(0)), tokens);
    }

    /// Closes the open folder, the keyboard back on its tile when it was in
    /// it; whether there was one.
    pub fn leave_folder(&mut self, tokens: &Tokens) -> bool {
        // One on the panel closes with its card.
        if self.form == Form::Folder {
            return false;
        }
        let Some(open) = self.open_folder() else {
            return self.folder.take().is_some();
        };
        eprintln!("edel-shell-ui: launcher folder {} closed", open.name);
        self.folder = None;
        let inside = matches!(self.chosen, Some(Part::Inside(_) | Part::FolderName));
        let back = inside && !self.by_pointer;
        self.hover = None;
        self.choose(back.then_some(Part::Entry(open.entry)), tokens);
        true
    }

    /// Whether `part` is a folder's tile.
    pub fn is_folder(&self, part: Option<Part>) -> bool {
        matches!(part, Some(Part::Entry(n)) if matches!(self.what(n), Some(What::Folder(..))))
    }

    /// Starts typing a name for the open folder, or for the folder on
    /// `part`, else the chosen one, which opens for it; whether there is
    /// one.
    pub fn name_folder(&mut self, part: Option<Part>, tokens: &Tokens) -> bool {
        if let (None, Some(Part::Entry(n))) = (&self.folder, part.or(self.chosen)) {
            self.open_folder_at(n, true, tokens);
        }
        let Some((folder, _)) = self.inside() else {
            return false;
        };
        if let Some(opened) = &mut self.folder {
            opened.field = Some(NameField::new(&folder.name, true));
        }
        self.choose(Some(Part::FolderName), tokens);
        true
    }

    /// Whether a folder's name is being typed.
    pub fn naming(&self) -> bool {
        self.folder.as_ref().is_some_and(|f| f.field.is_some())
    }

    /// A key while a folder is named: Return keeps the name, and gives the
    /// favourites with it when it changed, Escape leaves the old one.
    pub fn name_key(
        &mut self,
        sym: Keysym,
        typed: Option<&str>,
        shift: bool,
        ctrl: bool,
    ) -> Option<Vec<String>> {
        let opened = self.folder.as_mut()?;
        match opened.field.as_mut()?.key(sym, typed, shift, ctrl) {
            Typed::Done => self.take_name(),
            Typed::Dropped => {
                opened.field = None;
                None
            }
            Typed::Changed | Typed::Nothing => None,
        }
    }

    /// Ends the typing of a folder's name: the favourites with it, None when
    /// it is as it was, or empty.
    pub fn take_name(&mut self) -> Option<Vec<String>> {
        let opened = self.folder.as_mut()?;
        let name = opened.field.take()?.text;
        let list = app_folders::named(&self.favourites, opened.at, &name);
        (!name.trim().is_empty() && list != self.favourites).then_some(list)
    }

    /// The arrows in the open folder: `across` apps along, `down` rows down;
    /// over the first row lies its name.
    fn step_inside(&mut self, across: i32, down: i32, tokens: &Tokens) {
        let Some(place) = self.layout(tokens).folder else {
            return;
        };
        let last = place.tiles.len() as i32 - 1;
        let row = place.across as i32;
        let to = match self.chosen {
            Some(Part::Inside(n)) => {
                let (n, to) = (n as i32, n as i32 + across + down * row);
                if to < 0 && down < 0 {
                    None
                } else if to > last && n / row == last / row {
                    Some(n)
                } else {
                    Some(to.clamp(0, last))
                }
            }
            Some(Part::FolderName) if across + down < 0 => None,
            _ => Some(0),
        };
        let to = to.map_or(Part::FolderName, |n| Part::Inside(n as usize));
        self.choose(Some(to), tokens);
    }

    /// Up (-1) or Down (1): from the search line to the first app, from row
    /// to row, past the last to the foot, and back; at the side from page to
    /// page, each shown as it is reached.
    pub fn step(&mut self, by: i32, tokens: &Tokens) {
        if self.folder.is_some() {
            return self.step_inside(0, by, tokens);
        }
        let l = self.layout(tokens);
        let first = (!l.entries.is_empty()).then_some(Part::Entry(0));
        let last = l.entries.len().checked_sub(1).map(Part::Entry);
        // Past the last of the apps.
        let foot = l.foot().first().map(|(part, _)| *part);
        // Along the top the pages are one row of what Up and Down go through.
        let chips = self.form.chips() && !l.pages.is_empty();
        let page = self.pages().iter().position(|p| *p == self.page());
        let to = match self.chosen {
            None | Some(Part::Search) if chips && by > 0 => page.map(Part::Page),
            Some(Part::Page(_)) if chips => (by > 0).then_some(first.or(foot)).flatten(),
            None | Some(Part::Search) if by > 0 => first.or(foot),
            None | Some(Part::Search) => None,
            Some(Part::Page(i)) => {
                let i = i as i32 + by;
                let pages = self.pages();
                match pages.get(i.max(0) as usize) {
                    _ if i < 0 => None,
                    Some(page) => {
                        self.show(*page);
                        Some(Part::Page(i as usize))
                    }
                    None => foot,
                }
            }
            Some(Part::Entry(n)) => match l.beside(n, by) {
                Some(n) => Some(Part::Entry(n)),
                None if by > 0 => foot.or(Some(Part::Entry(n))),
                None if chips => page.map(Part::Page),
                None => None,
            },
            // The foot.
            Some(_) if by < 0 => last,
            foot => foot,
        };
        self.choose(to, tokens);
    }

    /// Left (-1) or Right (1): along the apps, from the first of a row to
    /// the pages at the side and back, and along the foot.
    pub fn side(&mut self, by: i32, tokens: &Tokens) {
        if self.folder.is_some() {
            return self.step_inside(by, 0, tokens);
        }
        let l = self.layout(tokens);
        let first = (!l.entries.is_empty()).then_some(Part::Entry(0));
        let chips = self.form.chips();
        let to = match self.chosen {
            None | Some(Part::Search) => first,
            Some(Part::Page(i)) if chips => {
                let pages = self.pages();
                let last = pages.len().saturating_sub(1);
                let i = i.saturating_add_signed(by as isize).min(last);
                self.show(pages[i]);
                Some(Part::Page(i))
            }
            Some(Part::Page(_)) if by > 0 => first,
            Some(Part::Page(i)) => Some(Part::Page(i)),
            Some(Part::Entry(n)) => {
                let row = l.entries[n].y;
                let next = n.checked_add_signed(by as isize);
                let same = |k: &usize| l.entries.get(*k).is_some_and(|r| r.y == row);
                match next.filter(same) {
                    Some(k) => Some(Part::Entry(k)),
                    None if by < 0 && !chips && !l.pages.is_empty() => {
                        let page = self.page();
                        let at = self.pages().iter().position(|p| *p == page);
                        Some(Part::Page(at.unwrap_or(0)))
                    }
                    // On past the end of a row, back past its start.
                    None => Some(Part::Entry(
                        next.filter(|k| *k < l.entries.len()).unwrap_or(n),
                    )),
                }
            }
            Some(foot) => {
                let parts = l.foot();
                let at = parts.iter().position(|(p, _)| *p == foot).unwrap_or(0) as i32;
                let at = (at + by).clamp(0, parts.len() as i32 - 1);
                Some(parts[at as usize].0)
            }
        };
        self.choose(to, tokens);
    }

    /// Tab (1) or Shift+Tab (-1): the next page, round again after the last;
    /// among the results, and where there are no pages, the next entry.
    pub fn turn(&mut self, by: i32, tokens: &Tokens) {
        if self.folder.is_some() {
            return self.step_inside(by, 0, tokens);
        }
        let pages = self.pages();
        if pages.is_empty() {
            let entries = self.view().entries() as i32;
            let at = match self.chosen {
                Some(Part::Entry(n)) => n as i32 + by,
                _ if by > 0 => 0,
                _ => entries - 1,
            };
            let to = (entries > 0).then(|| Part::Entry(at.clamp(0, entries - 1) as usize));
            return self.choose(to, tokens);
        }
        let page = self.page();
        let at = pages.iter().position(|p| *p == page).unwrap_or(0) as i32;
        let to = (at + by).rem_euclid(pages.len() as i32) as usize;
        self.show(pages[to]);
        self.chosen = None;
    }

    /// A screenful of rows up (-1) or down (1).
    pub fn leap(&mut self, by: i32, tokens: &Tokens) {
        let l = self.layout(tokens);
        if let Some(place) = &l.folder {
            return self.step_inside(0, by * place.rows as i32, tokens);
        }
        let from = match self.chosen {
            Some(Part::Entry(n)) => n,
            _ => 0,
        };
        let rows = l.rows_shown();
        if let Some(n) = l.beside(from, by * rows) {
            self.choose(Some(Part::Entry(n)), tokens);
        }
    }

    /// The first entry, or the last.
    pub fn end(&mut self, last: bool, tokens: &Tokens) {
        if let Some((_, apps)) = self.inside() {
            let n = if last { apps.len() - 1 } else { 0 };
            return self.choose(Some(Part::Inside(n)), tokens);
        }
        let entries = self.view().entries();
        if entries > 0 {
            let n = if last { entries - 1 } else { 0 };
            self.choose(Some(Part::Entry(n)), tokens);
        }
    }

    /// Scrolls the apps: `notches` of a wheel, else `far` logical pixels of a
    /// touchpad, down positive, not past the ends.
    pub fn scrolled(&mut self, notches: f32, far: f32, tokens: &Tokens) {
        let far = if notches == 0.0 { far } else { notches * NOTCH };
        if let Some(place) = self.layout(tokens).folder {
            if let Some(folder) = &mut self.folder {
                folder.scroll = (folder.scroll + far).clamp(0.0, place.most);
            }
            return;
        }
        self.scroll += far;
        self.keep_scroll(tokens);
    }

    fn keep_scroll(&mut self, tokens: &Tokens) {
        self.scroll = self.scroll.clamp(0.0, self.layout(tokens).most());
    }

    /// The pointer is at `x`, `y` on the card, or off it: the part under it
    /// is lit, an app as the keyboard would light it, and a favourite held
    /// comes along.
    pub fn pointed(&mut self, at: Option<(f32, f32)>, tokens: &Tokens) {
        let l = self.layout(tokens);
        if let (Some(press), Some(at)) = (self.press, at) {
            if self.drag.is_some() || moved(press.from, at) {
                self.drag_to(&l, press.part, at, tokens);
                return;
            }
        }
        self.hover = at.and_then(|(x, y)| l.hit(x, y, self.scroll));
        match self.hover {
            Some(part @ (Part::Entry(_) | Part::Inside(_))) => {
                self.chosen = Some(part);
                self.by_pointer = true;
            }
            _ if self.by_pointer => self.rest(),
            _ => {}
        }
    }

    /// The app or folder on `part` as a drag takes it up; None where nothing
    /// there can be dragged.
    fn held(&self, part: Part, at: (f32, f32)) -> Option<Held> {
        let what = match part {
            Part::Entry(n) => self.what(n)?,
            Part::Inside(n) => What::App(self.inside()?.1.get(n)?.1),
            _ => return None,
        };
        let (text, folder) = match &what {
            What::App(app) | What::New(app) if action_of(app).is_none() => {
                (self.text_of(app), false)
            }
            What::Folder(k, ..) => (self.favourites[*k].clone(), true),
            _ => return None,
        };
        let look = Drag {
            picture: self.entry(what, false).picture,
            from: Some(part),
            at,
            to: None,
            carried: false,
        };
        Some(Held { text, folder, look })
    }

    /// Drags what was pressed on `part` to `at`: in the open folder among
    /// its apps, which closes as the pointer leaves it, else among the
    /// favourites.
    fn drag_to(&mut self, l: &Layout, part: Part, at: (f32, f32), tokens: &Tokens) {
        let Some(mut held) = self.drag.take().or_else(|| self.held(part, at)) else {
            return;
        };
        held.look.at = at;
        held.look.to = match &l.folder {
            Some(folder) if folder.card.contains(at.0, at.1) => Some(folder.landing(at.0, at.1)),
            Some(_) => {
                self.by_pointer = true;
                if self.leave_folder(tokens) {
                    held.look.from = None;
                }
                None
            }
            None if !self.shows_favourites() => None,
            None => {
                let icon = l.grid.icon;
                let count = self.favourites().len();
                let to = l.landing(at, count, self.scroll, icon, !held.folder);
                // On its own place it makes no folder with itself.
                match to {
                    Some(Landing::Onto(k)) if held.look.from == Some(Part::Entry(k)) => {
                        Some(Landing::Before(k))
                    }
                    to => to,
                }
            }
        };
        self.drag = Some(held);
    }

    /// The app being dragged, by desktop file id, or the folder, as the
    /// favourites name it, which of the two it is, and its picture.
    pub fn dragged(&self) -> Option<(String, bool, Picture)> {
        let held = self.drag.as_ref()?;
        let app = apps::pinned(&self.apps, &held.text).filter(|_| !held.folder);
        let what = app.map_or(&held.text, |app| &app.id);
        Some((what.clone(), held.folder, held.look.picture.clone()))
    }

    /// The folder this card shows alone, as the panel's list names it, while
    /// it is one still.
    pub fn alone(&self) -> Option<&String> {
        let text = self.favourites.first();
        text.filter(|_| self.form == Form::Folder && self.folder.is_some())
    }

    /// Whether what is dragged would land where it is.
    pub fn lands(&self) -> bool {
        self.drag
            .as_ref()
            .is_some_and(|held| held.look.to.is_some())
    }

    /// Whether the pointer carries what is dragged itself.
    pub fn carry(&mut self, carried: bool) {
        if let Some(held) = &mut self.drag {
            held.look.carried = carried;
        }
    }

    /// What was held is let go where it does not land.
    pub fn let_go(&mut self) {
        self.press = None;
        self.drag = None;
    }

    /// The left button went down at `x`, `y`. What is there acts when it is
    /// let go, so an app can be dragged.
    pub fn pressed(&mut self, x: f32, y: f32, tokens: &Tokens) {
        let part = self.layout(tokens).hit(x, y, self.scroll);
        self.press = part.map(|part| Press { part, from: (x, y) });
    }

    /// The left button was let go at `x`, `y`: the part it was pressed on, if
    /// it is still there, or the favourites as a drag left them. A click
    /// ends the typing of a folder's name first, and one beside the open
    /// folder closes it.
    pub fn released(&mut self, x: f32, y: f32, tokens: &Tokens) -> Released {
        let press = self.press.take();
        if let Some(held) = self.drag.take() {
            return self
                .dropped(&held)
                .map_or(Released::Nothing, Released::List);
        }
        let l = self.layout(tokens);
        let part = l.hit(x, y, self.scroll);
        if self.naming() && part != Some(Part::FolderName) {
            return self.take_name().map_or(Released::Nothing, Released::List);
        }
        if let (None, Some(folder)) = (&press, &l.folder) {
            if !folder.card.contains(x, y) {
                self.by_pointer = true;
                self.leave_folder(tokens);
                return Released::Nothing;
            }
        }
        match press.filter(|p| Some(p.part) == part) {
            Some(press) => Released::On(press.part),
            None => Released::Nothing,
        }
    }

    /// The favourites with what was dragged where it was let go, None when
    /// that changes nothing.
    fn dropped(&self, held: &Held) -> Option<Vec<String>> {
        let (list, text) = (&self.favourites, &held.text);
        let shown = self.favourites();
        let new = match held.look.to? {
            Landing::Before(to) => {
                // Before itself or right after itself is where it was.
                let was = shown.iter().position(|(k, _)| list[*k] == *text);
                if was.is_some_and(|was| to == was || to == was + 1) {
                    return None;
                }
                app_folders::moved(list, text, shown.get(to).map_or(list.len(), |(k, _)| *k))
            }
            Landing::Onto(to) => {
                let (at, on) = shown.get(to)?;
                app_folders::onto(list, text, *at, &self.name_for(on, text))
            }
            Landing::Inside(to) => {
                let (folder, apps) = self.inside()?;
                let to = apps.get(to).map_or(folder.apps.len(), |(k, _)| *k);
                app_folders::moved_within(list, self.folder.as_ref()?.at, text, to)
            }
        };
        (new != *list).then_some(new)
    }

    /// What a new folder of `on` and the app `text` is called until it has a
    /// name: their group, when they are of one.
    fn name_for(&self, on: &What<'_>, text: &str) -> String {
        let group = |app: &App| apps::group(app);
        let other = apps::pinned(&self.apps, text).map(group);
        match on {
            What::App(app) if other == Some(group(app)) => group(app).title().to_string(),
            _ => tr("Folder").to_string(),
        }
    }

    /// Shows `list` as the favourites.
    pub fn set_favourites(&mut self, list: Vec<String>, tokens: &Tokens) {
        self.favourites = list;
        if self.folder.is_some() && self.open_folder().is_none() {
            self.folder = None;
            self.rest();
        }
        self.keep_scroll(tokens);
    }

    /// What `part`, else what the keyboard is on, does; None for the search
    /// line.
    pub fn pick(&self, part: Option<Part>) -> Option<Pick> {
        Some(match part.or(self.chosen)? {
            Part::Search => return None,
            Part::Page(i) => Pick::Show(*self.pages().get(i)?),
            Part::Entry(n) => match self.what(n)? {
                What::Install(url) => Pick::Install(url),
                What::Sum(sum) => Pick::Copy(sum.answer.clone()),
                What::Found(Found::Setting(setting)) => Pick::Setting(setting.name()),
                What::Found(Found::Switch(s)) => Pick::Switch(s.tile, !s.on),
                What::File(file) => Pick::Open(file.path.clone()),
                What::Get(app) => Pick::Get(app.id.clone()),
                What::New(app) => Pick::Start(app.clone()),
                What::Folder(..) => Pick::Folder(n),
                What::App(app) => match action_of(app) {
                    Some(action) => Pick::Act(action),
                    None => Pick::Start(app.clone()),
                },
            },
            Part::Lately => Pick::Show(Page::Recent),
            Part::FolderName => Pick::Name,
            Part::Inside(n) => Pick::Start(self.inside()?.1.get(n)?.1.clone()),
            Part::Person => Pick::Person,
            Part::Lock => Pick::Act(Action::Lock),
            Part::Settings => Pick::Settings,
            Part::Power => Pick::Power,
        })
    }

    /// The desktop file id of the app on `part`, else of the chosen one, and
    /// where it lies on the card; none for the install row (M8.53c: its own
    /// menu opens on a right click) and for a system action, which has no
    /// menu.
    pub fn app_at(&self, part: Option<Part>, tokens: &Tokens) -> Option<(String, popup::Rect)> {
        let n = match part.or(self.chosen)? {
            Part::Entry(n) => n,
            Part::Inside(n) => {
                let place = *self.layout(tokens).folder?.tiles.get(n)?;
                return Some((self.inside()?.1.get(n)?.1.id.clone(), place?));
            }
            _ => return None,
        };
        let (What::App(app) | What::New(app)) = self.what(n)? else {
            return None;
        };
        let place = self.layout(tokens).shown(n, self.scroll)?;
        action_of(app).is_none().then(|| (app.id.clone(), place))
    }

    /// The file on `part`, else the chosen one, whether it is a folder, and
    /// where it lies on the card.
    pub fn file_at(
        &self,
        part: Option<Part>,
        tokens: &Tokens,
    ) -> Option<(PathBuf, bool, popup::Rect)> {
        let Part::Entry(n) = part.or(self.chosen)? else {
            return None;
        };
        let What::File(file) = self.what(n)? else {
            return None;
        };
        let place = self.layout(tokens).shown(n, self.scroll)?;
        Some((file.path.clone(), file.folder, place))
    }

    /// The part at `x`, `y` on the card.
    pub fn at(&self, x: f32, y: f32, tokens: &Tokens) -> Option<Part> {
        self.layout(tokens).hit(x, y, self.scroll)
    }

    /// Starts `app`, kept as a child to collect when it ends; whether it
    /// started.
    pub fn run(&mut self, app: &App) -> bool {
        self.start_app(&apps::command(app), &app.name, &app.id)
    }

    /// Shows the app `id`, which is not installed, in the store; whether it
    /// started.
    pub fn get(&mut self, id: &str) -> bool {
        let Some(store) = apps_to_get::store(&self.apps).cloned() else {
            return false;
        };
        self.start_app(&apps_to_get::shows(&store, id), &store.name, &store.id)
    }

    /// Starts `argv` as `spawn` does, for the app whose desktop file id is
    /// `id`, and tells the compositor it is starting, so the pointer shows
    /// it is busy until the app's window maps (M8.52c). A default app that
    /// is still to come has no window: its download is asked for (M8.108).
    pub fn start_app(&mut self, argv: &[String], name: &str, id: &str) -> bool {
        let started = self.spawn(argv, name);
        if argv.iter().eq(edel::apps_fetch::NOW) {
            self.to_come |= started;
        } else if started {
            self.link.starting(id);
            self.starting.retain(|(s, _)| s != id);
            self.starting.push((id.to_string(), Instant::now()));
            self.pulse();
        }
        started
    }

    /// Starts `argv`, a program and its arguments, called `name` in what
    /// is logged, kept as a child to collect when it ends (quick settings
    /// start Settings this way too); whether it started.
    pub fn spawn(&mut self, argv: &[String], name: &str) -> bool {
        let Some((program, args)) = argv.split_first() else {
            return false;
        };
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(home) = std::env::var_os("HOME") {
            command.current_dir(home);
        }
        match command.spawn() {
            Ok(child) => {
                if let Some(id) = argv
                    .iter()
                    .find(|a| is_agent(crate::app_permissions::agents(), a))
                {
                    self.agents.push((child.id(), id.clone()));
                }
                self.children.push((child, name.to_string()));
                eprintln!("edel-shell-ui: launched {name} ({})", argv.join(" "));
                true
            }
            Err(e) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    crate::messages::app_not_started(name, e)
                );
                false
            }
        }
    }

    /// Collects the apps that ended, so none lingers as a zombie, and
    /// says which ended and how: a store whose window never showed is
    /// then told apart from one still starting.
    pub fn reap(&mut self) {
        let mut ended = Vec::new();
        self.children
            .retain_mut(|(child, name)| match child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    ended.push(child.id());
                    Self::said_ended(name, child.try_wait())
                }
                Ok(None) => true,
            });
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.agents)
            .into_iter()
            .partition(|(pid, _)| ended.contains(pid));
        self.agents = kept;
        self.ended_agents.extend(gone.into_iter().map(|(_, id)| id));
    }

    /// Whether a default app that is still to come was started since the last
    /// call (M8.108).
    pub fn take_to_come(&mut self) -> bool {
        std::mem::take(&mut self.to_come)
    }

    /// The AI agents that ended since the last call (M8.89), so shell-ui
    /// can say when one left changes in its copy.
    pub fn take_ended_agents(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ended_agents)
    }

    /// Says how a child ended; false, so `retain_mut` drops it.
    fn said_ended(name: &str, status: std::io::Result<Option<std::process::ExitStatus>>) -> bool {
        match status {
            Ok(Some(status)) if status.success() => {
                eprintln!("edel-shell-ui: {name} ended");
                false
            }
            Ok(Some(status)) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    crate::messages::app_failed(name, status)
                );
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str, categories: &str) -> App {
        let mut app = apps::parse(&format!(
            "[Desktop Entry]\nType=Application\nName={name}\nExec=true\nCategories={categories}\n"
        ))
        .unwrap();
        app.id = id.into();
        app
    }

    /// The menu open over `apps` and the system's actions, in its own size.
    /// Every feature there is, so every page of Settings.
    const FEATURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../features");

    fn open(apps: Vec<App>, favourites: &[&str]) -> (Launcher, Tokens) {
        let tokens = Tokens::built_in();
        let mut launcher = Launcher {
            apps,
            favourites: favourites.iter().map(|f| f.to_string()).collect(),
            settings_pages: settings_rows::pages_in(std::path::Path::new(FEATURES)),
            person: ("Ali".into(), 20.0),
            ..Launcher::default()
        };
        launcher.apps.extend(system_actions());
        launcher.fit(None, (1264, 740), &tokens);
        (launcher, tokens)
    }

    /// The search bar over the same apps as the menu's.
    fn bar(launcher: Launcher, tokens: &Tokens) -> Launcher {
        let mut bar = Launcher {
            form: Form::Bar,
            ..launcher
        };
        bar.fit(None, (1264, 500), tokens);
        bar
    }

    #[test]
    fn the_search_bar_is_one_line_and_grows_with_what_it_finds() {
        let (menu, tokens) = many();
        let mut bar = bar(menu, &tokens);
        let room = (1264, 500);
        let line = bar.size();
        assert_eq!(bar.view().entries(), 0, "nothing until something is typed");
        assert!(bar.view().pages.is_empty());
        // The arrows, Tab and Return find nothing to go to.
        for go in [Launcher::step, Launcher::side, Launcher::turn] {
            go(&mut bar, 1, &tokens);
            assert_eq!(bar.pick(None), None);
        }
        // One result, then many: never past the room, where they scroll.
        bar.typed("app 07");
        bar.fit(None, room, &tokens);
        let one = bar.size();
        assert!(one.1 > line.1 && one.0 == line.0, "{line:?} {one:?}");
        assert!(matches!(bar.pick(None), Some(Pick::Start(app)) if app.id == "app07"));
        bar.step(1, &tokens);
        assert!(
            matches!(bar.pick(None), Some(Pick::Start(_))),
            "it stays on the last"
        );
        for _ in 0..3 {
            bar.erase();
        }
        bar.fit(None, room, &tokens);
        assert_eq!(bar.size().1, 428);
        bar.fit(None, (600, 300), &tokens);
        assert_eq!(bar.size(), (600, 300), "never past its room");
        assert!(bar.layout(&tokens).most() > 0.0);
        // Nothing found still says so, and erased it is a line again.
        bar.typed(" zzz");
        bar.fit(None, room, &tokens);
        assert!(bar.size().1 > line.1 && bar.size().1 < one.1);
        bar.erase_word();
        bar.erase_word();
        bar.fit(None, room, &tokens);
        assert_eq!(bar.size(), line);
    }

    #[test]
    fn the_search_bar_finds_what_the_menu_finds() {
        let (mut menu, tokens) = many();
        menu.typed("lock");
        let found = names(&menu);
        let bar = bar(menu, &tokens);
        assert!(!found.is_empty());
        assert_eq!(names(&bar), found);
        assert!(bar.layout(&tokens).foot().is_empty());
    }

    fn few() -> (Launcher, Tokens) {
        let apps = vec![
            app("files", "Files", "System;"),
            app("foot", "Foot", "System;TerminalEmulator;"),
            app("text", "Text Editor", "Utility;"),
        ];
        open(apps, &["foot"])
    }

    /// Forty apps, "App 00" to "App 39", every fourth a game, and three of
    /// them favourites.
    fn many() -> (Launcher, Tokens) {
        let apps = (0..40)
            .map(|i| {
                let kind = if i % 4 == 0 { "Game;" } else { "Utility;" };
                app(&format!("app{i:02}"), &format!("App {i:02}"), kind)
            })
            .collect();
        open(apps, &["app05", "gone", "app01", "app09"])
    }

    fn names(launcher: &Launcher) -> Vec<String> {
        let view = launcher.view();
        (0..view.entries())
            .map(|n| view.entry(n).unwrap().name.clone())
            .collect()
    }

    fn middle(launcher: &Launcher, tokens: &Tokens, n: usize) -> (f32, f32) {
        let r = launcher.layout(tokens).shown(n, launcher.scroll).unwrap();
        (r.x + r.w / 2.0, r.middle())
    }

    #[test]
    fn settings_are_found_after_the_apps_unless_no_app_is_meant() {
        let (mut menu, _) = few();
        menu.typed("title bars");
        let view = menu.view();
        let best = &view.sections[0].entries[0];
        assert_eq!(best.name, "Title bars");
        assert_eq!(best.about, "Layout in Settings");
        assert_eq!(menu.pick(None), Some(Pick::Setting("layout.title_bars")));
        // An app comes before a setting named as well.
        menu.erase_word();
        menu.erase_word();
        menu.erase_word();
        menu.typed("lock");
        assert_eq!(menu.pick(None), Some(Pick::Act(Action::Lock)));
        let settings = &menu.view().sections[2];
        assert_eq!(settings.title, Some("Settings"));
        assert_eq!(settings.entries[0].name, "Lock screen");
        assert!(settings.entries.len() <= MOST_SETTINGS);
        // None for a single letter, nor without the Settings app.
        menu.erase_word();
        menu.typed("l");
        assert!(menu.view().sections[2].entries.is_empty());
        menu.settings_pages.clear();
        menu.typed("ock");
        assert!(menu.view().sections[2].entries.is_empty());
    }

    #[test]
    fn a_switch_is_found_and_switched_where_it_is() {
        let (mut menu, _) = few();
        let dark = |on| TileView {
            tile: Tile::DarkStyle,
            state: String::new(),
            on,
        };
        menu.set_switches(vec![dark(false)]);
        for typed in ["dark", "Dark mode"] {
            menu.typed(typed);
            assert_eq!(menu.view().sections[0].entries[0].name, "Dark style");
            assert_eq!(menu.pick(None), Some(Pick::Switch(Tile::DarkStyle, true)));
            menu.erase_word();
            menu.erase_word();
        }
        menu.typed("dark");
        menu.set_switches(vec![dark(true)]);
        assert_eq!(menu.pick(None), Some(Pick::Switch(Tile::DarkStyle, false)));
    }

    fn file(path: &str, days_ago: u64) -> File {
        let now = std::time::SystemTime::now();
        File {
            path: PathBuf::from("/home/ci").join(path),
            folder: false,
            changed: now - Duration::from_secs(days_ago * 24 * 60 * 60),
        }
    }

    #[test]
    fn the_files_changed_last_stand_under_the_favourites_and_on_their_page() {
        let (menu, tokens) = many();
        let new = vec![menu.apps[30].id.clone()];
        let mut menu = Launcher {
            recent: true,
            new,
            ..menu
        };
        let files = (0..50).map(|n| file(&format!("Documents/File {n:02}.odt"), n));
        menu.set_files(files.collect());
        let view = menu.view();
        let recent = &view.sections[1];
        assert_eq!((recent.title, recent.shape), (Some("Recent"), Shape::Pairs));
        let names: Vec<_> = recent.entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names.len(), FEW_RECENT);
        assert_eq!(names[1..3], ["File 00.odt", "File 01.odt"]);
        assert!(recent.entries[0].new, "the new app first");
        assert_eq!(recent.entries[1].about, "Documents, today");
        assert_eq!(recent.entries[2].about, "Documents, yesterday");
        // Two to a row, and Right goes to the second.
        let first = view.sections[0].entries.len() + 1;
        let l = menu.layout(&tokens);
        assert_eq!(l.entries[first].y, l.entries[first - 1].y);
        assert!(matches!(
            menu.pick(Some(Part::Entry(first))),
            Some(Pick::Open(path)) if path.ends_with("Documents/File 00.odt")
        ));
        menu.show(Page::Recent);
        assert_eq!(menu.view().sections[0].entries.len(), MOST_LATELY);
        // Turned off, there is neither.
        menu.recent = false;
        assert_eq!(menu.page(), Page::Favourites);
        assert_eq!(menu.view().sections[1].title, Some("All apps"));
    }

    #[test]
    fn a_file_is_found_by_name_after_apps_and_settings_unless_it_is_meant() {
        let (mut menu, _) = few();
        menu.typed("budget");
        assert_eq!(menu.pick(None), None);
        // The files come while something is typed already.
        menu.set_files(vec![
            file("Documents/Budget 2027.ods", 0),
            file("Documents/title bars.txt", 1),
        ]);
        let view = menu.view();
        assert_eq!(view.sections[0].entries[0].name, "Budget 2027.ods");
        assert_eq!(
            view.sections[0].entries[0].picture,
            Picture::File("x-office-spreadsheet")
        );
        assert!(matches!(menu.pick(None), Some(Pick::Open(_))));
        for _ in 0..6 {
            menu.erase();
        }
        menu.typed("title bars");
        let view = menu.view();
        assert_eq!(view.sections[0].entries[0].name, "Title bars");
        let files = view.sections.iter().find(|s| s.title == Some("Files"));
        assert_eq!(files.unwrap().entries.len(), 1);
    }

    #[test]
    fn an_app_to_get_comes_last_and_first_only_where_nothing_else_is_found() {
        let mut store = app("bazaar", "Bazaar", "PackageManager");
        store.argv = vec!["bazaar".into()];
        let (mut menu, _) = open(vec![app("kate", "Kate", "Utility"), store], &[]);
        let krita = |name: &str| ToGet {
            id: "org.kde.krita".into(),
            name: name.into(),
            about: "Paint".into(),
            icon: None,
        };
        menu.typed("ka");
        assert_eq!(menu.asks(), None);
        menu.erase();
        menu.typed("rit");
        assert_eq!(menu.asks().as_deref(), Some("krit"));
        menu.asked();
        assert_eq!(menu.asks(), None, "one question at a time");
        menu.answered("krit".into(), vec![krita("Krita")]);
        assert_eq!(names(&menu), ["Krita"]);
        assert_eq!(menu.pick(None), Some(Pick::Get("org.kde.krita".into())));
        menu.typed("a");
        assert_eq!(names(&menu), ["Krita"], "kept while more is typed");
        assert_eq!(menu.asks().as_deref(), Some("krita"));
        menu.erase_word();
        menu.typed("kate");
        assert!(matches!(menu.pick(None), Some(Pick::Start(_))));
        menu.answered("kate".into(), vec![krita("Kate's friend")]);
        assert_eq!(
            names(&menu).last().map(String::as_str),
            Some("Kate's friend")
        );
        assert!(matches!(menu.pick(None), Some(Pick::Start(_))));
        menu.close();
        menu.answered("kate".into(), vec![krita("Krita")]);
        assert!(menu.to_get.1.is_empty(), "nothing is kept while closed");
    }

    #[test]
    fn a_new_app_is_marked_and_said_to_be_new() {
        let (menu, tokens) = few();
        let id = menu.apps[0].id.clone();
        let mut menu = Launcher {
            new: vec![id],
            ..menu
        };
        menu.fit(None, (1264, 712), &tokens);
        let view = menu.view();
        let new: Vec<_> = (0..view.entries())
            .filter_map(|n| view.entry(n))
            .filter(|e| e.new)
            .collect();
        assert!(!new.is_empty());
        let (items, _) = look::nodes(&view, &tokens);
        let words = format!("{}, new", new[0].name);
        assert!(items.iter().any(|i| i.label == words), "{words}");
    }

    #[test]
    fn the_other_shapes_have_their_pages_along_the_top() {
        for form in [Form::Centred, Form::Large] {
            let (menu, tokens) = many();
            let mut menu = Launcher { form, ..menu };
            let room = (1264, 712);
            menu.fit(None, room, &tokens);
            let size = menu.size();
            assert!(size.0 < room.0 && size.1 < room.1, "{form:?} {size:?}");
            let l = menu.layout(&tokens);
            assert_eq!(l.pages.len(), 4);
            assert!(
                l.pages
                    .iter()
                    .all(|r| r.y == l.pages[0].y && r.y < l.body.y)
            );
            // Down from the search line goes through the pages to the apps
            // and Up back; Left and Right turn the pages.
            menu.step(1, &tokens);
            assert_eq!(menu.view().focus, Part::Page(0));
            menu.side(1, &tokens);
            assert_eq!(menu.page(), Page::All);
            menu.side(1, &tokens);
            menu.side(-1, &tokens);
            menu.step(1, &tokens);
            assert_eq!(menu.view().focus, Part::Entry(0));
            menu.side(-1, &tokens);
            assert_eq!(menu.view().focus, Part::Entry(0), "no page at the side");
            menu.step(-1, &tokens);
            assert_eq!(menu.view().focus, Part::Page(1));
            menu.step(-1, &tokens);
            assert_eq!(menu.view().focus, Part::Search);
            // On a phone it stays inside its room, the pages in lines.
            menu.fit(None, (344, 600), &tokens);
            assert!(menu.size().0 <= 344);
            let l = menu.layout(&tokens);
            assert!(l.pages.iter().all(|r| r.x >= 0.0 && r.right() <= 344.0));
        }
    }

    #[test]
    fn a_sum_is_answered_first_and_copied() {
        let (menu, tokens) = few();
        let mut bar = bar(menu, &tokens);
        bar.typed("5 miles in km");
        assert_eq!(bar.view().sections[0].shape, Shape::Sum);
        assert_eq!(names(&bar)[0], "8.05 km");
        assert_eq!(bar.pick(None), Some(Pick::Copy("8.05 km".into())));
        assert!(bar.app_at(None, &tokens).is_none(), "it has no menu");
        bar.close();
        assert!(bar.sum.is_none() && bar.found.is_empty());
    }

    #[test]
    fn a_machine_with_few_apps_gets_a_small_menu_of_them_all() {
        let (launcher, tokens) = few();
        let view = launcher.view();
        assert!(view.pages.is_empty());
        assert_eq!(names(&launcher), ["Files", "Foot", "Text Editor"]);
        assert_eq!(view.size.0, look::FEW_WIDTH);
        assert!(view.size.1 < look::SIZE.1, "{:?}", view.size);
        assert_eq!(launcher.layout(&tokens).most(), 0.0, "nothing to scroll");
        assert_eq!(launcher.count(), 3, "the system's actions are not counted");
    }

    #[test]
    fn many_apps_have_pages_for_the_groups_there_are() {
        let (mut launcher, _) = many();
        let view = launcher.view();
        assert_eq!(view.size, look::SIZE);
        let pages: Vec<&str> = view.pages.iter().map(|p| p.name()).collect();
        assert_eq!(pages, ["favourites", "all", "games", "tools"]);
        // The favourites that are installed, in their order, then all.
        assert_eq!(
            names(&launcher)[..4],
            ["App 05", "App 01", "App 09", "App 00"]
        );
        assert_eq!(view.entries(), 43);
        launcher.show(Page::Group(Group::Games));
        assert_eq!(names(&launcher).len(), 10);
        launcher.show(Page::All);
        assert_eq!(names(&launcher).len(), 40);
        assert!(names(&launcher).iter().all(|n| n.starts_with("App ")));
    }

    #[test]
    fn a_small_menu_leaves_the_pages_out_and_never_passes_the_screen() {
        let (mut launcher, tokens) = many();
        launcher.show(Page::Group(Group::Games));
        launcher.fit(Some((400, 500)), (1264, 740), &tokens);
        assert!(launcher.view().pages.is_empty());
        assert_eq!(launcher.view().page, Page::Favourites, "every app is there");
        launcher.fit(Some((9000, 9000)), (1264, 740), &tokens);
        assert_eq!(launcher.size(), (1264, 740));
        launcher.fit(Some((1, 1)), (1264, 740), &tokens);
        assert_eq!(
            launcher.size(),
            (
                look::least(Form::Classic, 0).0,
                look::least(Form::Classic, 4).1
            )
        );
        launcher.fit(Some((700, 1)), (1264, 740), &tokens);
        assert_eq!(launcher.view().pages.len(), 4, "not cut off when low");
        launcher.fit(None, (344, 600), &tokens);
        assert_eq!(launcher.size(), (344, 600), "a phone's width");
    }

    #[test]
    fn nothing_is_chosen_until_the_person_does_and_typing_lights_the_best() {
        let (mut launcher, tokens) = few();
        assert_eq!(launcher.view().focus, Part::Search);
        assert_eq!(launcher.pick(None), None, "Return starts nothing");
        launcher.typed("fo");
        assert_eq!(names(&launcher)[0], "Foot");
        assert_eq!(launcher.view().focus, Part::Entry(0));
        assert!(matches!(launcher.pick(None), Some(Pick::Start(a)) if a.id == "foot"));
        launcher.typed("zz");
        assert_eq!(launcher.view().entries(), 0);
        assert_eq!(launcher.pick(None), None);
        launcher.erase_word();
        assert_eq!(launcher.view().focus, Part::Search);
        launcher.step(1, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(0));
        launcher.step(-1, &tokens);
        assert_eq!(launcher.view().focus, Part::Search);
    }

    #[test]
    fn the_arrows_reach_the_pages_the_apps_and_the_foot() {
        let (mut launcher, tokens) = many();
        launcher.step(1, &tokens);
        launcher.side(1, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(1));
        launcher.side(-1, &tokens);
        launcher.side(-1, &tokens);
        assert_eq!(launcher.view().focus, Part::Page(0));
        launcher.step(1, &tokens);
        assert_eq!(launcher.view().focus, Part::Page(1));
        assert_eq!(launcher.view().page, Page::All, "shown as it is reached");
        launcher.side(1, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(0));
        launcher.end(true, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(39));
        assert_eq!(launcher.scroll, launcher.layout(&tokens).most());
        launcher.step(1, &tokens);
        assert_eq!(launcher.view().focus, Part::Person);
        for part in [Part::Lock, Part::Settings, Part::Power, Part::Power] {
            launcher.side(1, &tokens);
            assert_eq!(launcher.view().focus, part);
        }
        assert_eq!(launcher.pick(None), Some(Pick::Power));
        launcher.step(-1, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(39));
        launcher.end(false, &tokens);
        assert_eq!(launcher.scroll, 0.0);
        launcher.leap(1, &tokens);
        assert!(launcher.scroll > 0.0, "a screenful on");
    }

    #[test]
    fn tab_turns_the_pages_round_and_goes_along_the_results() {
        let (mut launcher, tokens) = many();
        launcher.turn(popup::tab_step(false), &tokens);
        assert_eq!(launcher.view().page, Page::All);
        launcher.turn(popup::tab_step(true), &tokens);
        launcher.turn(popup::tab_step(true), &tokens);
        assert_eq!(launcher.view().page, Page::Group(Group::Tools));
        launcher.typed("app 1");
        launcher.turn(popup::tab_step(false), &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(1));
        launcher.turn(popup::tab_step(true), &tokens);
        launcher.turn(popup::tab_step(true), &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(0));
    }

    #[test]
    fn the_wheel_scrolls_to_the_ends_and_no_further() {
        let (mut launcher, tokens) = many();
        launcher.scrolled(1.0, 15.0, &tokens);
        assert_eq!(launcher.scroll, NOTCH);
        launcher.scrolled(0.0, 7.5, &tokens);
        assert_eq!(launcher.scroll, NOTCH + 7.5, "a touchpad's own pixels");
        launcher.scrolled(100.0, 0.0, &tokens);
        assert_eq!(launcher.scroll, launcher.layout(&tokens).most());
        launcher.scrolled(-100.0, 0.0, &tokens);
        assert_eq!(launcher.scroll, 0.0);
    }

    #[test]
    fn the_pointer_lights_an_app_and_takes_the_light_with_it() {
        let (mut launcher, tokens) = many();
        launcher.pointed(Some(middle(&launcher, &tokens, 2)), &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(2));
        launcher.pointed(None, &tokens);
        assert_eq!(launcher.view().focus, Part::Search);
        launcher.typed("app");
        launcher.pointed(Some(middle(&launcher, &tokens, 1)), &tokens);
        launcher.pointed(None, &tokens);
        assert_eq!(launcher.view().focus, Part::Entry(0), "the best again");
    }

    #[test]
    fn a_click_is_let_go_where_it_was_pressed() {
        let (mut launcher, tokens) = many();
        let (x, y) = middle(&launcher, &tokens, 1);
        launcher.pressed(x, y, &tokens);
        assert_eq!(
            launcher.released(x + 1.0, y, &tokens),
            Released::On(Part::Entry(1))
        );
        launcher.pressed(x, y, &tokens);
        let (ox, oy) = middle(&launcher, &tokens, 2);
        assert_eq!(launcher.released(ox, oy, &tokens), Released::Nothing);
    }

    #[test]
    fn a_dragged_app_lands_among_the_favourites() {
        let (mut launcher, tokens) = many();
        let mut drag = |from: usize, to: usize, past: f32| {
            let (x, y) = middle(&launcher, &tokens, from);
            launcher.pressed(x, y, &tokens);
            let (x, y) = middle(&launcher, &tokens, to);
            launcher.pointed(Some((x + past, y)), &tokens);
            launcher.released(x + past, y, &tokens)
        };
        let list = |names: &[&str]| Released::List(names.iter().map(|n| n.to_string()).collect());
        // The last before the first; "gone" is not installed and keeps its
        // place in the list.
        assert_eq!(
            drag(2, 0, -30.0),
            list(&["app09", "app05", "gone", "app01"])
        );
        assert_eq!(drag(0, 2, 30.0), list(&["gone", "app01", "app09", "app05"]));
        assert_eq!(drag(0, 0, 30.0), Released::Nothing, "back where it was");
        // An app from under them is added where it lands.
        assert_eq!(
            drag(3, 1, -30.0),
            list(&["app05", "gone", "app00", "app01", "app09"])
        );
        // Over the other apps it lands nowhere.
        assert_eq!(drag(0, 9, 0.0), Released::Nothing);
    }

    /// Presses at the middle of `from`, moves to `to` and lets go there.
    fn drop_at(l: &mut Launcher, t: &Tokens, from: (f32, f32), to: (f32, f32)) -> Released {
        l.pressed(from.0, from.1, t);
        l.pointed(Some(to), t);
        l.released(to.0, to.1, t)
    }

    /// The middle of app `n` in the open folder.
    fn inside(l: &Launcher, t: &Tokens, n: usize) -> (f32, f32) {
        let r = l.layout(t).folder.unwrap().tiles[n].unwrap();
        (r.x + r.w / 2.0, r.middle())
    }

    fn listed(released: Released) -> Vec<String> {
        match released {
            Released::List(list) => list,
            other => panic!("no list: {other:?}"),
        }
    }

    #[test]
    fn an_app_dropped_on_another_makes_a_folder_that_opens_and_is_named() {
        let (mut launcher, tokens) = many();
        let (from, to) = (middle(&launcher, &tokens, 2), middle(&launcher, &tokens, 0));
        let list = listed(drop_at(&mut launcher, &tokens, from, to));
        assert_eq!(list[0], "Tools: app05, app09");
        launcher.set_favourites(list, &tokens);
        let view = launcher.view();
        let folder = &view.sections[0].entries[0];
        assert!(matches!(&folder.picture, Picture::Folder(icons) if icons.len() == 2));
        // A click opens it, one beside it closes it, Return opens it with
        // its first app chosen and Escape goes back to its tile.
        let pick = launcher.pick(Some(Part::Entry(0)));
        assert_eq!(pick, Some(Pick::Folder(0)));
        launcher.open_folder_at(0, false, &tokens);
        launcher.pressed(5.0, 5.0, &tokens);
        assert_eq!(launcher.released(5.0, 5.0, &tokens), Released::Nothing);
        assert!(launcher.view().folder.is_none());
        launcher.open_folder_at(0, true, &tokens);
        assert_eq!(launcher.view().focus, Part::Inside(0));
        launcher.side(1, &tokens);
        assert!(matches!(launcher.pick(None), Some(Pick::Start(a)) if a.id == "app09"));
        launcher.step(-1, &tokens);
        assert_eq!(launcher.view().focus, Part::FolderName);
        assert_eq!(launcher.pick(None), Some(Pick::Name));
        assert!(launcher.name_folder(None, &tokens));
        assert_eq!(
            launcher.name_key(Keysym::W, Some("Work"), false, false),
            None
        );
        let list = launcher.name_key(Keysym::Return, None, false, false);
        assert_eq!(list.unwrap()[0], "Work: app05, app09");
        assert!(launcher.leave_folder(&tokens));
        assert_eq!(launcher.view().focus, Part::Entry(0));
        assert!(!launcher.leave_folder(&tokens));
    }

    #[test]
    fn an_app_is_dragged_about_in_its_folder_and_out_of_it() {
        let (mut launcher, tokens) = many();
        let list = ["Work: app05, gone, app09, app01", "app02"];
        launcher.set_favourites(list.map(String::from).to_vec(), &tokens);
        launcher.open_folder_at(0, false, &tokens);
        let (from, to) = (inside(&launcher, &tokens, 2), inside(&launcher, &tokens, 0));
        let list = listed(drop_at(&mut launcher, &tokens, from, (to.0 - 30.0, to.1)));
        assert_eq!(list[0], "Work: app01, app05, gone, app09");
        // Past the folder's edge it closes and the app lands outside.
        let (x, y) = middle(&launcher, &tokens, 1);
        let end = (x + 30.0, y);
        let card = launcher.layout(&tokens).folder.unwrap().card;
        let past = (card.right() + 20.0, card.middle());
        launcher.pressed(from.0, from.1, &tokens);
        launcher.pointed(Some(past), &tokens);
        assert!(launcher.view().folder.is_none(), "closed");
        launcher.pointed(Some(end), &tokens);
        let list = listed(launcher.released(end.0, end.1, &tokens));
        assert_eq!(list, ["Work: app05, gone, app09", "app02", "app01"]);
    }

    #[test]
    fn a_full_folder_grows_wider_and_then_scrolls() {
        let (mut launcher, tokens) = many();
        let ids: Vec<String> = (0..40).map(|i| format!("app{i:02}")).collect();
        launcher.set_favourites(vec![format!("All: {}", ids.join(", "))], &tokens);
        launcher.open_folder_at(0, true, &tokens);
        let place = launcher.layout(&tokens).folder.unwrap();
        assert!(place.across > 3 && place.most > 0.0);
        let size = launcher.size();
        assert!(place.card.x >= 0.0 && place.card.right() <= size.0 as f32);
        launcher.end(true, &tokens);
        assert_eq!(launcher.view().focus, Part::Inside(39));
        let place = launcher.layout(&tokens).folder.unwrap();
        assert!(place.tiles[39].is_some() && place.tiles[0].is_none());
        launcher.typed("app");
        assert!(launcher.view().folder.is_none(), "typing searches");
    }

    #[test]
    fn a_website_can_be_installed_and_a_name_can_not() {
        let (mut launcher, tokens) = few();
        launcher.typed("example.org");
        assert_eq!(names(&launcher), ["Install example.org as an app"]);
        assert_eq!(
            launcher.pick(None),
            Some(Pick::Install("https://example.org".into()))
        );
        assert!(launcher.app_at(None, &tokens).is_none(), "it has no menu");
        launcher.erase_word();
        launcher.typed("files");
        assert_eq!(names(&launcher)[0], "Files");
        assert_eq!(launcher.app_at(None, &tokens).unwrap().0, "files");
    }

    #[test]
    fn typed_words_find_the_system_actions_with_their_action() {
        let cases = [
            ("reboot", Action::Power(power::Choice::Restart), "restart"),
            ("power off", Action::Power(power::Choice::ShutDown), "power"),
            ("lock", Action::Lock, "lock"),
            ("sleep", Action::Power(power::Choice::Suspend), "moon"),
        ];
        for (typed, want, glyph) in cases {
            let (mut launcher, tokens) = many();
            launcher.typed(typed);
            assert_eq!(launcher.pick(None), Some(Pick::Act(want)), "{typed}");
            let entry = launcher.view().entry(0).unwrap().clone();
            assert_eq!(entry.picture, Picture::Shell(glyph), "{typed}");
            assert!(launcher.app_at(None, &tokens).is_none(), "{typed}");
        }
        assert_eq!(Action::Lock.name(), "lock");
        assert_eq!(Action::Power(power::Choice::ShutDown).name(), "shutdown");
    }

    #[test]
    fn an_open_app_is_marked_and_closing_forgets_everything() {
        let (mut launcher, _) = few();
        launcher.windows = vec!["foot".into()];
        let view = launcher.view();
        assert!(view.entry(1).unwrap().open);
        assert!(!view.entry(0).unwrap().open);
        // `true` starts and ends at once.
        let Some(Pick::Start(app)) = launcher.pick(Some(Part::Entry(1))) else {
            panic!("the second app");
        };
        assert!(launcher.run(&app));
        launcher.children[0].0.wait().unwrap();
        launcher.close();
        assert!(launcher.children.is_empty());
        assert_eq!(launcher.view().entries(), 0);
    }
}

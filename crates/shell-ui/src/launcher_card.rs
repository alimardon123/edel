//! The shell's side of the app menu (M5.3b, M8.110): its surface over the
//! panel's menu button, the keyboard and the pointer on it, and what each
//! part of it does. `launcher.rs` says what it knows, `launcher_look.rs` how
//! it looks. The surface, its buffers, the keyboard and the app list are
//! kept only while it is open.
//!
//! It opens over the menu button that was clicked, on that panel's screen,
//! and for Super over the first panel that has one. Its edges away from the
//! panel, and those with room beside them, resize it as they are dragged;
//! the size a person let go is kept in their state directory. Its other
//! shapes (M8.110e) lie in the middle of the panel, resized on both sides
//! alike, or large in the middle of the screen over the veil.
//!
//! The search bar (M8.110c) is the same menu, opened by a key of its own in
//! the middle of the screen the pointer is on, a fifth of the way down, and
//! as tall as what it found.

use edel::app_icons::Icons;
use edel::apps;
use edel::i18n::tr;
use edel::panel_edit::{self, FAVOURITES};
use edel::person_files;
use edel::places;
use edel::presets::{Edge, Style};
use edel::settings;
use edel::shortcuts;
use serde::{Deserialize, Serialize};
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::WlKeyboard;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::Shape;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, BTN_RIGHT, PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity};

use crate::apps_to_get;
use crate::clipboard::Item;
use crate::desktop_files_card::person_folder;
use crate::desktop_files_do;
use crate::launcher::{Action, Opening, Pick, Released};
use crate::launcher_look::{self as look, Form, Part, View};
use crate::popup::{self, Popup};
use crate::{
    DOCK_MARGIN, LAUNCHER, MARGIN, PointMenuKind, SEARCH, SETTINGS, Shell, a11y, desktop_menu,
    lock, messages, paint, power, power_rules, settings_texts,
};

/// The open menu: its surface, the keyboard, let go when it closes, and
/// where it lies.
pub struct Menu {
    popup: Popup<View>,
    keyboard: Option<WlKeyboard>,
    /// What screen readers read of it (M6.9).
    reader: a11y::Reader,
    /// The panel it hangs on (the first, for the search bar, which hangs on
    /// none), the card's left edge on that panel's screen, and the room it
    /// may take there.
    panel: usize,
    left: i32,
    room: (u32, u32),
    /// The edge being dragged.
    pull: Option<Pull>,
    /// The last press on it, which a drag starts from.
    serial: u32,
    /// The icons of kinds of files, once the person's files are read.
    file_icons: Option<Icons>,
}

impl Menu {
    pub fn surface(&self) -> &WlSurface {
        self.popup.surface.wl_surface()
    }

    pub fn serial(&self) -> u32 {
        self.serial
    }

    pub fn scale(&self) -> f32 {
        self.popup.scale()
    }

    /// The room round the card for its shadow.
    pub fn room(&self) -> u32 {
        self.popup.room()
    }
}

/// A search that a change of look closed: its shape, what was typed, and the
/// panel it hung on with its middle along it.
pub struct Searching {
    form: Form,
    query: String,
    panel: usize,
    centre: f32,
}

/// An edge of the menu being dragged: which (as `look::grip` says), where
/// the press was, and the card's left edge and size then.
#[derive(Clone, Copy)]
struct Pull {
    grip: (i32, bool),
    from: (f32, f32),
    left: i32,
    size: (u32, u32),
}

/// The sizes a person gave the menu, by its shape, as
/// [`places::MENU_SIZE`] holds them.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Sizes {
    #[serde(skip_serializing_if = "Option::is_none")]
    classic: Option<(u32, u32)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    centred: Option<(u32, u32)>,
}

impl Sizes {
    /// The size kept for `form`; none for one nobody resizes.
    fn of(&mut self, form: Form) -> Option<&mut Option<(u32, u32)>> {
        match form {
            Form::Classic => Some(&mut self.classic),
            Form::Centred => Some(&mut self.centred),
            Form::Large | Form::Bar | Form::Folder => None,
        }
    }

    /// What the person's state directory holds; a file that cannot be read
    /// is as none.
    fn read() -> Sizes {
        places::person_state_dir()
            .and_then(|dir| std::fs::read_to_string(dir.join(places::MENU_SIZE)).ok())
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self) {
        let Some(dir) = places::person_state_dir() else {
            return;
        };
        let text = toml::to_string(self).unwrap_or_default();
        if let Err(e) = edel::files::replace(&dir.join(places::MENU_SIZE), text.as_bytes()) {
            eprintln!("edel-shell-ui: {}", messages::menu_size_not_kept(e));
        }
    }
}

/// The pointer's shape over an edge `grip` (as `look::grip` says), the
/// menu's free edge its top when `up`.
fn shape_of(grip: Option<(i32, bool)>, up: bool) -> Shape {
    match (grip, up) {
        (None, _) => Shape::Default,
        (Some((0, _)), _) => Shape::NsResize,
        (Some((_, false)), _) => Shape::EwResize,
        (Some((side, true)), up) if (side > 0) == up => Shape::NeswResize,
        (Some(_), _) => Shape::NwseResize,
    }
}

impl Shell {
    /// Super: the menu opens over the first panel's menu button, else its
    /// search field, else at the first panel's start; or closes if open.
    pub fn toggle_launcher(&mut self) {
        let holds = |name: &str| {
            self.panels.iter().enumerate().find_map(|(i, panel)| {
                let j = panel.row.all().position(|w| w.name == name)?;
                Some((i, panel.places.get(j).copied()?))
            })
        };
        let (i, (left, width)) = holds("menu")
            .or_else(|| holds("search"))
            .unwrap_or_default();
        self.toggle_launcher_at(i, left + width / 2.0);
    }

    /// A click on a menu button, its middle `centre` logical pixels along
    /// panel `i`: the menu opens there, moves there from another panel's
    /// button, or closes.
    pub fn toggle_launcher_at(&mut self, i: usize, centre: f32) {
        let there = self.app_menu().map(|menu| menu.panel);
        self.close_launcher();
        if there != Some(i) {
            self.open_launcher(i, centre);
        }
    }

    /// A click on the folder `text` of `panels.pinned`, the cell `id`, at `x`
    /// logical pixels along panel `i` (M8.110f): its card opens over the
    /// cell, or closes.
    pub fn toggle_app_folder(&mut self, i: usize, x: f32, id: &str, text: String) {
        let open = self.menu.is_some() && self.launcher.alone() == Some(&text);
        self.close_launcher();
        if !open {
            let centre = self.app_cell(i, id).unwrap_or(x);
            self.ready_launcher(Form::Folder, Some(text));
            self.hang_launcher(i, centre, None);
        }
    }

    /// The search bar's key (M8.110c): opens it, in the app menu's place when
    /// that is open, or closes it.
    pub fn toggle_search(&mut self) {
        let open = self.menu.is_some() && self.launcher.form() == Form::Bar;
        self.close_launcher();
        if !open {
            self.open_search();
        }
    }

    /// The menu with something typed, as [`Shell::search_again`] opens it
    /// after a change of look: a switch in the results may have made it.
    pub fn searching(&self) -> Option<Searching> {
        let menu = self.menu.as_ref()?;
        let query = self.launcher.query();
        let (_, start) = self.panel_on_screen(menu.panel);
        let middle = menu.left as f32 + self.launcher.size().0 as f32 / 2.0;
        (!query.is_empty()).then(|| Searching {
            form: self.launcher.form(),
            query: query.to_string(),
            panel: menu.panel,
            centre: middle - start as f32,
        })
    }

    /// Opens the menu again as it `was`.
    pub fn search_again(&mut self, was: Searching) {
        match was.form {
            Form::Bar => self.open_search(),
            _ => self.open_launcher(was.panel, was.centre),
        }
        self.launcher.typed(&was.query);
        self.draw_launcher();
    }

    /// Whether the app menu is open in its large shape.
    pub fn large_menu_open(&self) -> bool {
        self.menu.is_some() && self.launcher.form() == Form::Large
    }

    /// The app menu, if it is open, not the search bar.
    fn app_menu(&self) -> Option<&Menu> {
        self.menu
            .as_ref()
            .filter(|_| !matches!(self.launcher.form(), Form::Bar | Form::Folder))
    }

    /// The size of panel `i`'s screen, logical pixels, and where along it the
    /// panel starts: a dock and a floating bar lie in its middle.
    pub fn panel_on_screen(&self, i: usize) -> ((i32, i32), i32) {
        let main = self.screen_size();
        let main = (main.0 as i32, main.1 as i32);
        let Some(panel) = self.panels.get(i) else {
            return (main, 0);
        };
        let size = panel
            .output
            .as_ref()
            .or(panel.entered.as_ref())
            .and_then(|output| self.outputs.info(output))
            .and_then(|info| info.logical_size)
            .unwrap_or(main);
        (size, ((size.0 - panel.width as i32) / 2).max(0))
    }

    /// How much of its screen's height panel `i` takes, with its gap.
    fn panel_takes(&self, i: usize) -> i32 {
        let Some(p) = self.panels.get(i) else {
            return 0;
        };
        let gap = match p.style {
            Style::Dock => DOCK_MARGIN,
            _ if p.floating => self.tokens.gap as i32,
            _ => 0,
        };
        paint::height(p.style, p.size, &self.tokens) as i32 + gap
    }

    /// The room a card has on panel `i`'s screen, beside the panels there
    /// and [`MARGIN`] from them and from the screen's sides.
    fn room_beside(&self, i: usize) -> (u32, u32) {
        let ((width, height), _) = self.panel_on_screen(i);
        let screen = |i: usize| {
            let panel = self.panels.get(i)?;
            panel.output.as_ref().or(panel.entered.as_ref())
        };
        let taken: i32 = (0..self.panels.len())
            .filter(|&k| screen(k) == screen(i))
            .map(|k| self.panel_takes(k))
            .sum();
        // Before the compositor has said how tall the screen is, any height.
        let height = if height > 0 {
            height - taken
        } else {
            look::SIZE.1 as i32 + 2 * MARGIN
        };
        let beside = |side: i32| (side - 2 * MARGIN).max(1) as u32;
        (beside(width), beside(height))
    }

    /// The search bar's top edge, from the top of the room `high` between the
    /// panels, [`MARGIN`] at each end not counted in it.
    fn search_top(high: u32) -> i32 {
        (high as i32 + 2 * MARGIN) / 5
    }

    /// Closes the other cards and tells the launcher what it needs to open.
    /// `folder` is the one shown alone.
    fn ready_launcher(&mut self, form: Form, folder: Option<String>) {
        self.close_styles();
        self.close_app_windows();
        self.close_in_use();
        self.close_quick();
        self.close_centre();
        self.close_tray_grid();
        let (machine, person) = settings_texts();
        let name = lock::person_name().unwrap_or_else(lock::user);
        let windows = self.toplevels.tasks().into_iter().map(|t| t.app_id);
        let keys = shortcuts::keys_in("open_search", [machine.as_deref(), person.as_deref()]);
        self.launcher.open(Opening {
            form,
            keys: keys.map(|k| k.to_string()).unwrap_or_default(),
            favourites: match folder {
                Some(folder) => vec![folder],
                None => panel_edit::favourites_applying(machine.as_deref(), person.as_deref()),
            },
            windows: windows.collect(),
            settings_pages: if self.quick_settings {
                let features = edel::places::found_shared(edel::features::DIR);
                edel::settings_rows::pages_in(&features)
            } else {
                Vec::new()
            },
            switches: self.search_switches(),
            chips: look::chips(&self.tokens, &mut self.text),
            recent: settings::flag("layout.recent_files", machine.as_deref(), person.as_deref())
                .unwrap_or(true),
            person: look::person(&name, &self.tokens, &mut self.text),
            flat: self.shadow_room() == 0,
        });
    }

    /// Reads the person's files on a thread of their own, so a slow disk
    /// holds nothing up, and shows them when they are there.
    fn read_person_files(&mut self) {
        let folders = [
            ("XDG_DOCUMENTS_DIR", "Documents"),
            ("XDG_DESKTOP_DIR", "Desktop"),
            ("XDG_DOWNLOAD_DIR", "Downloads"),
            ("XDG_PICTURES_DIR", "Pictures"),
            ("XDG_MUSIC_DIR", "Music"),
            ("XDG_VIDEOS_DIR", "Videos"),
        ];
        let theme = self.icons.theme().to_string();
        self.files_work(
            move || {
                let folders = folders.iter();
                let folders = folders.filter_map(|(key, name)| person_folder(key, name));
                let files = person_files::read(&folders.collect::<Vec<_>>(), person_files::MOST);
                (files, Icons::of_files(apps::data_dirs(), &theme))
            },
            |shell, (files, icons)| {
                let Some(menu) = &mut shell.menu else {
                    return;
                };
                eprintln!("edel-shell-ui: launcher read {} files", files.len());
                menu.file_icons = Some(icons);
                shell.launcher.set_files(files);
                shell.draw_launcher();
            },
        );
    }

    /// Looks for apps to get (M8.110b) once the typing rests.
    fn look_for_apps(&mut self) {
        let Some(words) = self.launcher.asks() else {
            return;
        };
        let timer = Timer::from_duration(apps_to_get::REST);
        let inserted = self
            .handle
            .insert_source(timer, move |_, _, shell: &mut Shell| {
                // More was typed since, which set a timer of its own.
                if shell.launcher.asks().as_ref() == Some(&words) {
                    shell.ask_for_apps(words.clone());
                }
                TimeoutAction::Drop
            });
        if let Err(e) = inserted {
            eprintln!("edel-shell-ui: {}", messages::desktop_files_stuck(e));
        }
    }

    /// Asks for the apps to get for `words`, one question at a time.
    fn ask_for_apps(&mut self, words: String) {
        self.launcher.asked();
        let asked = words.clone();
        self.files_work(
            move || apps_to_get::find(&asked),
            |shell, found| {
                eprintln!("edel-shell-ui: launcher found {} apps to get", found.len());
                shell.launcher.answered(words, found);
                if shell.menu.is_some() {
                    shell.draw_launcher();
                    shell.look_for_apps();
                }
            },
        );
    }

    /// Opens the search bar, with the keyboard. The compositor puts it on the
    /// screen the pointer is on, in the middle across.
    fn open_search(&mut self) {
        self.ready_launcher(Form::Bar, None);
        let (wide, high) = self.room_beside(0);
        let top = Self::search_top(high);
        let room = (wide, (high as i32 + MARGIN - top).max(1) as u32);
        self.launcher.fit(None, room, &self.tokens);
        let size = self.launcher.size();
        let scale = self.panels.first().map_or(1, |p| p.scale);
        let shadow = self.shadow_room();
        let Some(mut popup) = Popup::new(self, SEARCH, size, size, scale, shadow) else {
            self.launcher.close();
            return;
        };
        let card = look::card(Form::Bar, size, &self.tokens);
        popup.set_cards(vec![card], &self.compositor);
        popup.surface.set_anchor(Anchor::TOP);
        popup.surface.set_margin(top - shadow as i32, 0, 0, 0);
        let ((width, _), _) = self.panel_on_screen(0);
        let left = (width - size.0 as i32) / 2;
        self.hold_launcher(popup, 0, left, room);
    }

    /// Opens the menu over `centre` along panel `i`, with the keyboard.
    fn open_launcher(&mut self, i: usize, centre: f32) {
        let (machine, person) = settings_texts();
        let shape = edel::presets::menu_shape(machine.as_deref(), person.as_deref());
        let form = Form::from(shape);
        self.ready_launcher(form, None);
        let kept = Sizes::read().of(form).and_then(|size| *size);
        self.hang_launcher(i, centre, kept);
        // The menu button's tile lights while the menu is open.
        self.live.launcher = true;
        self.draw_all();
    }

    /// Hangs the menu over `centre` along panel `i`, as its shape hangs, in
    /// the size `kept`, or its own.
    fn hang_launcher(&mut self, i: usize, centre: f32, kept: Option<(u32, u32)>) {
        let form = self.launcher.form();
        let room = self.room_beside(i);
        self.launcher.fit(kept, room, &self.tokens);
        let size = self.launcher.size();
        let ((width, _), start) = self.panel_on_screen(i);
        let left = match form {
            Form::Classic | Form::Folder => popup::beside(size.0, width, start as f32 + centre),
            _ => (width - size.0 as i32) / 2,
        };
        let (scale, output) = self.panels.get(i).map_or((1, None), |p| {
            (p.scale, p.output.clone().or(p.entered.clone()))
        });
        let shadow = self.shadow_room();
        let output = output.as_ref();
        let Some(mut popup) = Popup::on(self, LAUNCHER, size, size, scale, shadow, output) else {
            self.launcher.close();
            return;
        };
        let card = look::card(form, size, &self.tokens);
        popup.set_cards(vec![card], &self.compositor);
        if form == Form::Large {
            // On no edge, the compositor puts it in the middle of the room
            // the panels leave.
            popup.surface.set_anchor(Anchor::empty());
            self.show_veil(false);
        } else {
            popup::hang_at(&popup.surface, self.panel_edge(i), left, 0, shadow);
        }
        self.hold_launcher(popup, i, left, room);
    }

    /// Shows `popup` as the open menu, with the keyboard.
    fn hold_launcher(&mut self, popup: Popup<View>, panel: usize, left: i32, room: (u32, u32)) {
        popup
            .surface
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        popup.surface.commit();
        let keyboard = self.grab_keyboard("launcher", Shell::launcher_key);
        self.menu = Some(Menu {
            popup,
            keyboard,
            reader: a11y::Reader::new(match self.launcher.form() {
                Form::Bar => tr("Search"),
                Form::Folder => tr("Folder"),
                _ => tr("Launcher"),
            }),
            panel,
            left,
            room,
            pull: None,
            serial: 0,
            file_icons: None,
        });
        if self.launcher.form() != Form::Folder {
            self.read_person_files();
        }
    }

    fn panel_edge(&self, i: usize) -> Edge {
        self.panels.get(i).map_or(Edge::Bottom, |p| p.edge)
    }

    /// Closes the menu and lets go of its keyboard, buffers and apps.
    pub fn close_launcher(&mut self) {
        // A name being typed is kept, as when a click beside it ends it.
        if let Some(list) = self.launcher.take_name() {
            self.save_favourites(list);
        }
        let Some(menu) = self.menu.take() else {
            return;
        };
        if let Some(keyboard) = &menu.keyboard {
            self.let_go(keyboard);
        }
        drop(menu);
        self.hide_veil();
        self.launcher.close();
        if std::mem::take(&mut self.live.launcher) {
            self.draw_all();
        }
        let name = self.launcher.form().name();
        eprintln!("edel-shell-ui: {name} hidden");
    }

    /// Draws the menu if what it shows changed.
    pub fn draw_launcher(&mut self) {
        let glass = self.glass();
        let Some(menu) = &mut self.menu else {
            return;
        };
        let form = self.launcher.form();
        if matches!(form, Form::Bar | Form::Folder) {
            // It grows and shrinks with what it finds or holds.
            self.launcher.fit(None, menu.room, &self.tokens);
            let size = self.launcher.size();
            let card = look::card(form, size, &self.tokens);
            menu.popup.set_cards(vec![card], &self.compositor);
            menu.popup.resize(size, &self.compositor);
        }
        let view = self.launcher.view();
        let (items, focus) = look::nodes(&view, &self.tokens);
        let (w, h) = view.size;
        menu.reader
            .update_focused((f64::from(w), f64::from(h)), items, focus);
        let Some(mut pixmap) = menu.popup.canvas(&view) else {
            return;
        };
        let scale = menu.popup.scale();
        look::paint(
            &mut pixmap,
            &view,
            &self.tokens,
            Some(&mut self.text),
            Some(&mut look::Pictures {
                apps: &mut self.icons,
                files: menu.file_icons.as_mut(),
            }),
            scale,
        );
        let places = look::places(&view, &self.tokens);
        menu.popup.set_blur(
            &self.compositor,
            glass,
            look::card(form, view.size, &self.tokens).radius,
        );
        let name = form.name();
        let moves = matches!(form, Form::Bar | Form::Folder) || view.folder.is_some();
        let first = menu.popup.show(view, &pixmap, &self.tokens, name, &self.qh);
        if first {
            let count = self.launcher.count();
            eprintln!("edel-shell-ui: {name} shown, {count} apps");
        }
        if first || moves {
            eprintln!("edel-shell-ui: {name} places at {}, {places}", menu.left);
        }
    }

    /// Whether `surface` is the open menu's.
    pub fn is_launcher(&self, surface: &WlSurface) -> bool {
        self.menu.as_ref().is_some_and(|m| m.popup.is(surface))
    }

    /// The menu's popup, for what every card's surface gets (`cards.rs`).
    pub fn launcher_popup(&mut self) -> Option<&mut Popup<View>> {
        self.menu.as_mut().map(|menu| &mut menu.popup)
    }

    /// Does what `part` of the menu does, else what the keyboard is on:
    /// starts the app, installs the website, shows the page, or closes the
    /// menu for one of the shell's own.
    fn launcher_pick(&mut self, part: Option<Part>) {
        let Some(pick) = self.launcher.pick(part) else {
            return;
        };
        let settings = |page: &[&str]| {
            let words = [SETTINGS].iter().chain(page);
            words.map(|w| w.to_string()).collect::<Vec<_>>()
        };
        match pick {
            Pick::Show(page) => {
                self.launcher.show(page);
                self.draw_launcher();
            }
            Pick::Folder(n) => {
                let keyboard = part.is_none();
                self.launcher.open_folder_at(n, keyboard, &self.tokens);
                self.draw_launcher();
            }
            Pick::Name => {
                self.launcher.name_folder(None, &self.tokens);
                self.draw_launcher();
            }
            Pick::Start(app) => {
                if self.launcher.run(&app) {
                    self.close_launcher();
                }
            }
            Pick::Get(id) => {
                eprintln!("edel-shell-ui: launcher shows {id} in the store");
                if self.launcher.get(&id) {
                    self.close_launcher();
                }
            }
            Pick::Install(url) => self.install_web_app(&url),
            Pick::Copy(text) => {
                self.close_launcher();
                if self.clipboard_give(Item::Text(text)) {
                    eprintln!("edel-shell-ui: launcher copied an answer");
                }
            }
            Pick::Switch(tile, on) => {
                self.toggle_tile(tile, on);
                self.launcher.set_switches(self.search_switches());
                self.draw_launcher();
            }
            Pick::Open(path) => {
                eprintln!("edel-shell-ui: launcher opens a file");
                self.close_launcher();
                let connection = self._portal.clone();
                self.files_ask(path, move |path| {
                    desktop_files_do::open(path, connection.as_ref())
                });
            }
            Pick::Setting(name) => {
                self.close_launcher();
                self.launcher
                    .spawn(&settings(&["--page", name]), "Settings");
            }
            Pick::Act(action) => self.launcher_action(action),
            Pick::Power => {
                eprintln!("edel-shell-ui: launcher power");
                self.open_quick_power(power::Choice::ShutDown);
            }
            Pick::Settings => {
                self.close_launcher();
                self.launcher.spawn(&settings(&[]), "Settings");
            }
            Pick::Person => {
                self.close_launcher();
                self.launcher
                    .spawn(&settings(&["--page", "users"]), "Settings");
            }
        }
    }

    /// Does what the launcher's system action asks (M5.3b): the launcher
    /// closes as it does when an app starts, then the screen locks, or the
    /// power list opens (Suspend locks first and then suspends, as the power
    /// button does), so a slip never loses work.
    fn launcher_action(&mut self, action: Action) {
        eprintln!("edel-shell-ui: launcher action {}", action.name());
        self.close_launcher();
        match action {
            Action::Lock => self.lock_screen(),
            Action::Power(power::Choice::Suspend) => self.act_power(power_rules::Do::Suspend),
            Action::Power(choice) => self.open_quick_power(choice),
        }
    }

    /// Makes `url` a web app of the person's (M6.4), starts it at once and
    /// closes the launcher; a failure says so and keeps the launcher open.
    fn install_web_app(&mut self, url: &str) {
        match edel::web_apps::add(url, None) {
            Ok(added) => {
                eprintln!("edel-shell-ui: web app {} added", added.name);
                let started = apps::read_all(&apps::dirs())
                    .into_iter()
                    .find(|app| app.id == added.id);
                self.close_launcher();
                if let Some(app) = started {
                    self.launcher.run(&app);
                }
            }
            Err(why) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    messages::web_app_not_added(url, format!("{why:#}"))
                );
            }
        }
    }

    /// The app on `part`, else the chosen one, gets its own menu (M8.53c):
    /// the launcher closes and the menu opens where the pointer is, `at` on
    /// the card, else over the app.
    fn launcher_app_menu(&mut self, part: Option<Part>, at: Option<(f32, f32)>) {
        let Some((id, place)) = self.launcher.app_at(part, &self.tokens) else {
            return self.launcher_file_menu(part, at);
        };
        let Some(menu) = &self.menu else {
            return;
        };
        let (x, y) = at.unwrap_or((place.x + place.w / 2.0, place.middle()));
        let (i, left) = (menu.panel, menu.left);
        let lift = self.launcher_lift(i, y);
        self.close_launcher();
        let (_, start) = self.panel_on_screen(i);
        let centre = left as f32 + x - start as f32;
        self.open_app_menu_at(i, centre, lift as i32, &id);
    }

    /// How far `y` on the card is from where the edge of a card that hangs
    /// from panel `i` lies.
    fn launcher_lift(&self, i: usize, y: f32) -> f32 {
        let (top, bottom) = match self.launcher.form() {
            Form::Classic | Form::Centred | Form::Folder => (0, self.launcher.size().1 as i32),
            Form::Large => {
                let high = self.room_beside(i).1 as i32;
                let top = (high - self.launcher.size().1 as i32) / 2;
                (top, high - top)
            }
            // The bar's card lies lower than a card hanging from a panel
            // above, and higher than one from a panel below.
            Form::Bar => {
                let high = self.room_beside(i).1;
                let top = Self::search_top(high) - MARGIN;
                (top, high as i32 - top)
            }
        };
        match self.panel_edge(i) {
            Edge::Top => top as f32 + y,
            Edge::Bottom => bottom as f32 - y,
        }
    }

    /// The menu of the file on `part` (M8.110), as [`launcher_app_menu`]
    /// opens an app's.
    ///
    /// [`launcher_app_menu`]: Shell::launcher_app_menu
    fn launcher_file_menu(&mut self, part: Option<Part>, at: Option<(f32, f32)>) {
        let file = self.launcher.file_at(part, &self.tokens);
        let (Some((path, folder, place)), Some(menu)) = (file, &self.menu) else {
            return;
        };
        let (x, y) = at.unwrap_or((place.x + place.w / 2.0, place.middle()));
        let (i, left) = (menu.panel, menu.left);
        let away = MARGIN + self.panel_takes(i) + self.launcher_lift(i, y) as i32;
        let ((_, high), _) = self.panel_on_screen(i);
        let down = match self.panel_edge(i) {
            Edge::Top => away,
            Edge::Bottom => high - away,
        };
        let origin = self.panels.get(i).and_then(|panel| {
            let output = panel.output.as_ref().or(panel.entered.as_ref())?;
            self.outputs.info(output)?.logical_position
        });
        let origin = origin.unwrap_or_default();
        let view = desktop_menu::found_view(folder, self.file_on_desktop(&path));
        self.close_launcher();
        self.found = Some(path);
        let (x, y) = (origin.0 + left + x as i32, origin.1 + down);
        self.open_point_menu(PointMenuKind::Found, view, x, y);
    }

    /// Does the row `id` of the menu of a file in the app menu.
    pub(crate) fn found_do(&mut self, id: &str) {
        let Some(path) = self.found.take() else {
            return;
        };
        let connection = self._portal.clone();
        match id {
            "open" => self.files_ask(path, move |path| {
                desktop_files_do::open(path, connection.as_ref())
            }),
            "open-with" => self.files_ask(path, move |path| {
                desktop_files_do::open_with(path, connection.as_ref())
            }),
            "show" => self.files_ask(path, move |path| {
                desktop_files_do::show(path, connection.as_ref())
            }),
            "copy" => self.clipboard_set_files(&[path], false),
            "copy-path" => self.clipboard_set_text(path.display().to_string()),
            "desktop" => self.desktop_toggle_file(path),
            _ => {}
        }
    }

    /// The favourites changed, by a drag here or a row of an app's menu:
    /// written to the person's `panels.favourites`, a default never (ADR-008),
    /// and shown at once.
    pub fn save_favourites(&mut self, list: Vec<String>) {
        let alone = self.launcher.alone().filter(|_| self.menu.is_some());
        if let Some(folder) = alone.cloned() {
            return self.save_app_folder(&folder, list);
        }
        eprintln!("edel-shell-ui: favourites {}", list.join(", "));
        let (machine, person) = settings_texts();
        let value = panel_edit::favourites_to_write(&list, machine.as_deref(), person.as_deref());
        match places::person_settings().map(|p| places::found(&p)) {
            Some(path) => {
                if let Err(e) = settings::write(&path, FAVOURITES, value.as_deref()) {
                    eprintln!(
                        "edel-shell-ui: {}",
                        messages::favourites_not_kept(format!("{e:#}"))
                    );
                }
            }
            None => eprintln!("edel-shell-ui: {}", messages::FAVOURITES_NO_HOME),
        }
        self.follow_favourites(list);
    }

    /// The folder of apps on the panel, open alone, is `now` this.
    fn save_app_folder(&mut self, folder: &str, now: Vec<String>) {
        let pins = self.pins.iter();
        let pins = pins.flat_map(|pin| match pin == folder {
            true => now.clone(),
            false => vec![pin.clone()],
        });
        let pins = pins.collect();
        self.save_pins(pins);
        self.launcher.set_favourites(now, &self.tokens);
        // The last app but one was taken out: it is a folder no more.
        if self.launcher.alone().is_none() {
            return self.close_launcher();
        }
        self.draw_launcher();
    }

    /// Shows `list` as the favourites while the menu is open.
    pub fn follow_favourites(&mut self, list: Vec<String>) {
        if self.app_menu().is_some() {
            self.launcher.set_favourites(list, &self.tokens);
            self.draw_launcher();
        }
    }

    /// A key while the menu is open: Escape closes; Return does what is chosen; the arrows, Tab, Page Up, Page Down, Home
    /// and End choose; Backspace erases, and text searches.
    pub fn launcher_key(&mut self, event: KeyEvent) {
        if self.menu.is_none() {
            return;
        }
        let tokens = &self.tokens;
        // A folder's name is typed before anything else is (M8.110f).
        if self.launcher.naming() {
            let typed = event.utf8.as_deref();
            let (shift, ctrl) = (self.shift, self.ctrl);
            if let Some(list) = self.launcher.name_key(event.keysym, typed, shift, ctrl) {
                self.save_favourites(list);
            }
            return self.draw_launcher();
        }
        match event.keysym {
            // An open folder closes first.
            Keysym::Escape => {
                if !self.launcher.leave_folder(tokens) {
                    return self.close_launcher();
                }
            }
            Keysym::F2 => {
                self.launcher.name_folder(None, tokens);
            }
            // The Menu key, or Shift+F10, opens the chosen app's own menu.
            Keysym::Menu => return self.launcher_app_menu(None, None),
            Keysym::F10 if self.shift => return self.launcher_app_menu(None, None),
            Keysym::Return | Keysym::KP_Enter => return self.launcher_pick(None),
            Keysym::Up => self.launcher.step(-1, tokens),
            Keysym::Down => self.launcher.step(1, tokens),
            Keysym::Left => self.launcher.side(-1, tokens),
            Keysym::Right => self.launcher.side(1, tokens),
            Keysym::Page_Up => self.launcher.leap(-1, tokens),
            Keysym::Page_Down => self.launcher.leap(1, tokens),
            Keysym::Home => self.launcher.end(false, tokens),
            Keysym::End => self.launcher.end(true, tokens),
            // Shift+Tab goes back (M6.9); the keymap may send it as Tab
            // with Shift held or as ISO_Left_Tab.
            Keysym::Tab => self.launcher.turn(popup::tab_step(self.shift), tokens),
            Keysym::ISO_Left_Tab => self.launcher.turn(popup::tab_step(true), tokens),
            Keysym::BackSpace if self.ctrl => self.launcher.erase_word(),
            Keysym::BackSpace => self.launcher.erase(),
            _ => {
                // Keys that type nothing (F-keys and the like) give "".
                if let Some(text) = event
                    .utf8
                    .filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
                {
                    self.launcher.typed(&text);
                }
            }
        }
        self.look_for_apps();
        self.draw_launcher();
    }

    /// The edge of the menu at `x`, `y` on the card, as `look::grip` says.
    fn launcher_grip(&self, x: f32, y: f32) -> Option<(i32, bool)> {
        let form = self.launcher.form();
        let menu = self
            .menu
            .as_ref()
            .filter(|_| matches!(form, Form::Classic | Form::Centred))?;
        let size = self.launcher.size();
        let ((width, _), _) = self.panel_on_screen(menu.panel);
        let free = (
            menu.left > MARGIN,
            menu.left + (size.0 as i32) < width - MARGIN,
        );
        let up = self.panel_edge(menu.panel) == Edge::Bottom;
        look::grip(size, x, y, free, up)
    }

    /// A pointer event on the menu.
    pub fn launcher_pointer(&mut self, event: &PointerEvent) {
        let Some(menu) = &self.menu else {
            return;
        };
        // From the card's corner, inside the shadow's room.
        let room = menu.popup.room() as f32;
        let (x, y) = (
            event.position.0 as f32 - room,
            event.position.1 as f32 - room,
        );
        let pull = menu.pull;
        match &event.kind {
            PointerEventKind::Enter { serial } => self.pointer_came(*serial),
            // The drag has the pointer from here on (`launcher_drag.rs`).
            PointerEventKind::Motion { .. } if self.app_drag.is_some() => {}
            PointerEventKind::Motion { .. } => {
                if let Some(pull) = pull {
                    return self.pull_launcher(pull, x, y);
                }
                let grip = self.launcher_grip(x, y);
                self.shape_launcher(grip);
                // An edge is no part of what lies beside it.
                let at = grip.is_none().then_some((x, y));
                self.launcher.pointed(at, &self.tokens);
                self.app_drag_begin();
                self.draw_launcher();
            }
            PointerEventKind::Leave { .. } if pull.is_none() => {
                self.launcher.pointed(None, &self.tokens);
                self.draw_launcher();
            }
            // The wheel goes notch by notch, a touchpad by its own pixels.
            PointerEventKind::Axis { vertical, .. } => {
                let notches = match (vertical.value120, vertical.discrete) {
                    (0, notches) => notches as f32,
                    (parts, _) => parts as f32 / 120.0,
                };
                let far = vertical.absolute as f32;
                self.launcher.scrolled(notches, far, &self.tokens);
                self.launcher.pointed(Some((x, y)), &self.tokens);
                self.draw_launcher();
            }
            PointerEventKind::Press { button, serial, .. } if *button == BTN_LEFT => {
                let grip = self.launcher_grip(x, y);
                let size = self.launcher.size();
                if let Some(menu) = &mut self.menu {
                    menu.serial = *serial;
                }
                if let (Some(grip), Some(menu)) = (grip, &mut self.menu) {
                    menu.pull = Some(Pull {
                        grip,
                        from: (x, y),
                        left: menu.left,
                        size,
                    });
                } else {
                    self.launcher.pressed(x, y, &self.tokens);
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                if pull.is_some() {
                    return self.launcher_pulled();
                }
                match self.launcher.released(x, y, &self.tokens) {
                    Released::On(part) => self.launcher_pick(Some(part)),
                    Released::List(list) => self.save_favourites(list),
                    Released::Nothing => {}
                }
                self.draw_launcher();
            }
            // An app's own menu (M8.53c), as on the panel.
            PointerEventKind::Press { button, .. } if *button == BTN_RIGHT => {
                let part = self.launcher.at(x, y, &self.tokens);
                if part.is_some() {
                    self.launcher_app_menu(part, Some((x, y)));
                }
                // A folder's own is its name.
                if self.launcher.is_folder(part) {
                    self.launcher.name_folder(part, &self.tokens);
                    self.draw_launcher();
                }
            }
            _ => {}
        }
    }

    /// The pointer takes the shape of the edge under it.
    fn shape_launcher(&mut self, grip: Option<(i32, bool)>) {
        let Some(menu) = &self.menu else {
            return;
        };
        let up = self.panel_edge(menu.panel) == Edge::Bottom;
        self.set_pointer_shape(shape_of(grip, up));
    }

    /// The pointer came onto another surface of ours: the arrow is back,
    /// when an edge of the menu had changed it.
    pub fn pointer_came(&mut self, serial: u32) {
        self.pointer_serial = serial;
        self.set_pointer_shape(Shape::Default);
    }

    /// Gives the pointer `shape` over the surface it is on, where the
    /// compositor lets a program choose one.
    fn set_pointer_shape(&mut self, shape: Shape) {
        if shape == self.pointer_shape {
            return;
        }
        self.pointer_shape = shape;
        if let (Some(shapes), Some(pointer)) = (&self.pointer_shapes, &self.pointer) {
            let device = shapes.get_shape_device(pointer, &self.qh);
            device.set_shape(self.pointer_serial, shape);
            device.destroy();
        }
    }

    /// The dragged edge follows the pointer, now at `x`, `y` from where the
    /// card's corner was at the press: the card takes the size it asks for,
    /// inside its room and never under its least, the other edges still.
    fn pull_launcher(&mut self, pull: Pull, x: f32, y: f32) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        let edge = self.panels.get(menu.panel).map_or(Edge::Bottom, |p| p.edge);
        let (side, away) = pull.grip;
        let (dx, dy) = ((x - pull.from.0) as i32, (y - pull.from.1) as i32);
        let up = edge == Edge::Bottom;
        let form = self.launcher.form();
        // A menu in the middle of its panel grows on both sides alike.
        let centred = form == Form::Centred;
        let wide = pull.size.0 as i32 + side * dx * if centred { 2 } else { 1 };
        let tall = match (away, up) {
            (false, _) => 0,
            (true, true) => -dy,
            (true, false) => dy,
        } + pull.size.1 as i32;
        // The edge that stays, and how far the other can go from it.
        let right = pull.left + pull.size.0 as i32;
        let most = if centred {
            menu.room.0 as i32
        } else if side < 0 {
            right - MARGIN
        } else {
            menu.room.0 as i32 + MARGIN - pull.left
        };
        let asked = (wide.clamp(1, most.max(1)) as u32, tall.max(1) as u32);
        self.launcher.fit(Some(asked), menu.room, &self.tokens);
        let size = self.launcher.size();
        menu.left = if centred {
            pull.left + (pull.size.0 as i32 - size.0 as i32) / 2
        } else if side < 0 {
            right - size.0 as i32
        } else {
            pull.left
        };
        let cards = vec![look::card(form, size, &self.tokens)];
        popup::hang_at(&menu.popup.surface, edge, menu.left, 0, menu.popup.room());
        menu.popup.resize(size, &self.compositor);
        menu.popup.set_cards(cards, &self.compositor);
    }

    /// The dragged edge was let go: the size is kept for the next time.
    fn launcher_pulled(&mut self) {
        if let Some(menu) = &mut self.menu {
            menu.pull = None;
        }
        let (w, h) = self.launcher.size();
        eprintln!("edel-shell-ui: launcher sized {w}x{h}");
        let mut sizes = Sizes::read();
        if let Some(size) = sizes.of(self.launcher.form()) {
            *size = Some((w, h));
        }
        sizes.write();
        self.draw_launcher();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_size_reads_back_and_a_broken_file_is_as_none() {
        let sizes = Sizes {
            classic: Some((820, 640)),
            centred: None,
        };
        let text = toml::to_string(&sizes).unwrap();
        assert_eq!(text.trim(), "classic = [820, 640]");
        let back: Sizes = toml::from_str(&text).unwrap();
        assert_eq!(back.classic, Some((820, 640)));
        assert!(toml::from_str::<Sizes>("classic = \"big\"").is_err());
        assert!(toml::from_str::<Sizes>("").unwrap().classic.is_none());
    }

    #[test]
    fn an_edge_shows_the_way_it_goes() {
        assert_eq!(shape_of(None, true), Shape::Default);
        assert_eq!(shape_of(Some((0, true)), true), Shape::NsResize);
        assert_eq!(shape_of(Some((1, false)), true), Shape::EwResize);
        // The top right corner over a panel at the bottom, and its mirror.
        assert_eq!(shape_of(Some((1, true)), true), Shape::NeswResize);
        assert_eq!(shape_of(Some((-1, true)), true), Shape::NwseResize);
        assert_eq!(shape_of(Some((1, true)), false), Shape::NwseResize);
        assert_eq!(shape_of(Some((-1, true)), false), Shape::NeswResize);
    }
}

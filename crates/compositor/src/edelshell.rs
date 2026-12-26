//! `edel-shell-v1` (roadmap M5.3), our private protocol between the
//! compositor and shell-ui, from `protocols/edel-shell-v1.xml`: what the
//! standard protocols do not carry. Today the shown workspace's policy,
//! sent when shell-ui binds and whenever it changes (`sync_shell`, run
//! with the state file), for the panel's layout toggle; `toggle_policy`,
//! which switches it as Super+Y does; the launcher's key (M5.3b) and the
//! tray's key (M5.9h), which show or hide shell-ui's grids, and the
//! settings files' changes (M5.9h), which shell-ui reads again;
//! which shows or hides shell-ui's launcher; and the window switcher's
//! titles and its end (M5.3c), which shell-ui draws; and the keyboard's
//! layouts and the one in use (M5.9f), for the layout indicator, with the
//! request that goes to the next one; the battery, which shell-ui reads and
//! tells us (M7.7c), and whether a game plays, which shell-ui is told so its
//! timers stop behind one. Any client may
//! bind it, as with the workspace protocol: a narrower rule waits for a
//! client the person did not start.

use std::cell::RefCell;

use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
};

use smithay::desktop::Window;
use smithay::utils::{Logical, Point, Rectangle};

use crate::decoration::title;
use crate::state::Edel;

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    missing_docs,
    unused_imports
)]
pub mod protocol {
    use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::server::*;
    use smithay::reexports::wayland_server;
    use wayland_server::protocol::*;
    pub mod __interfaces {
        use smithay::reexports::wayland_protocols_wlr::foreign_toplevel::v1::server::__interfaces::*;
        use smithay::reexports::wayland_server::backend as wayland_backend;
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("protocols/edel-shell-v1.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_server_code!("protocols/edel-shell-v1.xml");
}

use protocol::edel_shell_v1::{self, EdelShellV1};

/// Every bound link, with what it was last told.
#[derive(Default)]
pub struct Links(RefCell<Vec<(EdelShellV1, Told)>>);

/// What a link was last told: the policy, and the keyboard's layouts and
/// the one in use (M5.9f), `None` until it was told them.
#[derive(Default)]
pub struct Told {
    policy: String,
    keyboard: Option<(String, u32)>,
    /// Whether a game plays on every screen (M7.7c).
    playing: bool,
    /// Whether a game plays on some screen (M7.7b).
    game: bool,
    /// Whether touch mode is on (M9.6).
    touch: bool,
}

/// Offers `edel_shell_v1` to every client.
pub fn create_global(display: &DisplayHandle) {
    display.create_global::<Edel, EdelShellV1, ()>(1, ());
}

impl Edel {
    /// Tells each link the shown workspace's policy if it changed, and
    /// whether a game plays on every screen (M7.7c), so its timers stop
    /// behind it, and on some screen (M7.7b), so it asks for full power,
    /// and whether touch mode is on (M9.6).
    pub fn sync_shell(&self) {
        let Ok(mut links) = self.links.0.try_borrow_mut() else {
            return;
        };
        links.retain(|(link, _)| link.is_alive());
        let now = self.desks.layout().name();
        let playing = self.playing_everywhere();
        let game = self.playing();
        let touch = self.tablet_mode;
        for (link, told) in links.iter_mut() {
            if told.policy != now {
                link.policy(now.to_string());
                told.policy = now.to_string();
            }
            if told.playing != playing {
                link.playing(u32::from(playing));
                told.playing = playing;
            }
            if told.game != game {
                link.game(u32::from(game));
                told.game = game;
            }
            if told.touch != touch {
                link.touch_mode(u32::from(touch));
                told.touch = touch;
            }
        }
    }

    /// Tells each link the keyboard's layouts and the one in use, if they
    /// changed since it was last told (M5.9f). The layouts are xkb's
    /// names for `region.keyboard`, empty when nothing is set or it does
    /// not parse, as `apply_layout` keeps the layout in use then.
    pub fn tell_keyboard(&mut self) {
        let Some(keyboard) = self.seat.get_keyboard() else {
            return;
        };
        let written = self.settings.keyboard.as_deref().unwrap_or_default().trim();
        let layouts = match edel::keyboard::parse(written) {
            Ok(parsed) if !written.is_empty() => edel::keyboard::xkb_names(&parsed).0,
            _ => String::new(),
        };
        let active = keyboard.with_xkb_state(self, |context| {
            let xkb = context.xkb().lock().ok()?;
            Some(xkb.active_layout().0)
        });
        let now = (layouts, active.unwrap_or(0));
        let Ok(mut links) = self.links.0.try_borrow_mut() else {
            return;
        };
        links.retain(|(link, _)| link.is_alive());
        for (link, told) in links.iter_mut() {
            if told.keyboard.as_ref() != Some(&now) {
                link.keyboard(now.0.clone(), now.1);
                told.keyboard = Some(now.clone());
            }
        }
    }
}

impl Links {
    /// Whether shell-ui, or any client, holds the link.
    pub fn any(&self) -> bool {
        self.0.borrow().iter().any(|(link, _)| link.is_alive())
    }

    /// Tells each link to open the desktop's menu at `x`, `y` (M8.107).
    pub fn show_desktop_menu(&self, x: i32, y: i32) {
        for (link, _) in self.0.borrow().iter() {
            if link.is_alive() {
                link.desktop_menu(x, y);
            }
        }
    }

    /// Tells each link the desktop's selection rectangle (M8.51), and
    /// whether it is the last one.
    pub fn show_desktop_box(&self, rect: Rectangle<i32, Logical>, done: bool) {
        for (link, _) in self.0.borrow().iter() {
            if link.is_alive() {
                let (loc, size) = (rect.loc, rect.size);
                link.desktop_box(loc.x, loc.y, size.w, size.h, u32::from(done));
            }
        }
    }

    /// Tells each link to open the window menu at `x`, `y` (M8.60).
    pub fn show_window_menu(&self, x: i32, y: i32, maximized: bool) {
        for (link, _) in self.0.borrow().iter() {
            if link.is_alive() {
                link.window_menu(x, y, u32::from(maximized));
            }
        }
    }

    /// Sends shell-ui's ping with `serial` to the links of the client with
    /// `pid` (M8.56). Whether one was sent: none while shell-ui has not
    /// bound yet, so an unbound shell-ui is not taken for a hung one.
    pub fn ping_shell(&self, display: &DisplayHandle, pid: u32, serial: u32) -> bool {
        let mut sent = false;
        for (link, _) in self.0.borrow().iter() {
            if !link.is_alive() {
                continue;
            }
            let Some(client) = link.client() else {
                continue;
            };
            if client
                .get_credentials(display)
                .is_ok_and(|credentials| credentials.pid == pid as i32)
            {
                link.ping(serial);
                sent = true;
            }
        }
        sent
    }
}

impl Edel {
    /// The window menu (M8.60) opens for `window` at `at`, in the global
    /// logical space: the window takes the keyboard, the menu opens there
    /// in shell-ui, and its choice acts on `window` (`window_menu_chose`).
    /// A right click on our title bar and a window's own request both come
    /// here.
    pub fn open_window_menu(&mut self, window: &Window, at: Point<i32, Logical>) {
        self.focus(window);
        eprintln!(
            "edel-compositor: window menu asked for {} at {},{}",
            title(window),
            at.x,
            at.y
        );
        let maximized = self.is_maximized(window);
        self.window_menu = Some(window.clone());
        self.links.show_window_menu(at.x, at.y, maximized);
    }

    /// Does what the window menu's row `choice` says to its window: the
    /// same as the title bar's buttons and the shortcuts (M8.60). Shell-ui
    /// holds the keyboard while its menu is open, so the window is the one
    /// the menu opened for, not the focused one.
    pub fn window_menu_chose(&mut self, choice: &str) {
        let Some(window) = self.window_menu.take().or_else(|| self.focused_window()) else {
            return;
        };
        if !window.toplevel().is_some_and(|t| t.alive()) {
            return;
        }
        match choice {
            "minimize" => self.minimize(&window),
            "maximize" => self.toggle_maximized(&window),
            "fullscreen" => self.toggle_fullscreen(&window),
            // The shortcuts move the focused window, so the menu's one
            // takes the focus first (M8.60b).
            "next_workspace" | "previous_workspace" => {
                self.focus(&window);
                self.move_to_neighbour(choice == "next_workspace");
            }
            "close" => self.close(&window),
            _ => {}
        }
    }

    /// Tells each link that the app with `app_id` does not respond, or
    /// answers again (M8.53b).
    pub fn tell_not_responding(&self, app_id: &str, stuck: bool) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.not_responding(app_id.to_string(), u32::from(stuck));
            }
        }
    }

    /// The switcher's titles, the chosen one marked (M5.3c).
    pub fn show_switcher(&self, titles: &str, chosen: u32) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.switcher(titles.to_string(), chosen);
            }
        }
    }

    pub fn hide_switcher(&self) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.switcher_hide();
            }
        }
    }

    /// A volume or brightness key (M5.9c): shell-ui changes the level and
    /// shows it.
    pub fn media_key(&self, name: &str) {
        eprintln!("edel-compositor: media key {name}");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.media_key(name.to_string());
            }
        }
    }

    /// The lid moved (M7.8): shell-ui does what `power.lid_close` says
    /// when it closes.
    pub fn tell_lid(&self, closed: bool) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.lid(u32::from(closed));
            }
        }
    }

    /// Game mode went on or off (M7.7): shell-ui shows it.
    pub fn tell_game_mode(&self, on: bool) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.game_mode(u32::from(on));
            }
        }
    }

    /// Super+V (M7.13): shell-ui opens its clipboard history, or closes it.
    pub fn show_clipboard(&self) {
        eprintln!("edel-compositor: clipboard history");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.clipboard();
            }
        }
    }

    /// The Undo bar's key: shell-ui undoes what Done just changed, when its
    /// Undo bar shows, and does nothing otherwise.
    pub fn undo_change(&self) {
        eprintln!("edel-compositor: undo desktop change");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.undo();
            }
        }
    }

    /// The launcher's key: shell-ui shows its launcher, or hides it.
    pub fn show_launcher(&self) {
        eprintln!("edel-compositor: launcher");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.launcher();
            }
        }
    }

    /// The search bar's key (M8.110c): shell-ui shows it, or hides it.
    pub fn show_search(&self) {
        eprintln!("edel-compositor: search");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.search();
            }
        }
    }

    /// The tray's key (M5.9h): shell-ui opens the grid of the apps behind
    /// the tray's arrow, or closes it.
    pub fn show_tray(&self) {
        eprintln!("edel-compositor: tray");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.tray();
            }
        }
    }

    /// The tiling styles' key (M6.9): shell-ui opens the layout button's
    /// menu of styles with the keyboard on it, or closes it.
    pub fn show_styles(&self) {
        eprintln!("edel-compositor: styles");
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.styles();
            }
        }
    }

    /// The settings files changed (M5.9h): every link reads them again, as
    /// the tray's list is read when the tray changes. Nothing is logged,
    /// as it happens at every change.
    /// Super+L (M5.10): shell-ui locks the screen. Whether a link heard it.
    pub fn tell_lock(&self) -> bool {
        let mut told = false;
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.lock();
                told = true;
            }
        }
        if told {
            eprintln!("edel-compositor: lock asked for");
        }
        told
    }

    pub fn tell_settings(&self) {
        for (link, _) in self.links.0.borrow().iter() {
            if link.is_alive() {
                link.settings();
            }
        }
    }
}

impl GlobalDispatch<EdelShellV1, ()> for Edel {
    /// Hidden from sandboxed apps: only the shell's (M5.22).
    fn can_view(client: Client, _: &()) -> bool {
        crate::sandbox::shell_may(&client)
    }

    fn bind(
        state: &mut Edel,
        _: &DisplayHandle,
        _: &Client,
        resource: New<EdelShellV1>,
        _: &(),
        data_init: &mut DataInit<'_, Edel>,
    ) {
        let link = data_init.init(resource, ());
        // A locked session whose lock screen went with the last shell-ui
        // is locked again by this one (M5.10).
        if state.lock_orphaned() {
            link.lock();
        }
        state.links.0.borrow_mut().push((link, Told::default()));
        state.sync_shell();
        state.tell_keyboard();
    }
}

impl Dispatch<EdelShellV1, ()> for Edel {
    fn request(
        state: &mut Edel,
        _: &Client,
        _: &EdelShellV1,
        request: edel_shell_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, Edel>,
    ) {
        match request {
            edel_shell_v1::Request::TogglePolicy => state.toggle_tiling(),
            edel_shell_v1::Request::OpenTerminal => state.open_terminal(),
            edel_shell_v1::Request::NextKeyboardLayout => state.next_keyboard_layout(),
            edel_shell_v1::Request::ToggleOverview => state.toggle_overview(),
            edel_shell_v1::Request::Paste => state.paste(),
            edel_shell_v1::Request::AppsTold => state.look_told(),
            edel_shell_v1::Request::SettingsFollowed => state.look_followed(),
            edel_shell_v1::Request::OnBattery { on } => state.battery_changed(on != 0),
            edel_shell_v1::Request::Saver { on } => state.saver_changed(on != 0),
            edel_shell_v1::Request::ScreensOff => state.screens_off_asked(),
            edel_shell_v1::Request::ForceQuit { app_id } => state.force_quit(&app_id),
            edel_shell_v1::Request::Starting { app_id } => state.app_starting(&app_id),
            edel_shell_v1::Request::WindowMenuChose { choice } => {
                state.window_menu_chose(&choice);
            }
            edel_shell_v1::Request::MoveWorkspace { from, to } => {
                state.move_workspace(from as usize, to as usize);
            }
            edel_shell_v1::Request::WindowPicture {
                surface,
                toplevel,
                x,
                y,
                width,
                height,
            } => {
                if let Some(window) = state.window_of_handle(&toplevel) {
                    let place = Rectangle::new((x, y).into(), (width, height).into());
                    state.picture_told(surface, window, place);
                }
            }
            edel_shell_v1::Request::Peek { toplevel } => {
                let window = toplevel.and_then(|t| state.window_of_handle(&t));
                state.peek_at(window);
            }
            // shell-ui answered the ping (M8.56).
            edel_shell_v1::Request::Pong { serial } if state.shell_ui.ping == Some(serial) => {
                state.shell_ui.ping = None;
            }
            _ => {}
        }
    }

    fn destroyed(
        state: &mut Edel,
        _: smithay::reexports::wayland_server::backend::ClientId,
        resource: &EdelShellV1,
        _: &(),
    ) {
        state
            .links
            .0
            .borrow_mut()
            .retain(|(link, _)| link != resource);
    }
}

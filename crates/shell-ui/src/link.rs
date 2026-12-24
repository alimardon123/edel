//! shell-ui's end of `edel-shell-v1` (roadmap M5.3), the compositor's
//! private protocol (`crates/compositor/protocols/edel-shell-v1.xml`):
//! the shown workspace's policy, for the layout toggle, and the request
//! that switches it; the launcher's key (M5.3b); the window
//! switcher's titles and its end (M5.3c); and the keyboard's layouts and
//! the one in use, for the layout indicator, with the request for the
//! next one (M5.9f); the tray's key, which opens the tray's grid
//! with the keyboard (M5.9h); and the settings files' changes, which
//! shell-ui reads again (M5.9h); a game playing on every screen, which
//! pauses the timers (M7.7c), and the battery's state, which the request
//! tells the compositor (M7.7c). Without it (another compositor) the
//! toggle shows nothing and only the menu button opens the launcher.

use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::client::Proxy as _;
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::ZwlrForeignToplevelHandleV1;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};

use crate::Shell;

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    missing_docs,
    unused_imports
)]
pub mod protocol {
    use smithay_client_toolkit::reexports::client as wayland_client;
    use wayland_client::protocol::*;
    pub mod __interfaces {
        use smithay_client_toolkit::reexports::client::backend as wayland_backend;
        use smithay_client_toolkit::reexports::client::protocol::__interfaces::*;
        use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::__interfaces::*;
        wayland_scanner::generate_interfaces!("../compositor/protocols/edel-shell-v1.xml");
    }
    use self::__interfaces::*;
    use smithay_client_toolkit::reexports::protocols_wlr::foreign_toplevel::v1::client::*;
    wayland_scanner::generate_client_code!("../compositor/protocols/edel-shell-v1.xml");
}

use protocol::edel_shell_v1::{self, EdelShellV1};

#[derive(Clone, Default)]
pub struct Link(Option<EdelShellV1>);

impl Link {
    /// Apps were told the look the settings choose; sent at once, as the
    /// panels are drawn next and the apps may draw before them.
    pub fn apps_told(&self) {
        if let Some(link) = &self.0 {
            link.apps_told();
            if let Some(backend) = link.backend().upgrade() {
                let _ = backend.flush();
            }
        }
    }

    pub fn bind(globals: &GlobalList, qh: &QueueHandle<Shell>) -> Link {
        let link = globals.bind(qh, 1..=1, Events).ok();
        if link.is_none() {
            eprintln!("edel-shell-ui: the compositor offers no edel_shell_v1, so no layout toggle");
        }
        Link(link)
    }

    /// Asks for the shown workspace's other policy, as Super+Y.
    pub fn toggle_policy(&self) {
        if let Some(link) = &self.0 {
            link.toggle_policy();
        }
    }

    /// Asks for the keyboard's next layout, as Super+Space (M5.9f).
    pub fn next_keyboard_layout(&self) {
        if let Some(link) = &self.0 {
            link.next_keyboard_layout();
        }
    }

    /// Asks for the overview, or to leave it, as Super+W (M5.2j-b): a click
    /// on the switcher's lit workspace.
    pub fn toggle_overview(&self) {
        if let Some(link) = &self.0 {
            link.toggle_overview();
        }
    }

    /// Asks the compositor to paste the selection into the window under
    /// the clipboard history, which just set it (M7.13).
    pub fn paste(&self) {
        if let Some(link) = &self.0 {
            link.paste();
        }
    }

    /// Asks for workspace `from` to move to place `to`, as a drag of its
    /// switcher button does (M5.2p).
    pub fn move_workspace(&self, from: usize, to: usize) {
        if let Some(link) = &self.0 {
            link.move_workspace(from as u32, to as u32);
        }
    }

    /// Tells the compositor whether the machine runs on its battery, so it
    /// need not read the power supply itself (M7.7c).
    pub fn on_battery(&self, on: bool) {
        if let Some(link) = &self.0 {
            link.on_battery(u32::from(on));
        }
    }

    /// Tells the compositor whether the battery saver is on, so it draws at
    /// most the Lite tier (M8.31).
    pub fn saver(&self, on: bool) {
        if let Some(link) = &self.0 {
            link.saver(u32::from(on));
        }
    }

    /// Tells the compositor the app with desktop file id `app_id` is
    /// starting, for the busy pointer (M8.52c).
    pub fn starting(&self, app_id: &str) {
        if let Some(link) = &self.0 {
            link.starting(app_id.to_string());
        }
    }

    /// Asks the compositor to end the app whose windows have `app_id`,
    /// which it found not responding (M8.53b).
    pub fn force_quit(&self, app_id: &str) {
        if let Some(link) = &self.0 {
            link.force_quit(app_id.to_string());
        }
    }

    /// Asks the compositor to do the window menu's row `choice` (M8.60) to
    /// the window the menu opened for: minimize, maximize, fullscreen or
    /// close.
    pub fn window_menu_chose(&self, choice: &str) {
        if let Some(link) = &self.0 {
            link.window_menu_chose(choice.to_string());
        }
    }

    /// Asks the compositor to open the person's terminal, as Super+T does,
    /// for the desktop's menu (M8.107).
    pub fn open_terminal(&self) {
        if let Some(link) = &self.0 {
            link.open_terminal();
        }
    }

    /// Whether the compositor can draw a window's picture on a card: the
    /// link is bound (M8.107).
    pub fn can_picture(&self) -> bool {
        self.0.is_some()
    }

    /// Asks the compositor to draw the window `hand`'s picture at the place
    /// `(x, y, width, height)` logical pixels on the card's `surface`; a zero
    /// size takes it away (M8.107).
    pub fn window_picture(
        &self,
        surface: &WlSurface,
        hand: &ZwlrForeignToplevelHandleV1,
        (x, y, width, height): (i32, i32, i32, i32),
    ) {
        if let Some(link) = &self.0 {
            link.window_picture(surface, hand, x, y, width, height);
        }
    }

    /// Asks the compositor to show the window `hand` over the others for a
    /// moment, as the person points at its picture; `None` ends it (M8.107).
    pub fn peek(&self, hand: Option<&ZwlrForeignToplevelHandleV1>) {
        if let Some(link) = &self.0 {
            link.peek(hand);
        }
    }

    /// Asks the compositor to turn every screen off until the next input,
    /// after nobody used the machine for `power.screen_off_minutes` (M7.16b).
    pub fn screens_off(&self) {
        if let Some(link) = &self.0 {
            link.screens_off();
        }
    }
}

/// The link's user data: its events change what the panel shows.
pub struct Events;

impl Dispatch2<EdelShellV1, Shell> for Events {
    fn event(
        &self,
        shell: &mut Shell,
        link: &EdelShellV1,
        event: edel_shell_v1::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
        match event {
            // Answered here, in the handler, so a stuck loop does not
            // answer (M8.56).
            edel_shell_v1::Event::Ping { serial } => link.pong(serial),
            edel_shell_v1::Event::Policy { name } => {
                shell.live.policy = name;
                shell.draw_all();
            }
            edel_shell_v1::Event::Keyboard { layouts, active } => {
                shell.live.keyboard = (
                    layouts
                        .split(',')
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string)
                        .collect(),
                    active as usize,
                );
                shell.draw_all();
            }
            edel_shell_v1::Event::Launcher => shell.toggle_launcher(),
            edel_shell_v1::Event::Search => shell.toggle_search(),
            edel_shell_v1::Event::Switcher { titles, chosen } => {
                shell.show_switcher(crate::switcher::View::from_event(&titles, chosen));
            }
            edel_shell_v1::Event::SwitcherHide => shell.hide_switcher(),
            edel_shell_v1::Event::MediaKey { key } => shell.media_key(&key),
            edel_shell_v1::Event::Tray => shell.tray_key_pressed(),
            edel_shell_v1::Event::Styles => shell.styles_key_pressed(),
            edel_shell_v1::Event::Settings => {
                shell.settings_changed();
                link.settings_followed();
            }
            edel_shell_v1::Event::Lock => shell.lock_screen(),
            edel_shell_v1::Event::Lid { closed } => shell.lid(closed != 0),
            edel_shell_v1::Event::GameMode { on } => shell.game_mode(on != 0),
            edel_shell_v1::Event::TouchMode { on } => {
                if let Some(connection) = &shell._portal {
                    crate::portal::follow_touch(connection, on != 0);
                }
            }
            edel_shell_v1::Event::Playing { on } => shell.playing_changed(on != 0),
            edel_shell_v1::Event::Game { on } => shell.game_changed(on != 0),
            edel_shell_v1::Event::Clipboard => shell.clipboard_key_pressed(),
            edel_shell_v1::Event::Undo => shell.undo_key_pressed(),
            edel_shell_v1::Event::NotResponding { app_id, stuck } => {
                shell.not_responding(app_id, stuck != 0)
            }
            edel_shell_v1::Event::WindowMenu { x, y, maximized } => {
                shell.window_menu_shown(x, y, maximized != 0)
            }
            edel_shell_v1::Event::DesktopMenu { x, y } => shell.desktop_menu_shown(x, y),
            edel_shell_v1::Event::DesktopBox {
                x,
                y,
                width,
                height,
                done,
            } => shell.files_boxed((x, y, width, height), done != 0),
        }
    }
}

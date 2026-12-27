//! Apps' own pop-ups (xdg_popup): menus, drop-downs, right-click menus,
//! completion lists and tooltips. A pop-up shows only once the compositor
//! has answered it with a configure, so each one gets its place on the
//! first commit, kept on the screens its window is on and off the panel (the
//! positioner's own rules for sliding and flipping, `unconstrained`). A menu
//! that asks for a grab gets the keyboard and the pointer until it closes: a
//! click anywhere else closes every pop-up of the chain (`popup_done`), as on
//! every other desktop, and keys go to the open menu. The panel lies over
//! every menu, and a long one had its last rows under it until M8.118.
//!
//! Before this module no pop-up was ever configured, so a GTK app that
//! opened a menu waited for it forever and took no more clicks or keys:
//! the text editor and the store "froze" (2026-12-11, Alimardon's test in
//! VirtualBox), and no app ever showed a tooltip.
//!
//! A menu's grab holds the keyboard against any other focus, so before the
//! lock screen or a shell surface takes the keyboard, `end_menus` closes
//! the app's menus (M8.76). Without it, with a menu open, Super+L showed
//! the lock while every key typed went to the app behind it, and the
//! launcher opened over the menu and got no keys (2026-12-19).

use std::time::Duration;

use smithay::desktop::{
    PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, find_popup_root_surface,
    get_popup_toplevel_coords, layer_map_for_output,
};
use smithay::input::Seat;
use smithay::input::pointer::Focus;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Clock, Monotonic, SERIAL_COUNTER, Serial};
use smithay::wayland::shell::xdg::PopupSurface;

use crate::state::Edel;

impl Edel {
    /// The first commit of a pop-up asks for its first configure: it gets
    /// its place, kept on its window's screens, and may then draw.
    pub fn popup_commit(&mut self, surface: &WlSurface) {
        let Some(PopupKind::Xdg(popup)) = self.popups.find_popup(surface) else {
            return;
        };
        if popup.is_initial_configure_sent() {
            return;
        }
        self.unconstrain(&popup);
        // Only fails for a pop-up whose parent is already gone.
        let _ = popup.send_configure();
    }

    /// Moves `popup` so it stays on the screens its window is on, in the
    /// part the panel and the dock leave free, as its positioner allows (sliding, flipping, resizing).
    pub fn unconstrain(&self, popup: &PopupSurface) {
        let kind = PopupKind::Xdg(popup.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        let Some(window) = self.window_of(&root) else {
            return;
        };
        let Some(place) = self.space.element_geometry(&window) else {
            return;
        };
        // The panel lies over the windows' menus, so they keep off it, but
        // for a fullscreen window, which has the whole screen.
        let whole = self.is_fullscreen(&window);
        let Some(screens) = self
            .space
            .outputs_for_element(&window)
            .iter()
            .filter_map(|output| {
                let screen = self.space.output_geometry(output)?;
                if whole {
                    return Some(screen);
                }
                let mut free = layer_map_for_output(output).non_exclusive_zone();
                free.loc += screen.loc;
                Some(free)
            })
            .reduce(|a, b| a.merge(b))
        else {
            return;
        };
        // The positioner works in the parent's coordinates.
        let mut target = screens;
        target.loc -= place.loc + get_popup_toplevel_coords(&kind);
        popup.with_pending_state(|state| {
            state.geometry = state.positioner.get_unconstrained_geometry(target);
        });
    }

    /// A menu asks for the keyboard and the pointer. It gets them only
    /// when it opened in answer to the latest press of a window of this
    /// app that still has them (the serial), so a stray pop-up cannot take
    /// the input from what the person is doing.
    pub fn popup_grab(&mut self, popup: PopupSurface, seat: &Seat<Edel>, serial: Serial) {
        let kind = PopupKind::Xdg(popup);
        let Ok(root) = find_popup_root_surface(&kind) else {
            return;
        };
        if self.window_of(&root).is_none() {
            return;
        }
        let Ok(mut grab) = self.popups.grab_popup(root, kind, seat, serial) else {
            return;
        };
        if let Some(keyboard) = seat.get_keyboard() {
            if keyboard.is_grabbed()
                && !(keyboard.has_grab(serial)
                    || keyboard.has_grab(grab.previous_serial().unwrap_or(serial)))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            keyboard.set_focus(self, grab.current_grab(), serial);
            keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
        }
        if let Some(pointer) = seat.get_pointer() {
            if pointer.is_grabbed()
                && !(pointer.has_grab(serial)
                    || pointer.has_grab(grab.previous_serial().unwrap_or_else(|| grab.serial())))
            {
                grab.ungrab(PopupUngrabStrategy::All);
                return;
            }
            pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
        }
        self.menu_grab = Some((grab, serial));
    }

    /// Closes every app menu that holds the keyboard and the pointer,
    /// before the lock screen or a shell surface takes the keyboard: each
    /// menu of the chain is told it is done, and the menu's keyboard and
    /// pointer grabs are let go at once, since smithay keeps them until
    /// the app has destroyed its menus. Returns whether a menu was open.
    pub fn end_menus(&mut self) -> bool {
        let Some((mut grab, serial)) = self.menu_grab.take() else {
            return false;
        };
        if grab.has_ended() {
            return false;
        }
        grab.ungrab(PopupUngrabStrategy::All);
        let keyboard = self.seat.get_keyboard();
        if let Some(keyboard) = keyboard.filter(|k| k.has_grab(serial)) {
            keyboard.unset_grab(self);
        }
        self.let_go_of_pointer(serial);
        eprintln!("edel-compositor: app menus closed for the shell");
        true
    }

    /// Lets go of the pointer for a menu the app itself has closed, before
    /// the next input. Smithay would end the grab with that input alone: a
    /// move was lost to it, and a press reached the app without its click
    /// grab, so a drag begun right after Escape was refused (M8.113).
    pub fn forget_ended_menu(&mut self) {
        if let Some((_, serial)) = self.menu_grab.take_if(|(grab, _)| grab.has_ended()) {
            self.let_go_of_pointer(serial);
        }
    }

    /// Ends the pointer grab of the menu opened with `serial`, if it still
    /// stands.
    fn let_go_of_pointer(&mut self, serial: Serial) {
        let pointer = self.seat.get_pointer();
        if let Some(pointer) = pointer.filter(|p| p.has_grab(serial)) {
            let now = Clock::<Monotonic>::new().now();
            let time = Duration::from(now).as_millis() as u32;
            pointer.unset_grab(self, SERIAL_COUNTER.next_serial(), time);
        }
    }
}

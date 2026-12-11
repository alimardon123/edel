//! Apps' own pop-ups (xdg_popup): menus, drop-downs, right-click menus,
//! completion lists and tooltips. A pop-up shows only once the compositor
//! has answered it with a configure, so each one gets its place on the
//! first commit, kept inside the screens its window is on (the positioner's
//! own rules for sliding and flipping, `unconstrained`). A menu that asks
//! for a grab gets the keyboard and the pointer until it closes: a click
//! anywhere else closes every pop-up of the chain (`popup_done`), as on
//! every other desktop, and keys go to the open menu.
//!
//! Before this module no pop-up was ever configured, so a GTK app that
//! opened a menu waited for it forever and took no more clicks or keys:
//! the text editor and the store "froze" (2026-12-11, Alimardon's test in
//! VirtualBox), and no app ever showed a tooltip.

use smithay::desktop::{
    PopupKeyboardGrab, PopupKind, PopupPointerGrab, PopupUngrabStrategy, find_popup_root_surface,
    get_popup_toplevel_coords,
};
use smithay::input::Seat;
use smithay::input::pointer::Focus;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::Serial;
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

    /// Moves `popup` so it stays inside the screens its window is on,
    /// as its positioner allows (sliding, flipping, resizing).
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
        let Some(screens) = self
            .space
            .outputs_for_element(&window)
            .iter()
            .filter_map(|o| self.space.output_geometry(o))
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
    }
}

//! Dialogs another program or a portal opens over an app (M8.54b).
//!
//! xdg-dialog-v1 lets an app mark a dialog modal: while it is open, its
//! parent hands the keyboard on to it, so a click on the parent can never
//! leave the dialog waiting unseen. xdg-foreign-v2 lets a window of another
//! program, such as the portal's file chooser, take an app's window as its
//! parent; smithay sets that parent, and from there a dialog of another
//! program floats over its parent as an app's own does (`state.rs`).

use smithay::delegate_xdg_dialog;
use smithay::delegate_xdg_foreign;
use smithay::desktop::Window;
use smithay::wayland::compositor::with_states;
use smithay::wayland::shell::xdg::dialog::XdgDialogHandler;
use smithay::wayland::shell::xdg::{ToplevelSurface, XdgToplevelSurfaceData};
use smithay::wayland::xdg_foreign::{XdgForeignHandler, XdgForeignState};

use crate::state::Edel;

/// Whether `window` is a dialog its app marked modal.
pub fn is_modal(window: &Window) -> bool {
    let Some(toplevel) = window.toplevel() else {
        return false;
    };
    with_states(toplevel.wl_surface(), |states| {
        states
            .data_map
            .get::<XdgToplevelSurfaceData>()
            .is_some_and(|data| data.lock().is_ok_and(|role| role.modal))
    })
}

impl XdgDialogHandler for Edel {
    fn modal_changed(&mut self, toplevel: ToplevelSurface, is_modal: bool) {
        // GTK marks a dialog before it maps, so the title is read from the
        // toplevel, not from a window on screen.
        let name = with_states(toplevel.wl_surface(), |states| {
            states
                .data_map
                .get::<XdgToplevelSurfaceData>()
                .and_then(|data| data.lock().ok().and_then(|role| role.title.clone()))
        })
        .unwrap_or_default();
        eprintln!(
            "edel-compositor: window {name} modal {}",
            if is_modal { "yes" } else { "no" }
        );
        // A dialog made modal while its parent has the keyboard takes it.
        let Some(window) = self.window_of(toplevel.wl_surface()) else {
            return;
        };
        if is_modal
            && self
                .focused_window()
                .is_some_and(|f| self.dialog_of(&f).as_ref() == Some(&window))
        {
            self.focus(&window);
        }
    }
}

impl XdgForeignHandler for Edel {
    fn xdg_foreign_state(&mut self) -> &mut XdgForeignState {
        &mut self.xdg_foreign
    }
}

delegate_xdg_dialog!(Edel);
delegate_xdg_foreign!(Edel);

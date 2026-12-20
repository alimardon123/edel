//! The Inhibit portal's backend (M8.61): an app, a Flatpak one above all,
//! asks `org.freedesktop.portal.Inhibit` to keep the screen on while it
//! plays a film or shows slides, and xdg-desktop-portal hands the request to
//! `org.freedesktop.impl.portal.Inhibit` here. shell-ui runs the idle ladder
//! itself (`power_card.rs`: dim, screen off, lock, sleep), so keeping awake
//! is shell-ui not asking for its idle steps while a request is held. A
//! Wayland app that asks the compositor (`zwp_idle_inhibit`) is kept awake
//! by the compositor instead; this is the way for apps that cannot.
//!
//! Each request is a `org.freedesktop.impl.portal.Request` object at the
//! handle the portal gives; the portal calls its `Close` when the app ends
//! the request or leaves the bus, and the object goes with it. Only the
//! Suspend (4) and Idle (8) flags keep anything awake: Logout (1) and User
//! Switch (2) have nothing here to hold back.

use std::collections::HashMap;

use smithay_client_toolkit::reexports::calloop::channel;
use zbus::message::Header;
use zbus::object_server::ObjectServer;
use zbus::zvariant::{OwnedObjectPath, OwnedValue};

use crate::shell_bus::Edit;

/// The flags that keep the machine awake: Suspend and Idle.
const AWAKE: u32 = 4 | 8;

/// Whether a request with `flags` keeps the machine awake.
pub fn keeps_awake(flags: u32) -> bool {
    flags & AWAKE != 0
}

/// The backend: it passes each held request to the event loop.
pub struct Inhibit {
    pub edits: channel::Sender<Edit>,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Inhibit")]
impl Inhibit {
    /// Holds a request from `app_id` at `handle` until the portal closes
    /// it. `window` and the `reason` option are not used: the request holds
    /// for every screen.
    async fn inhibit(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        handle: OwnedObjectPath,
        app_id: String,
        window: String,
        flags: u32,
        options: HashMap<String, OwnedValue>,
    ) -> zbus::fdo::Result<()> {
        let _ = (&window, &options);
        let awake = keeps_awake(flags);
        let held = Held {
            edits: self.edits.clone(),
            app: app_id.clone(),
            awake,
        };
        server.at(handle, held).await?;
        if awake {
            let _ = self.edits.send(Edit::Awake {
                app: app_id,
                on: true,
            });
        }
        Ok(())
    }
}

/// One held request, at the handle the portal gave.
struct Held {
    edits: channel::Sender<Edit>,
    app: String,
    awake: bool,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Held {
    /// Ends the request: the machine may sleep again once no other holds it.
    async fn close(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(header)] header: Header<'_>,
    ) -> zbus::fdo::Result<()> {
        if self.awake {
            let _ = self.edits.send(Edit::Awake {
                app: self.app.clone(),
                on: false,
            });
        }
        if let Some(path) = header.path() {
            server.remove::<Held, _>(path.to_owned()).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_suspend_and_idle_keep_the_machine_awake() {
        assert!(!keeps_awake(1));
        assert!(!keeps_awake(2));
        assert!(keeps_awake(4));
        assert!(keeps_awake(8));
        assert!(keeps_awake(1 | 8));
        assert!(!keeps_awake(0));
    }
}

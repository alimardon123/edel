//! The xdg-activation token of a notification's click (M8.58): when a person
//! presses a notification, the app that sent it is told a token first
//! (`notify::token`, the notification spec's `ActivationToken`), and then the
//! action (`notify::invoked`), so the app can bring its window forward with
//! it. shell-ui asks the compositor for the token over `xdg_activation_v1`,
//! bound here as the other globals are; without that global the app is told
//! the action alone, as before.

use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, Proxy, QueueHandle};
use smithay_client_toolkit::reexports::protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};

use crate::{Shell, notify};

/// The compositor's xdg_activation_v1, or `None` when it has none: then the
/// app is told the action alone (`notify_card.rs`).
pub fn bind(globals: &GlobalList, qh: &QueueHandle<Shell>) -> Option<XdgActivationV1> {
    globals
        .bind(qh, 1..=1, ())
        .inspect_err(|_| {
            eprintln!("edel-shell-ui: the compositor offers no xdg_activation_v1, so no notification token")
        })
        .ok()
}

/// What a token request is for: the notification's id and the action key
/// the person pressed, told to the app once the token is given.
pub struct Pending {
    pub id: u32,
    pub key: String,
}

/// Asks for a token for `pending`, with the surface the click was on; the
/// token comes later as the `done` event (`Dispatch` below).
pub fn ask(
    activation: &XdgActivationV1,
    qh: &QueueHandle<Shell>,
    surface: &WlSurface,
    pending: Pending,
) {
    let token = activation.get_activation_token(qh, pending);
    token.set_surface(surface);
    token.commit();
}

impl Dispatch<XdgActivationV1, ()> for Shell {
    fn event(
        _: &mut Shell,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
    }
}

impl Dispatch<XdgActivationTokenV1, Pending> for Shell {
    fn event(
        shell: &mut Shell,
        token: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        pending: &Pending,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
        if let xdg_activation_token_v1::Event::Done { token: given } = event {
            token.destroy();
            // The token goes first, so the app has it when the action comes.
            if let Some(connection) = &shell._portal {
                notify::token(connection, pending.id, &given, &pending.key);
            }
        }
    }
}

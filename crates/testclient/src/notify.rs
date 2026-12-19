//! `--notify` (roadmap M8.58): once its window is drawn, the window sends a
//! notification to the session's notification server and follows what a
//! click on it does. It prints `notification token` when the server sends
//! the `ActivationToken` of the click, and `notification invoked KEY` when
//! the action comes; with a token in hand it then asks xdg-activation to
//! bring the window forward, printing `activation asked` (`activate.rs`).
//!
//! The notification's signals are read on two threads of their own, as the
//! `--recolour` watch is, with the zbus blocking calls that `sni.rs` makes.
//! Each signal goes to the loop over a channel, followed by a wake-up
//! through the Wayland display, so the loop's blocking dispatch returns and
//! takes what came, in order.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use anyhow::{Context, Result};
use zbus::zvariant::Value;

const SERVICE: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";

/// What the loop is told: the token of the click, or the action pressed.
pub enum Event {
    Token(String),
    Invoked(String),
}

/// Sends the notification for `title` and starts listening for its signals.
/// `wake` is called after each signal is sent, so the loop takes it.
pub fn start(title: &str, wake: Arc<dyn Fn() + Send + Sync>) -> Result<Receiver<Event>> {
    let (events, received) = mpsc::channel();
    let connection =
        zbus::blocking::Connection::session().context("connecting to the session's bus")?;
    let proxy = zbus::blocking::Proxy::new(&connection, SERVICE, PATH, SERVICE)
        .context("making a proxy for the notification server")?;
    // Listening starts before the notification is sent, so no signal for it
    // can come before a listener is there.
    let tokens = proxy
        .receive_signal("ActivationToken")
        .context("listening for ActivationToken")?;
    let invoked = proxy
        .receive_signal("ActionInvoked")
        .context("listening for ActionInvoked")?;
    let hints: HashMap<&str, Value<'_>> = HashMap::new();
    let actions = vec!["default", "Open"];
    let body = (
        "edel-testclient",
        0u32,
        "",
        title,
        "click me",
        actions,
        hints,
        0i32,
    );
    let id: u32 = proxy
        .call("Notify", &body)
        .context("sending the notification")?;
    spawn_listener(tokens, id, true, events.clone(), wake.clone());
    spawn_listener(invoked, id, false, events, wake);
    Ok(received)
}

/// Reads one signal's messages on a thread of its own and sends those for
/// `id` on, as a token when `token`, else as the action invoked.
fn spawn_listener(
    signals: impl Iterator<Item = zbus::Message> + Send + 'static,
    id: u32,
    token: bool,
    events: Sender<Event>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    std::thread::spawn(move || {
        for message in signals {
            let Ok((signalled, text)) = message.body().deserialize::<(u32, String)>() else {
                continue;
            };
            if signalled != id {
                continue;
            }
            let event = if token {
                Event::Token(text)
            } else {
                Event::Invoked(text)
            };
            if events.send(event).is_err() {
                break;
            }
            wake();
        }
    });
}

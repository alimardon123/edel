//! The windows, for Switch to and Quit. The Task Manager is a Wayland client
//! of its own, beside the toolkit's connection, that listens to
//! `zwlr_foreign_toplevel_manager_v1`: the compositor offers it to every
//! client, and it tells each window's app id, title and state. The list is
//! read without waiting, so a slow compositor never holds the window still
//! drawing, and a window's own events are only taken when they are there.
//! Without a display or the protocol there is no list: the app then shows no
//! Switch to and ends apps by signal alone.

use std::os::fd::AsRawFd;
use std::sync::Arc;

use wayland_client::backend::ObjectData;
use wayland_client::protocol::{wl_output, wl_registry, wl_seat};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_handle_v1::{
    self, ZwlrForeignToplevelHandleV1,
};
use wayland_protocols_wlr::foreign_toplevel::v1::client::zwlr_foreign_toplevel_manager_v1::{
    self, ZwlrForeignToplevelManagerV1,
};

/// The protocol's state number for a minimized window.
const MINIMIZED: u32 = 1;

/// One window as the compositor last described it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Window {
    /// The protocol's number for the window; `activate` and `close` take it.
    pub id: u32,
    pub app_id: String,
    pub title: String,
    pub minimized: bool,
    /// On at least one screen and not minimized.
    pub on_screen: bool,
}

/// The connection and the windows it has heard of.
pub struct Windows {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
}

impl Windows {
    /// None without a display or the protocol. Takes one round trip for the
    /// globals, binds the manager last, and takes one more round trip for the
    /// windows that already exist.
    pub fn connect() -> Option<Windows> {
        let conn = Connection::connect_to_env().ok()?;
        let mut queue: EventQueue<State> = conn.new_event_queue();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        let mut state = State {
            registry: Some(registry.clone()),
            ..State::default()
        };
        queue.roundtrip(&mut state).ok()?;
        let name = state.manager_global?;
        state.manager =
            Some(registry.bind::<ZwlrForeignToplevelManagerV1, (), State>(name, 1, &qh, ()));
        queue.roundtrip(&mut state).ok()?;
        Some(Windows { conn, queue, state })
    }

    /// Takes the news that has come, without waiting, and returns every
    /// window that has been described. After a protocol or connection error
    /// the list is empty, and every later call does nothing.
    pub fn list(&mut self) -> Vec<Window> {
        if self.state.dead {
            return Vec::new();
        }
        if self.pump().is_err() {
            self.state.dead = true;
            return Vec::new();
        }
        self.state
            .windows
            .iter()
            .filter_map(|e| {
                let facts = e.shown.as_ref()?;
                Some(Window {
                    id: e.handle.id().protocol_id(),
                    app_id: facts.app_id.clone(),
                    title: facts.title.clone(),
                    minimized: facts.minimized,
                    on_screen: on_screen(&e.screens, facts.minimized),
                })
            })
            .collect()
    }

    /// Brings the window forward, back out of minimized. Nothing when there
    /// is no seat or no such window.
    pub fn activate(&mut self, id: u32) {
        if self.state.dead {
            return;
        }
        let (Some(seat), Some(handle)) = (self.state.seat.clone(), self.handle(id)) else {
            return;
        };
        handle.activate(&seat);
        self.send();
    }

    /// Asks the window to close, as its close button does.
    pub fn close(&mut self, id: u32) {
        if self.state.dead {
            return;
        }
        if let Some(handle) = self.handle(id) {
            handle.close();
            self.send();
        }
    }

    fn handle(&self, id: u32) -> Option<ZwlrForeignToplevelHandleV1> {
        self.state
            .windows
            .iter()
            .find(|e| e.handle.id().protocol_id() == id)
            .map(|e| e.handle.clone())
    }

    /// Flushes the requests we have made; a failure ends the list.
    fn send(&mut self) {
        if self.conn.flush().is_err() {
            self.state.dead = true;
        }
    }

    /// Sends what is waiting and takes what the compositor has sent, with a
    /// zero timeout: `poll` says whether the socket has anything to read.
    fn pump(&mut self) -> Result<(), ()> {
        self.conn.flush().map_err(|_| ())?;
        if let Some(guard) = self.queue.prepare_read() {
            let mut fds = [libc::pollfd {
                fd: guard.connection_fd().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            }];
            // SAFETY: `fds` is one live pollfd and the timeout is zero, so
            // the call only looks at the socket and never waits.
            let ready = unsafe { libc::poll(fds.as_mut_ptr(), 1, 0) };
            if ready > 0 && fds[0].revents & libc::POLLIN != 0 {
                guard.read().map_err(|_| ())?;
            }
        }
        self.queue
            .dispatch_pending(&mut self.state)
            .map_err(|_| ())?;
        Ok(())
    }
}

/// What the compositor has said so far about one window.
#[derive(Debug, Clone, Default)]
struct Facts {
    title: String,
    app_id: String,
    minimized: bool,
}

/// One window: its handle, what it says now, and the outputs it is on.
struct Entry {
    handle: ZwlrForeignToplevelHandleV1,
    /// Changed by the events as they come.
    pending: Facts,
    /// Taken at `done`, so a half-sent change is never shown.
    shown: Option<Facts>,
    /// The outputs' protocol numbers; a window on none is hidden away.
    screens: Vec<u32>,
}

#[derive(Default)]
struct State {
    registry: Option<WlRegistry>,
    /// The manager's global name, bound in `connect`.
    manager_global: Option<u32>,
    manager: Option<ZwlrForeignToplevelManagerV1>,
    /// Every output, with its global name so its removal can find it.
    outputs: Vec<(u32, WlOutput)>,
    seat: Option<WlSeat>,
    windows: Vec<Entry>,
    dead: bool,
}

impl State {
    fn entry(&mut self, handle: &ZwlrForeignToplevelHandleV1) -> Option<&mut Entry> {
        self.windows.iter_mut().find(|e| &e.handle == handle)
    }
}

/// Whether a window is on a screen: on at least one output, not minimized.
fn on_screen(screens: &[u32], minimized: bool) -> bool {
    !screens.is_empty() && !minimized
}

/// Whether a `state` array (a list of native-endian numbers) says minimized.
fn minimized_in(states: &[u8]) -> bool {
    states
        .chunks_exact(4)
        .any(|b| <[u8; 4]>::try_from(b).is_ok_and(|n| u32::from_ne_bytes(n) == MINIMIZED))
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } => match interface.as_str() {
                // Version 1 is all that is used; every output is bound, as
                // the compositor names only those a client has bound.
                "wl_output" => {
                    let output = registry.bind::<WlOutput, (), State>(name, version.min(1), qh, ());
                    state.outputs.push((name, output));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat =
                        Some(registry.bind::<WlSeat, (), State>(name, version.min(1), qh, ()));
                }
                "zwlr_foreign_toplevel_manager_v1" => state.manager_global = Some(name),
                _ => {}
            },
            wl_registry::Event::GlobalRemove { name } => {
                let Some(pos) = state.outputs.iter().position(|(global, _)| *global == name) else {
                    return;
                };
                let (_, output) = state.outputs.remove(pos);
                let id = output.id().protocol_id();
                for entry in &mut state.windows {
                    entry.screens.retain(|s| *s != id);
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WlOutput, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlOutput,
        _: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } => {
                state.windows.push(Entry {
                    handle: toplevel,
                    pending: Facts::default(),
                    shown: None,
                    screens: Vec::new(),
                });
            }
            // The compositor will say no more: the list stops here.
            zwlr_foreign_toplevel_manager_v1::Event::Finished => state.dead = true,
            _ => {}
        }
    }

    fn event_created_child(_: u16, qh: &QueueHandle<Self>) -> Arc<dyn ObjectData> {
        qh.make_data::<ZwlrForeignToplevelHandleV1, ()>(())
    }
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::Event;
        match event {
            Event::Closed => {
                state.windows.retain(|e| &e.handle != handle);
                handle.destroy();
            }
            Event::Done => {
                if let Some(entry) = state.entry(handle) {
                    entry.shown = Some(entry.pending.clone());
                }
            }
            Event::Title { title } => {
                if let Some(entry) = state.entry(handle) {
                    entry.pending.title = title;
                }
            }
            Event::AppId { app_id } => {
                if let Some(entry) = state.entry(handle) {
                    entry.pending.app_id = app_id;
                }
            }
            Event::State { state: states } => {
                if let Some(entry) = state.entry(handle) {
                    entry.pending.minimized = minimized_in(&states);
                }
            }
            Event::OutputEnter { output } => {
                let id = output.id().protocol_id();
                if let Some(entry) = state.entry(handle).filter(|e| !e.screens.contains(&id)) {
                    entry.screens.push(id);
                }
            }
            Event::OutputLeave { output } => {
                let id = output.id().protocol_id();
                if let Some(entry) = state.entry(handle) {
                    entry.screens.retain(|s| *s != id);
                }
            }
            // Parent and the events of newer versions do not change the list.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimized_is_read_from_the_state_array() {
        assert!(minimized_in(&MINIMIZED.to_ne_bytes()));
        // Activated (2) and minimized (1) together.
        let both: Vec<u8> = [2u32, 1].iter().flat_map(|n| n.to_ne_bytes()).collect();
        assert!(minimized_in(&both));
        let activated = 2u32.to_ne_bytes();
        assert!(!minimized_in(&activated));
        assert!(!minimized_in(&[]));
        // A cut-short number is not a state.
        assert!(!minimized_in(&[1, 0, 0]));
    }

    #[test]
    fn a_window_is_on_screen_only_when_on_an_output_and_not_minimized() {
        assert!(on_screen(&[3], false));
        assert!(!on_screen(&[], false));
        assert!(!on_screen(&[3], true));
        assert!(!on_screen(&[], true));
    }
}

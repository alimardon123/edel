//! Files and folders dragged here from another app. The toolkit takes drops
//! on Windows and macOS only, so on Wayland this listens beside it: on the
//! window's own connection, with a queue and a thread of its own, as the
//! compositor tells a drag only to the client it is over. Drop this when a
//! release of the toolkit does it (`Ui::dropped_files`).

// Every `unsafe` block says why it is right.
#![allow(unsafe_code)]

use std::io::{ErrorKind, Read};
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use cpui::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use cpui::{Ui, Waker};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::pipe::{PipeFlags, pipe_with};
use wayland_backend::client::{Backend, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
};

/// How a dragged file is named, by every file manager.
const FILES: &str = "text/uri-list";

/// What a drag does over the window; places are the window's own.
#[derive(Debug, Clone, PartialEq)]
pub enum Drag {
    Over((f32, f32)),
    Left,
    Dropped((f32, f32), Vec<PathBuf>),
}

/// Listens for drags until dropped, which must be before the toolkit ends:
/// the connection is the toolkit's.
pub struct Drops {
    drags: Receiver<Drag>,
    /// Closed to end the thread.
    stop: Option<OwnedFd>,
    thread: Option<JoinHandle<()>>,
}

impl Drops {
    /// None where the window is not on Wayland or nothing can be dragged.
    pub fn listen(ui: &Ui<'_>) -> Option<Drops> {
        let RawDisplayHandle::Wayland(display) = ui.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the display of the window being drawn. The toolkit closes
        // it after the window, and `Drops` ends its thread before that. The
        // connection is only shared: this one never closes it.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let handle = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&handle, 3..=3, ()).ok()?;
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
        manager.get_data_device(&seat, &handle, ());
        let (sender, drags) = channel();
        let (stopped, stop) = pipe_with(PipeFlags::CLOEXEC).ok()?;
        let state = State {
            sender,
            waker: ui.waker(),
            named: Vec::new(),
            over: None,
            at: (0.0, 0.0),
            agreed: false,
            stopped,
        };
        let thread = std::thread::Builder::new().name("drops".into());
        let thread = thread.spawn(move || listen(&connection, queue, state));
        Some(Drops {
            drags,
            stop: Some(stop),
            thread: Some(thread.ok()?),
        })
    }

    /// What happened since the last frame.
    pub fn take(&self) -> impl Iterator<Item = Drag> {
        self.drags.try_iter()
    }
}

impl Drop for Drops {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    sender: Sender<Drag>,
    waker: Waker,
    /// What is offered, and whether it is files. The compositor also names
    /// what lies in the clipboard, which is let go at once.
    named: Vec<(WlDataOffer, bool)>,
    /// The files that are over the window.
    over: Option<WlDataOffer>,
    at: (f32, f32),
    /// Whether the app they come from lets them be taken.
    agreed: bool,
    stopped: OwnedFd,
}

/// Waits for either; whether it was the first and nobody said to stop.
fn ready(what: impl AsFd, stopped: &OwnedFd) -> bool {
    let mut both = [
        PollFd::new(&what, PollFlags::IN),
        PollFd::new(stopped, PollFlags::IN),
    ];
    loop {
        match poll(&mut both, None) {
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return false,
            Ok(_) => return both[1].revents().is_empty(),
        }
    }
}

fn listen(connection: &Connection, mut queue: EventQueue<State>, mut state: State) {
    loop {
        if queue.dispatch_pending(&mut state).is_err() || connection.flush().is_err() {
            return;
        }
        // None when another thread has read events for this queue meanwhile.
        let Some(guard) = queue.prepare_read() else {
            continue;
        };
        if !ready(guard.connection_fd(), &state.stopped) {
            return;
        }
        match guard.read() {
            // Another thread read them, for this queue too.
            Err(WaylandError::Io(why)) if why.kind() == ErrorKind::WouldBlock => {}
            Err(_) => return,
            Ok(_) => {}
        }
    }
}

impl State {
    fn say(&self, drag: Drag) {
        let _ = self.sender.send(drag);
        self.waker.wake();
    }

    fn forget(&mut self, offer: &WlDataOffer) {
        self.named.retain(|(named, _)| named != offer);
        offer.destroy();
    }

    /// The dropped files' list, from the app they come from.
    fn read(&self, connection: &Connection, offer: &WlDataOffer) -> Option<String> {
        let (list, to) = pipe_with(PipeFlags::CLOEXEC).ok()?;
        offer.receive(FILES.into(), to.as_fd());
        connection.flush().ok()?;
        drop(to);
        let (mut list, mut bytes) = (std::fs::File::from(list), Vec::new());
        let mut part = [0; 4096];
        while ready(&list, &self.stopped) {
            match list.read(&mut part) {
                Ok(0) => return String::from_utf8(bytes).ok(),
                Ok(many) => bytes.extend_from_slice(&part[..many]),
                Err(_) => return None,
            }
        }
        None
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        connection: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event;
        match event {
            Event::DataOffer { id } => state.named.push((id, false)),
            Event::Enter {
                serial,
                x,
                y,
                id: Some(offer),
                ..
            } => {
                if state
                    .named
                    .iter()
                    .any(|(named, files)| *named == offer && *files)
                {
                    // Never as a move: the files stay where they are.
                    offer.accept(serial, Some(FILES.into()));
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                    state.at = (x as f32, y as f32);
                    state.say(Drag::Over(state.at));
                    state.over = Some(offer);
                } else {
                    state.forget(&offer);
                }
            }
            Event::Motion { x, y, .. } if state.over.is_some() => {
                state.at = (x as f32, y as f32);
                state.say(Drag::Over(state.at));
            }
            Event::Leave => {
                if let Some(offer) = state.over.take() {
                    state.forget(&offer);
                    state.say(Drag::Left);
                }
            }
            Event::Drop => {
                if let Some(offer) = state.over.take() {
                    let files = state.read(connection, &offer);
                    let files = files.map_or(Vec::new(), |list| paths(&list));
                    if state.agreed && !files.is_empty() {
                        offer.finish();
                    }
                    state.forget(&offer);
                    state.say(Drag::Dropped(state.at, files));
                }
            }
            Event::Selection { id: Some(offer) } => state.forget(&offer),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(
        state: &mut Self,
        offer: &WlDataOffer,
        event: wl_data_offer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_offer::Event::Offer { mime_type } if mime_type == FILES => {
                let named = state.named.iter_mut().find(|(named, _)| named == offer);
                if let Some((_, files)) = named {
                    *files = true;
                }
            }
            wl_data_offer::Event::Action { dnd_action } => {
                state.agreed = dnd_action == WEnum::Value(DndAction::Copy);
            }
            _ => {}
        }
    }
}

/// These say nothing this needs.
macro_rules! quiet {
    ($($what:ty, $data:ty, $event:ty;)*) => {$(
        impl Dispatch<$what, $data> for State {
            fn event(
                _: &mut Self,
                _: &$what,
                _: $event,
                _: &$data,
                _: &Connection,
                _: &QueueHandle<Self>,
            ) {
            }
        }
    )*};
}
quiet! {
    WlRegistry, GlobalListContents, wl_registry::Event;
    WlDataDeviceManager, (), <WlDataDeviceManager as Proxy>::Event;
    WlSeat, (), wl_seat::Event;
}

/// The files of this computer that a list of addresses names.
fn paths(list: &str) -> Vec<PathBuf> {
    let files = list.lines().filter_map(|line| {
        let rest = line.trim_end().strip_prefix("file://")?;
        Some(rest.strip_prefix("localhost").unwrap_or(rest))
    });
    files.filter_map(plain).collect()
}

/// An address' path with its `%20` and the like read; None for one that is
/// not whole.
fn plain(address: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut bytes = Vec::with_capacity(address.len());
    let mut rest = address.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'%' => {
                let mut digit = || char::from(rest.next()?).to_digit(16);
                u8::try_from(digit()? * 16 + digit()?).ok()?
            }
            _ => byte,
        });
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(bytes));
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_list_becomes_paths() {
        let list = "# from Files\r\nfile:///home/me/My%20photos\r\nfile://localhost/tmp/%D1%8F.txt\r\n\
                    https://example.org/a\r\ntrash:///b\r\nfile:///broken%2\r\n";
        let all = ["/home/me/My photos", "/tmp/я.txt"].map(PathBuf::from);
        assert_eq!(paths(list), all);
        assert!(paths("").is_empty());
    }
}

//! Files on the clipboard and dragged between apps. The toolkit exchanges
//! only text on Linux, so this speaks Wayland beside it: on the window's own
//! connection, with a queue and a thread of its own, as the compositor tells
//! a drag only to the client it is over. Drop this when a release of the
//! toolkit does it (`Ui::dropped_files` is for Windows and macOS only).

// Every `unsafe` block says why it is right.
#![allow(unsafe_code)]

use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use cpui::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use cpui::{Ui, Waker};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::pipe::{PipeFlags, pipe_with};
use wayland_backend::client::{Backend, ObjectId, WaylandError};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_pointer::{self, ButtonState, WlPointer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, event_created_child,
};

use crate::board::{Board, FILES, MARKED, TEXT, read, written};

/// What happened; places are the window's own.
pub enum News {
    /// Files are over the window, at a place of it.
    Over((f32, f32)),
    Left,
    Dropped((f32, f32), Vec<PathBuf>),
    /// What lay on the clipboard, after `paste`.
    Pasted(Board),
}

/// What both the window and the thread look at.
#[derive(Default)]
struct Shared {
    /// What another app has on the clipboard, and how it names it.
    lies: Option<(WlDataOffer, &'static str)>,
    /// What this window put there, while it is still there.
    own: Option<(WlDataSource, Board)>,
    /// The numbers of the last press and the last event, which the
    /// compositor wants to hear from who starts a drag or copies.
    press: u32,
    last: u32,
    /// The drag that began here.
    drag: Option<WlDataSource>,
}

/// Lives until dropped, which must be before the toolkit ends: the
/// connection is the toolkit's.
pub struct Exchange {
    news: Receiver<News>,
    shared: Arc<Mutex<Shared>>,
    connection: Connection,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    handle: QueueHandle<State>,
    surface: Option<WlSurface>,
    out: Sender<News>,
    waker: Waker,
    /// Closed to end the thread.
    stop: Option<OwnedFd>,
    thread: Option<JoinHandle<()>>,
}

impl Exchange {
    /// Drops, the clipboard and drags out of the window. None where the
    /// window is not on Wayland.
    pub fn start(ui: &Ui<'_>) -> Option<Exchange> {
        Exchange::with(ui, true)
    }

    /// Only files dropped on the window, for an app that hands none on.
    pub fn drops(ui: &Ui<'_>) -> Option<Exchange> {
        Exchange::with(ui, false)
    }

    fn with(ui: &Ui<'_>, both_ways: bool) -> Option<Exchange> {
        let RawDisplayHandle::Wayland(display) = ui.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: the display of the window being drawn. The toolkit closes
        // it after the window, and `Exchange` ends its thread before that.
        // The connection is only shared: this one never closes it.
        let backend = unsafe { Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let surface = match ui.window_handle().ok()?.as_raw() {
            RawWindowHandle::Wayland(window) => {
                // SAFETY: the surface of the window being drawn, which lives
                // as long as the window; it is only named in requests.
                let id = unsafe {
                    ObjectId::from_ptr(WlSurface::interface(), window.surface.as_ptr().cast())
                };
                id.ok()
                    .and_then(|id| WlSurface::from_id(&connection, id).ok())
            }
            _ => None,
        };
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        let handle = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&handle, 3..=3, ()).ok()?;
        let seat: WlSeat = globals.bind(&handle, 1..=1, ()).ok()?;
        let device = manager.get_data_device(&seat, &handle, ());
        let (out, news) = channel();
        let (stopped, stop) = pipe_with(PipeFlags::CLOEXEC).ok()?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let state = State {
            out: out.clone(),
            waker: ui.waker(),
            shared: shared.clone(),
            both_ways,
            named: Vec::new(),
            over: None,
            at: (0.0, 0.0),
            agreed: false,
            pointer: None,
            keyboard: None,
            stopped,
        };
        let there = connection.clone();
        let thread = std::thread::Builder::new().name("exchange".into());
        let thread = thread.spawn(move || listen(&there, queue, state)).ok()?;
        Some(Exchange {
            news,
            shared,
            connection,
            manager,
            device,
            handle,
            surface,
            out,
            waker: ui.waker(),
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// What happened since the last frame.
    pub fn take(&self) -> Vec<News> {
        self.news.try_iter().collect()
    }

    /// The files this window put on the clipboard, while they are there.
    pub fn own(&self) -> Option<Board> {
        lock(&self.shared)
            .own
            .as_ref()
            .map(|(_, board)| board.clone())
    }

    pub fn has_files(&self) -> bool {
        let shared = lock(&self.shared);
        shared.own.is_some() || shared.lies.is_some()
    }

    fn source(&self, board: &Board, names: &[&str]) -> WlDataSource {
        let source = self.manager.create_data_source(&self.handle, board.clone());
        names.iter().for_each(|name| source.offer((*name).into()));
        source
    }

    pub fn copy(&self, board: Board) {
        let source = self.source(&board, &[MARKED, FILES, TEXT, "UTF8_STRING", "text/plain"]);
        let mut shared = lock(&self.shared);
        self.device.set_selection(Some(&source), shared.last);
        if let Some((old, _)) = shared.own.replace((source, board)) {
            old.destroy();
        }
        drop(shared);
        let _ = self.connection.flush();
    }

    /// Takes this window's files from the clipboard again.
    pub fn clear(&self) {
        let mut shared = lock(&self.shared);
        if let Some((old, _)) = shared.own.take() {
            self.device.set_selection(None, shared.last);
            old.destroy();
            let _ = self.connection.flush();
        }
    }

    /// Asks the app that copied; the answer comes as news.
    pub fn paste(&self) {
        let Some((offer, name)) = lock(&self.shared).lies.clone() else {
            return;
        };
        let Ok((list, to)) = pipe_with(PipeFlags::CLOEXEC) else {
            return;
        };
        offer.receive(name.into(), to.as_fd());
        let _ = self.connection.flush();
        drop(to);
        let (out, waker) = (self.out.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let mut text = String::new();
            if std::fs::File::from(list).read_to_string(&mut text).is_ok() {
                let _ = out.send(News::Pasted(read(&text)));
                waker.wake();
            }
        });
    }

    /// Hands a drag that left the window to the system; whether it took it.
    pub fn drag(&self, paths: Vec<PathBuf>) -> bool {
        let Some(surface) = &self.surface else {
            return false;
        };
        let source = self.source(&Board { cut: false, paths }, &[FILES, TEXT]);
        source.set_actions(DndAction::Copy | DndAction::Move);
        let mut shared = lock(&self.shared);
        self.device
            .start_drag(Some(&source), surface, None, shared.press);
        shared.drag = Some(source);
        drop(shared);
        self.connection.flush().is_ok()
    }
}

impl Drop for Exchange {
    fn drop(&mut self) {
        // The window is to go now, also when a copy keeps the app.
        let _ = self.connection.flush();
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

struct State {
    out: Sender<News>,
    waker: Waker,
    shared: Arc<Mutex<Shared>>,
    /// Whether files also go out, by the clipboard or a drag. Without it the
    /// keys, the pointer and what lies on the clipboard are nothing to it.
    both_ways: bool,
    /// What is offered, and how it names files, where it has any.
    named: Vec<(WlDataOffer, Option<&'static str>)>,
    /// The files that are over the window.
    over: Option<WlDataOffer>,
    at: (f32, f32),
    /// Whether the app they come from lets them be taken.
    agreed: bool,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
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
    fn say(&self, news: News) {
        let _ = self.out.send(news);
        self.waker.wake();
    }

    fn forget(&mut self, offer: &WlDataOffer) {
        self.named.retain(|(named, _)| named != offer);
        offer.destroy();
    }

    fn files_in(&self, offer: &WlDataOffer) -> Option<&'static str> {
        self.named.iter().find(|(named, _)| named == offer)?.1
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
            Event::DataOffer { id } => state.named.push((id, None)),
            Event::Enter {
                serial,
                x,
                y,
                id: Some(offer),
                ..
            } => {
                if state.files_in(&offer).is_none() {
                    return state.forget(&offer);
                }
                offer.accept(serial, Some(FILES.into()));
                // The files are copied or moved here, not by who has them.
                offer.set_actions(DndAction::Copy, DndAction::Copy);
                state.at = (x as f32, y as f32);
                state.say(News::Over(state.at));
                state.over = Some(offer);
            }
            Event::Motion { x, y, .. } if state.over.is_some() => {
                state.at = (x as f32, y as f32);
                state.say(News::Over(state.at));
            }
            Event::Leave => {
                if let Some(offer) = state.over.take() {
                    state.forget(&offer);
                    state.say(News::Left);
                }
            }
            Event::Drop => {
                if let Some(offer) = state.over.take() {
                    // Our own drag is read from here, as this thread is the
                    // one that would write it.
                    let own = lock(&state.shared)
                        .drag
                        .as_ref()
                        .and_then(|drag| drag.data::<Board>().cloned());
                    let files = match own {
                        Some(board) => board.paths,
                        None => state
                            .read(connection, &offer)
                            .map_or(Vec::new(), |list| read(&list).paths),
                    };
                    if state.agreed && !files.is_empty() {
                        offer.finish();
                    }
                    state.forget(&offer);
                    state.say(News::Dropped(state.at, files));
                }
            }
            Event::Selection { id } => {
                let files = id.and_then(|offer| match state.files_in(&offer) {
                    Some(name) if state.both_ways => Some((offer, name)),
                    _ => {
                        state.forget(&offer);
                        None
                    }
                });
                let old = std::mem::replace(&mut lock(&state.shared).lies, files);
                if let Some((old, _)) = old {
                    state.forget(&old);
                }
                if state.both_ways {
                    state.waker.wake();
                }
            }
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
            wl_data_offer::Event::Offer { mime_type } => {
                let name = [MARKED, FILES].into_iter().find(|name| *name == mime_type);
                let named = state.named.iter_mut().find(|(named, _)| named == offer);
                if let (Some((_, had)), Some(name)) = (named, name)
                    // Only this one says whether they were cut.
                    && *had != Some(MARKED)
                {
                    *had = Some(name);
                }
            }
            wl_data_offer::Event::Action { dnd_action } => {
                state.agreed =
                    matches!(dnd_action, WEnum::Value(DndAction::Copy | DndAction::Move));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, Board> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        board: &Board,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_source::Event;
        match event {
            Event::Send { mime_type, fd } => {
                let text = written(board, &mime_type);
                // Who asks may read slowly, or never.
                std::thread::spawn(move || std::fs::File::from(fd).write_all(text.as_bytes()));
            }
            Event::Cancelled | Event::DndFinished => {
                let mut shared = lock(&state.shared);
                if shared.drag.as_ref() == Some(source) {
                    shared.drag = None;
                    source.destroy();
                } else if shared.own.as_ref().is_some_and(|(own, _)| own == source) {
                    shared.own = None;
                    source.destroy();
                }
                drop(shared);
                state.waker.wake();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
            && state.both_ways
        {
            if has.contains(Capability::Pointer) && state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(handle, ()));
            }
            if has.contains(Capability::Keyboard) && state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(handle, ()));
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button {
            serial, state: how, ..
        } = event
        {
            let mut shared = lock(&state.shared);
            shared.last = serial;
            if how == WEnum::Value(ButtonState::Pressed) {
                shared.press = serial;
            }
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event;
        if let Event::Key { serial, .. } | Event::Enter { serial, .. } = event {
            lock(&state.shared).last = serial;
        }
    }
}

/// These say nothing this needs.
macro_rules! quiet {
    ($($what:ty, $data:ty, $event:ty;)*) => {$(
        impl Dispatch<$what, $data> for State {
            fn event(_: &mut Self, _: &$what, _: $event, _: &$data, _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
quiet! {
    WlRegistry, GlobalListContents, wl_registry::Event;
    WlDataDeviceManager, (), <WlDataDeviceManager as Proxy>::Event;
}

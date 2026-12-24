//! Dragging the desktop's files (M8.51), as every program drags: with
//! `wl_data_device`, so one way serves files moved about on the desktop,
//! into a folder there, out to a program and in from one.
//!
//! A file let go on the empty desktop stands there from then on, in the
//! nearest free slot, and one let go on a folder is moved into it, or
//! copied with Ctrl held, both with Undo. What another program drags here
//! is copied, unless it can only be moved, so nothing vanishes from where
//! it was. The compositor counts the empty desktop as the files' surface
//! while something is dragged, so places outside the surface come here too.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use smithay_client_toolkit::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use smithay_client_toolkit::data_device_manager::data_source::{DataSourceHandler, DragSource};
use smithay_client_toolkit::data_device_manager::{DataDeviceManagerState, WritePipe};
use smithay_client_toolkit::reexports::client::globals::GlobalList;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device::WlDataDevice;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;
use smithay_client_toolkit::reexports::client::protocol::wl_data_source::WlDataSource;
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_shm;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::Buffer;
use tiny_skia::Pixmap;

use crate::clipboard;
use crate::clipboard_card::{files_from, hand_over};
use crate::desktop_files::{self as model, Kind};
use crate::desktop_files_card::around;
use crate::popup::Rect;
use crate::{Shell, paint};

/// How far the pointer goes with the button held before a press is a drag.
const DRAG_START: f32 = crate::editor::DRAG_START;

/// The protocol's objects.
pub struct Drags {
    manager: Option<DataDeviceManagerState>,
    device: Option<DataDevice>,
}

/// The drag of the desktop's files or over them.
#[derive(Default)]
pub struct Drag {
    /// Where the left button went down on a file, on the surface, and the
    /// press's serial.
    pub press: Option<(f32, f32, u32)>,
    /// The folder what is dragged would go into.
    pub into: Option<OsString>,
    held: Option<Held>,
}

/// The files of ours that are dragged.
struct Held {
    names: BTreeSet<OsString>,
    paths: Vec<PathBuf>,
    /// Where the pointer took them, in the usable area.
    from: (f32, f32),
    source: DragSource,
    /// The picture under the pointer, kept while it shows.
    icon: WlSurface,
    _buffer: Buffer,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.icon.destroy();
    }
}

impl Drags {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<Shell>) -> Drags {
        let manager = DataDeviceManagerState::bind(globals, qh);
        if let Err(e) = &manager {
            eprintln!("edel-shell-ui: files cannot be dragged: {e}");
        }
        Drags {
            manager: manager.ok(),
            device: None,
        }
    }

    /// Hears what is dragged with `seat`, once.
    pub fn listen(&mut self, seat: &WlSeat, qh: &QueueHandle<Shell>) {
        if let (Some(manager), None) = (&self.manager, &self.device) {
            self.device = Some(manager.get_data_device(qh, seat));
        }
    }

    /// Starts a drag of what `types` name from the press `serial` on
    /// `origin`, `icon` under the pointer; None where nothing can be
    /// dragged.
    pub fn start(
        &self,
        qh: &QueueHandle<Shell>,
        types: &[&str],
        origin: &WlSurface,
        icon: &WlSurface,
        serial: u32,
    ) -> Option<DragSource> {
        let (manager, device) = (self.manager.as_ref()?, self.device.as_ref()?);
        let actions = DndAction::Copy | DndAction::Move;
        let source = manager.create_drag_and_drop_source(qh, types.to_vec(), actions);
        source.start_drag(device, origin, Some(icon), serial);
        Some(source)
    }

    pub fn offer(&self) -> Option<DragOffer> {
        self.device.as_ref()?.data().drag_offer()
    }
}

impl Shell {
    /// The pointer is at `x`, `y` on the files' surface: starts a drag of
    /// the selected files when it went far enough with the button held on
    /// one. Whether it did.
    pub(crate) fn files_drag_begin(&mut self, x: f32, y: f32) -> bool {
        let Some((px, py, serial)) = self.files.drag.press else {
            return false;
        };
        if (x - px).hypot(y - py) < DRAG_START {
            return false;
        }
        self.files.drag.press = None;
        self.files_drag((px, py), serial).is_some()
    }

    fn files_drag(&mut self, (px, py): (f32, f32), serial: u32) -> Option<()> {
        let place = self.files.place?;
        let grid = self.files_grid()?;
        let names = self.files.chosen.names.clone();
        let slots: Vec<(usize, Rect)> = (self.files.entries.iter().enumerate())
            .filter(|(_, e)| names.contains(&e.name))
            .filter_map(|(i, e)| Some((i, grid.rect(*self.files.at.get(&e.name)?))))
            .collect();
        let bounds = around(slots.iter().map(|(_, r)| *r))?;
        let scale = self.files.scale.max(1);
        let (w, h) = (bounds.w as i32 * scale, bounds.h as i32 * scale);
        let mut pixmap = Pixmap::new(w as u32, h as u32)?;
        self.files_paint(&mut pixmap, &slots, &bounds, true);
        let made = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888);
        let (buffer, canvas) = made.ok()?;
        paint::to_argb(&pixmap, canvas);

        let origin = self.files.surface.as_ref()?.wl_surface().clone();
        let from = (px + place.x, py + place.y);
        let icon = self.compositor.create_surface(&self.qh);
        let types = clipboard::FILES_TYPES;
        let Some(source) = self.drags.start(&self.qh, types, &origin, &icon, serial) else {
            icon.destroy();
            return None;
        };
        icon.set_buffer_scale(scale);
        let _ = buffer.attach_to(&icon);
        icon.offset((bounds.x - from.0) as i32, (bounds.y - from.1) as i32);
        icon.damage_buffer(0, 0, w, h);
        icon.commit();
        eprintln!("edel-shell-ui: dragging {} desktop files", names.len());
        self.files.drag.held = Some(Held {
            paths: self.files.chosen_paths(),
            names,
            from,
            source,
            icon,
            _buffer: buffer,
        });
        Some(())
    }

    /// Something is dragged to `x`, `y` on the files' surface: takes it
    /// where it can go, and shows the folder it would go into.
    fn files_dragged(&mut self, x: f64, y: f64) {
        let Some(offer) = self.drags.offer() else {
            return;
        };
        if !self.files_own(&offer.surface) {
            return;
        }
        let over = self.files_hit(x as f32, y as f32).filter(|name| {
            let ours = self.files.drag.held.as_ref();
            let folder = |e: &model::Entry| e.kind == Kind::Folder;
            self.files.entry(name).is_some_and(folder)
                && !ours.is_some_and(|held| held.names.contains(name))
        });
        let kind = offer.with_mime_types(clipboard::files_type);
        let copies = match &self.files.drag.held {
            Some(_) => self.ctrl && over.is_some(),
            None => offer.source_actions.contains(DndAction::Copy),
        };
        let action = match (kind, copies) {
            (None, _) => DndAction::None,
            (_, true) => DndAction::Copy,
            _ => DndAction::Move,
        };
        offer.accept_mime_type(offer.serial, kind.map(str::to_string));
        offer.set_actions(action, action);
        let into = over.filter(|_| kind.is_some());
        if self.files.drag.into != into {
            self.files.drag.into = into;
            self.files.dirty = true;
            self.draw_files();
        }
    }

    pub(crate) fn files_own(&self, surface: &WlSurface) -> bool {
        let files = self.files.surface.as_ref();
        files.is_some_and(|files| files.wl_surface() == surface)
    }

    /// What was dragged is let go on the files' surface.
    fn files_dropped(&mut self) {
        let into = self.files.drag.into.take();
        self.files.dirty = true;
        let Some(offer) = self.drags.offer() else {
            return;
        };
        let place = self.files.place.filter(|_| self.files_own(&offer.surface));
        let (Some(place), Some(mime)) = (place, offer.with_mime_types(clipboard::files_type))
        else {
            offer.destroy();
            return;
        };
        let at = (offer.x as f32 + place.x, offer.y as f32 + place.y);
        let folder = into.map(|name| self.files.path(&name));
        let moved = offer.selected_action == DndAction::Move;
        if let Some(held) = self.files.drag.held.take() {
            offer.finish();
            offer.destroy();
            match folder {
                Some(folder) => self.files_put_into(held.paths.clone(), folder, moved, None),
                None => self.files_let_down(&held, at),
            }
            self.draw_files();
            return;
        }
        let slot = self.files_grid().and_then(|grid| {
            let taken = self.files.at.values().copied().collect();
            grid.nearest(at.0, at.1, &taken)
        });
        let Ok((ours, theirs)) = UnixStream::pair() else {
            offer.destroy();
            return;
        };
        offer.inner().receive(mime.to_string(), theirs.as_fd());
        drop(theirs);
        let read = move || files_from(ours);
        self.files_work(read, move |shell, (mut paths, _)| {
            offer.finish();
            offer.destroy();
            let into = folder.unwrap_or_else(|| shell.files.dir.clone());
            // What lies there already stays as it is.
            paths.retain(|path| path.parent() != Some(&into));
            if !paths.is_empty() && shell.files.on {
                let slot = slot.filter(|_| into == shell.files.dir);
                shell.files_put_into(paths, into, moved, slot);
            }
        });
        self.draw_files();
    }

    /// Our files `held` are let go at `at` on the empty desktop: every file
    /// stands where it is seen from now on.
    fn files_let_down(&mut self, held: &Held, at: (f32, f32)) {
        let Some(grid) = self.files_grid() else {
            return;
        };
        let by = (at.0 - held.from.0, at.1 - held.from.1);
        let stand = model::dropped(&self.files.at, &held.names, by, &grid);
        for (name, slot) in &stand {
            self.files_place(name, *slot);
        }
        self.files.at = stand;
        self.files_arrange();
        self.files_keep_state();
        eprintln!("edel-shell-ui: desktop files moved about");
    }

    /// The drag from `source` is over, dropped or not.
    fn files_drag_over(&mut self, source: &WlDataSource) {
        let held = &mut self.files.drag.held;
        if held.as_ref().is_some_and(|h| h.source.inner() == source) {
            *held = None;
            self.files.drag.into = None;
            self.files.dirty = true;
            self.draw_files();
        }
    }
}

impl DataDeviceHandler for Shell {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataDevice,
        x: f64,
        y: f64,
        _: &WlSurface,
    ) {
        if !self.app_dragged(x, y) {
            self.files_dragged(x, y);
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        if !self.app_drag_left() && self.files.drag.into.take().is_some() {
            self.files.dirty = true;
            self.draw_files();
        }
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, x: f64, y: f64) {
        if !self.app_dragged(x, y) {
            self.files_dragged(x, y);
        }
    }

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {
        if !self.app_dropped() {
            self.files_dropped();
        }
    }
}

impl DataOfferHandler for Shell {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

impl DataSourceHandler for Shell {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        source: &WlDataSource,
        mime: String,
        to: WritePipe,
    ) {
        let held = self.files.drag.held.as_ref();
        if let Some(held) = held.filter(|h| h.source.inner() == source) {
            hand_over(clipboard::files_as(&held.paths, false, &mime), to.into());
        }
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.app_drag_done(source);
        self.files_drag_over(source);
    }

    /// Kept until the program that took the files has read them.
    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        self.files_drag_over(source);
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

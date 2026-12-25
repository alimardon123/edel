//! An app dragged out of the app menu (M8.110f): among the favourites and
//! into folders as `launcher.rs` says, onto the panel, where it is pinned
//! where it is let go, and onto the desktop, where it stands from then on.
//!
//! It goes the way every drag does, with `wl_data_device`
//! (`desktop_files_drag.rs`), so one drag crosses every surface with its
//! picture under the pointer. It carries a type only we know: no other
//! program is offered it.

use smithay_client_toolkit::data_device_manager::data_offer::DragOffer;
use smithay_client_toolkit::data_device_manager::data_source::DragSource;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;
use smithay_client_toolkit::reexports::client::protocol::wl_data_source::WlDataSource;
use smithay_client_toolkit::reexports::client::protocol::wl_shm;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::shm::slot::Buffer;

use crate::launcher::Released;
use crate::{Shell, launcher_look as look, paint};

/// The type of what is dragged.
const TYPE: &str = "application/x-edel-app";

/// The drag of an app or a folder out of the menu.
pub struct AppDrag {
    /// The app's desktop file id, or the folder as the favourites name it.
    what: String,
    folder: bool,
    source: DragSource,
    /// The picture under the pointer, kept while it shows.
    icon: WlSurface,
    _buffer: Buffer,
    /// The panel it is over, and where on it.
    over: Option<(usize, (f32, f32))>,
}

impl Drop for AppDrag {
    fn drop(&mut self) {
        self.icon.destroy();
    }
}

/// Where an app would land.
#[derive(Clone, Copy)]
enum Place {
    /// In the menu, at this point of its card.
    Menu(f32, f32),
    /// On this panel, before the pinned app at the second place.
    Panel(usize, usize),
    /// On the desktop, at this point of the global logical space.
    Desktop(i32, i32),
}

impl Shell {
    /// The menu's pointer moved with an app held: from now on it is a drag
    /// of the whole screen's. Where that cannot be, the menu draws it.
    pub(crate) fn app_drag_begin(&mut self) {
        if self.app_drag.is_none() && self.launcher.dragged().is_some() {
            self.app_drag = self.app_drag_start();
            self.launcher.carry(self.app_drag.is_some());
        }
    }

    fn app_drag_start(&mut self) -> Option<AppDrag> {
        let (what, folder, picture) = self.launcher.dragged()?;
        let menu = self.menu.as_ref()?;
        let (origin, serial) = (menu.surface().clone(), menu.serial());
        let scale = menu.scale() as i32;
        let icon = self.launcher.grid(&self.tokens).icon;
        let pixmap = look::lift(&picture, icon, &self.tokens, &mut self.icons, scale as f32)?;
        let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
        let made = self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888);
        let (buffer, canvas) = made.ok()?;
        paint::to_argb(&pixmap, canvas);
        let icon = self.compositor.create_surface(&self.qh);
        let started = self.drags.start(&self.qh, &[TYPE], &origin, &icon, serial);
        let Some(source) = started else {
            icon.destroy();
            return None;
        };
        icon.set_buffer_scale(scale);
        let _ = buffer.attach_to(&icon);
        icon.offset(-w / scale / 2, -h / scale / 2);
        icon.damage_buffer(0, 0, w, h);
        icon.commit();
        eprintln!(
            "edel-shell-ui: dragging {} out of the menu",
            if folder { "a folder" } else { &what }
        );
        Some(AppDrag {
            what,
            folder,
            source,
            icon,
            _buffer: buffer,
            over: None,
        })
    }

    /// Where the dragged app would land from `x`, `y` on `surface`.
    fn app_place(&mut self, surface: &WlSurface, x: f32, y: f32) -> Option<Place> {
        if let Some(menu) = self.menu.as_ref().filter(|m| m.surface() == surface) {
            let room = menu.room() as f32;
            return Some(Place::Menu(x - room, y - room));
        }
        if let Some(i) = self.panel_of(surface) {
            return self.pin_boundary(i, x).map(|to| Place::Panel(i, to));
        }
        // A folder of apps is none on the desktop.
        let app = !self.app_drag.as_ref()?.folder;
        let place = self.files.place;
        let place = place.filter(|_| app && self.files_own(surface))?;
        let origin = self.files_origin();
        Some(Place::Desktop(
            origin.0 + (x + place.x) as i32,
            origin.1 + (y + place.y) as i32,
        ))
    }

    /// Something is dragged to `x`, `y` on a surface of ours; whether it is
    /// an app of the menu's.
    pub(crate) fn app_dragged(&mut self, x: f64, y: f64) -> bool {
        if self.app_drag.is_none() {
            return false;
        }
        let Some(offer) = self.drags.offer() else {
            return true;
        };
        let at = (x as f32, y as f32);
        let place = self.app_place(&offer.surface, at.0, at.1);
        let over = match place {
            Some(Place::Panel(i, _)) => Some((i, at)),
            _ => None,
        };
        let menu = match place {
            Some(Place::Menu(x, y)) => (x, y),
            _ => OFF,
        };
        self.launcher.pointed(Some(menu), &self.tokens);
        self.draw_launcher();
        let lands = match place {
            Some(Place::Menu(..)) => self.launcher.lands(),
            place => place.is_some(),
        };
        let action = if lands {
            DndAction::Copy
        } else {
            DndAction::None
        };
        offer.accept_mime_type(offer.serial, lands.then(|| TYPE.to_string()));
        offer.set_actions(action, action);
        self.app_drag_over(over);
        true
    }

    /// The dragged app is over the panel and the place `over`, whose caret
    /// shows it.
    fn app_drag_over(&mut self, over: Option<(usize, (f32, f32))>) {
        if let Some(drag) = self.app_drag.as_mut().filter(|d| d.over != over) {
            drag.over = over;
            self.draw_all();
        }
    }

    /// What is dragged left a surface of ours; whether it is ours.
    pub(crate) fn app_drag_left(&mut self) -> bool {
        if self.app_drag.is_none() {
            return false;
        }
        self.launcher.pointed(Some(OFF), &self.tokens);
        self.draw_launcher();
        self.app_drag_over(None);
        true
    }

    /// Where on panel `i` an app dragged out of the menu is, logical pixels.
    pub(crate) fn app_drag_at(&self, i: usize) -> Option<(f32, f32)> {
        let (panel, at) = self.app_drag.as_ref()?.over?;
        (panel == i).then_some(at)
    }

    /// What is dragged is let go on a surface of ours; whether it is an app
    /// of the menu's.
    pub(crate) fn app_dropped(&mut self) -> bool {
        if self.app_drag.is_none() {
            return false;
        }
        let Some(offer) = self.drags.offer() else {
            return true;
        };
        let place = self.app_place(&offer.surface, offer.x as f32, offer.y as f32);
        self.app_let_go(&offer, place);
        true
    }

    fn app_let_go(&mut self, offer: &DragOffer, place: Option<Place>) {
        if place.is_some() {
            offer.finish();
        }
        offer.destroy();
        self.app_drag_over(None);
        let Some(what) = self.app_drag.take().map(|drag| drag.what.clone()) else {
            return;
        };
        match place {
            Some(Place::Menu(x, y)) => {
                if let Released::List(list) = self.launcher.released(x, y, &self.tokens) {
                    self.save_favourites(list);
                }
                self.draw_launcher();
            }
            Some(Place::Panel(_, to)) => {
                self.close_launcher();
                self.pin_dragged(&what, to);
            }
            Some(Place::Desktop(x, y)) => {
                self.close_launcher();
                self.desktop_add(&what, Some((x, y)));
            }
            None => self.launcher_let_go(),
        }
    }

    /// The drag from `source` is over: what was held is back in its place.
    pub(crate) fn app_drag_done(&mut self, source: &WlDataSource) {
        let ours = |drag: &AppDrag| drag.source.inner() == source;
        if self.app_drag.as_ref().is_some_and(ours) {
            self.app_drag_over(None);
            self.app_drag = None;
            self.launcher_let_go();
        }
    }

    fn launcher_let_go(&mut self) {
        self.launcher.let_go();
        self.draw_launcher();
    }
}

/// A point off the menu's card.
const OFF: (f32, f32) = (-1000.0, -1000.0);

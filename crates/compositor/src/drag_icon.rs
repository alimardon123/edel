//! The drag icon (M8.59): what an app drags is drawn under the pointer,
//! above every layer, as anvil (smithay's example compositor) does. The app
//! hands the icon's surface over when the drag starts; a commit may move
//! it against the pointer by its buffer's offset; it goes when the drag
//! ends, dropped or not.

use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::surface::render_elements_from_surface_tree;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::input::Seat;
use smithay::reexports::wayland_server::Resource as _;
use smithay::reexports::wayland_server::protocol::wl_data_source::WlDataSource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Scale};
use smithay::wayland::compositor::{SurfaceAttributes, with_states};
use smithay::wayland::selection::data_device::{ClientDndGrabHandler, ServerDndGrabHandler};

use crate::render::Element;
use crate::state::Edel;

/// The icon of the drag under way, and where it lies from the pointer.
pub struct DragIcon {
    surface: WlSurface,
    offset: Point<i32, Logical>,
}

impl ClientDndGrabHandler for Edel {
    fn started(
        &mut self,
        _source: Option<WlDataSource>,
        icon: Option<WlSurface>,
        _seat: Seat<Self>,
    ) {
        self.dropping = true;
        self.drag_icon = icon.map(|surface| DragIcon {
            surface,
            offset: (0, 0).into(),
        });
        if self.drag_icon.is_some() {
            eprintln!("edel-compositor: drag icon shown");
        }
        self.dirty = true;
    }

    fn dropped(&mut self, target: Option<WlSurface>, validated: bool, _seat: Seat<Self>) {
        self.dropping = false;
        self.drag_icon = None;
        self.dirty = true;
        self.dropped_on = target.filter(|_| validated);
    }
}

impl ServerDndGrabHandler for Edel {}

impl Edel {
    /// A commit of the drag icon: its buffer's offset moves it (M8.59).
    /// Whether `surface` was the icon.
    pub fn drag_icon_commit(&mut self, surface: &WlSurface) -> bool {
        let Some(icon) = self.drag_icon.as_mut().filter(|i| &i.surface == surface) else {
            return false;
        };
        let delta = with_states(surface, |states| {
            states
                .cached_state
                .get::<SurfaceAttributes>()
                .current()
                .buffer_delta
                .take()
                .unwrap_or_default()
        });
        icon.offset += delta;
        self.dirty = true;
        true
    }

    /// Whoever drops something into a window goes on there (M8.117): a
    /// file's name in the terminal is followed by Enter, not by a click.
    /// Called once the pointer has let the drag go, as the keyboard cannot
    /// move while smithay still ends it.
    pub fn go_on_where_dropped(&mut self) {
        let taken = self.dropped_on.take();
        if let Some(window) = taken.and_then(|surface| self.window_of(&surface)) {
            self.focus(&window);
        }
    }

    /// The drag icon at `at`, the pointer on this screen in logical
    /// pixels, if a drag shows one.
    pub fn drag_icon_elements(
        &self,
        renderer: &mut GlesRenderer,
        at: Point<f64, Logical>,
        scale: f64,
    ) -> Vec<Element> {
        let Some(icon) = self.drag_icon.as_ref().filter(|i| i.surface.is_alive()) else {
            return Vec::new();
        };
        let origin = (at + icon.offset.to_f64())
            .to_physical(scale)
            .to_i32_round();
        render_elements_from_surface_tree(
            renderer,
            &icon.surface,
            origin,
            Scale::from(scale),
            1.0,
            Kind::Unspecified,
        )
        .into_iter()
        .map(Element::Surface)
        .collect()
    }
}

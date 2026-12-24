//! Panels, docks and backgrounds (roadmap M5.1a): `zwlr_layer_shell_v1`,
//! the protocol shell-ui and other desktop parts draw with. Each screen
//! keeps its layer surfaces in smithay's `LayerMap`, which places them by
//! their anchors and margins; their exclusive zones shrink the area
//! windows are placed, tiled and maximized in. Background and bottom
//! layers are drawn under the windows, top and overlay layers over them,
//! and the pointer meets them in that order. A layer that takes the
//! keyboard gets it when clicked.

use smithay::backend::renderer::element::AsRenderElements;
use smithay::backend::renderer::element::surface::WaylandSurfaceRenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::utils::with_renderer_surface_state;
use smithay::desktop::{LayerSurface, Window, WindowSurfaceType, layer_map_for_output};
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_output::WlOutput;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Physical, Point, Rectangle, SERIAL_COUNTER, Scale};
use smithay::wayland::compositor::{send_surface_state, with_states};
use smithay::wayland::fractional_scale::with_fractional_scale;
use smithay::wayland::shell::wlr_layer::{
    KeyboardInteractivity, Layer, LayerSurface as WlrLayerSurface, LayerSurfaceData,
    WlrLayerShellHandler, WlrLayerShellState,
};
use smithay::wayland::shell::xdg::PopupSurface;
use std::time::Duration;
use toml::{Table, Value};

use edel_compositor::desks::screen_in;
use edel_compositor::layout::ScreenSizes;
use edel_compositor::room::{Kept, Room};

use crate::animate::Animations;
use crate::backdrop::blur_rects;
use crate::render::{Drawn, Element, centre_of, zoomed};
use crate::state::Edel;

/// The layers drawn over the windows, the topmost first.
pub const ABOVE: [Layer; 2] = [Layer::Overlay, Layer::Top];
/// shell-ui's dock's namespace (M5.4d), which may hide (M5.4f).
pub const DOCK: &str = "edel-dock";
/// The clipboard history's namespace (M7.13), opened on the pointer's screen.
const CLIPBOARD: &str = "edel-clipboard";
/// How near the screen's edge the pointer brings a hidden dock back.
const EDGE: f64 = 2.0;
/// The layers drawn under them, the topmost first.
pub const BELOW: [Layer; 2] = [Layer::Bottom, Layer::Background];

impl Edel {
    /// Each screen's area left to windows once panels have taken their
    /// exclusive zones, by the screen's name, the first screen first:
    /// where windows open, tile and maximize, each on its own (M5.2g).
    pub fn window_areas(&self) -> Vec<(String, Rectangle<i32, Logical>)> {
        self.space
            .outputs()
            .filter_map(|output| {
                let screen = self.space.output_geometry(output)?;
                let mut zone = layer_map_for_output(output).non_exclusive_zone();
                zone.loc += screen.loc;
                Some((output.name(), zone))
            })
            .collect()
    }

    /// The first screen's area left to windows.
    pub fn window_area(&self) -> Option<Rectangle<i32, Logical>> {
        self.window_areas().into_iter().next().map(|(_, area)| area)
    }

    /// The screen at `point`, by name, with its area; else the first.
    pub fn screen_at(
        &self,
        point: Point<f64, Logical>,
    ) -> Option<(String, Rectangle<i32, Logical>)> {
        let areas = self.window_areas();
        let name = self.space.output_under(point).next().map(|o| o.name());
        screen_in(&areas, name.as_deref()).map(|(name, area)| (name.to_string(), area))
    }

    /// The screen the pointer is on, where a new window opens.
    pub fn pointer_screen(&self) -> Option<(String, Rectangle<i32, Logical>)> {
        let at = self
            .seat
            .get_pointer()
            .map(|p| p.current_location())
            .unwrap_or_default();
        self.screen_at(at)
    }

    /// The screen `window` lies on in the shown workspace, with its area;
    /// else the first.
    pub fn home(&self, window: &Window) -> Option<(String, Rectangle<i32, Logical>)> {
        let areas = self.window_areas();
        let name = self.desks.layout_of(window).screen_of(window);
        screen_in(&areas, name).map(|(name, area)| (name.to_string(), area))
    }

    /// Every screen's whole size, by name.
    pub fn screen_sizes(&self) -> ScreenSizes {
        self.space
            .outputs()
            .filter_map(|o| Some((o.name(), self.space.output_geometry(o)?.size)))
            .collect()
    }

    /// The room `window`'s screen has now.
    fn room(&self, window: &Window) -> Room {
        let Some((name, area)) = self.home(window) else {
            return Room::default();
        };
        let sizes = self.screen_sizes();
        let screen = sizes.into_iter().find(|(n, _)| *n == name);
        Room {
            area,
            screen: screen.map_or_else(Default::default, |(_, size)| size),
        }
    }

    /// `frame`, which `window` goes back to later, with the room it is in.
    pub fn keep(&self, window: &Window, frame: Rectangle<i32, Logical>) -> Kept {
        Kept::new(frame, self.room(window))
    }

    /// Where a frame kept for `window` is now: as it was, or fitted to the
    /// screen when that has another scale or size since.
    pub fn kept_frame(&self, window: &Window, kept: &Kept) -> Rectangle<i32, Logical> {
        let now = self.room(window);
        if kept.room.screen == now.screen {
            return kept.frame;
        }
        kept.place(now)
    }

    /// Tells the owners of what lies on `output`, a screen that went, such
    /// as the panel, that it is gone, so they can make it afresh elsewhere.
    pub fn close_layers_of(&mut self, output: &Output) {
        for layer in layer_map_for_output(output).layers() {
            layer.layer_surface().send_close();
        }
    }

    /// Places every screen's layers again and tells them its scale, after
    /// a screen came, went, or changed size or scale.
    pub fn screens_changed_for_layers(&mut self) {
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            map.arrange();
            for layer in map.layers() {
                send_scale(output, layer);
            }
        }
    }

    /// A commit to a layer surface: the screen's layers are placed again,
    /// the surface hears its first configure, and windows make room when
    /// an exclusive zone changed. Returns false for other surfaces.
    pub fn layer_commit(&mut self, surface: &WlSurface) -> bool {
        let Some(output) = self
            .space
            .outputs()
            .find(|o| {
                layer_map_for_output(o)
                    .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                    .is_some()
            })
            .cloned()
        else {
            return false;
        };
        let before = self.window_areas();
        {
            let mut map = layer_map_for_output(&output);
            map.arrange();
            let configured = with_states(surface, |states| {
                states
                    .data_map
                    .get::<LayerSurfaceData>()
                    .and_then(|data| data.lock().ok().map(|d| d.initial_configure_sent))
                    .unwrap_or(true)
            });
            if let Some(layer) = map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL) {
                send_scale(&output, layer);
                if !configured {
                    layer.layer_surface().send_configure();
                }
            }
        }
        self.give_keyboard(&output, surface);
        // The desktop's files have come and nothing has the keyboard: a
        // person who just logged in reaches them with the arrows (M8.51).
        if self.space.elements().next().is_none()
            && self.keyboard_is_free()
            && let Some((files, _)) = self.desktop_files()
            && files.wl_surface() == surface
        {
            self.focus_desktop();
        }
        // An overlay surface pops up the first time it shows a picture
        // (M5.12b4), and pops up again after it hid.
        let overlay = layer_map_for_output(&output)
            .layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
            .filter(|layer| layer.layer() == Layer::Overlay)
            .map(|layer| layer.namespace().to_string());
        let shown =
            with_renderer_surface_state(surface, |state| state.buffer().is_some()).unwrap_or(false);
        match (shown, overlay) {
            (true, Some(namespace)) => self.popup_mapped(surface, &namespace),
            (false, _) => self.popup_gone(surface),
            _ => {}
        }
        if self.window_areas() != before {
            self.relayout();
        }
        self.dirty = true;
        self.state_changed();
        true
    }

    /// Every dock, with its place and its screen's, while docks hide when
    /// covered (M5.4f); none otherwise.
    fn hiding_docks(&self) -> Vec<Dock> {
        if !self.settings.dock_hides() {
            return Vec::new();
        }
        let mut docks = Vec::new();
        for output in self.space.outputs() {
            let Some(screen) = self.space.output_geometry(output) else {
                continue;
            };
            let map = layer_map_for_output(output);
            for layer in map.layers().filter(|l| l.namespace() == DOCK) {
                if let Some(mut place) = map.layer_geometry(layer) {
                    place.loc += screen.loc;
                    docks.push(Dock {
                        surface: layer.wl_surface().clone(),
                        place,
                        screen,
                    });
                }
            }
        }
        docks
    }

    /// The docks not drawn now (M5.4f): those a window's frame overlaps,
    /// unless the pointer has brought them back.
    pub fn hidden_layers(&self) -> Vec<WlSurface> {
        if self.dock_shown {
            return Vec::new();
        }
        self.hiding_docks()
            .into_iter()
            .filter(|dock| {
                self.space.elements().any(|window| {
                    self.space
                        .element_geometry(window)
                        .is_some_and(|w| self.insets(window).frame(w).overlaps(dock.place))
                })
            })
            .map(|dock| dock.surface)
            .collect()
    }

    /// The pointer at `point` brings a hidden dock back when it reaches
    /// the dock's edge of the screen, and lets it hide again once it
    /// leaves the dock (M5.4f).
    pub fn reveal_docks(&mut self, point: Point<f64, Logical>) {
        let shown = self.hiding_docks().into_iter().any(|dock| {
            reaches_edge(point, dock.place, dock.screen)
                || (self.dock_shown && dock.place.to_f64().contains(point))
        });
        if shown != self.dock_shown {
            self.dock_shown = shown;
            self.dirty = true;
        }
    }

    /// The layer surface under `point` among `layers`, with its place on
    /// screen.
    pub fn layer_under(
        &self,
        layers: &[Layer],
        point: Point<f64, Logical>,
    ) -> Option<(LayerSurface, WlSurface, Point<f64, Logical>)> {
        let hidden = self.hidden_layers();
        for output in self.space.outputs() {
            let Some(screen) = self.space.output_geometry(output) else {
                continue;
            };
            let map = layer_map_for_output(output);
            for layer in layers {
                for surface in map.layers_on(*layer).rev() {
                    if hidden.contains(surface.wl_surface()) {
                        continue;
                    }
                    let Some(place) = map.layer_geometry(surface) else {
                        continue;
                    };
                    let origin = (place.loc + screen.loc).to_f64();
                    if let Some((under, offset)) =
                        surface.surface_under(point - origin, WindowSurfaceType::ALL)
                    {
                        return Some((surface.clone(), under, origin + offset.to_f64()));
                    }
                }
            }
        }
        None
    }

    /// A layer above the windows that asks for the keyboard alone, such
    /// as the launcher, gets it once, when it first shows; a click
    /// elsewhere takes it away again, as the launcher expects.
    fn give_keyboard(&mut self, output: &Output, surface: &WlSurface) {
        // Locked, the keyboard stays with the lock screen (M5.10).
        if self.is_locked() {
            return;
        }
        if !crate::state::has_buffer(surface) {
            // Hidden without being destroyed: it gives the keyboard back,
            // and gets it again when it shows.
            if self.keyboard_layer.as_ref() == Some(surface) {
                self.take_keyboard_back();
                self.keyboard_layer = None;
            }
            return;
        }
        if self.keyboard_layer.as_ref() == Some(surface) {
            return;
        }
        let wants = {
            let map = layer_map_for_output(output);
            map.layer_for_surface(surface, WindowSurfaceType::TOPLEVEL)
                .is_some_and(|layer| {
                    ABOVE.contains(&layer.layer())
                        && layer.cached_state().keyboard_interactivity
                            == KeyboardInteractivity::Exclusive
                })
        };
        if !wants {
            return;
        }
        let now = self.seat.get_keyboard().and_then(|k| k.current_focus());
        // From one card to the next, what had it before the first counts.
        if now.is_none() || now != self.keyboard_layer {
            self.desktop_had_keyboard = now.is_some_and(|now| {
                self.desktop_files()
                    .is_some_and(|(files, _)| *files.wl_surface() == now)
            });
        }
        self.keyboard_layer = Some(surface.clone());
        // An app's open menu would keep the keys (M8.76).
        self.end_menus();
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface.clone()), SERIAL_COUNTER.next_serial());
        }
        self.sync_toplevels();
    }

    /// A click on nothing takes the keyboard back from such a layer, as a
    /// click on a window does: the launcher closes, and the top window
    /// has the keyboard again.
    pub fn take_keyboard_back(&mut self) {
        let (Some(layer), Some(keyboard)) = (self.keyboard_layer.clone(), self.seat.get_keyboard())
        else {
            return;
        };
        if keyboard.current_focus().as_ref() != Some(&layer) {
            return;
        }
        self.give_keyboard_back();
    }

    /// The keyboard goes from a layer above the windows to what had it: the
    /// desktop's files (M8.51), else the top window.
    fn give_keyboard_back(&mut self) {
        if std::mem::take(&mut self.desktop_had_keyboard) && self.focus_desktop() {
            return;
        }
        if let Some(top) = self.space.elements().last().cloned() {
            self.focus(&top);
        } else {
            self.focus_no_window();
        }
    }

    fn keyboard_is_free(&self) -> bool {
        let keyboard = self.seat.get_keyboard();
        keyboard.is_some_and(|k| k.current_focus().is_none())
    }

    /// With no window to take it, the keyboard goes to the desktop's files,
    /// so the arrows reach them without the mouse (M8.51), else to nothing.
    pub fn focus_no_window(&mut self) {
        if !self.focus_desktop()
            && let Some(keyboard) = self.seat.get_keyboard()
        {
            keyboard.set_focus(self, None, SERIAL_COUNTER.next_serial());
        }
        self.sync_toplevels();
    }

    /// A click on the empty desktop gives the keyboard to the desktop's
    /// files (M8.51). Whether there are any.
    pub fn focus_desktop(&mut self) -> bool {
        let Some((files, _)) = self.desktop_files() else {
            return false;
        };
        self.focus_layer(&files);
        true
    }

    /// The desktop's files, the surface on the background layer that takes
    /// the keyboard (M8.51), and where the area the panels leave free on its
    /// screen starts, in the global logical space.
    pub fn desktop_files(&self) -> Option<(LayerSurface, Point<i32, Logical>)> {
        self.space.outputs().find_map(|output| {
            let map = layer_map_for_output(output);
            let files = map
                .layers_on(Layer::Background)
                .find(|layer| layer.can_receive_keyboard_focus())?;
            let screen = self.space.output_geometry(output)?;
            Some((files.clone(), screen.loc + map.non_exclusive_zone().loc))
        })
    }

    /// The surface of the desktop's files and where it lies, in the global
    /// logical space.
    pub fn desktop_files_surface(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        let (files, _) = self.desktop_files()?;
        self.space.outputs().find_map(|output| {
            let place = layer_map_for_output(output).layer_geometry(&files)?;
            let screen = self.space.output_geometry(output)?;
            Some((
                files.wl_surface().clone(),
                (screen.loc + place.loc).to_f64(),
            ))
        })
    }

    /// A click on a layer that takes the keyboard gives it the keyboard.
    pub fn focus_layer(&mut self, layer: &LayerSurface) {
        if !layer.can_receive_keyboard_focus() || self.is_locked() {
            return;
        }
        let surface = layer.wl_surface().clone();
        self.end_menus();
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface), SERIAL_COUNTER.next_serial());
        }
        // The window list shows no window as focused.
        self.sync_toplevels();
    }

    /// The `[[layers]]` of the state file: each screen's layer surfaces,
    /// bottom first, with their namespace, layer and place on screen.
    pub fn layers_toml(&self) -> Vec<Value> {
        let mut rows = Vec::new();
        for output in self.space.outputs() {
            let Some(screen) = self.space.output_geometry(output) else {
                continue;
            };
            let map = layer_map_for_output(output);
            for layer in BELOW.iter().rev().chain(ABOVE.iter().rev()) {
                for surface in map.layers_on(*layer) {
                    let Some(place) = map.layer_geometry(surface) else {
                        continue;
                    };
                    let mut t = Table::new();
                    t.insert(
                        "namespace".into(),
                        Value::String(surface.namespace().into()),
                    );
                    t.insert("layer".into(), Value::String(name(*layer).into()));
                    t.insert("output".into(), Value::String(output.name()));
                    for (key, value) in [
                        ("x", place.loc.x + screen.loc.x),
                        ("y", place.loc.y + screen.loc.y),
                        ("width", place.size.w),
                        ("height", place.size.h),
                    ] {
                        t.insert(key.into(), Value::Integer(value.into()));
                    }
                    rows.push(Value::Table(t));
                }
            }
        }
        rows
    }
}

/// A dock that may hide, with its place and its screen's, on screen.
struct Dock {
    surface: WlSurface,
    place: Rectangle<i32, Logical>,
    screen: Rectangle<i32, Logical>,
}

/// Whether `point` is within `EDGE` of the screen's edge that a dock at
/// `place` lies along: the bottom for a dock in the lower half, else the
/// top.
fn reaches_edge(
    point: Point<f64, Logical>,
    place: Rectangle<i32, Logical>,
    screen: Rectangle<i32, Logical>,
) -> bool {
    let (place, screen) = (place.to_f64(), screen.to_f64());
    let across = point.x >= screen.loc.x && point.x < screen.loc.x + screen.size.w;
    let lower = place.loc.y + place.size.h / 2.0 > screen.loc.y + screen.size.h / 2.0;
    across
        && if lower {
            point.y >= screen.loc.y + screen.size.h - EDGE
        } else {
            point.y < screen.loc.y + EDGE
        }
}

/// Tells a layer's surfaces its screen's scale, as windows hear theirs.
fn send_scale(output: &Output, layer: &LayerSurface) {
    let scale = output.current_scale();
    let transform = output.current_transform();
    layer.with_surfaces(|surface, data| {
        send_surface_state(surface, data, scale.integer_scale(), transform);
        with_fractional_scale(data, |fractional| {
            fractional.set_preferred_scale(scale.fractional_scale());
        });
    });
}

fn name(layer: Layer) -> &'static str {
    match layer {
        Layer::Background => "background",
        Layer::Bottom => "bottom",
        Layer::Top => "top",
        Layer::Overlay => "overlay",
    }
}

/// A surface that asks for a blur behind it (`backdrop.rs`): where it lies
/// among a frame's elements, the rectangles it blurs and how it is shown.
pub struct Spot {
    /// The index, in the frame's elements, just after the surface's own
    /// parts: the blur goes there, under the surface and over what lies
    /// behind.
    pub after: usize,
    /// The rectangles to blur, in the output's physical pixels.
    pub rects: Vec<Rectangle<i32, Physical>>,
    /// The centre the surface zooms about, as its parts have it.
    pub centre: Point<i32, Physical>,
    /// The surface's zoom, as its parts have it.
    pub zoom: f64,
    /// The surface's alpha, as its parts have it.
    pub alpha: f32,
    /// Whether the surface is popping up, so its blur is kept as it is.
    pub frozen: bool,
}

/// A surface's blur region (`blur_rects`) in the output's physical pixels:
/// each rectangle clipped to the surface, moved to its place and rounded at
/// both corners, so rows one logical pixel high leave no gap at fractional
/// scales.
fn blur_places(
    surface: &WlSurface,
    place: Rectangle<i32, Logical>,
    scale: f64,
) -> Vec<Rectangle<i32, Physical>> {
    let bounds = Rectangle::from_size(place.size);
    blur_rects(surface)
        .into_iter()
        .filter_map(|rect| {
            let rect = rect.intersection(bounds)?;
            let loc = rect.loc + place.loc;
            let a = loc.to_physical_precise_round(scale);
            let b = Point::from((loc.x + rect.size.w, loc.y + rect.size.h))
                .to_physical_precise_round(scale);
            let rect = Rectangle::from_extremities(a, b);
            (!rect.is_empty()).then_some(rect)
        })
        .collect()
}

/// `output`'s layer surfaces on `layers`, the topmost first, for drawing,
/// but for those `hidden`. A popup that popped up (M5.12b4) fades in and
/// grows about its centre, as a window opens. With `spots`, each surface
/// that asks for a blur behind it is noted there (`Spot`).
pub fn elements(
    renderer: &mut GlesRenderer,
    output: &Output,
    layers: &[Layer],
    scale: f64,
    hidden: &[WlSurface],
    animations: &Animations,
    mut spots: Option<&mut Vec<Spot>>,
) -> Vec<Drawn> {
    let map = layer_map_for_output(output);
    let now = animations.now();
    let mut elements = Vec::new();
    for layer in layers {
        for surface in map.layers_on(*layer).rev() {
            if hidden.contains(surface.wl_surface()) {
                continue;
            }
            let Some(place) = map.layer_geometry(surface) else {
                continue;
            };
            let look = animations.popup_look(surface.wl_surface(), now);
            let (alpha, zoom) = look.unwrap_or((1.0, 1.0));
            let parts = surface.render_elements::<WaylandSurfaceRenderElement<GlesRenderer>>(
                renderer,
                place.loc.to_physical_precise_round(scale),
                Scale::from(scale),
                alpha,
            );
            let centre = centre_of(place, Point::default(), scale, Point::default());
            elements.extend(
                parts
                    .into_iter()
                    .map(|e| zoomed(Element::Surface(e), centre, zoom)),
            );
            if let Some(spots) = spots.as_mut() {
                let rects = blur_places(surface.wl_surface(), place, scale);
                if !rects.is_empty() {
                    spots.push(Spot {
                        after: elements.len(),
                        rects,
                        centre,
                        zoom,
                        alpha,
                        frozen: look.is_some(),
                    });
                }
            }
        }
    }
    elements
}

/// Frame callbacks for `output`'s layer surfaces, after a frame is drawn:
/// only those on the layers `only` names when a game plays there (M7.7c),
/// every layer otherwise.
pub fn send_frames(output: &Output, now: Duration, only: Option<&[Layer]>) {
    let map = layer_map_for_output(output);
    for layer in map.layers() {
        if only.is_some_and(|only| !only.contains(&layer.layer())) {
            continue;
        }
        layer.send_frame(output, now, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }
}

impl WlrLayerShellHandler for Edel {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell
    }

    /// A layer surface goes on the screen it asked for, else the first.
    fn new_layer_surface(
        &mut self,
        surface: WlrLayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        // The clipboard history opens where the pointer is (M7.13).
        let here = (namespace == CLIPBOARD)
            .then(|| self.pointer_screen())
            .flatten()
            .and_then(|(name, _)| self.space.outputs().find(|o| o.name() == name).cloned());
        let output = output
            .as_ref()
            .and_then(Output::from_resource)
            .or(here)
            .or_else(|| self.space.outputs().next().cloned());
        let Some(output) = output else {
            eprintln!("edel-compositor: no screen for layer {namespace}");
            surface.send_close();
            return;
        };
        if let Err(e) =
            layer_map_for_output(&output).map_layer(&LayerSurface::new(surface, namespace))
        {
            eprintln!("edel-compositor: placing a layer failed: {e}");
        }
    }

    fn new_popup(&mut self, _parent: WlrLayerSurface, popup: PopupSurface) {
        let _ = self.popups.track_popup(popup.into());
    }

    fn layer_destroyed(&mut self, surface: WlrLayerSurface) {
        if self.keyboard_layer.as_ref() == Some(surface.wl_surface()) {
            self.keyboard_layer = None;
        }
        self.popup_gone(surface.wl_surface());
        let had_keyboard = self
            .seat
            .get_keyboard()
            .and_then(|k| k.current_focus())
            .is_some_and(|focus| &focus == surface.wl_surface());
        if had_keyboard {
            self.give_keyboard_back();
        }
        let before = self.window_areas();
        for output in self.space.outputs() {
            let mut map = layer_map_for_output(output);
            let gone = map
                .layers()
                .find(|l| l.layer_surface() == &surface)
                .cloned();
            if let Some(layer) = gone {
                map.unmap_layer(&layer);
            }
        }
        if self.window_areas() != before {
            self.relayout();
        }
        self.dirty = true;
        self.state_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dock_comes_back_only_from_its_own_edge_of_its_own_screen() {
        let screen = Rectangle::new((0, 0).into(), (1280, 800).into());
        let bottom = Rectangle::new((500, 740).into(), (280, 52).into());
        let top = Rectangle::new((500, 8).into(), (280, 52).into());
        let at = |x: f64, y: f64| Point::from((x, y));
        assert!(reaches_edge(at(10.0, 799.0), bottom, screen));
        assert!(!reaches_edge(at(640.0, 790.0), bottom, screen));
        assert!(!reaches_edge(at(640.0, 0.0), bottom, screen));
        assert!(reaches_edge(at(640.0, 0.5), top, screen));
        // The screen to the right is another screen.
        assert!(!reaches_edge(at(1300.0, 799.0), bottom, screen));
    }
}

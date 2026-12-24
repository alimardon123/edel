//! The pictures of an app's windows on shell-ui's card (roadmap M8.107).
//! shell-ui leaves a place on the card for each window and says which over
//! `edel-shell-v1` (`window_picture`); the compositor draws the window's own
//! textures there, made smaller. So a picture is live, no copy of a window is
//! ever made or handed out, and it costs one small textured rectangle, only
//! while the card is open. A minimized window shows its last picture.
//!
//! While the person points at a picture (`peek`) its window is drawn over the
//! others where it is, a minimized one where it was. Nothing is focused,
//! raised or moved, so letting go leaves the desktop as it was.
//!
//! Logs: `picture of T at X,Y WxH` when a place is told, and `peek at T` and
//! `peek ended`.

use smithay::backend::renderer::Renderer;
use smithay::backend::renderer::Texture;
use smithay::backend::renderer::element::texture::TextureRenderElement;
use smithay::backend::renderer::element::{Id, Kind};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::utils::CommitCounter;
use smithay::desktop::{Window, WindowSurfaceType, layer_map_for_output};
use smithay::output::Output;
use smithay::reexports::wayland_server::Resource;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{IsAlive, Logical, Point, Rectangle, Scale, Size, Transform};

use edel_compositor::pixels;

use crate::animate::Look;
use crate::decoration::{data, title};
use crate::render::{Drawn, Element, centre_of, zoomed};
use crate::rounded::Clipped;
use crate::state::Edel;

/// The corners of a picture, logical pixels.
const RADIUS: f64 = 4.0;

/// The ids a window's parts are drawn under, kept while a part shows the
/// same commit, so only a window that drew is drawn again.
type Ids = Vec<(Id, CommitCounter)>;

/// A window's place on a card.
struct Slot {
    surface: WlSurface,
    window: Window,
    /// On the surface, logical pixels.
    place: Rectangle<i32, Logical>,
    ids: Ids,
}

/// The pictures on the open card, and the window peeked at.
#[derive(Default)]
pub struct Pictures {
    slots: Vec<Slot>,
    peek: Option<Window>,
    peek_ids: Ids,
}

/// Where a window `size` big goes in `place`: as large as fits in its own
/// shape, never larger than it is, in the middle.
pub fn fitted(size: Size<i32, Logical>, place: Rectangle<i32, Logical>) -> Rectangle<f64, Logical> {
    let (w, h) = (f64::from(size.w.max(1)), f64::from(size.h.max(1)));
    let k = (f64::from(place.size.w) / w)
        .min(f64::from(place.size.h) / h)
        .min(1.0);
    let (w, h) = (w * k, h * k);
    Rectangle::new(
        (
            f64::from(place.loc.x) + (f64::from(place.size.w) - w) / 2.0,
            f64::from(place.loc.y) + (f64::from(place.size.h) - h) / 2.0,
        )
            .into(),
        (w, h).into(),
    )
}

impl Edel {
    /// shell-ui says `window`'s picture goes at `place` on its card
    /// `surface`; an empty place takes it away.
    pub fn picture_told(
        &mut self,
        surface: WlSurface,
        window: Window,
        place: Rectangle<i32, Logical>,
    ) {
        let slots = &mut self.pictures.slots;
        slots.retain(|s| s.surface != surface || s.window != window);
        if !place.is_empty() {
            eprintln!(
                "edel-compositor: picture of {} at {},{} {}x{}",
                title(&window),
                place.loc.x,
                place.loc.y,
                place.size.w,
                place.size.h
            );
            slots.push(Slot {
                surface,
                window,
                place,
                ids: Vec::new(),
            });
        }
        self.dirty = true;
    }

    /// The person points at `window`'s picture, or at none any more.
    pub fn peek_at(&mut self, window: Option<Window>) {
        if self.pictures.peek == window {
            return;
        }
        match &window {
            Some(window) => eprintln!("edel-compositor: peek at {}", title(window)),
            None => eprintln!("edel-compositor: peek ended"),
        }
        self.pictures.peek = window;
        self.pictures.peek_ids.clear();
        self.dirty = true;
    }

    /// The window drawn over the others while it is peeked at.
    pub fn peeked(&self) -> Option<&Window> {
        self.pictures.peek.as_ref()
    }

    /// The pictures of cards that went, and of windows that closed, go; so
    /// does the peek with the last card, should shell-ui end during one.
    fn prune_pictures(&mut self) {
        let fading = &self.animations.fading;
        self.pictures.slots.retain(|s| {
            s.window.alive()
                && (s.surface.is_alive() || fading.iter().any(|f| f.surface() == &s.surface))
        });
        let open = self.pictures.slots.iter().any(|s| s.surface.is_alive());
        if !open || self.pictures.peek.as_ref().is_some_and(|w| !w.alive()) {
            self.peek_at(None);
        }
    }

    /// The pictures on `output`'s card at `scale`, to lie over the card:
    /// they fade and grow with it as it opens and closes.
    pub fn window_picture_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
        scale: f64,
    ) -> Vec<Drawn> {
        if self.pictures.slots.is_empty() {
            return Vec::new();
        }
        self.prune_pictures();
        let now = self.animations.now();
        let mut slots = std::mem::take(&mut self.pictures.slots);
        let map = layer_map_for_output(output);
        let mut drawn = Vec::new();
        for slot in &mut slots {
            let card = map
                .layer_for_surface(&slot.surface, WindowSurfaceType::TOPLEVEL)
                .and_then(|layer| map.layer_geometry(layer));
            let (card, (alpha, zoom)) = match card {
                Some(card) => {
                    let look = self.animations.popup_look(&slot.surface, now);
                    (card, look.unwrap_or((1.0, 1.0)))
                }
                None => match self.animations.fading_look(&slot.surface, output, now) {
                    Some(fading) => fading,
                    None => continue,
                },
            };
            let place = Rectangle::new(card.loc + slot.place.loc, slot.place.size);
            let to = fitted(slot.window.geometry().size, place);
            let centre = centre_of(card, Point::default(), scale, Point::default());
            drawn.extend(
                self.scaled_window(renderer, &slot.window, to, scale, alpha, &mut slot.ids)
                    .into_iter()
                    .map(|e| zoomed(e, centre, zoom)),
            );
        }
        self.pictures.slots = slots;
        drawn
    }

    /// The window peeked at when it is minimized: its last picture in the
    /// frame it had, on the screen `screen`. One that is shown is drawn over
    /// the others with the windows.
    pub fn peek_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        screen: Rectangle<i32, Logical>,
        scale: f64,
    ) -> Vec<Drawn> {
        let Some(window) = self.pictures.peek.clone() else {
            return Vec::new();
        };
        let Some(frame) = self.desks.minimized_shown(&window) else {
            return Vec::new();
        };
        let insets = self.insets(&window);
        let inner = insets.window(frame);
        let to = Rectangle::new(inner.loc - screen.loc, inner.size);
        let mut ids = std::mem::take(&mut self.pictures.peek_ids);
        let mut parts = self.scaled_window(renderer, &window, to.to_f64(), scale, 1.0, &mut ids);
        self.pictures.peek_ids = ids;
        let content = Rectangle::new(
            to.loc.to_physical_precise_round(scale),
            to.size.to_physical_precise_round(scale),
        );
        let glass = screen.size.to_physical_precise_round(scale);
        let places = pixels::parts(content, inner.size, insets, scale, glass);
        let look = Look {
            alpha: 1.0,
            zoom: 1.0,
            offset: Point::default(),
        };
        parts.extend(self.frame_elements(renderer, &window, &places, scale, look));
        parts.into_iter().map(Drawn::Plain).collect()
    }

    /// `window`'s last picture, its content alone, filling `to` on the
    /// screen: cut to `to` with small round corners where the shader is
    /// there, so an app's own shadow never leaves the picture.
    fn scaled_window(
        &self,
        renderer: &mut GlesRenderer,
        window: &Window,
        to: Rectangle<f64, Logical>,
        scale: f64,
        alpha: f32,
        ids: &mut Ids,
    ) -> Vec<Element> {
        let geometry = window.geometry();
        let k = to.size.w / f64::from(geometry.size.w.max(1));
        let origin = to.loc - geometry.loc.to_f64().upscale(k);
        let context = renderer.context_id();
        let clip = Rectangle::new(
            to.loc.to_physical_precise_round(scale),
            to.size.to_physical_precise_round(scale),
        );
        // A minimized window peeked at is drawn in full, square as it was.
        let small = k < 0.99;
        let radii = [if small { (RADIUS * scale) as f32 } else { 0.0 }; 4];
        let frame = data(window).borrow();
        ids.truncate(frame.picture.len());
        let mut parts = Vec::new();
        for (n, part) in frame.picture.iter().enumerate() {
            match ids.get_mut(n) {
                Some(kept) if kept.1 == part.commit => {}
                Some(kept) => *kept = (Id::new(), part.commit),
                None => ids.push((Id::new(), part.commit)),
            }
            let texture = TextureRenderElement::from_static_texture(
                ids[n].0.clone(),
                context.clone(),
                (origin + part.at.to_f64().upscale(k)).to_physical(scale),
                part.texture.clone(),
                part.scale,
                part.transform,
                Some(alpha),
                Some(part.src),
                Some(part.size.to_f64().upscale(k).to_i32_round()),
                None,
                Kind::Unspecified,
            );
            parts.push(match &self.rounded {
                Some(rounded) => {
                    let plain =
                        part.transform == Transform::Normal && !part.texture.is_y_inverted();
                    Element::ClippedPicture(Clipped::new(
                        texture,
                        Scale::from(scale),
                        if small { &rounded.small } else { &rounded.clip },
                        clip,
                        radii,
                        part.texture.size(),
                        plain,
                    ))
                }
                None => Element::Picture(texture),
            });
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_its_place_in_the_window_s_own_shape() {
        let place = Rectangle::new((10, 20).into(), (208, 130).into());
        let wide = fitted((1300, 650).into(), place);
        assert_eq!(wide.size, (208.0, 104.0).into());
        assert_eq!(wide.loc, (10.0, 33.0).into());
        let tall = fitted((500, 1000).into(), place);
        assert_eq!(tall.size, (65.0, 130.0).into());
        assert_eq!(tall.loc, (81.5, 20.0).into());
        let small = fitted((100, 50).into(), place);
        assert_eq!(small.size, (100.0, 50.0).into(), "never made larger");
    }
}

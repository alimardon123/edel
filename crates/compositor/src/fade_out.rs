//! Popups fade out as they faded in (roadmap M8.52e): menus, quick
//! settings, the launcher and every other overlay surface that popped up
//! (`animate.rs`'s `popup_mapped`) leave their last picture behind when
//! they hide or go, fading out and shrinking a little over the style's
//! close length, as a closed window does. The picture is the textures the
//! popup showed in the last frame drawn (`remember_popups`), as a hidden
//! surface has let its own go.
//!
//! Logs: `popup NAMESPACE closes over N ms`, once a session for each.

use smithay::backend::renderer::Renderer;
use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::texture::TextureRenderElement;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::layer_map_for_output;
use smithay::output::Output;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle};
use smithay::wayland::shell::wlr_layer::Layer;

use edel_compositor::animation::{Anim, closing};

use crate::animate::{Part, surface_parts};
use crate::render::{Drawn, Element, centre_of, zoomed};
use crate::state::Edel;

/// A popup's last picture as drawn: its parts, its place on its screen,
/// the screen's name and its namespace.
pub struct Shown {
    parts: Vec<Part>,
    place: Rectangle<i32, Logical>,
    screen: String,
    namespace: String,
}

/// A popup's last picture, fading out.
pub struct Fading {
    anim: Anim,
    surface: WlSurface,
    parts: Vec<(Id, Part)>,
    place: Rectangle<i32, Logical>,
    screen: String,
}

impl Fading {
    pub fn done(&self, now: std::time::Duration) -> bool {
        self.anim.done(now)
    }

    pub fn surface(&self) -> &WlSurface {
        &self.surface
    }
}

impl Edel {
    /// Keeps the textures `output`'s popups show, for their fade out; only
    /// the overlay surfaces that popped up, so it costs nothing without one.
    pub fn remember_popups(&mut self, output: &Output) {
        let Some(context) = self.animations.context.clone() else {
            return;
        };
        if self.animations.style.close.is_zero() {
            return;
        }
        let map = layer_map_for_output(output);
        for layer in map.layers_on(Layer::Overlay) {
            let surface = layer.wl_surface();
            if !self.animations.popped(surface) {
                continue;
            }
            let Some(place) = map.layer_geometry(layer) else {
                continue;
            };
            let parts = surface_parts(&context, surface);
            if parts.is_empty() {
                continue;
            }
            self.animations.shown.insert(
                surface.clone(),
                Shown {
                    parts,
                    place,
                    screen: output.name(),
                    namespace: layer.namespace().to_string(),
                },
            );
        }
    }

    /// The popup `surface` hid or went: its last picture fades out, when
    /// it was drawn and closing takes time.
    pub fn fade_out(&mut self, surface: &WlSurface) {
        let Some(shown) = self.animations.shown.remove(surface) else {
            return;
        };
        let close = self.animations.style.close;
        if close.is_zero() {
            return;
        }
        if self.animations.closed_said.insert(shown.namespace.clone()) {
            eprintln!(
                "edel-compositor: popup {} closes over {} ms",
                shown.namespace,
                close.as_millis()
            );
        }
        let now = self.animations.now();
        self.animations.fading.push(Fading {
            anim: Anim::new(now, close),
            surface: surface.clone(),
            parts: shown.parts.into_iter().map(|p| (Id::new(), p)).collect(),
            place: shown.place,
            screen: shown.screen,
        });
        self.dirty = true;
    }

    /// The popups fading out on `output`, the newest on top, at `scale`.
    pub fn fading_elements(
        &self,
        renderer: &mut GlesRenderer,
        output: &Output,
        scale: f64,
    ) -> Vec<Drawn> {
        let now = self.animations.now();
        let style = &self.animations.style;
        let context = renderer.context_id();
        let name = output.name();
        let mut elements = Vec::new();
        for fading in self.animations.fading.iter().rev() {
            if fading.screen != name {
                continue;
            }
            let (alpha, zoom) = closing(style, fading.anim.eased(now, style.feel.popups));
            let centre = centre_of(fading.place, Point::default(), scale, Point::default());
            for (id, part) in &fading.parts {
                let at = (fading.place.loc + part.at).to_f64().to_physical(scale);
                let texture = TextureRenderElement::from_static_texture(
                    id.clone(),
                    context.clone(),
                    at,
                    part.texture.clone(),
                    part.scale,
                    part.transform,
                    Some(alpha),
                    Some(part.src),
                    Some(part.size),
                    None,
                    Kind::Unspecified,
                );
                elements.push(zoomed(Element::Picture(texture), centre, zoom));
            }
        }
        elements
    }
}

impl crate::animate::Animations {
    /// `surface` shows again: a picture of it still fading goes.
    pub fn shows_again(&mut self, surface: &WlSurface) {
        self.fading.retain(|f| &f.surface != surface);
    }

    /// Where `surface` is fading out on `output`, with its alpha and size,
    /// for what the compositor draws over it (M8.107).
    #[allow(clippy::type_complexity)]
    pub fn fading_look(
        &self,
        surface: &WlSurface,
        output: &Output,
        now: std::time::Duration,
    ) -> Option<(Rectangle<i32, Logical>, (f32, f64))> {
        let name = output.name();
        let fading = self
            .fading
            .iter()
            .find(|f| &f.surface == surface && f.screen == name)?;
        let eased = fading.anim.eased(now, self.style.feel.popups);
        Some((fading.place, closing(&self.style, eased)))
    }
}

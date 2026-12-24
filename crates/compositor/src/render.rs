//! What a frame draws, for both backends (M4.4): the cursor on top
//! (M4.6b), then the windows from the top down, each with its popups above
//! it and its title bar and border round it. Bars, borders and cursor
//! images keep their ids between frames, so damage tracking redraws only
//! what changed and an idle desktop draws nothing. While a window opens,
//! closes or slides (M5.11b), its parts are drawn as `animate.rs` says:
//! faded, grown or shrunk about its centre, or off its place.

use smithay::backend::renderer::Renderer;
use smithay::backend::renderer::Texture;
use smithay::backend::renderer::element::memory::{
    MemoryRenderBuffer, MemoryRenderBufferRenderElement,
};
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::backend::renderer::element::surface::{
    WaylandSurfaceRenderElement, WaylandSurfaceTexture, render_elements_from_surface_tree,
};
use smithay::backend::renderer::element::texture::TextureRenderElement;
use smithay::backend::renderer::element::utils::{
    Relocate, RelocateRenderElement, RescaleRenderElement,
};
use smithay::backend::renderer::element::{AsRenderElements, Element as _, Kind};
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexProgram, GlesTexture};
use smithay::desktop::{PopupManager, Window};
use smithay::input::pointer::{CursorIcon, CursorImageStatus};
use smithay::output::Output;
use smithay::utils::{Logical, Physical, Point, Rectangle, Scale, Size, Transform};

use edel_compositor::corners;
use edel_compositor::frame::{Border, Look};
use edel_compositor::pixels;
use edel_compositor::tokens::{Colour, Tokens};

use crate::animate::{Closing, Look as Seen};
use crate::decoration::data;
use crate::glance::painted;
use crate::glance_look;
use crate::pointer::surface_hotspot;
use crate::rounded::{Clipped, RingLook, ring_element, ring_once};
use crate::state::Edel;

smithay::backend::renderer::element::render_elements! {
    pub Element<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Bar=MemoryRenderBufferRenderElement<GlesRenderer>,
    Border=SolidColorRenderElement,
    Picture=TextureRenderElement<GlesTexture>,
    Clipped=crate::rounded::Clipped<WaylandSurfaceRenderElement<GlesRenderer>>,
    ClippedPicture=crate::rounded::Clipped<TextureRenderElement<GlesTexture>>,
    Ring=crate::rounded::Drawn,
    Exact=RescaleRenderElement<MemoryRenderBufferRenderElement<GlesRenderer>>,
}

// What a frame draws: elements as they are, or grown or shrunk about a
// window's centre while it opens or closes.
smithay::backend::renderer::element::render_elements! {
    pub Drawn<=GlesRenderer>;
    Plain=Element,
    Zoomed=RescaleRenderElement<Element>,
    Morphed=RelocateRenderElement<RescaleRenderElement<Element>>,
}

/// `element`, drawn for the frame `from` (in a screen's pixels), stretched
/// to `to` (M8.52d).
pub(crate) fn morphed(
    element: Element,
    from: Rectangle<f64, Physical>,
    to: Rectangle<f64, Physical>,
) -> Drawn {
    let by = Scale {
        x: to.size.w / from.size.w.max(1.0),
        y: to.size.h / from.size.h.max(1.0),
    };
    let grown = RescaleRenderElement::from_element(element, from.loc.to_i32_round(), by);
    let shift = (to.loc - from.loc).to_i32_round();
    Drawn::Morphed(RelocateRenderElement::from_element(
        grown,
        shift,
        Relocate::Relative,
    ))
}

/// `element` at `zoom` times its size about `centre`.
pub(crate) fn zoomed(element: Element, centre: Point<i32, Physical>, zoom: f64) -> Drawn {
    if (zoom - 1.0).abs() < f64::EPSILON {
        Drawn::Plain(element)
    } else {
        Drawn::Zoomed(RescaleRenderElement::from_element(element, centre, zoom))
    }
}

/// `buffer`, `pixels` big, drawn at exactly `place` on a screen at `scale`:
/// smithay takes a size in whole logical pixels alone, so it is made as if
/// they were the screen's and brought back to them.
fn exact(
    renderer: &mut GlesRenderer,
    buffer: &MemoryRenderBuffer,
    pixels: (i32, i32),
    place: Rectangle<i32, Physical>,
    scale: f64,
    alpha: f32,
) -> Option<Element> {
    if place.is_empty() {
        return None;
    }
    let element = MemoryRenderBufferRenderElement::from_buffer(
        renderer,
        place.loc.to_f64(),
        buffer,
        Some(alpha),
        Some(Rectangle::from_size(
            (f64::from(pixels.0), f64::from(pixels.1)).into(),
        )),
        Some(place.size.to_logical(1)),
        Kind::Unspecified,
    );
    match element {
        Ok(element) => Some(Element::Exact(RescaleRenderElement::from_element(
            element,
            place.loc,
            1.0 / scale,
        ))),
        Err(e) => {
            eprintln!("edel-compositor: drawing a window's frame failed: {e}");
            None
        }
    }
}

/// A plain side of a border at `at`, `buffer` already its size in pixels.
fn side(buffer: &SolidColorBuffer, at: Point<i32, Physical>, alpha: f32) -> Element {
    Element::Border(SolidColorRenderElement::from_buffer(
        buffer,
        at,
        1.0,
        alpha,
        Kind::Unspecified,
    ))
}

/// The opacity a window is drawn with (M5.12b3): the focused window's
/// `window_opacity` or the others' `window_opacity_unfocused`, as a share
/// of one. A fullscreen window is always opaque, as it covers the screen.
pub fn window_opacity(focused: bool, fullscreen: bool, tokens: &Tokens) -> f32 {
    if fullscreen {
        return 1.0;
    }
    let percent = if focused {
        tokens.window_opacity
    } else {
        tokens.window_opacity_unfocused
    };
    percent.min(100) as f32 / 100.0
}

/// The centre of `frame` on a screen at `screen`, in its pixels, moved by
/// `shift`.
pub(crate) fn centre_of(
    frame: Rectangle<i32, Logical>,
    screen: Point<i32, Logical>,
    scale: f64,
    shift: Point<i32, Physical>,
) -> Point<i32, Physical> {
    let centre = (frame.loc - screen).to_f64() + frame.size.to_f64().downscale(2.0).to_point();
    centre.to_physical(scale).to_i32_round() + shift
}

/// A border's plain left, right and bottom sides at `places`, those with a
/// colour and a place.
fn sides(
    buffers: &mut [SolidColorBuffer],
    places: &pixels::Parts,
    colours: [Option<Colour>; 3],
    alpha: f32,
) -> Vec<Element> {
    let places = [places.left, places.right, places.bottom];
    let mut parts = Vec::new();
    for ((buffer, place), colour) in buffers.iter_mut().zip(places).zip(colours) {
        let Some(colour) = colour.filter(|_| !place.is_empty()) else {
            continue;
        };
        buffer.update(place.size.to_logical(1), colour.rgba());
        parts.push(side(buffer, place.loc, alpha));
    }
    parts
}

/// The area of a rounded window's ring, its border below the bar.
fn ring_area(places: &pixels::Parts) -> Rectangle<i32, Physical> {
    Rectangle::new(
        places.left.loc,
        Size::from((
            places.bottom.size.w,
            places.bottom.loc.y + places.bottom.size.h - places.left.loc.y,
        )),
    )
}

/// How that ring looks: `border`'s colours, `side` wide with corners of
/// `radius`, both logical, a pixel wider inwards to reach `under` a content
/// that ends inside one.
fn ring_look(border: Border, side: i32, radius: u32, under: bool, scale: f64) -> RingLook {
    RingLook {
        start: border.start.rgba(),
        end: border.end.rgba(),
        edge: (pixels::px(side, scale) + i32::from(under)) as f32,
        radius: radius as f32 * scale as f32,
    }
}

/// `window`'s surfaces drawn at `origin`, as smithay draws a window: its
/// popups above its toplevel's tree, unclipped (M5.14). With `clip` (the
/// clip shader, the rectangle in pixels and the corner radii) the toplevel's
/// textures are clipped to their rounded corners; with `solid` only that
/// part counts as opaque (`pixels::solid`); a window with no toplevel is
/// drawn as smithay draws it.
fn surfaces(
    renderer: &mut GlesRenderer,
    window: &Window,
    origin: Point<i32, Physical>,
    scale: f64,
    alpha: f32,
    clip: Option<(GlesTexProgram, Rectangle<i32, Physical>, [f32; 4])>,
    solid: Option<Rectangle<i32, Physical>>,
) -> Vec<Element> {
    let Some(toplevel) = window.toplevel() else {
        return window
            .render_elements::<WaylandSurfaceRenderElement<GlesRenderer>>(
                renderer,
                origin,
                Scale::from(scale),
                alpha,
            )
            .into_iter()
            .map(Element::Surface)
            .collect();
    };
    let surface = toplevel.wl_surface();
    let mut elements = Vec::new();
    for (popup, popup_offset) in PopupManager::popups_for_surface(surface) {
        let offset = (window.geometry().loc + popup_offset - popup.geometry().loc)
            .to_physical_precise_round(scale);
        elements.extend(
            render_elements_from_surface_tree(
                renderer,
                popup.wl_surface(),
                origin + offset,
                Scale::from(scale),
                alpha,
                Kind::Unspecified,
            )
            .into_iter()
            .map(Element::Surface),
        );
    }
    let tree: Vec<WaylandSurfaceRenderElement<GlesRenderer>> = render_elements_from_surface_tree(
        renderer,
        surface,
        origin,
        Scale::from(scale),
        alpha,
        Kind::Unspecified,
    );
    let Some((program, rect, radii)) = clip else {
        elements.extend(tree.into_iter().map(|element| match solid {
            Some(solid) => Element::Clipped(Clipped::trimmed(element, Scale::from(scale), solid)),
            None => Element::Surface(element),
        }));
        return elements;
    };
    for element in tree {
        // A texture drawn untransformed and not upside down is clipped; any
        // other is drawn as it is, unclipped (`Clipped::new`'s `plain`).
        let clipped = match element.texture() {
            WaylandSurfaceTexture::Texture(texture) => Some((
                texture.size(),
                element.transform() == Transform::Normal && !texture.is_y_inverted(),
            )),
            WaylandSurfaceTexture::SolidColor(_) => None,
        };
        match clipped {
            Some((size, plain)) => elements.push(Element::Clipped(
                Clipped::new(
                    element,
                    Scale::from(scale),
                    &program,
                    rect,
                    radii,
                    size,
                    plain,
                )
                .solid(solid.unwrap_or(rect)),
            )),
            None => elements.push(Element::Surface(element)),
        }
    }
    elements
}

impl Edel {
    /// The opacity `window` is drawn with (M5.12b3), see [`window_opacity`].
    fn opacity_of(&self, window: &Window) -> f32 {
        let focused = self.focused_window().as_ref() == Some(window);
        window_opacity(focused, self.is_fullscreen(window), &self.tokens)
    }

    /// The cursor at the pointer, if it is on this screen.
    fn cursor_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        screen: Point<i32, smithay::utils::Logical>,
        scale: f64,
    ) -> Vec<Element> {
        let Some(pointer) = self.seat.get_pointer() else {
            return Vec::new();
        };
        let at = pointer.current_location() - screen.to_f64();
        let kind = if self.cursors.software {
            Kind::Unspecified
        } else {
            Kind::Cursor
        };
        if let Some(surface) = self.cursors.surface() {
            let origin = (at - surface_hotspot(&surface).to_f64())
                .to_physical(scale)
                .to_i32_round();
            return render_elements_from_surface_tree(
                renderer,
                &surface,
                origin,
                Scale::from(scale),
                1.0,
                kind,
            )
            .into_iter()
            .map(Element::Surface)
            .collect();
        }
        let CursorImageStatus::Named(icon) = self.cursors.status.clone() else {
            return Vec::new();
        };
        let px = (f64::from(self.cursors.size) * scale).round() as u32;
        // An app starting (M8.52c) makes the plain arrow the busy one.
        let name = if self.starting.busy() && icon == CursorIcon::Default {
            CursorIcon::Progress.name()
        } else {
            icon.name()
        };
        let image = self.cursors.image(name, px);
        let origin = at.to_physical(scale).to_i32_round::<i32>() - image.hotspot;
        // Drawn in the screen's own pixels, as title bars are.
        let size = Size::<f64, Physical>::from((f64::from(image.width), f64::from(image.height)));
        match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            origin.to_f64(),
            &image.buffer,
            None,
            Some(Rectangle::from_size((size.w, size.h).into())),
            Some(size.to_logical(scale).to_i32_round()),
            kind,
        ) {
            Ok(element) => vec![Element::Bar(element)],
            Err(e) => {
                eprintln!("edel-compositor: drawing the cursor failed: {e}");
                Vec::new()
            }
        }
    }

    /// Everything on `output`, front to back; while a new look is on its
    /// way, under the screen's picture in the old one (`relook.rs`).
    pub fn elements(&mut self, renderer: &mut GlesRenderer, output: &Output) -> Vec<Drawn> {
        self.elements_and_over(renderer, output).0
    }

    /// [`Edel::elements`], and how many of them, from the first, lie over
    /// the desktop: the pointer, what it drags and the message that the
    /// panel stopped.
    pub fn elements_and_over(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> (Vec<Drawn>, usize) {
        let (mut elements, over) = self.live_elements(renderer, output);
        self.old_look(renderer, output, &mut elements, over);
        (elements, over)
    }

    /// What `output` shows by itself, and how many of it lie over the
    /// desktop.
    fn live_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> (Vec<Drawn>, usize) {
        let Some(screen) = self.space.output_geometry(output) else {
            return (Vec::new(), 0);
        };
        let scale = output.current_scale().fractional_scale();
        let glass = output
            .current_mode()
            .map(|mode| output.current_transform().transform_size(mode.size))
            .unwrap_or_default();
        // Pixel for pixel for a game drawn at a whole fraction of the
        // screen (M8.28), smoothly for everything else.
        self.scale_for(renderer, output, scale);
        let now = self.animations.now();
        self.animations.prune(now);
        let mut elements: Vec<Drawn> = self
            .cursor_elements(renderer, screen.loc, scale)
            .into_iter()
            .map(Drawn::Plain)
            .collect();
        // What a drag carries, under the cursor and over the rest (M8.59).
        if let Some(pointer) = self.seat.get_pointer() {
            let at = pointer.current_location() - screen.loc.to_f64();
            elements.extend(
                self.drag_icon_elements(renderer, at, scale)
                    .into_iter()
                    .map(Drawn::Plain),
            );
        }
        // The message that the panel stopped, over everything (M8.56).
        elements.extend(self.stranded_elements(renderer, output, scale));
        let over = elements.len();
        // A locked session shows its lock screen alone (M5.10).
        if self.is_locked() {
            self.drop_look();
            self.drop_backdrop(output);
            elements.extend(self.lock_elements(renderer, output, scale));
            return (elements, over);
        }
        // The overview covers the screen while it is open (M5.2j).
        if self.overview.is_some() {
            self.drop_look();
            self.drop_backdrop(output);
            elements.extend(self.overview_elements(renderer, output, scale));
            return (elements, over);
        }
        // A game plays alone on its screen (M7.7c): its window is drawn,
        // the layers over it and the cursor, nothing else.
        let game = self.playing_on(output).cloned();
        // A title bar button's tooltip over everything but the cursor
        // (M8.50b), none over a game.
        if game.is_none() {
            let tip = self.bar_tip_elements(renderer, screen, scale);
            elements.extend(tip);
        }
        // The frame rate overlay over it (M8.27), under the cursor.
        if game.is_some() {
            let overlay = self.frame_rate_elements(renderer, output, scale);
            elements.extend(overlay);
        }
        let mut windows: Vec<_> = match &game {
            Some(top) => vec![top.clone()],
            None => self.space.elements().rev().cloned().collect(),
        };
        // The window whose picture the person points at, over the others for
        // that moment (M8.107).
        if let Some(at) = self
            .peeked()
            .and_then(|peek| windows.iter().position(|w| w == peek))
        {
            windows[..=at].rotate_right(1);
        }
        // Panels over the windows, backgrounds under them (M5.1a); a dock
        // a window covers is not drawn (M5.4f).
        let hidden = self.hidden_layers();
        // The blur behind the popups among them (`backdrop.rs`) lies under
        // each popup, so their places are noted as the parts are made.
        // Popups fading out over the rest (M8.52e).
        self.remember_popups(output);
        // The windows' pictures on shell-ui's card (M8.107), over the card.
        let pictured = self.window_picture_elements(renderer, output, scale);
        elements.extend(pictured);
        let fading = self.fading_elements(renderer, output, scale);
        elements.extend(fading);
        let base = elements.len();
        let mut spots = Vec::new();
        elements.extend(crate::layers::elements(
            renderer,
            output,
            self.layers_over(output),
            scale,
            &hidden,
            &self.animations,
            Some(&mut spots),
        ));
        for spot in &mut spots {
            spot.after += base;
        }
        let peeked = self.peek_elements(renderer, screen, scale);
        elements.extend(peeked);
        // Closed windows fading out where they were in the stack (M5.11b),
        // none behind a game (M7.7c).
        let mut pictures: Vec<(usize, Vec<Drawn>)> = if game.is_some() {
            Vec::new()
        } else {
            self.animations
                .closing
                .iter()
                .map(|closed| {
                    let drawn = self.closing_elements(renderer, closed, screen.loc, scale, now);
                    (closed.above, drawn)
                })
                .collect()
        };
        for (index, window) in windows.into_iter().enumerate() {
            for (_, drawn) in pictures.iter_mut().filter(|(above, _)| *above == index) {
                elements.append(drawn);
            }
            let Some(place) = self.space.element_geometry(&window) else {
                continue;
            };
            // A switch's key is built only while one runs (M5.14).
            let switch = if self.animations.switches.is_empty() {
                None
            } else {
                self.window_switch_key(&window)
            };
            let insets = self.insets(&window);
            let outer = insets.frame(place);
            // The app has taken in the size a morph asked for (M8.103).
            let answered = self.animations.awaited(&window)
                && window.toplevel().is_some_and(|toplevel| {
                    let asked = toplevel.with_pending_state(|state| state.size);
                    asked.is_some() && toplevel.current_state().size == asked
                });
            if self
                .animations
                .keeps_its_size(&window, now, outer, place.size, answered)
            {
                data(&window).borrow_mut().kept_size = Some(place.size);
            }
            let mut look = self.animations.look(&window, now, &switch);
            // The window's opacity (M5.12b3) multiplies its own fade, so its
            // picture, title bar and border all show it.
            look.alpha *= self.opacity_of(&window);
            let shift = look.offset.to_physical(scale).to_i32_round::<i32>();
            let origin = (place.loc - window.geometry().loc - screen.loc)
                .to_physical_precise_round(scale)
                + shift;
            // Rounded corners (M5.14): the window's surfaces are clipped to
            // its place in pixels, with the radii its frame leaves.
            let radius = self.corner_radius(&window);
            let content = Rectangle::new(
                origin + window.geometry().loc.to_physical_precise_round(scale),
                place.size.to_physical_precise_round(scale),
            );
            // Where the content ends inside a pixel, that pixel is not
            // taken as solid, so what is drawn under it shows, not black. A
            // fullscreen window has nothing under it.
            let solid = Some(pixels::solid(content, window.geometry(), scale))
                .filter(|solid| *solid != content && !self.is_fullscreen(&window));
            let clip = self.rounded.as_ref().filter(|_| radius > 0).map(|rounded| {
                let radii = corners::surface_radii(
                    radius as f32 * scale as f32,
                    insets.side as f32 * scale as f32,
                    insets.top > 0,
                );
                (rounded.clip.clone(), content, radii)
            });
            // An input method's popup (M6.8) lies above the window it types
            // into, so it comes first, as the top of the window's parts.
            let mut parts: Vec<Element> = window
                .toplevel()
                .map(|toplevel| {
                    crate::ime::popup_elements(
                        renderer,
                        toplevel.wl_surface(),
                        origin,
                        scale,
                        look.alpha,
                    )
                })
                .unwrap_or_default()
                .into_iter()
                .map(Element::Surface)
                .collect();
            parts.extend(surfaces(
                renderer, &window, origin, scale, look.alpha, clip, solid,
            ));
            self.remember_picture(&window);
            let places = pixels::parts(content, place.size, insets, scale, glass);
            parts.extend(self.frame_elements(renderer, &window, &places, scale, look));
            let centre = centre_of(outer, screen.loc, scale, shift);
            // Its shadow lies under the window's own parts (M5.12b3).
            let shadow = self.shadow_elements(renderer, &window, outer, screen.loc, scale, look);
            // A window maximized, put back or snapped morphs (M8.52d): it is
            // stretched from its frame to the frame between, under its old
            // picture stretched from the old frame, fading out.
            let pixels = |frame: Rectangle<f64, Logical>| {
                Rectangle::new(
                    (frame.loc - screen.loc.to_f64()).to_physical(scale)
                        + look.offset.to_physical(scale),
                    frame.size.to_physical(scale),
                )
            };
            match self.animations.morph_at(&window, now, outer, place.size) {
                Some(morph) => {
                    let between = pixels(morph.between);
                    let live = pixels(outer.to_f64());
                    if let Some((pictured, alpha)) = morph.old
                        && let Some(old) = self.animations.morph_picture(&window)
                    {
                        let fade = Seen {
                            alpha: alpha * look.alpha,
                            zoom: 1.0,
                            offset: look.offset,
                        };
                        let old = self.closing_parts(renderer, old, screen.loc, scale, fade);
                        let start = pixels(pictured.to_f64());
                        elements.extend(old.into_iter().map(|e| morphed(e, start, between)));
                    }
                    elements.extend(parts.into_iter().map(|e| morphed(e, live, between)));
                    elements.extend(shadow.into_iter().map(|e| morphed(e, live, between)));
                }
                None => {
                    elements.extend(parts.into_iter().map(|e| zoomed(e, centre, look.zoom)));
                    elements.extend(shadow.into_iter().map(|e| zoomed(e, centre, look.zoom)));
                }
            }
            // Where it lands at a screen's edge lies under it (M8.49).
            elements.extend(
                self.snap_elements(renderer, &window, screen.loc, scale)
                    .into_iter()
                    .map(Drawn::Plain),
            );
        }
        for (_, drawn) in &mut pictures {
            elements.append(drawn);
        }
        // The layers under the windows and the wallpaper are not drawn
        // behind a game (M7.7c), and nothing is blurred behind it.
        if game.is_some() {
            self.drop_look();
            self.drop_backdrop(output);
            return (elements, over);
        }
        // The drag's selection rectangle (M8.107): under the windows and the
        // panels, over the desktop.
        elements.extend(
            self.selection_elements(screen, scale)
                .into_iter()
                .map(Drawn::Plain),
        );
        elements.extend(crate::layers::elements(
            renderer,
            output,
            &crate::layers::BELOW,
            scale,
            &hidden,
            &self.animations,
            None,
        ));
        // The wallpaper lies under everything, so it comes last (M5.10c4b).
        elements.extend(self.wallpaper_elements(renderer, output, screen.size, scale));
        self.add_backdrops(renderer, output, &mut elements, spots);
        (elements, over)
    }

    /// The soft shadow under `window`'s frame `outer` (M5.12b3), drawn as
    /// the window's own parts are: faded with its look and grown about its
    /// centre. On every tier until frames still miss at Lite (M8.52a,
    /// `effects::Deadline::shapes`), never for a fullscreen window, and none at all for a shadow of no blur. The
    /// picture is painted again only when its size, scale or shadow changes.
    fn shadow_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        window: &Window,
        outer: Rectangle<i32, Logical>,
        screen: Point<i32, Logical>,
        scale: f64,
        look: Seen,
    ) -> Vec<Element> {
        if !self.deadline.shapes() || self.is_fullscreen(window) || self.tokens.shadow_blur == 0 {
            return Vec::new();
        }
        // The shadow follows the window's corners (M5.14); square, the 6 it
        // always had.
        let radius = match self.corner_radius(window) {
            0 => glance_look::SQUARE_SHADOW_RADIUS,
            r => r as f32,
        };
        let shows = format!(
            "{:?} {scale} {:?} {} {} {radius}",
            outer.size, self.tokens.shadow, self.tokens.shadow_blur, self.tokens.shadow_offset
        );
        if self
            .window_shadows
            .get(window)
            .is_none_or(|(p, _)| p.shows != shows)
        {
            match glance_look::shadow(outer.size.w, outer.size.h, scale, &self.tokens, radius) {
                Some((pixmap, margin)) => {
                    self.window_shadows
                        .insert(window.clone(), (painted(shows, &pixmap), margin));
                }
                None => return Vec::new(),
            }
        }
        let Some((picture, margin)) = self.window_shadows.get(window) else {
            return Vec::new();
        };
        // The picture stands `margin` pixels out from the frame on each side.
        let margin = f64::from(*margin);
        let shift = look.offset.to_physical(scale);
        let at = (outer.loc - screen).to_f64().to_physical(scale) + shift
            - Point::from((margin, margin));
        let pixels = (f64::from(picture.pixels.0), f64::from(picture.pixels.1));
        let size = Size::<f64, Physical>::from(pixels);
        let element = match MemoryRenderBufferRenderElement::from_buffer(
            renderer,
            at,
            &picture.buffer,
            Some(look.alpha),
            Some(Rectangle::from_size(pixels.into())),
            Some(size.to_logical(scale).to_i32_round()),
            Kind::Unspecified,
        ) {
            Ok(element) => element,
            Err(e) => {
                eprintln!("edel-compositor: drawing a window's shadow failed: {e}");
                return Vec::new();
            }
        };
        vec![Element::Bar(element)]
    }

    /// A closed window's last picture, fading out (M5.11b).
    fn closing_elements(
        &self,
        renderer: &mut GlesRenderer,
        closed: &Closing,
        screen: Point<i32, Logical>,
        scale: f64,
        now: std::time::Duration,
    ) -> Vec<Drawn> {
        let look = self.animations.closing_look(closed, now);
        let shift = look.offset.to_physical(scale);
        let centre = centre_of(closed.frame, screen, scale, shift.to_i32_round());
        self.closing_parts(renderer, closed, screen, scale, look)
            .into_iter()
            .map(|e| zoomed(e, centre, look.zoom))
            .collect()
    }

    /// A window's last picture drawn as `look` says, unzoomed: a closed
    /// window's, or a morphing window's old one (M8.52d).
    fn closing_parts(
        &self,
        renderer: &mut GlesRenderer,
        closed: &Closing,
        screen: Point<i32, Logical>,
        scale: f64,
        look: Seen,
    ) -> Vec<Element> {
        let context = renderer.context_id();
        let shift = look.offset.to_physical(scale);
        let at = |p: Point<i32, Logical>| (p - screen).to_f64().to_physical(scale) + shift;
        // A rounded closing window's pictures are clipped to the place it
        // had (M5.14), with the radii its frame leaves.
        let clip = self
            .rounded
            .as_ref()
            .zip(closed.clip_frame)
            .filter(|_| closed.radius > 0)
            .map(|(rounded, place)| {
                let rect = Rectangle::new(
                    at(place.loc).to_i32_round::<i32>(),
                    place.size.to_physical_precise_round(scale),
                );
                let top = place.loc.y - closed.frame.loc.y;
                let radii = corners::surface_radii(
                    closed.radius as f32 * scale as f32,
                    closed.insets.side as f32 * scale as f32,
                    top > 0,
                );
                (&rounded.clip, rect, radii)
            });
        let mut parts: Vec<Element> = closed
            .parts
            .iter()
            .map(|(id, part)| {
                let texture = TextureRenderElement::from_static_texture(
                    id.clone(),
                    context.clone(),
                    at(part.at),
                    part.texture.clone(),
                    part.scale,
                    part.transform,
                    Some(look.alpha),
                    Some(part.src),
                    Some(part.size),
                    None,
                    Kind::Unspecified,
                );
                match clip {
                    Some((program, rect, radii)) => {
                        let plain =
                            part.transform == Transform::Normal && !part.texture.is_y_inverted();
                        Element::ClippedPicture(Clipped::new(
                            texture,
                            Scale::from(scale),
                            program,
                            rect,
                            radii,
                            part.texture.size(),
                            plain,
                        ))
                    }
                    None => Element::Picture(texture),
                }
            })
            .collect();
        let place = closed.insets.window(closed.frame);
        let content = Rectangle::new(
            at(place.loc).to_i32_round::<i32>(),
            place.size.to_physical_precise_round(scale),
        );
        let places = pixels::parts(content, place.size, closed.insets, scale, Size::default());
        if let Some(bar) = &closed.bar {
            let (buffer, size) = (&bar.buffer, bar.pixels);
            parts.extend(exact(renderer, buffer, size, places.bar, scale, look.alpha));
        }
        // A rounded window's border is one ring (M5.14); a square one keeps
        // its sides and its strip.
        if let (Some(rounded), Some(_), Some(border)) =
            (self.rounded.as_ref(), closed.clip_frame, closed.border)
        {
            let look_of = ring_look(
                border,
                closed.insets.side,
                closed.radius,
                places.under,
                scale,
            );
            parts.push(Element::Ring(ring_once(
                &rounded.ring,
                ring_area(&places),
                look_of,
                look.alpha,
                scale,
            )));
            return parts;
        }
        let sides = [places.left, places.right, places.bottom];
        for (buffer, place) in closed.borders.iter().zip(sides) {
            parts.push(side(buffer, place.loc, look.alpha));
        }
        if let Some(strip) = &closed.strip {
            let (buffer, size) = (&strip.buffer, strip.pixels);
            parts.extend(exact(
                renderer,
                buffer,
                size,
                places.bottom,
                scale,
                look.alpha,
            ));
        }
        parts
    }

    /// `window`'s title bar and border, if it has our frame, at
    /// `places` in the screen's pixels, faded as `seen` says while it
    /// animates.
    pub(crate) fn frame_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        window: &Window,
        places: &pixels::Parts,
        scale: f64,
        seen: Seen,
    ) -> Vec<Element> {
        let is_focused = self.focused_window().as_ref() == Some(window);
        let mut parts = Vec::new();
        let insets = self.insets(window);
        if insets.top == 0 {
            // A maximized app with a bar of its own reaches the edge too.
            if self.is_maximized(window) {
                let frame = &mut *data(window).borrow_mut();
                let colours = [Some(self.tokens.window); 3];
                parts.extend(sides(&mut frame.borders, places, colours, seen.alpha));
            }
            return parts;
        }
        let border = Border::of(&self.tokens, is_focused);
        let radius = self.corner_radius(window);
        // The bar is drawn in the screen's own pixels, so it stays sharp
        // at any scale.
        let pixels = places.bar.size;
        // The app's icon left of the title, 16 px as the mockups draw it.
        let icon_px = (16.0 * scale).round() as u32;
        let icon_name = self.app_icons.name(&crate::decoration::app_id(window));
        let look = Look {
            width: pixels.w,
            height: pixels.h,
            scale_120: (scale * 120.0).round() as u32,
            title: self.bar_title(window),
            icon: icon_name.clone(),
            focused: is_focused,
            maximized: self.is_maximized(window),
            hovered: self
                .hover
                .as_ref()
                .filter(|(w, _)| w == window)
                .map(|(_, b)| *b),
            text: self.text.is_some(),
            text_key: self.text_key,
            side: self.settings.button_side(),
            shown: self.shown(window),
            scheme: self.settings.color_scheme,
            border,
            radius: (f64::from(radius) * scale).round() as u32,
        };
        let mut frame = data(window).borrow_mut();
        let icon = icon_name.and_then(|name| self.app_icons.picture(&name, icon_px));
        let bar = frame.bar(look, &self.tokens, self.text.as_mut(), icon);
        parts.extend(exact(
            renderer,
            bar,
            (pixels.w, pixels.h),
            places.bar,
            scale,
            seen.alpha,
        ));
        // A rounded window's border is one ring (M5.14), its bottom corners
        // curved, drawn below the bar and moved with it as the bar is.
        let lined = insets.side > 0 || insets.bottom > 0;
        if let Some(rounded) = self.rounded.as_ref().filter(|_| radius > 0 && lined) {
            parts.push(Element::Ring(ring_element(
                &mut frame.ring,
                &rounded.ring,
                ring_area(places),
                ring_look(border, insets.side, radius, places.under, scale),
                seen.alpha,
                scale,
            )));
            return parts;
        }
        // The border round the window, as the mockups draw it (M5.12b2b):
        // its left and right sides in the colours of its two ends, its
        // bottom in one colour, or a gradient of the two as a texture. The
        // bar draws its own part of it. A maximized window has no line, and
        // its background only under an end inside a pixel.
        let (start, end) = if lined {
            (border.start, border.end)
        } else {
            (self.tokens.window, self.tokens.window)
        };
        let colours = [Some(start), Some(end), (start == end).then_some(start)];
        parts.extend(sides(&mut frame.borders, places, colours, seen.alpha));
        if start != end {
            let px = (places.bottom.size.w, places.bottom.size.h);
            let strip = frame.gradient(px, border);
            parts.extend(exact(renderer, strip, px, places.bottom, scale, seen.alpha));
        }
        parts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focused_and_the_other_windows_take_their_own_opacity() {
        let mut tokens = Tokens::built_in();
        tokens.window_opacity = 90;
        tokens.window_opacity_unfocused = 70;
        assert_eq!(window_opacity(true, false, &tokens), 0.9);
        assert_eq!(window_opacity(false, false, &tokens), 0.7);
    }

    #[test]
    fn a_fullscreen_window_is_always_opaque() {
        let mut tokens = Tokens::built_in();
        tokens.window_opacity = 20;
        tokens.window_opacity_unfocused = 20;
        assert_eq!(window_opacity(true, true, &tokens), 1.0);
        assert_eq!(window_opacity(false, true, &tokens), 1.0);
    }

    #[test]
    fn the_release_draws_every_window_opaque() {
        let tokens = Tokens::built_in();
        assert_eq!(window_opacity(true, false, &tokens), 1.0);
        assert_eq!(window_opacity(false, false, &tokens), 1.0);
    }
}

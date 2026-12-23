//! Windows snap to the screen's edges (roadmap M8.49): the side of it that
//! needs the display. `grabs.rs` asks [`Edel::snap_zone`] on each motion of
//! a move; the place it lands is drawn under the window as an accent
//! outline over a faint accent fill, plain colours so it shows on every
//! tier; when the window is let go there, [`Edel::snap_to`] maximizes it
//! (the top) or puts it in its half or quarter, remembering its frame so
//! dragging it away gives it its size again (`unmaximize_under`). The
//! maths of the zones and places is `edel_compositor::snap`. The outline
//! has round corners and stands a little inside its place; it fades in as
//! a window opens, growing out of the one dragged, glides from place to
//! place (M8.103), and fades out as a window closes (M8.52b,
//! `Animations::outline_in`), the place it left kept in
//! `Edel::snap_leaving` until it has gone. Its corners are four small
//! pictures and the rest plain rectangles, so it costs a software renderer
//! no more than a square one.
//!
//! The keyboard (M8.49c), in a floating workspace: Super+Shift and an
//! arrow steps the focused window from zone to zone ([`Edel::snap_key`]),
//! and Super+Alt+Shift and an arrow arranges every window of its screen,
//! the focused one taking that half ([`Edel::arrange_windows`]); they stay
//! floating, and each goes back to its own size when dragged away.
//!
//! Two snapped windows that meet share the line between them (M8.49b):
//! a resize of one from that edge moves the others' edges with it
//! ([`Edel::share_line`]), and all stay snapped; a snapped window keeps
//! its share of the area when a panel moves or the scale changes
//! ([`Edel::refit_snapped`], from `Edel::relayout`).
//!
//! Logs: `window TITLE snapped ZONE at X,Y WxH` (the frame), `window TITLE
//! back to its own size`, `arranged N windows WAY, TITLE first`, `windows
//! A and B share the line at X`, `window TITLE keeps its share of the
//! screen at X,Y WxH`.

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::memory::{
    MemoryRenderBuffer, MemoryRenderBufferRenderElement,
};
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::Window;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{ResizeEdge, State};
use smithay::utils::{Logical, Physical, Point, Rectangle, Size, Transform};
use tiny_skia::{BlendMode, FillRule, Paint, Pixmap, Shader};

use edel::draw::rounded;
use edel_compositor::layout::Direction;
use edel_compositor::snap::{self, Step, Zone};
use edel_compositor::tokens::Colour;

use crate::decoration::{data, title};
use crate::render::Element;
use crate::state::Edel;

/// The outline's width, and how far it stands inside its place, logical
/// pixels.
const EDGE: f64 = 2.0;
const INSET: i32 = 6;

/// How strongly the accent fills the place, and draws its edge.
const FILL: f32 = 0.28;
const LINE: f32 = 0.9;

/// Where the window being dragged lands if let go now.
pub struct Preview {
    pub window: Window,
    pub zone: Zone,
    /// The frame it takes there.
    pub frame: Rectangle<i32, Logical>,
}

/// The outline's parts, kept between frames so only a change is drawn.
#[derive(Default)]
pub struct Buffers {
    fill: [SolidColorBuffer; 3],
    edges: [SolidColorBuffer; 4],
    /// The four corners and what they show: the corner's side, its radius
    /// and the line, in the screen's pixels, and the accent.
    corners: Option<(Corner, [MemoryRenderBuffer; 4])>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Corner {
    side: i32,
    radius: i32,
    line: i32,
    accent: Colour,
}

impl Corner {
    /// The four corners, top left first and round to the bottom left.
    fn paint(self) -> Option<[MemoryRenderBuffer; 4]> {
        let whole = self.picture()?;
        let size = self.side;
        let part = |x: i32, y: i32| {
            let rect = tiny_skia::IntRect::from_xywh(x * size, y * size, size as u32, size as u32)?;
            let part = whole.clone_rect(rect)?;
            Some(MemoryRenderBuffer::from_slice(
                part.data(),
                Fourcc::Abgr8888,
                (size, size),
                1,
                Transform::Normal,
                None,
            ))
        };
        Some([part(0, 0)?, part(1, 0)?, part(1, 1)?, part(0, 1)?])
    }

    /// The outline of a square two corners wide: the fill and the line
    /// round it.
    fn picture(self) -> Option<Pixmap> {
        let size = (self.side * 2) as f32;
        let mut pixmap = Pixmap::new(size as u32, size as u32)?;
        let whole = |inset: f32| {
            let radius = (self.radius as f32 - inset).max(0.0);
            rounded(inset, inset, size - 2.0 * inset, size - 2.0 * inset, radius)
        };
        let mut paint = |inset: f32, colour: [f32; 4], mode| {
            let path = whole(inset)?;
            let [r, g, b, a] = colour;
            let paint = Paint {
                shader: Shader::SolidColor(tiny_skia::Color::from_rgba(r, g, b, a)?),
                blend_mode: mode,
                anti_alias: true,
                ..Paint::default()
            };
            pixmap.fill_path(&path, &paint, FillRule::Winding, Default::default(), None);
            Some(())
        };
        let [r, g, b, _] = self.accent.rgba();
        // The line's shape whole, then the fill cut into it.
        paint(0.0, [r, g, b, LINE], BlendMode::SourceOver)?;
        let line = self.line as f32;
        if line * 2.0 < size {
            paint(line, [0.0, 0.0, 0.0, 1.0], BlendMode::DestinationOut)?;
            paint(line, [r, g, b, FILL], BlendMode::Plus)?;
        }
        Some(pixmap)
    }
}

impl Edel {
    /// Whether `window` is snapped to an edge.
    pub fn is_snapped(&self, window: &Window) -> bool {
        data(window).borrow().snapped.is_some()
    }

    /// `window`, moved with the pointer at `at`: the zone it lands in if
    /// let go now, shown under it. None in a tiling workspace, which
    /// places its windows itself, and away from the edges.
    pub fn snap_zone(&mut self, window: &Window, at: Point<f64, Logical>) -> Option<Zone> {
        let found = self.zone_at(window, at);
        let shown = self.snap_preview.as_ref().map(|p| (p.zone, p.frame));
        if found != shown {
            let was = self.snap_preview.take();
            self.snap_preview = found.map(|(zone, frame)| Preview {
                window: window.clone(),
                zone,
                frame,
            });
            match (&was, &self.snap_preview) {
                (_, Some(to)) => {
                    let to = shown_at(to.frame);
                    let from = self.frame_of(window).unwrap_or(to);
                    self.animations.outline_in(from, to);
                }
                (Some(_), None) => self.fade_snap_outline(was),
                _ => {}
            }
            self.dirty = true;
        }
        found.map(|(zone, _)| zone)
    }

    fn zone_at(
        &self,
        window: &Window,
        at: Point<f64, Logical>,
    ) -> Option<(Zone, Rectangle<i32, Logical>)> {
        if self.desks.layout_of(window).rearranges() {
            return None;
        }
        let output = self.space.output_under(at).next()?.clone();
        let screen = self.space.output_geometry(&output)?;
        let screens: Vec<_> = self
            .space
            .outputs()
            .filter_map(|o| self.space.output_geometry(o))
            .collect();
        let zone = snap::zone(at, screen, &screens)?;
        let area = self
            .window_areas()
            .into_iter()
            .find(|(name, _)| *name == output.name())
            .map(|(_, area)| area)?;
        Some((zone, snap::place(zone, area)))
    }

    /// The outline goes, the window let go away from the edges.
    pub fn drop_snap_preview(&mut self) {
        let was = self.snap_preview.take();
        if was.is_some() {
            self.fade_snap_outline(was);
            self.dirty = true;
        }
    }

    /// The outline at `was` fades out where it was.
    fn fade_snap_outline(&mut self, was: Option<Preview>) {
        self.snap_leaving = was;
        self.animations.outline_out();
    }

    /// `window` let go in `zone`: the top maximizes it, a side or a corner
    /// puts its frame in that half or quarter.
    pub fn snap_to(&mut self, window: &Window, zone: Zone) {
        let Some(preview) = self.snap_preview.take() else {
            return;
        };
        self.dirty = true;
        let (zone_was, window_was) = (preview.zone, preview.window.clone());
        self.fade_snap_outline(Some(preview));
        let Some(preview) = self.snap_leaving.as_ref() else {
            return;
        };
        let frame = preview.frame;
        if zone_was != zone || &window_was != window {
            return;
        }
        if zone == Zone::Top {
            self.maximize(window);
        } else {
            self.snap_frame(window, Some(zone), frame);
        }
        log_snap(window, zone, frame);
    }

    /// Puts `window`'s frame at `frame`, in `zone` or arranged, keeping the
    /// frame it had before it first snapped.
    fn snap_frame(&mut self, window: &Window, zone: Option<Zone>, frame: Rectangle<i32, Logical>) {
        if self.is_maximized(window) {
            self.unmaximize(window);
        }
        let Some(before) = self.frame_of(window) else {
            return;
        };
        let centre = frame.loc.to_f64() + frame.size.to_f64().to_point().downscale(2.0);
        let area = self.screen_at(centre).map(|(_, area)| area);
        let before = self.keep(window, before);
        {
            let mut data = data(window).borrow_mut();
            let before = data.snapped.map_or(before, |(b, _)| b);
            data.snapped = Some((before, zone));
            data.snapped_in = area;
        }
        self.morph(window, frame);
        let place = self.insets(window).window(frame);
        self.placed(window, place);
    }

    /// The zone `window` is in: the top when maximized.
    fn zone_of(&self, window: &Window) -> Option<Zone> {
        if self.is_maximized(window) {
            return Some(Zone::Top);
        }
        data(window).borrow().snapped.and_then(|(_, zone)| zone)
    }

    /// Super+Shift and an arrow in a floating workspace: the focused window
    /// steps `way` from the zone it is in (`snap::step`).
    pub fn snap_key(&mut self, window: &Window, way: Direction) {
        let Some((_, area)) = self.home(window) else {
            return;
        };
        let zone = self.zone_of(window);
        // An arranged window (snapped, in no zone) goes back with Down too.
        let arranged = zone.is_none() && self.is_snapped(window);
        let step = match way {
            Direction::Down if arranged => Step::Restore,
            _ => snap::step(zone, way),
        };
        match step {
            Step::Stay => {}
            Step::To(Zone::Top) => {
                self.maximize(window);
                log_snap(window, Zone::Top, area);
            }
            Step::To(zone) => {
                let frame = snap::place(zone, area);
                self.snap_frame(window, Some(zone), frame);
                log_snap(window, zone, frame);
            }
            Step::Restore => {
                if self.is_maximized(window) {
                    self.unmaximize(window);
                } else {
                    let Some((before, _)) = data(window).borrow_mut().snapped.take() else {
                        return;
                    };
                    let before = self.kept_frame(window, &before);
                    self.morph(window, before);
                    let place = self.insets(window).window(before);
                    self.placed(window, place);
                }
                eprintln!(
                    "edel-compositor: window {} back to its own size",
                    title(window)
                );
            }
        }
    }

    /// Super+Alt+Shift and an arrow in a floating workspace: the focused
    /// window takes that half of its screen and every other window shown
    /// there shares the other half (`snap::arrange`), all still floating.
    pub fn arrange_windows(&mut self, way: Direction) {
        let Some(focused) = self.focused_window() else {
            return;
        };
        if self.desks.layout_of(&focused).rearranges() {
            return;
        }
        let Some((_, area)) = self.home(&focused) else {
            return;
        };
        let layout = self.desks.layout_of(&focused);
        let screen = layout.screen_of(&focused);
        let mut windows = vec![focused.clone()];
        windows.extend(
            self.space
                .elements()
                .filter(|w| **w != focused)
                .filter(|w| layout.screen_of(w) == screen)
                .cloned()
                .collect::<Vec<_>>(),
        );
        let frames = snap::arrange(way, area, windows.len());
        for (window, frame) in windows.iter().zip(frames) {
            self.snap_frame(window, None, frame);
        }
        eprintln!(
            "edel-compositor: arranged {} windows {}, {} first",
            windows.len(),
            way.name(),
            title(&focused)
        );
    }

    /// A snapped `window`'s frame once the area it snapped in changed, a
    /// panel moved or the scale did (M8.49b): the same share of the new
    /// area (`snap::refit`); None when it is not snapped or nothing
    /// changed.
    pub fn refit_snapped(&mut self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let was = {
            let data = data(window).borrow();
            data.snapped?;
            data.snapped_in?
        };
        let (_, now) = self.home(window)?;
        if now == was {
            return None;
        }
        let frame = snap::refit(self.frame_of(window)?, was, now);
        data(window).borrow_mut().snapped_in = Some(now);
        eprintln!(
            "edel-compositor: window {} keeps its share of the screen at {},{} {}x{}",
            title(window),
            frame.loc.x,
            frame.loc.y,
            frame.size.w,
            frame.size.h
        );
        Some(frame)
    }

    /// The snapped windows whose frames meet snapped `window`'s edge that
    /// a resize from `edges` moves, with their places (M8.49b): two
    /// halves, or a half and the quarters beside it; none for a window
    /// not snapped, for the top or bottom edge, and in tiling.
    pub fn line_partners(
        &self,
        window: &Window,
        place: Rectangle<i32, Logical>,
        edges: ResizeEdge,
    ) -> Vec<(Window, Rectangle<i32, Logical>)> {
        let Some(right) = crate::grabs::side_of(edges) else {
            return Vec::new();
        };
        if !self.is_snapped(window) || self.desks.layout_of(window).rearranges() {
            return Vec::new();
        }
        let frame = self.insets(window).frame(place);
        let others: Vec<(Window, Rectangle<i32, Logical>)> = self
            .space
            .elements()
            .filter(|w| *w != window && self.is_snapped(w))
            .filter_map(|w| Some((w.clone(), self.space.element_geometry(w)?)))
            .collect();
        let frames: Vec<_> = others
            .iter()
            .map(|(w, p)| self.insets(w).frame(*p))
            .collect();
        snap::partners(frame, right, &frames)
            .into_iter()
            .map(|i| others[i].clone())
            .collect()
    }

    /// `window`, resized from `edges` at `initial` to `place`, moves the
    /// line it shares with `partners` (their places when the resize
    /// began): they follow it, each kept at least `grabs::MIN_W` wide;
    /// returns `window`'s place, kept the same way.
    pub fn share_line(
        &mut self,
        window: &Window,
        initial: Rectangle<i32, Logical>,
        place: Rectangle<i32, Logical>,
        edges: ResizeEdge,
        partners: &[(Window, Rectangle<i32, Logical>)],
    ) -> Rectangle<i32, Logical> {
        let Some(right) = crate::grabs::side_of(edges) else {
            return place;
        };
        let insets = self.insets(window);
        let (was, now) = (insets.frame(initial), insets.frame(place));
        let wanted = if right {
            now.loc.x + now.size.w
        } else {
            now.loc.x
        };
        let grabbed = Rectangle::new(
            (was.loc.x, now.loc.y).into(),
            (was.size.w, now.size.h).into(),
        );
        let frames: Vec<_> = partners
            .iter()
            .map(|(w, p)| self.insets(w).frame(*p))
            .collect();
        let (frame, moved) = snap::share_line(grabbed, right, &frames, wanted, crate::grabs::MIN_W);
        for ((other, _), to) in partners.iter().zip(moved) {
            let at = self.insets(other).window(to);
            let size = self
                .space
                .element_geometry(other)
                .map_or(at.size, |g| g.size);
            crate::grabs::resize_to(other, at, size);
            self.space.map_element(other.clone(), at.loc, false);
        }
        insets.window(frame)
    }

    /// The resize that moved a shared line ended: every window keeps its
    /// new size and stays snapped, so it still follows the area and
    /// dragging it away gives it its own size back.
    pub fn line_shared(
        &mut self,
        window: &Window,
        place: Rectangle<i32, Logical>,
        partners: &[(Window, Rectangle<i32, Logical>)],
    ) {
        let mut names = vec![title(window)];
        for (other, _) in partners {
            if let Some(toplevel) = other.toplevel() {
                toplevel.with_pending_state(|state| state.states.unset(State::Resizing));
                toplevel.send_pending_configure();
            }
            if let Some(at) = self.space.element_geometry(other) {
                self.placed(other, at);
            }
            names.push(title(other));
        }
        let frame = self.insets(window).frame(place);
        let line = if partners
            .iter()
            .filter_map(|(w, _)| self.frame_of(w))
            .any(|f| f.loc.x >= frame.loc.x + frame.size.w)
        {
            frame.loc.x + frame.size.w
        } else {
            frame.loc.x
        };
        eprintln!(
            "edel-compositor: windows {} share the line at {line}",
            names.join(" and ")
        );
    }

    /// `window` resized by hand: it is no longer snapped, and keeps the
    /// size it was given.
    pub fn unsnapped(&mut self, window: &Window) {
        data(window).borrow_mut().snapped = None;
    }

    /// The outline of where `window` lands, when it is the one dragged to
    /// an edge, in the screen at `screen`'s pixels: its corners, its edges,
    /// then the fill.
    pub fn snap_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        window: &Window,
        screen: Point<i32, Logical>,
        scale: f64,
    ) -> Vec<Element> {
        let now = self.animations.now();
        let Some((place, alpha)) = self.animations.outline_at(now) else {
            self.snap_leaving = None;
            return Vec::new();
        };
        if !self
            .snap_preview
            .as_ref()
            .or(self.snap_leaving.as_ref())
            .is_some_and(|p| &p.window == window)
        {
            return Vec::new();
        }
        let near = (place.loc - screen.to_f64()).to_physical(scale);
        let far = near + place.size.to_physical(scale).to_point();
        let near: Point<i32, Physical> = near.to_i32_round();
        let far: Point<i32, Physical> = far.to_i32_round();
        let (x, y, w, h) = (near.x, near.y, far.x - near.x, far.y - near.y);
        let line = ((EDGE * scale).round() as i32).max(1);
        let half = w.min(h) / 2;
        if half <= line {
            return Vec::new();
        }
        let radius = (f64::from(self.tokens.radius_window) * scale).round() as i32;
        let radius = radius.min(half);
        let side = radius.max(line);
        let accent = self.tokens.accent;
        let colour = |a: f32| {
            let [r, g, b, _] = accent.rgba();
            [r * a, g * a, b * a, a]
        };
        let mut parts = Vec::with_capacity(11);

        let corner = Corner {
            side,
            radius,
            line,
            accent,
        };
        let buffers = &mut self.snap_buffers;
        if buffers
            .corners
            .as_ref()
            .is_none_or(|(was, _)| *was != corner)
        {
            buffers.corners = corner.paint().map(|painted| (corner, painted));
        }
        let spots = [
            (x, y),
            (x + w - side, y),
            (x + w - side, y + h - side),
            (x, y + h - side),
        ];
        for ((_, painted), place) in buffers.corners.iter().flat_map(|(corner, painted)| {
            painted
                .iter()
                .map(move |buffer| (corner, buffer))
                .zip(spots)
        }) {
            // Its own pixels, one for one: the size is asked for in logical
            // ones only.
            let size = Size::<f64, Physical>::from((f64::from(side), f64::from(side)));
            match MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                Point::<f64, Physical>::from((f64::from(place.0), f64::from(place.1))),
                painted,
                Some(alpha),
                Some(Rectangle::from_size((size.w, size.h).into())),
                Some(size.to_logical(scale).to_i32_round()),
                Kind::Unspecified,
            ) {
                Ok(element) => parts.push(Element::Bar(element)),
                Err(e) => eprintln!("edel-compositor: drawing the snap outline failed: {e}"),
            }
        }

        // The rest in the screen's pixels, hence a scale of 1.
        let mut plain = |buffer: &mut SolidColorBuffer, (x, y, w, h): (i32, i32, i32, i32), a| {
            if w <= 0 || h <= 0 {
                return;
            }
            buffer.update((w, h), colour(a));
            parts.push(Element::Border(SolidColorRenderElement::from_buffer(
                buffer,
                (x, y),
                1.0,
                alpha,
                Kind::Unspecified,
            )));
        };
        let (long, tall) = (w - 2 * side, h - 2 * side);
        let edges = [
            (x + side, y, long, line),
            (x + side, y + h - line, long, line),
            (x, y + side, line, tall),
            (x + w - line, y + side, line, tall),
        ];
        for (buffer, edge) in buffers.edges.iter_mut().zip(edges) {
            plain(buffer, edge, LINE);
        }
        let fill = [
            (x + side, y + line, long, h - 2 * line),
            (x + line, y + side, side - line, tall),
            (x + w - side, y + side, side - line, tall),
        ];
        for (buffer, part) in buffers.fill.iter_mut().zip(fill) {
            plain(buffer, part, FILL);
        }
        parts
    }
}

/// Where the outline of `frame` is drawn: a little inside it.
fn shown_at(frame: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
    Rectangle::new(
        frame.loc + Point::from((INSET, INSET)),
        frame.size - Size::from((2 * INSET, 2 * INSET)),
    )
}

/// Says where `window` snapped.
fn log_snap(window: &Window, zone: Zone, f: Rectangle<i32, Logical>) {
    eprintln!(
        "edel-compositor: window {} snapped {} at {},{} {}x{}",
        title(window),
        zone.name(),
        f.loc.x,
        f.loc.y,
        f.size.w,
        f.size.h
    );
}

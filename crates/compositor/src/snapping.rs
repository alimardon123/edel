//! Windows snap to the screen's edges (roadmap M8.49): the side of it that
//! needs the display. `grabs.rs` asks [`Edel::snap_zone`] on each motion of
//! a move; the place it lands is drawn under the window as an accent
//! outline over a faint accent fill, plain colours so it shows on every
//! tier; when the window is let go there, [`Edel::snap_to`] maximizes it
//! (the top) or puts it in its half or quarter, remembering its frame so
//! dragging it away gives it its size again (`unmaximize_under`). The
//! maths of the zones and places is `edel_compositor::snap`. The outline
//! fades in as a window opens and out as one closes (M8.52b,
//! `Animations::outline_in`), the place it left kept in
//! `Edel::snap_leaving` until it has gone.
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

use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::desktop::Window;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::{ResizeEdge, State};
use smithay::utils::{Logical, Point, Rectangle};

use edel_compositor::layout::Direction;
use edel_compositor::snap::{self, Step, Zone};

use crate::decoration::{data, title};
use crate::render::Element;
use crate::state::Edel;

/// The outline's width, logical pixels.
const EDGE: i32 = 2;

/// How strongly the accent fills the place, and draws its edge.
const FILL: f32 = 0.18;
const LINE: f32 = 0.85;

/// Where the window being dragged lands if let go now.
pub struct Preview {
    pub window: Window,
    pub zone: Zone,
    /// The frame it takes there.
    pub frame: Rectangle<i32, Logical>,
}

/// The outline's colours, kept between frames so only a change is drawn.
#[derive(Default)]
pub struct Buffers {
    fill: SolidColorBuffer,
    edges: [SolidColorBuffer; 4],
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
                (None, Some(_)) => self.animations.outline_in(),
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
    /// an edge, in the screen at `screen`'s pixels: its edges, then the
    /// fill, front to back.
    pub fn snap_elements(
        &mut self,
        window: &Window,
        screen: Point<i32, Logical>,
        scale: f64,
    ) -> Vec<Element> {
        let now = self.animations.now();
        let Some(alpha) = self.animations.outline_alpha(now) else {
            self.snap_leaving = None;
            return Vec::new();
        };
        let Some(preview) = self
            .snap_preview
            .as_ref()
            .or(self.snap_leaving.as_ref())
            .filter(|p| &p.window == window)
        else {
            return Vec::new();
        };
        let f = preview.frame;
        let accent = self.tokens.accent;
        let colour = |a: f32| {
            let [r, g, b, _] = accent.rgba();
            [r * a, g * a, b * a, a]
        };
        let (x, y, w, h) = (f.loc.x, f.loc.y, f.size.w, f.size.h);
        let sides = [
            Rectangle::new((x, y).into(), (w, EDGE).into()),
            Rectangle::new((x, y + h - EDGE).into(), (w, EDGE).into()),
            Rectangle::new((x, y + EDGE).into(), (EDGE, h - 2 * EDGE).into()),
            Rectangle::new((x + w - EDGE, y + EDGE).into(), (EDGE, h - 2 * EDGE).into()),
        ];
        let at = |p: Point<i32, Logical>| (p - screen).to_physical_precise_round(scale);
        let mut parts = Vec::with_capacity(5);
        for (buffer, side) in self.snap_buffers.edges.iter_mut().zip(sides) {
            buffer.update(side.size, colour(LINE));
            parts.push(Element::Border(SolidColorRenderElement::from_buffer(
                buffer,
                at(side.loc),
                scale,
                alpha,
                Kind::Unspecified,
            )));
        }
        let fill = &mut self.snap_buffers.fill;
        fill.update(f.size, colour(FILL));
        parts.push(Element::Border(SolidColorRenderElement::from_buffer(
            fill,
            at(f.loc),
            scale,
            alpha,
            Kind::Unspecified,
        )));
        parts
    }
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

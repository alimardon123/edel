//! Windows snap to the screen's edges (roadmap M8.49): the side of it that
//! needs the display. `grabs.rs` asks [`Edel::snap_zone`] on each motion of
//! a move; the place it lands is drawn under the window as an accent
//! outline over a faint accent fill, plain colours so it shows on every
//! tier; when the window is let go there, [`Edel::snap_to`] maximizes it
//! (the top) or puts it in its half or quarter, remembering its frame so
//! dragging it away gives it its size again (`unmaximize_under`). The
//! maths of the zones and places is `edel_compositor::snap`.
//!
//! Logs: `window TITLE snapped ZONE at X,Y WxH` (the frame).

use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::solid::{SolidColorBuffer, SolidColorRenderElement};
use smithay::desktop::Window;
use smithay::utils::{Logical, Point, Rectangle};

use edel_compositor::snap::{self, Zone};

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
            self.snap_preview = found.map(|(zone, frame)| Preview {
                window: window.clone(),
                zone,
                frame,
            });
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
        if self.snap_preview.take().is_some() {
            self.dirty = true;
        }
    }

    /// `window` let go in `zone`: the top maximizes it, a side or a corner
    /// puts its frame in that half or quarter.
    pub fn snap_to(&mut self, window: &Window, zone: Zone) {
        let Some(preview) = self.snap_preview.take() else {
            return;
        };
        self.dirty = true;
        if preview.zone != zone || &preview.window != window {
            return;
        }
        if zone == Zone::Top {
            self.maximize(window);
        } else {
            let Some(before) = self.frame_of(window) else {
                return;
            };
            {
                let mut data = data(window).borrow_mut();
                if data.snapped.is_none() {
                    data.snapped = Some(before);
                }
            }
            let place = self.insets(window).window(preview.frame);
            self.placed(window, place);
        }
        let f = preview.frame;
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
        let Some(preview) = self.snap_preview.as_ref().filter(|p| &p.window == window) else {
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
                1.0,
                Kind::Unspecified,
            )));
        }
        let fill = &mut self.snap_buffers.fill;
        fill.update(f.size, colour(FILL));
        parts.push(Element::Border(SolidColorRenderElement::from_buffer(
            fill,
            at(f.loc),
            scale,
            1.0,
            Kind::Unspecified,
        )));
        parts
    }
}

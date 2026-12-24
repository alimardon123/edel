//! Minimize and restore move towards and from the panel (roadmap M8.52b):
//! shell-ui tells each window where its app's cell is on the panel, with
//! wlr-foreign-toplevel's `set_rectangle` (a place on the panel's surface);
//! a window minimized shrinks into that cell as it fades, over the slide's
//! time, and one restored grows out of it as it opens. A window with no
//! cell told, or whose panel has gone, fades where it is, as before.
//!
//! Logs: `window T minimizes into the panel at X,Y`, `window T restores
//! from the panel at X,Y`.

use smithay::desktop::{Window, WindowSurfaceType, layer_map_for_output};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle};

use crate::decoration::{data, title};
use crate::state::Edel;

/// The centre of `frame`.
fn centre(frame: Rectangle<i32, Logical>) -> Point<f64, Logical> {
    frame.loc.to_f64() + frame.size.to_f64().downscale(2.0).to_point()
}

/// How far a picture of `frame` moves and how small it gets to land in
/// `cell`: the offset from its centre to the cell's, and the share of its
/// size that fits the cell.
pub fn towards(
    frame: Rectangle<i32, Logical>,
    cell: Rectangle<i32, Logical>,
) -> (Point<f64, Logical>, f64) {
    let by = centre(cell) - centre(frame);
    let w = f64::from(cell.size.w) / f64::from(frame.size.w.max(1));
    let h = f64::from(cell.size.h) / f64::from(frame.size.h.max(1));
    (by, w.min(h).clamp(0.01, 1.0))
}

impl Edel {
    /// shell-ui says `window`'s app cell is at `rect` on its panel surface
    /// `surface`.
    pub fn cell_told(
        &mut self,
        window: &Window,
        surface: WlSurface,
        rect: Rectangle<i32, Logical>,
    ) {
        data(window).borrow_mut().cell = Some((surface, rect));
    }

    /// Where `window`'s app cell is on the screens, if a panel told it and
    /// is still shown.
    pub fn cell_of(&self, window: &Window) -> Option<Rectangle<i32, Logical>> {
        let (surface, rect) = data(window).borrow().cell.clone()?;
        if rect.size.w <= 0 || rect.size.h <= 0 {
            return None;
        }
        self.space.outputs().find_map(|output| {
            let map = layer_map_for_output(output);
            let layer = map.layer_for_surface(&surface, WindowSurfaceType::TOPLEVEL)?;
            let place = map.layer_geometry(layer)?;
            let screen = self.space.output_geometry(output)?;
            Some(Rectangle::new(screen.loc + place.loc + rect.loc, rect.size))
        })
    }

    /// `window` was just minimized and its picture kept (`snapshot_minimizing`):
    /// the picture goes into its app's cell, if it has one.
    pub fn minimize_into_cell(&mut self, window: &Window) {
        let Some(cell) = self.cell_of(window) else {
            return;
        };
        if self.animations.send_into_cell(cell) {
            eprintln!(
                "edel-compositor: window {} minimizes into the panel at {},{}",
                title(window),
                cell.loc.x,
                cell.loc.y
            );
        }
    }

    /// `window` was just restored to `frame` and opens: it grows out of its
    /// app's cell, if it has one.
    pub fn restore_from_cell(&mut self, window: &Window, frame: Rectangle<i32, Logical>) {
        let Some(cell) = self.cell_of(window) else {
            return;
        };
        if self.animations.out_of_cell(window, towards(frame, cell)) {
            eprintln!(
                "edel-compositor: window {} restores from the panel at {},{}",
                title(window),
                cell.loc.x,
                cell.loc.y
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_shrinks_to_fit_its_cell_and_moves_to_its_centre() {
        let frame = Rectangle::new((100, 100).into(), (400, 300).into());
        let cell = Rectangle::new((40, 760).into(), (40, 40).into());
        let (by, zoom) = towards(frame, cell);
        assert_eq!(by, (60.0 - 300.0, 780.0 - 250.0).into());
        assert!((zoom - 0.1).abs() < 1e-9);
    }
}

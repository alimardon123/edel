//! Tiling shows a new layout whole (M8.75), as COSMIC and niri do: when a
//! window opens or closes and the tiles change size, each window that was
//! told a new size keeps its old place, and its old picture, until it has
//! drawn at the size asked (it committed after acking that configure) or
//! `LONGEST` passes; then every window takes its new place at once, and
//! slides there. Before it each window jumped as it committed, so for a
//! few frames tiles overlapped or showed half way through a resize.
//! A tile that only moves waits with the rest, so all move together, and
//! a layout where nothing is to be drawn moves at once. A window that
//! opens maps at once: only those already shown wait, and only in a new
//! layout (`relayout`), never while the person drags one.

use std::time::Duration;

use smithay::desktop::Window;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::utils::{Logical, Point, Serial};
use smithay::wayland::compositor::with_states;
use smithay::wayland::shell::xdg::XdgToplevelSurfaceData;

use crate::state::Edel;

/// The longest a layout waits for its windows.
pub const LONGEST: Duration = Duration::from_millis(150);

/// One window's move, held back: where it goes, and the configure it must
/// have drawn first (None once it has).
#[derive(Debug, Clone, PartialEq)]
pub struct Held<W> {
    pub window: W,
    pub to: Point<i32, Logical>,
    pub serial: Option<Serial>,
}

/// The moves a layout holds back, and which wait they belong to, so a
/// timer of an earlier wait does not end a later one.
#[derive(Debug)]
pub struct Wait<W> {
    pub held: Vec<Held<W>>,
    pub id: u64,
    /// When the wait started, and how many tiles were told a new size.
    pub since: Option<std::time::Instant>,
    pub asked: usize,
}

impl<W> Default for Wait<W> {
    fn default() -> Self {
        Wait {
            held: Vec::new(),
            id: 0,
            since: None,
            asked: 0,
        }
    }
}

impl<W: PartialEq + Clone> Wait<W> {
    /// Holds `window`'s move to `to` until it draws configure `serial`
    /// (None: it has nothing new to draw, and only moves with the rest);
    /// a later move of the same window replaces the earlier. Whether this
    /// started a wait (nothing was held before).
    pub fn hold(&mut self, window: W, to: Point<i32, Logical>, serial: Option<Serial>) -> bool {
        let started = self.held.is_empty();
        if started {
            self.id = self.id.wrapping_add(1);
            self.since = Some(std::time::Instant::now());
            self.asked = 0;
        }
        self.held.retain(|h| h.window != window);
        self.asked += usize::from(serial.is_some());
        self.held.push(Held { window, to, serial });
        started
    }

    /// `window` drew the configure `acked` (its current one): its move is
    /// ready if that is the one it waits for, or newer.
    pub fn drawn(&mut self, window: &W, acked: Serial) {
        for held in self.held.iter_mut().filter(|h| &h.window == window) {
            if held.serial.is_some_and(|s| acked.is_no_older_than(&s)) {
                held.serial = None;
            }
        }
    }

    /// Whether every held window has drawn.
    pub fn ready(&self) -> bool {
        !self.held.is_empty() && self.held.iter().all(|h| h.serial.is_none())
    }

    /// Whether `window`'s move is held.
    pub fn holds(&self, window: &W) -> bool {
        self.held.iter().any(|h| &h.window == window)
    }

    /// The moves to make now, and the wait emptied.
    pub fn take(&mut self) -> Vec<Held<W>> {
        std::mem::take(&mut self.held)
    }
}

impl Edel {
    /// Holds `window`'s move to `to` until it draws configure `serial`,
    /// arming the wait's timer when this starts one.
    pub fn hold_move(&mut self, window: &Window, to: Point<i32, Logical>, serial: Option<Serial>) {
        if !self.tiling_wait.hold(window.clone(), to, serial) {
            return;
        }
        let id = self.tiling_wait.id;
        if let Some(handle) = &self.handle {
            let _ = handle.insert_source(
                Timer::from_duration(LONGEST),
                move |_, _, state: &mut Edel| {
                    if state.tiling_wait.id == id && !state.tiling_wait.held.is_empty() {
                        state.end_wait();
                    }
                    TimeoutAction::Drop
                },
            );
        }
    }

    /// A window committed: if its move is held and it drew the size asked,
    /// it is ready, and once all are the layout shows.
    pub fn wait_committed(&mut self, window: &Window) {
        if !self.tiling_wait.holds(window) {
            return;
        }
        let acked = window.toplevel().and_then(|t| {
            with_states(t.wl_surface(), |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()?
                    .lock()
                    .ok()?
                    .current_serial
            })
        });
        if let Some(acked) = acked {
            self.tiling_wait.drawn(window, acked);
        }
        if self.tiling_wait.ready() {
            self.end_wait();
        }
    }

    /// Every held window takes its new place at once, sliding there; a
    /// window gone or moved off the screen meanwhile is left alone.
    pub fn end_wait(&mut self) {
        let held = self.tiling_wait.take();
        let late = held.iter().filter(|h| h.serial.is_some()).count();
        // Logged when some tile had to draw first, with how long it took.
        if self.tiling_wait.asked > 0 {
            let waited = self
                .tiling_wait
                .since
                .map_or(0, |s| s.elapsed().as_millis());
            eprintln!(
                "edel-compositor: layout shown whole after {waited} ms, {} tiles, {} resized, {late} late",
                held.len(),
                self.tiling_wait.asked
            );
        }
        // Moving a window raises it, so the stack order is put back after:
        // a floating dialog stays above the tiles (M8.54).
        let stack: Vec<Window> = self.space.elements().cloned().collect();
        for held in held {
            if self.space.element_geometry(&held.window).is_none() {
                continue;
            }
            self.slide(&held.window, held.to);
            self.space.map_element(held.window.clone(), held.to, false);
        }
        for window in &stack {
            self.space.raise_element(window, false);
        }
        self.dirty = true;
        self.state_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn serial(n: u32) -> Serial {
        Serial::from(n)
    }

    #[test]
    fn a_layout_shows_once_every_window_drew_its_new_size() {
        let mut wait: Wait<&str> = Wait::default();
        assert!(
            wait.hold("a", (0, 0).into(), Some(serial(5))),
            "the first hold starts a wait"
        );
        assert!(!wait.hold("b", (100, 0).into(), Some(serial(6))));
        assert!(!wait.ready());
        wait.drawn(&"a", serial(4));
        assert!(!wait.ready(), "an older configure is not the size asked");
        wait.drawn(&"a", serial(5));
        assert!(!wait.ready(), "b has not drawn yet");
        wait.drawn(&"b", serial(7));
        assert!(wait.ready(), "a newer configure counts too");
        let moves = wait.take();
        assert_eq!(moves.len(), 2);
        assert_eq!(moves[1].to, (100, 0).into());
        assert!(!wait.ready(), "an empty wait is never ready");
        wait.hold("c", (0, 0).into(), None);
        assert!(wait.ready(), "a tile that only moves is ready at once");
    }

    #[test]
    fn a_window_moved_again_waits_for_its_latest_configure_only() {
        let mut wait: Wait<&str> = Wait::default();
        wait.hold("a", (0, 0).into(), Some(serial(5)));
        let id = wait.id;
        wait.hold("a", (50, 0).into(), Some(serial(8)));
        assert_eq!(wait.id, id, "the same wait");
        assert_eq!(wait.held.len(), 1);
        wait.drawn(&"a", serial(5));
        assert!(!wait.ready());
        wait.drawn(&"a", serial(8));
        assert!(wait.ready());
        assert_eq!(wait.take()[0].to, (50, 0).into());
        wait.hold("a", (0, 0).into(), Some(serial(9)));
        assert_ne!(wait.id, id, "a new wait after the last ended");
    }
}

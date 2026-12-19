//! Windows nobody sees still get a frame callback once a second (M8.72),
//! as niri does: a minimized window, one on another workspace, every
//! window while the screen is locked. Behind a game they get one only
//! just before a ping, as game mode keeps the desktop still (M7.7c). An app
//! drawing with OpenGL waits for its frame callback inside its buffer
//! swap, so without one it handled no close, no ping and no timer until it
//! was shown again, and the panel's Close was called not responding
//! (2026-12-18). The timer runs only while such a window exists, so an
//! idle desktop with every window shown wakes for nothing.

use std::time::Duration;

use smithay::desktop::Window;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::utils::{Clock, Monotonic};

use crate::state::Edel;

/// How often a window nobody sees is told to draw.
pub const EVERY: Duration = Duration::from_secs(1);

impl Edel {
    /// Whether some window gets no frames from the screens: one off
    /// screen, or any while the screen is locked; none while a game
    /// plays, which the desktop steps aside for (M7.7c).
    fn some_window_unseen(&self) -> bool {
        if self.playing() {
            return false;
        }
        self.desks.hidden().next().is_some()
            || (self.space.elements().next().is_some() && self.is_locked())
    }

    /// Arms the once-a-second timer if some window goes unseen and it is
    /// not armed yet; it disarms itself once every window is seen.
    pub fn arm_hidden_frames(&self) {
        if self.hidden_frames.get() || !self.some_window_unseen() {
            return;
        }
        let Some(handle) = &self.handle else {
            return;
        };
        self.hidden_frames.set(true);
        let _ = handle.insert_source(Timer::from_duration(EVERY), |_, _, state: &mut Edel| {
            if !state.some_window_unseen() {
                state.hidden_frames.set(false);
                return TimeoutAction::Drop;
            }
            let windows: Vec<Window> = state
                .space
                .elements()
                .chain(state.desks.hidden().map(|(_, w, _)| w))
                .cloned()
                .collect();
            for window in &windows {
                state.frame_unseen(window, EVERY - Duration::from_millis(100));
            }
            TimeoutAction::ToDuration(EVERY)
        });
    }

    /// Tells `window` to draw unless it was told less than `since` ago,
    /// whether or not a screen shows it: once a second while unseen, and
    /// just before it is pinged (`answering.rs`), so an app that is only
    /// waiting to draw is never taken for one that stopped.
    pub fn frame_unseen(&self, window: &Window, since: Duration) {
        let Some(output) = self.space.outputs().next().cloned() else {
            return;
        };
        let now = Clock::<Monotonic>::new().now();
        window.send_frame(&output, now, Some(since), |_, _| Some(output.clone()));
    }
}

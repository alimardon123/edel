//! Apps starting (roadmap M8.52c): shell-ui says through `edel-shell-v1`'s
//! `starting` which app it just started, by its desktop file id; until a
//! window of that app maps (`edel::apps::belongs`) or [`LIMIT`] passes,
//! the pointer shows the busy shape where it would show the plain arrow
//! (`render.rs`'s cursor), so a slow start never looks like nothing
//! happened. Over a window that chose its own pointer, that one stays.
//!
//! Logs: `app ID starting`, `app ID started in N ms`, `app ID gave no
//! window in 20 s`.

use std::time::{Duration, Instant};

use smithay::desktop::Window;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use crate::state::Edel;

/// How long the pointer stays busy for an app that shows no window.
pub const LIMIT: Duration = Duration::from_secs(20);

/// An app shell-ui started, by its desktop file id, and since when.
pub struct Started {
    id: String,
    since: Instant,
}

/// The apps starting now.
#[derive(Default)]
pub struct Starting(Vec<Started>);

impl Starting {
    /// Whether any app is starting, so the pointer shows it.
    pub fn busy(&self) -> bool {
        !self.0.is_empty()
    }
}

impl Edel {
    /// shell-ui started the app `id`: the pointer is busy until its window
    /// maps or [`LIMIT`] passes.
    pub fn app_starting(&mut self, id: &str) {
        if id.is_empty() {
            return;
        }
        let now = Instant::now();
        self.starting.0.retain(|s| s.id != id);
        self.starting.0.push(Started {
            id: id.to_string(),
            since: now,
        });
        eprintln!("edel-compositor: app {id} starting");
        self.dirty = true;
        if let Some(handle) = &self.handle {
            let _ = handle.insert_source(Timer::from_duration(LIMIT), |_, _, state: &mut Edel| {
                state.starting_due();
                TimeoutAction::Drop
            });
        }
    }

    /// `window` mapped: the app it belongs to has started.
    pub fn window_started(&mut self, window: &Window) {
        let app_id = crate::decoration::app_id(window);
        let before = self.starting.0.len();
        self.starting.0.retain(|s| {
            let done = edel::apps::belongs(&app_id, &s.id);
            if done {
                eprintln!(
                    "edel-compositor: app {} started in {} ms",
                    s.id,
                    s.since.elapsed().as_millis()
                );
            }
            !done
        });
        if self.starting.0.len() != before {
            self.dirty = true;
        }
    }

    /// An app's [`LIMIT`] may have passed: one that showed no window by
    /// then stops the pointer being busy.
    fn starting_due(&mut self) {
        let before = self.starting.0.len();
        self.starting.0.retain(|s| {
            let late = s.since.elapsed() + Duration::from_millis(50) >= LIMIT;
            if late {
                eprintln!(
                    "edel-compositor: app {} gave no window in {} s",
                    s.id,
                    LIMIT.as_secs()
                );
            }
            !late
        });
        if self.starting.0.len() != before {
            self.dirty = true;
        }
    }
}

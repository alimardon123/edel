//! The session's effect tier (roadmap M5.11): picked once the renderer is
//! known (`edel_compositor::effects` holds the rules), lowered by the
//! frame-deadline monitor as frames are drawn, logged as `tier=NAME` and
//! written to the state file, where `edel status` reads it.
//! `EDEL_EFFECTS=lite|balanced|full` sets the starting tier instead, for
//! tests.

use std::ffi::CStr;
use std::fs;
use std::os::raw::c_char;
use std::path::Path;
use std::time::Duration;

use smithay::backend::renderer::gles::{GlesRenderer, ffi};
use smithay::output::Output;

use edel_compositor::effects::{Deadline, Drop, MISSES, Tier, WINDOW, draws_on_cpu, starting_tier};

use crate::state::Edel;

/// The GL renderer's name, such as `llvmpipe (LLVM 22.1.3, 256 bits)`.
pub fn renderer_name(renderer: &mut GlesRenderer) -> String {
    renderer
        .with_context(|gl| {
            // SAFETY: GL is current inside with_context, and RENDERER is a
            // string GL owns for the context's life, read before it ends.
            let name = unsafe { gl.GetString(ffi::RENDERER) };
            if name.is_null() {
                return String::from("unknown");
            }
            unsafe { CStr::from_ptr(name as *const c_char) }
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|_| String::from("unknown"))
}

/// Whether the machine runs on a battery that is discharging.
pub fn on_battery() -> bool {
    edel::battery_care::batteries(Path::new(edel::battery_care::POWER_SUPPLY))
        .iter()
        .any(|battery| {
            fs::read_to_string(battery.join("status")).is_ok_and(|s| s.trim() == "Discharging")
        })
}

/// The time between two frames on `output`, 60 Hz when it has no mode.
pub fn refresh_interval(output: &Output) -> Duration {
    output
        .current_mode()
        .filter(|mode| mode.refresh > 0)
        .map_or(Duration::from_micros(16_667), |mode| {
            Duration::from_secs_f64(1000.0 / f64::from(mode.refresh))
        })
}

/// The variable that picks how GTK 4 draws, and its value for drawing on
/// the processor without GL.
const GTK_RENDERER: (&str, &str) = ("GSK_RENDERER", "cairo");

impl Edel {
    /// The variables every program the compositor starts is given: the
    /// cursors', the language chosen in Settings, which apps that are not
    /// ours read from `LANG` (Alpine's own, `C.UTF-8`, names none), and on a machine without a graphics driver GTK's own way of
    /// drawing on the processor. GL there first compiles its shaders on the
    /// processor: measured on 2026-12-22, an editor's first opening took
    /// 0.34 s in place of 1.9 s and 150 MB less, and scrolling took less of
    /// the processor too. A value someone set for the session, an app or in
    /// Flatpak's overrides wins.
    pub fn programs_env(&self) -> Vec<(&'static str, String)> {
        let mut env = Vec::from(self.cursors.env());
        env.push(("LANG", edel::i18n::locale()));
        let (name, value) = GTK_RENDERER;
        if self.draws_on_cpu && std::env::var_os(name).is_none() {
            env.push((name, value.to_string()));
        }
        env
    }

    /// The tier drawing uses (M8.31): the deadline's own, unless the battery
    /// saver holds it at Lite while it is on.
    pub fn tier(&self) -> Tier {
        if self.saver {
            Tier::Lite
        } else {
            self.deadline.tier()
        }
    }

    /// Sets the starting tier from the renderer, the battery or
    /// `EDEL_EFFECTS`, and says which.
    pub fn start_effects(&mut self, renderer: &str) {
        let forced = std::env::var("EDEL_EFFECTS")
            .ok()
            .and_then(|name| Tier::parse(&name));
        let battery = on_battery();
        let tier = forced.unwrap_or_else(|| starting_tier(renderer, battery));
        let why = match forced {
            Some(_) => String::from("EDEL_EFFECTS"),
            None if battery => format!("renderer {renderer}, on battery"),
            None => format!("renderer {renderer}"),
        };
        eprintln!("edel-compositor: tier={tier} ({why})");
        self.draws_on_cpu = draws_on_cpu(renderer);
        self.deadline = Deadline::new(tier);
        // The battery's first reading (M7.7c); shell-ui's readings follow.
        self.battery_changed(battery);
        self.state_changed();
    }

    /// A frame took `took` to draw on a screen refreshing every
    /// `interval`; the tier drops when too many miss, and at Lite the
    /// windows' shadows (M8.52a).
    ///
    /// A new look on its way (`relook.rs`) draws the whole screen twice over
    /// for a moment, once a change, which says nothing of the desktop's own
    /// frames, so its frames do not count.
    pub fn frame_drawn(&mut self, took: Duration, interval: Duration) {
        if self.relook.running() {
            return;
        }
        match self.deadline.frame(took, interval) {
            Some(Drop::Tier(tier)) => {
                eprintln!(
                    "edel-compositor: tier={tier} after {MISSES} of {WINDOW} frames missed the screen's refresh"
                );
                self.state_changed();
                self.restyle();
            }
            Some(Drop::Shadows) => {
                eprintln!(
                    "edel-compositor: windows without shadows after {MISSES} of {WINDOW} frames missed the screen's refresh at tier lite"
                );
                self.repaint = true;
                self.dirty = true;
            }
            None => {}
        }
    }

    /// shell-ui says whether the battery saver is on (M8.31): while it is,
    /// drawing holds at Lite, and the deadline's own tier comes back when it
    /// goes off.
    pub fn saver_changed(&mut self, on: bool) {
        if self.saver == on {
            return;
        }
        self.saver = on;
        if on {
            eprintln!(
                "edel-compositor: battery saver on: tier lite (own tier {})",
                self.deadline.tier()
            );
        } else {
            eprintln!("edel-compositor: battery saver off: tier {}", self.tier());
        }
        self.state_changed();
        self.restyle();
    }
}

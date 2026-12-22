//! A frozen GPU never leaves a frozen screen (M8.62): what the DRM backend
//! (`drm.rs`) decides when frames keep failing and after the machine slept.
//!
//! `Failures` counts the frames in a row that could not be drawn or shown.
//! After [`RESET_AFTER`] it asks for the screens to be set up afresh, as a
//! switch back from another terminal does; when [`GIVE_UP_AFTER`] more fail
//! as well, it gives up, and the backend ends the session with a plain
//! message, so the login screen comes back instead of a frozen picture, as
//! KWin does when its GPU is lost. One frame shown starts the count again.
//!
//! `Sleep` tells a resume from the gap between the boot clock, which runs
//! while the machine sleeps, and the monotonic clock, which stops: when the
//! gap has grown since the last look, the machine slept, and the backend
//! sets every screen's mode again, as KWin does for drivers that come back
//! from sleep with a screen that shows nothing.

use std::time::Duration;

/// Failed frames in a row before the screens are set up afresh: half a
/// second at 60 Hz.
pub const RESET_AFTER: u32 = 30;
/// Failed frames in a row, after the reset, before giving up.
pub const GIVE_UP_AFTER: u32 = 30;

/// What the backend does after one frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// Go on drawing.
    Fine,
    /// Set every screen up afresh.
    Reset,
    /// End the session: the GPU does not come back.
    GiveUp,
}

impl Health {
    /// The more serious of two verdicts, for several screens' frames.
    pub fn max_with(self, other: Health) -> Health {
        let rank = |h: Health| match h {
            Health::Fine => 0,
            Health::Reset => 1,
            Health::GiveUp => 2,
        };
        if rank(other) > rank(self) {
            other
        } else {
            self
        }
    }
}

/// The frames in a row that failed, and whether the screens were reset
/// during this run.
#[derive(Debug, Default)]
pub struct Failures {
    run: u32,
    reset: bool,
}

impl Failures {
    /// Counts one frame: `ok` when it was drawn and queued.
    pub fn frame(&mut self, ok: bool) -> Health {
        if ok {
            *self = Failures::default();
            return Health::Fine;
        }
        self.run = self.run.saturating_add(1);
        if !self.reset && self.run >= RESET_AFTER {
            self.reset = true;
            self.run = 0;
            return Health::Reset;
        }
        if self.reset && self.run >= GIVE_UP_AFTER {
            return Health::GiveUp;
        }
        Health::Fine
    }
}

/// How much the boot clock must gain on the monotonic one to count as a
/// sleep: a busy machine's clocks differ by far less.
const SLEPT: Duration = Duration::from_secs(1);

/// The gap between the two clocks when last looked at.
#[derive(Debug, Default)]
pub struct Sleep {
    gap: Option<Duration>,
}

impl Sleep {
    /// Looks at the gap `now` (boot time less monotonic time): how long the
    /// machine slept since the last look, if it did. The first look only
    /// remembers the gap.
    pub fn woke(&mut self, now: Duration) -> Option<Duration> {
        let before = self.gap.replace(now)?;
        let slept = now.saturating_sub(before);
        (slept >= SLEPT).then_some(slept)
    }
}

/// The boot clock less the monotonic clock now, or `None` where the boot
/// clock cannot be read.
pub fn clock_gap() -> Option<Duration> {
    use rustix::time::{ClockId, Timespec, clock_gettime};
    let read = |t: Timespec| -> Option<Duration> {
        Some(Duration::new(
            u64::try_from(t.tv_sec).ok()?,
            u32::try_from(t.tv_nsec).ok()?,
        ))
    };
    let boot = read(clock_gettime(ClockId::Boottime));
    let mono = read(clock_gettime(ClockId::Monotonic));
    Some(boot?.saturating_sub(mono?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_frames_reset_the_screens_then_give_up() {
        let mut f = Failures::default();
        for _ in 1..RESET_AFTER {
            assert_eq!(f.frame(false), Health::Fine);
        }
        assert_eq!(f.frame(false), Health::Reset);
        for _ in 1..GIVE_UP_AFTER {
            assert_eq!(f.frame(false), Health::Fine);
        }
        assert_eq!(f.frame(false), Health::GiveUp);
    }

    #[test]
    fn one_frame_shown_starts_the_count_again() {
        let mut f = Failures::default();
        for _ in 1..RESET_AFTER {
            f.frame(false);
        }
        assert_eq!(f.frame(true), Health::Fine);
        for _ in 1..RESET_AFTER {
            assert_eq!(f.frame(false), Health::Fine);
        }
        assert_eq!(f.frame(false), Health::Reset);
    }

    #[test]
    fn a_grown_clock_gap_is_a_sleep() {
        let mut s = Sleep::default();
        assert_eq!(s.woke(Duration::from_secs(5)), None);
        assert_eq!(s.woke(Duration::from_millis(5_200)), None);
        assert_eq!(
            s.woke(Duration::from_secs(65)),
            Some(Duration::from_millis(59_800))
        );
        assert_eq!(s.woke(Duration::from_secs(65)), None);
    }

    #[test]
    fn the_clocks_can_be_read() {
        assert!(clock_gap().is_some());
    }
}

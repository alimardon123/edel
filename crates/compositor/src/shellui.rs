//! shell-ui, the second long-running process (ADR-002, M5.1b): the
//! compositor starts `edel-shell-ui` once the desktop is on screen, in
//! every session but the greeter's (which runs one program, M4.7b), and
//! starts it again when it ends, so a crashed panel comes back and never
//! takes the windows with it. One that keeps failing within seconds of
//! starting is given up on after a few tries, and the log says so, rather
//! than burning the CPU; but never while the screen is locked, as shell-ui
//! draws the lock screen and nothing else can unlock it: then it is
//! started again with a wait that grows to [`LONGEST`] (M6.17). An image without it (the `shell` feature) is
//! said once and left alone. A change of preset restarts it (M5.4a), so
//! its panels follow the new preset; that restart is no failure. While a
//! window is open, shell-ui is pinged over `edel-shell-v1` every 5 s, and
//! one that has not answered by the next check is killed and started again
//! (M8.56), as a crash is; a run that hung after a long time is no quick
//! failure. Once it is given up on, the compositor draws a message over
//! the screens itself (`stranded.rs`) until Super+Shift+Escape starts it
//! again (`restart`, M8.56).

use std::io::ErrorKind;
use std::process::{Command, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Event};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use edel_compositor::messages;

use crate::glance::Painted;
use crate::state::Edel;

/// The program's name, found on the `PATH`.
const NAME: &str = "edel-shell-ui";

/// A run shorter than this counts as a failure to start.
const QUICK: Duration = Duration::from_secs(10);

/// Quick failures in a row before it is given up on.
const TRIES: u32 = 5;

/// How long after an end it starts again.
const AGAIN: Duration = Duration::from_millis(500);

/// The longest wait between tries while the screen is locked.
const LONGEST: Duration = Duration::from_secs(30);

/// How often shell-ui is pinged, and how long it has to answer (M8.56).
const ANSWER: Duration = Duration::from_secs(5);

/// What the compositor knows of shell-ui.
#[derive(Default)]
pub struct ShellUi {
    started: bool,
    /// When the running one started.
    since: Option<Instant>,
    /// Quick failures in a row.
    failures: u32,
    /// The running shell-ui's process, while it runs (M8.56).
    pid: Option<u32>,
    /// The serial of the ping shell-ui has not answered yet (M8.56).
    pub(crate) ping: Option<u32>,
    /// The last serial sent (M8.56).
    serial: u32,
    /// Whether the check timer runs (M8.56).
    checking: bool,
    /// Whether the compositor gave up on shell-ui and says so (M8.56).
    pub(crate) given_up: bool,
    /// The wayland socket name, to start shell-ui again with (M8.56).
    wayland: Option<String>,
    /// The message drawn while given up, painted once for each scale
    /// (`stranded.rs`, M8.56).
    pub(crate) notice: Vec<Painted>,
}

/// Starts shell-ui the first time the desktop is on screen, unless the
/// session is the greeter's, which runs one program instead. A game
/// session's (M8.26) gets `--game`: no panels, but the lock screen and the
/// idle ladder, which only shell-ui draws and keeps.
pub fn start(handle: &LoopHandle<'static, Edel>, state: &mut Edel, wayland: &str) {
    if state.shell_ui.started || state.greeter() {
        return;
    }
    state.shell_ui.started = true;
    state.shell_ui.wayland = Some(wayland.to_string());
    spawn(handle, state, wayland.to_string());
}

fn spawn(handle: &LoopHandle<'static, Edel>, state: &mut Edel, wayland: String) {
    let mut command = Command::new(NAME);
    command
        .envs(state.programs_env())
        .env("WAYLAND_DISPLAY", &wayland);
    if state.game_session() {
        command.arg("--game");
    }
    // The apps the launcher starts inherit it, X11 ones too.
    match &state.x11 {
        Some(x11) => command.env("DISPLAY", format!(":{}", x11.number)),
        None => command.env_remove("DISPLAY"),
    };
    let child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!("edel-compositor: no {NAME} in this image, so no panel");
            return;
        }
        Err(e) => {
            eprintln!(
                "edel-compositor: {}",
                messages::shell_ui_not_started(NAME, e)
            );
            ended(handle, state, wayland, None);
            return;
        }
    };
    let pid = child.id();
    eprintln!("edel-compositor: started {NAME}, pid {pid}");
    state.shell_ui.since = Some(Instant::now());
    let (sender, receiver) = channel::channel::<Option<ExitStatus>>();
    let again = handle.clone();
    let inserted = handle.insert_source(receiver, move |event, _, state: &mut Edel| {
        if let Event::Msg(status) = event {
            ended(&again, state, wayland.clone(), status);
        }
    });
    if let Err(e) = inserted {
        eprintln!("edel-compositor: watching {NAME} failed: {e}");
        return;
    }
    state.shell_ui.pid = Some(pid);
    let mut child = child;
    let waiter = thread::Builder::new()
        .name("shell-ui".into())
        .spawn(move || {
            let _ = sender.send(child.wait().ok());
        });
    if let Err(e) = waiter {
        eprintln!("edel-compositor: waiting for {NAME} failed: {e}");
    }
    check(handle, state);
}

/// Arms the timer that pings shell-ui every [`ANSWER`] while a window is
/// open (M8.56). Called when a window is placed and when shell-ui starts;
/// it does nothing while the timer runs.
pub fn check(handle: &LoopHandle<'static, Edel>, state: &mut Edel) {
    if state.shell_ui.checking {
        return;
    }
    state.shell_ui.checking = true;
    let armed = handle.insert_source(Timer::from_duration(ANSWER), |_, _, state: &mut Edel| {
        tick(state)
    });
    if let Err(e) = armed {
        state.shell_ui.checking = false;
        eprintln!("edel-compositor: checking {NAME} failed: {e}");
    }
}

/// One check (M8.56): nothing runs with no window open or shell-ui not
/// running; an unanswered ping gets shell-ui killed, else a new ping goes
/// out. The kill ends the process, and `ended` starts it again.
fn tick(state: &mut Edel) -> TimeoutAction {
    let shown = state.space.elements().next().is_some() || state.desks.hidden().next().is_some();
    let Some(pid) = state.shell_ui.pid.filter(|_| shown) else {
        state.shell_ui.checking = false;
        state.shell_ui.ping = None;
        return TimeoutAction::Drop;
    };
    if state.shell_ui.ping.take().is_some() {
        eprintln!(
            "edel-compositor: {}",
            messages::shell_ui_not_answering(NAME, ANSWER.as_secs())
        );
        if let Some(pid) = Pid::from_raw(pid as i32) {
            let _ = kill_process(pid, Signal::KILL);
        }
        return TimeoutAction::ToDuration(ANSWER);
    }
    state.shell_ui.serial = state.shell_ui.serial.wrapping_add(1);
    let serial = state.shell_ui.serial;
    if state.links.ping_shell(&state.display, pid, serial) {
        state.shell_ui.ping = Some(serial);
    }
    TimeoutAction::ToDuration(ANSWER)
}

/// shell-ui ended, or could not start: start it again shortly, unless it
/// keeps failing.
fn ended(
    handle: &LoopHandle<'static, Edel>,
    state: &mut Edel,
    wayland: String,
    status: Option<ExitStatus>,
) {
    // Its process is gone, and so is a ping it did not answer (M8.56).
    state.shell_ui.pid = None;
    state.shell_ui.ping = None;
    let quick = state
        .shell_ui
        .since
        .take()
        .is_none_or(|t| t.elapsed() < QUICK);
    state.shell_ui.failures = if quick {
        state.shell_ui.failures + 1
    } else {
        0
    };
    let how = status.map_or_else(|| "was lost".to_string(), |s| format!("ended ({s})"));
    let Some(wait) = next_try(state.shell_ui.failures, state.is_locked()) else {
        eprintln!(
            "edel-compositor: {}",
            messages::shell_ui_given_up(NAME, &how, TRIES, QUICK.as_secs())
        );
        // The message over the screens says so until restart (M8.56).
        state.shell_ui.given_up = true;
        state.dirty = true;
        eprintln!("edel-compositor: shown that the panel stopped working");
        return;
    };
    if state.shell_ui.failures >= TRIES {
        eprintln!(
            "edel-compositor: {}",
            messages::shell_ui_kept_for_lock(NAME, &how, wait.as_secs_f32())
        );
    } else {
        eprintln!("edel-compositor: {NAME} {how}; starting it again");
    }
    let restart = handle.clone();
    let timer = handle.insert_source(Timer::from_duration(wait), move |_, _, state: &mut Edel| {
        spawn(&restart, state, wayland.clone());
        TimeoutAction::Drop
    });
    if let Err(e) = timer {
        eprintln!("edel-compositor: starting {NAME} again failed: {e}");
    }
}

/// Super+Shift+Escape (`restart_shell`, M8.56): starts shell-ui again
/// after the compositor gave up on it, and takes the message away. Does
/// nothing otherwise.
pub fn restart(state: &mut Edel) {
    if !state.shell_ui.given_up {
        return;
    }
    let (Some(handle), Some(wayland)) = (state.handle.clone(), state.shell_ui.wayland.clone())
    else {
        return;
    };
    state.shell_ui.given_up = false;
    state.shell_ui.failures = 0;
    state.dirty = true;
    eprintln!("edel-compositor: starting {NAME} again, as asked");
    spawn(&handle, state, wayland);
}

/// How long after a failure shell-ui starts again: soon while it has
/// failed fewer than [`TRIES`] times quickly; after that only while the
/// screen is locked, waiting twice as long each time up to [`LONGEST`];
/// else never.
fn next_try(failures: u32, locked: bool) -> Option<Duration> {
    if failures < TRIES {
        return Some(AGAIN);
    }
    if !locked {
        return None;
    }
    let doublings = (failures - TRIES + 1).min(6);
    Some((AGAIN * 2u32.pow(doublings)).min(LONGEST))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gives_up_unlocked_but_never_while_locked() {
        assert_eq!(next_try(0, false), Some(AGAIN));
        assert_eq!(next_try(TRIES - 1, false), Some(AGAIN));
        assert_eq!(next_try(TRIES, false), None);
        // Locked: the waits grow, 1 s, 2 s and on, and stop at LONGEST.
        assert_eq!(next_try(TRIES, true), Some(Duration::from_secs(1)));
        assert_eq!(next_try(TRIES + 1, true), Some(Duration::from_secs(2)));
        assert_eq!(next_try(TRIES + 5, true), Some(LONGEST));
        assert_eq!(next_try(TRIES + 500, true), Some(LONGEST));
    }
}

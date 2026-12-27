//! The session's own programs (roadmap M5.7b): what the preset's
//! `[session] start` lists (`edel::presets::Session`), by default the
//! sound system, PipeWire, WirePlumber and the PulseAudio server apps
//! speak to it through, then the keyring (`edel boot keyring`, M7.18). They run for this person only, as the person, so
//! nothing of them runs on a machine nobody is using, and they start once
//! the desktop is on screen, after shell-ui, in the order listed (each
//! needs the one before).
//!
//! A program that fails within a few seconds of starting is tried again a
//! few times, because WirePlumber started before PipeWire's socket exists
//! fails at once and is right a moment later. One that fails after running
//! a while, a crash such as PipeWire's assertions or WirePlumber losing
//! PipeWire, is started again too, up to [`REVIVES`] times a session, so
//! sound comes back by itself; one that someone stopped with a signal
//! (`kill`, so SIGTERM, or SIGKILL, SIGINT or SIGHUP) is left stopped, as
//! asked, and so is one that ended well, unless a program before it in
//! the list crashed within a few seconds: WirePlumber ends well when the
//! PipeWire it serves goes, so it is started again with PipeWire, or sound
//! would stay off (found in CI on 2026-11-02). The log says each. They end with the
//! compositor, the kernel sending each SIGTERM when it goes, a crash
//! included, so the next session never meets a second sound system. A
//! change of preset does not start or end them until the next login.
//!
//! The input method (M6.8) is the one exception that follows the settings
//! while the desktop runs: fcitx5 starts when `region.input_method` is
//! fcitx5 and is stopped when it changes away (`follow_input_method`), so
//! it runs only for a person who types in a language their keyboard lacks.
//! The low-latency sound file (M7.6b) is the other link the settings
//! make: `follow_low_latency` links it into the person's PipeWire drop-in
//! folder before PipeWire starts, so it applies from the next login.

use std::fs;
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process, set_parent_process_death_signal};
use smithay::reexports::calloop::LoopHandle;
use smithay::reexports::calloop::channel::{self, Event};
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};

use edel_compositor::messages;

use crate::program::installed_app;
use crate::state::Edel;

/// A failure this soon after starting is tried again.
const QUICK: Duration = Duration::from_secs(5);

/// Runs of one program, the first included, before it is given up on.
const TRIES: u32 = 4;

/// Times a program that failed after running a while is started again in
/// one session, before it is left, so a program that crashes over and
/// over does not take the processor with it.
const REVIVES: u32 = 3;

/// How long after a quick failure it starts again.
const AGAIN: Duration = Duration::from_millis(500);

/// What the compositor knows of the session's programs.
#[derive(Default)]
pub struct Services {
    started: bool,
    /// The last program of the list to crash and be started again, so the
    /// ones after it that end well with it start again too.
    crashed: Option<Crash>,
    /// Programs that ended well lately, in case a program before them
    /// turns out to have crashed: the two ends can be heard in either
    /// order.
    ended_well: Vec<Ended>,
    /// The input method the compositor runs, while the settings name one
    /// (M6.8).
    input_method: Option<Input>,
}

/// A program of the list that crashed and was started again.
#[derive(Clone)]
struct Crash {
    order: usize,
    name: String,
    at: Instant,
}

/// A program of the list that ended well.
struct Ended {
    command: String,
    runs: Runs,
    at: Instant,
    env: Env,
}

/// Whether a program at `order` in the list that ended well at `at` ended
/// because of `crash`: a program before it crashed within [`QUICK`] of
/// its end, either side of it.
fn follows(crash: Option<&Crash>, order: usize, at: Instant) -> bool {
    crash.is_some_and(|crash| {
        let apart = if at > crash.at {
            at - crash.at
        } else {
            crash.at - at
        };
        crash.order < order && apart < QUICK
    })
}

/// The input method's program, as `region.input_method` names it (M6.8).
const INPUT_METHOD: &str = "fcitx5";

/// A running input method: its process and whether the compositor asked
/// it to stop, which its end is logged as.
struct Input {
    pid: Pid,
    asked: Arc<AtomicBool>,
}

/// Starts the session's programs the first time the desktop is on
/// screen, unless the session runs one program instead (the greeter); a
/// game session (M8.26) starts them too, but no startup apps or welcome.
pub fn start(handle: &LoopHandle<'static, Edel>, state: &mut Edel) {
    if state.services.started || state.greeter() {
        return;
    }
    state.services.started = true;
    follow_low_latency(state);
    let env = state.programs_env();
    for (order, command) in state.settings.session_start().into_iter().enumerate() {
        let runs = Runs {
            order,
            run: 1,
            revived: 0,
        };
        spawn(handle, command, runs, env.clone());
    }
    follow_input_method(handle, state);
    // A game session (M8.26) opens its game alone.
    if !state.game_session() {
        start_apps(state);
        start_welcome(state);
    }
}

/// Links the person's low-latency PipeWire file in, or takes our link
/// out, as `sound.low_latency` says (M7.6b): in `start`, before PipeWire,
/// and again when the key changes, so PipeWire reads it at its next
/// start, the next login. Never under the greeter or the development
/// window, whose PipeWire is the developer's own; a file there that is
/// not our link is the person's own and is left alone.
pub fn follow_low_latency(state: &mut Edel) {
    if !state.services.started || state.greeter() {
        return;
    }
    let Some(link) = edel::places::low_latency_link() else {
        return;
    };
    // Off the frame, as a disk busy with a download can take a second to make
    // a link (2026-12-24); the last choice is followed when two came close.
    let on = state.settings.low_latency;
    state.off_loop("low-latency", move || {
        link_low_latency(&link, on);
        Box::new(move |state: &mut Edel| {
            if state.settings.low_latency != on {
                follow_low_latency(state);
            }
        })
    });
}

/// Links the low-latency file at `link` when `on`, else takes the link out.
fn link_low_latency(link: &std::path::Path, on: bool) {
    let file = edel::places::found_shared(edel::places::LOW_LATENCY);
    let wanted = match (on, file.exists()) {
        (true, true) => Some(file.as_path()),
        (true, false) => {
            eprintln!("edel-compositor: {}", messages::low_latency_missing(&file));
            None
        }
        (false, _) => None,
    };
    let now = edel::sound::link_now(link);
    let step = edel::sound::link_step(now.as_ref().map(|n| n.as_deref()), wanted);
    if let Err(e) = edel::sound::take_link_step(link, &step) {
        eprintln!(
            "edel-compositor: {}",
            messages::low_latency_not_linked(link, format!("{e:#}"))
        );
        return;
    }
    match step {
        edel::sound::LinkStep::Link(target) => eprintln!(
            "edel-compositor: low latency on, {} links to {}, which PipeWire reads at its next start",
            link.display(),
            target.display()
        ),
        edel::sound::LinkStep::Remove => eprintln!(
            "edel-compositor: low latency off, {} taken out, which PipeWire notices at its next start",
            link.display()
        ),
        edel::sound::LinkStep::Keep => {}
    }
}

/// Starts the input method when `region.input_method` is fcitx5 and
/// stops it when the setting moves away (M6.8). Only once the session's
/// programs have started, so never under the greeter, and never under the
/// development window, which starts none of them.
pub fn follow_input_method(handle: &LoopHandle<'static, Edel>, state: &mut Edel) {
    if !state.services.started || state.greeter() {
        return;
    }
    let wanted = state.settings.input_method.as_deref() == Some(INPUT_METHOD);
    match (wanted, state.services.input_method.is_some()) {
        (true, false) => start_input_method(handle, state),
        (false, true) => stop_input_method(state),
        _ => {}
    }
}

/// The input method is started as a session program is, kept by the
/// compositor as its child and ended with it, but never started again:
/// it runs as long as the setting asks for it.
fn start_input_method(handle: &LoopHandle<'static, Edel>, state: &mut Edel) {
    // fcitx5 types into Wayland apps, so it needs the desktop's socket,
    // which session programs do not get. It gets no X display: connecting
    // to one would start XWayland, which waits for an X11 app (M4.7).
    let mut process = Command::new(INPUT_METHOD);
    process
        .envs(state.programs_env())
        .env("WAYLAND_DISPLAY", &state.socket)
        .env_remove("DISPLAY")
        .stdin(Stdio::null());
    ends_with_us(&mut process);
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!(
                "edel-compositor: {}",
                messages::input_method_missing(INPUT_METHOD)
            );
            return;
        }
        Err(e) => {
            eprintln!(
                "edel-compositor: {}",
                messages::session_program_not_started(INPUT_METHOD, e)
            );
            return;
        }
    };
    let pid = Pid::from_child(&child);
    eprintln!(
        "edel-compositor: started {INPUT_METHOD}, pid {}",
        child.id()
    );
    let asked = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&asked);
    let (sender, receiver) = channel::channel::<Option<ExitStatus>>();
    let inserted = handle.insert_source(receiver, move |event, _, state: &mut Edel| {
        if let Event::Msg(status) = event {
            if state
                .services
                .input_method
                .as_ref()
                .is_some_and(|input| input.pid == pid)
            {
                state.services.input_method = None;
            }
            if stopping.load(Ordering::SeqCst) {
                eprintln!("edel-compositor: input method off, {INPUT_METHOD} ended");
            } else {
                let how = status.map_or_else(|| "was lost".to_string(), |s| format!("ended ({s})"));
                eprintln!(
                    "edel-compositor: {}",
                    messages::input_method_ended(INPUT_METHOD, &how)
                );
            }
        }
    });
    if let Err(e) = inserted {
        eprintln!("edel-compositor: watching {INPUT_METHOD} failed: {e}");
        return;
    }
    let waiter = thread::Builder::new()
        .name(format!("session-{INPUT_METHOD}"))
        .spawn(move || {
            let _ = sender.send(child.wait().ok());
        });
    if let Err(e) = waiter {
        eprintln!("edel-compositor: waiting for {INPUT_METHOD} failed: {e}");
        return;
    }
    state.services.input_method = Some(Input { pid, asked });
}

/// Asks the running input method to stop (SIGTERM); its end is logged when
/// it comes (`start_input_method`). A program that already ended is no
/// reason to say anything more.
fn stop_input_method(state: &mut Edel) {
    let Some(input) = state.services.input_method.take() else {
        return;
    };
    input.asked.store(true, Ordering::SeqCst);
    let _ = kill_process(input.pid, Signal::TERM);
}

/// Starts the apps `startup.apps` names (M6.10), after the session's own
/// programs, each through the same `program::run` the shortcuts use, so it
/// gets the session's socket and display. An id no installed app has is
/// logged and skipped. The list is read when the session starts, so a change
/// takes effect at the next login.
fn start_apps(state: &Edel) {
    let apps = edel::apps::read_all(&edel::apps::dirs());
    for id in &state.settings.startup {
        let Some(app) = installed_app(&apps, id) else {
            eprintln!("edel-compositor: {}", messages::startup_app_missing(id));
            continue;
        };
        if crate::program::run(state, &edel::apps::command(app), &app.id) {
            eprintln!("edel-compositor: started startup app {}", app.id);
        }
    }
}

/// The Welcome's command (M6.12): Settings opened on its first-start pages.
const WELCOME: [&str; 2] = ["edel-settings", "--welcome"];

/// Opens Settings' Welcome when this session is the first start
/// (`edel::first_start::due`: the account live, logged in by itself on a
/// stick or a computer nobody has an account on, with no stamp), through
/// the same `program::run` the startup apps use. Never under the greeter
/// or the development window, as `start` runs only in a person's session.
fn start_welcome(state: &Edel) {
    let Some(uid) = edel::users::current() else {
        return;
    };
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    if !edel::first_start::due(&passwd, uid, edel::first_start::seen()) {
        return;
    }
    let argv: Vec<String> = WELCOME.iter().map(|word| word.to_string()).collect();
    if crate::program::run(state, &argv, "welcome") {
        eprintln!("edel-compositor: started the Welcome, the first start");
    }
}

/// The variables the programs are given (`programs_env`).
type Env = Vec<(&'static str, String)>;

/// Makes the kernel end `process`'s program with the thread that starts
/// it, the compositor's main thread, where every spawn happens.
fn ends_with_us(process: &mut Command) {
    // SAFETY: the closure only makes the prctl system call, which is safe
    // between fork and exec. The kernel then ends the program with the
    // thread that started it, the compositor's main thread, where every
    // spawn happens.
    unsafe {
        process.pre_exec(|| {
            set_parent_process_death_signal(Some(Signal::TERM))?;
            Ok(())
        });
    }
}

fn spawn(handle: &LoopHandle<'static, Edel>, command: String, runs: Runs, env: Env) {
    let mut words = command.split_whitespace();
    let Some(name) = words.next().map(str::to_string) else {
        return;
    };
    let mut process = Command::new(&name);
    process.args(words).envs(env.clone()).stdin(Stdio::null());
    ends_with_us(&mut process);
    // Our own services open only this computer's files. Without this,
    // WirePlumber's GLib would start GVfs, the servers' part, with every
    // session (M8.118). A program a person added may want it.
    if edel::presets::SESSION_START.contains(&command.as_str()) {
        process.env("GIO_USE_VFS", "local");
    }
    let mut child = match process.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            eprintln!(
                "edel-compositor: {}",
                messages::session_program_missing(&name)
            );
            return;
        }
        Err(e) => {
            eprintln!(
                "edel-compositor: {}",
                messages::session_program_not_started(&name, e)
            );
            return;
        }
    };
    eprintln!("edel-compositor: started {name}, pid {}", child.id());
    let began = Instant::now();
    let (sender, receiver) = channel::channel::<Option<ExitStatus>>();
    let again = handle.clone();
    let inserted = handle.insert_source(receiver, move |event, _, state: &mut Edel| {
        if let Event::Msg(status) = event {
            let end = Ended {
                command: command.clone(),
                runs,
                at: Instant::now(),
                env: env.clone(),
            };
            ended(&again, state, end, began, status);
        }
    });
    if let Err(e) = inserted {
        eprintln!("edel-compositor: watching {name} failed: {e}");
        return;
    }
    let waiter = thread::Builder::new()
        .name(format!("session-{name}"))
        .spawn(move || {
            let _ = sender.send(child.wait().ok());
        });
    if let Err(e) = waiter {
        eprintln!("edel-compositor: waiting for {name} failed: {e}");
    }
}

/// A program of the session: `order` is its place in the list, `run`
/// counts quick failures in a row, the first run included, and `revived`
/// the times it was started again after failing once it had run a while,
/// or after ending with a program before it.
#[derive(Clone, Copy)]
struct Runs {
    order: usize,
    run: u32,
    revived: u32,
}

/// Whether a program ended because someone stopped it with a signal
/// (`kill`'s SIGTERM, SIGKILL, SIGINT or SIGHUP), which is left as asked,
/// rather than by crashing or failing.
fn was_stopped(status: Option<ExitStatus>) -> bool {
    use std::os::unix::process::ExitStatusExt as _;
    let asked = [Signal::TERM, Signal::KILL, Signal::INT, Signal::HUP].map(Signal::as_raw);
    status
        .and_then(|s| s.signal())
        .is_some_and(|sig| asked.contains(&sig))
}

/// A program of the session ended: tried again if it failed right after
/// starting, or if it failed after a while without being stopped, up to
/// [`REVIVES`] times, and if it ended well with a program before it that
/// crashed; said so either way.
fn ended(
    handle: &LoopHandle<'static, Edel>,
    state: &mut Edel,
    end: Ended,
    began: Instant,
    status: Option<ExitStatus>,
) {
    let name = label(&end.command);
    let failed = status.is_none_or(|s| !s.success());
    let how = status.map_or_else(|| "was lost".to_string(), |s| format!("ended ({s})"));
    let Runs {
        order,
        run,
        revived,
    } = end.runs;
    if !failed {
        let crash = state.services.crashed.clone();
        if follows(crash.as_ref(), order, end.at) && revived < REVIVES {
            let cause = crash.map(|c| c.name).unwrap_or_default();
            follow(handle, &name, &how, &cause, end);
            return;
        }
        eprintln!("edel-compositor: {name} {how}");
        let services = &mut state.services;
        services.ended_well.retain(|e| e.at.elapsed() < QUICK);
        services.ended_well.push(end);
        return;
    }
    if began.elapsed() >= QUICK {
        if was_stopped(status) {
            eprintln!(
                "edel-compositor: {}",
                messages::session_program_stopped(&name, &how)
            );
            return;
        }
        if revived >= REVIVES {
            eprintln!(
                "edel-compositor: {}",
                messages::session_program_crashed_too_often(&name, &how, REVIVES)
            );
            return;
        }
        eprintln!(
            "edel-compositor: {}",
            messages::session_program_revived(&name, &how, revived + 1, REVIVES)
        );
        let crash = Crash {
            order,
            name: name.clone(),
            at: end.at,
        };
        // The ones after it that ended well first, heard before its end.
        let (with, rest): (Vec<Ended>, Vec<Ended>) = std::mem::take(&mut state.services.ended_well)
            .into_iter()
            .partition(|e| follows(Some(&crash), e.runs.order, e.at) && e.runs.revived < REVIVES);
        state.services.ended_well = rest;
        state.services.crashed = Some(crash);
        let runs = Runs {
            order,
            run: 1,
            revived: revived + 1,
        };
        again(handle, end.command, runs, end.env);
        for later in with {
            let later_name = label(&later.command);
            follow(handle, &later_name, "ended (exit status: 0)", &name, later);
        }
        return;
    }
    if run >= TRIES {
        eprintln!(
            "edel-compositor: {}",
            messages::session_program_given_up(&name, &how, TRIES, QUICK.as_secs())
        );
        return;
    }
    eprintln!("edel-compositor: {name} {how}; starting it again");
    again(
        handle,
        end.command,
        Runs {
            order,
            run: run + 1,
            revived,
        },
        end.env,
    );
}

/// Starts again a program that ended well with `cause`, a program before
/// it that crashed; if `cause` is not back yet, its quick failures are
/// tried again as at the start.
fn follow(handle: &LoopHandle<'static, Edel>, name: &str, how: &str, cause: &str, end: Ended) {
    let revived = end.runs.revived + 1;
    eprintln!(
        "edel-compositor: {}",
        messages::session_program_follows(name, how, cause, revived, REVIVES)
    );
    let runs = Runs {
        order: end.runs.order,
        run: 1,
        revived,
    };
    again(handle, end.command, runs, end.env);
}

/// The name a session program goes by in the log: its program, or the
/// whole command for one of `edel`'s own (`edel boot keyring`).
fn label(command: &str) -> String {
    let mut words = command.split_whitespace();
    match words.next() {
        Some("edel") => command.split_whitespace().collect::<Vec<_>>().join(" "),
        Some(name) => name.to_string(),
        None => String::new(),
    }
}

/// Starts `command` again after [`AGAIN`].
fn again(handle: &LoopHandle<'static, Edel>, command: String, runs: Runs, env: Env) {
    let later = handle.clone();
    let name = command
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .to_string();
    let timer = handle.insert_source(Timer::from_duration(AGAIN), move |_, _, _: &mut Edel| {
        spawn(&later, command.clone(), runs, env.clone());
        TimeoutAction::Drop
    });
    if let Err(e) = timer {
        eprintln!("edel-compositor: starting {name} again failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_someone_stopped_is_left_and_a_crash_is_not() {
        use std::os::unix::process::ExitStatusExt as _;
        // A signal's number in the low byte, as wait(2) reports it.
        let by = |sig: Signal| Some(ExitStatus::from_raw(sig.as_raw()));
        assert!(was_stopped(by(Signal::TERM)), "kill");
        assert!(was_stopped(by(Signal::KILL)));
        assert!(!was_stopped(by(Signal::ABORT)), "an assertion");
        assert!(!was_stopped(by(Signal::SEGV)));
        assert!(!was_stopped(Some(ExitStatus::from_raw(1 << 8))), "exit 1");
        assert!(!was_stopped(None), "lost");
    }

    #[test]
    fn a_session_program_goes_by_its_program_or_edels_whole_command() {
        assert_eq!(label("pipewire"), "pipewire");
        assert_eq!(label("wireplumber -d"), "wireplumber");
        assert_eq!(label("edel  boot keyring"), "edel boot keyring");
    }

    #[test]
    fn a_program_that_ends_well_with_one_before_it_that_crashed_follows_it() {
        let now = Instant::now();
        let crash = Crash {
            order: 0,
            name: "pipewire".into(),
            at: now,
        };
        let soon = now + Duration::from_secs(1);
        assert!(
            follows(Some(&crash), 1, soon),
            "wireplumber after pipewire's end"
        );
        assert!(follows(Some(&crash), 1, now), "at the same moment");
        let before = now.checked_sub(Duration::from_secs(1)).unwrap();
        let crash_later = Crash {
            at: soon,
            ..crash.clone()
        };
        assert!(
            follows(Some(&crash_later), 1, before + Duration::from_secs(1)),
            "heard first"
        );
        assert!(!follows(Some(&crash), 0, soon), "itself");
        assert!(
            !follows(
                Some(&Crash {
                    order: 2,
                    ..crash.clone()
                }),
                1,
                soon
            ),
            "a program after it"
        );
        assert!(!follows(Some(&crash), 1, now + QUICK), "long after");
        assert!(!follows(None, 1, soon), "nothing crashed");
    }

    #[test]
    fn a_startup_id_names_the_installed_app_with_that_desktop_file_id() {
        // read_all gives each app its id from its file name, so the test
        // writes two desktop files in a folder of its own.
        let dir = std::env::temp_dir().join(format!("edel-startup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("org.example.Notes.desktop"),
            "[Desktop Entry]\nType=Application\nName=Notes\nExec=notes\n",
        )
        .unwrap();
        let apps = edel::apps::read_all(std::slice::from_ref(&dir));
        let found = installed_app(&apps, "org.example.Notes").map(|a| a.name.clone());
        assert_eq!(found.as_deref(), Some("Notes"));
        assert!(
            installed_app(&apps, "org.example.Notes.desktop").is_none(),
            "the id has no .desktop"
        );
        assert!(
            installed_app(&apps, "org.example.Gone").is_none(),
            "not installed"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! `edel boot guard`: a slot that hangs falls back too, not only one that
//! crashes (roadmap M1.5, ADR-006). The `edel-guard` service starts it in
//! the background early in boot. It opens the watchdog and pets it until
//! every health file the image names exists, then confirms the slot, stops
//! the watchdog and exits, so no daemon stays. If the files do not appear
//! in time it stops petting: the watchdog resets the machine and GRUB
//! counts the try. A machine with no watchdog at all, such as a cloud VM
//! that offers none on a kernel without softdog, is restarted by the
//! guard itself, forced, so a hung service cannot hold the restart up
//! (M1.10). A restart only helps while some slot has a try left in GRUB's
//! environment: once none has, GRUB starts a slot anyway, so the guard
//! stops the watchdog and keeps the machine running, says why on the
//! console and in `edel status`, and still confirms the slot should it
//! become healthy later (M6.17). When everything but the desktop is
//! there and no other slot is OK to go back to, as on a first start, a
//! restart could only start the same version again: the guard turns the
//! desktop off for this start instead, so its console asks for the first
//! person or shows the login prompt, and confirms the slot; the next
//! start tries the desktop again (2026-12-10, a VirtualBox machine whose
//! renderer crashed restarted three times, then stopped on a black screen).
//!
//! A machine with no screen is reached over its network alone, so there a
//! slot that came with an update over the network needs one more thing to
//! be healthy: an address and a default route (M8.96). `network_update.rs`
//! has the note that asks for it. The slot gets [`network_wait`] for it,
//! longer than for its health; then it ends as one missing a health file
//! does, if the other slot can take over, and is confirmed as it is if
//! not. The slot gone back to is confirmed at once, and only then does the
//! guard look whether that one has a network, which says whose fault it
//! was.
//!
//! Early in boot the only watchdog is often softdog, a kernel timer that a
//! frozen kernel never fires, or none at all (a kernel built without it).
//! A hardware watchdog (a laptop's iTCO_wdt or sp5100_tco, QEMU's
//! i6300esb) loads later, from hwdrivers, so the guard takes the first one
//! that appears and stops softdog. Until the slot is confirmed, the
//! kernel's lockup detectors panic and so restart it too (`softlockup_panic=1`
//! and `nmi_watchdog=panic` on the command line, `boot::WATCHDOG_ARGS`): a
//! kernel that locks up before the guard runs, or with no hardware
//! watchdog, costs a try instead of hanging for ever. Once the slot is
//! confirmed, or the guard stands down, [`calm_lockups`] turns that off,
//! so a running machine only logs a lockup, as before (M6.17), and turns
//! the NMI watchdog off: its hard-lockup detector holds a performance
//! counter of every processor, which keeps them from resting as deep, while
//! soft lockups are still logged (M7.16d, as powertop advises).

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::Result;

use edel::places;

use crate::boot::TRIES;
use crate::grubenv::{Env, Slot};
use crate::network_update::Note;
use crate::release::os_release_value;
use crate::update;

/// The health names edel itself writes, and the file that says each one
/// is reached. OpenRC's own `softlevel` is never used: OpenRC writes it
/// when a runlevel starts, while services may still hang. Any other name
/// is a feature's own check, its file in [`places::HEALTH_DIR`] (M1.11).
const SENTINELS: [(&str, &str); 2] = [
    ("default-runlevel", places::DEFAULT_REACHED),
    ("compositor", places::READY_FILE),
];
/// How long a slot may take to become healthy when the image says nothing.
pub const DEFAULT_TIMEOUT: u64 = 120;
const CONFIRMED: &str = places::CONFIRMED;
/// Where the kernel lists watchdogs, each with its `identity`.
const WATCHDOG_CLASS: &str = "/sys/class/watchdog";
/// softdog's identity; every other watchdog is hardware.
const SOFTDOG: &str = "Software Watchdog";

/// Whether `name` is one of the health names edel itself writes.
pub fn is_built_in(name: &str) -> bool {
    SENTINELS.iter().any(|(n, _)| *n == name)
}

/// The file that says health `name` is reached: edel's own, else the
/// feature's in [`places::HEALTH_DIR`]; none for a name that is not one
/// (a-z, 0-9 and '-').
pub fn health_file(name: &str) -> Option<PathBuf> {
    match SENTINELS.iter().find(|(n, _)| *n == name) {
        Some((_, file)) => Some(PathBuf::from(file)),
        None if edel::features::is_name(name) => Some(Path::new(places::HEALTH_DIR).join(name)),
        None => None,
    }
}

/// What the guard waits for, from os-release.
#[derive(Clone)]
struct HealthPlan {
    /// The health files every machine waits for.
    files: Vec<PathBuf>,
    /// The desktop's, only a machine with a screen waits for
    /// (`EDEL_HEALTH_SCREEN`, M8.17): a server or a virtual machine with no
    /// graphics card starts no desktop, so nothing would ever write them.
    screen_files: Vec<PathBuf>,
    timeout: u64,
    /// Names that are no health name, skipped.
    unknown: Vec<String>,
}

/// The health files to wait for and the timeout, from os-release. A name
/// that is no name is skipped and returned.
fn health_plan(os_release: &str) -> HealthPlan {
    let names = |key| -> Vec<String> {
        os_release_value(os_release, key)
            .unwrap_or_default()
            .split([' ', ','])
            .filter(|n| !n.is_empty())
            .map(String::from)
            .collect()
    };
    let screen = names("EDEL_HEALTH_SCREEN");
    let mut plan = HealthPlan {
        files: Vec::new(),
        screen_files: Vec::new(),
        timeout: os_release_value(os_release, "EDEL_HEALTH_TIMEOUT")
            .and_then(|t| t.parse().ok())
            .unwrap_or(DEFAULT_TIMEOUT),
        unknown: Vec::new(),
    };
    for name in names("EDEL_HEALTH") {
        match health_file(&name) {
            Some(file) if screen.contains(&name) => plan.screen_files.push(file),
            Some(file) => plan.files.push(file),
            None => plan.unknown.push(name),
        }
    }
    plan
}

impl HealthPlan {
    /// This plan with the health of the add-ons mounted under `run_dir`
    /// (`places::ADDONS_RUN`), each read from the feature files it ships
    /// (M8.17c): the desktop add-on's compositor is waited for as a built-in
    /// one is, so a broken desktop falls back with its slot. The guard
    /// starts before the add-ons mount, so it asks again at every look.
    fn with_addons(&self, run_dir: &Path) -> HealthPlan {
        let mut plan = self.clone();
        let features_dir = edel::features::DIR.trim_start_matches('/');
        let Ok(mounts) = fs::read_dir(run_dir) else {
            return plan;
        };
        let mut features: Vec<edel::features::Feature> = mounts
            .flatten()
            .flat_map(|m| edel::services::installed_in(&m.path().join(features_dir)))
            .map(|(_, f)| f)
            .collect();
        // Waited for everywhere when any feature without screen lists it.
        features.sort_by_key(|f| f.screen);
        for feature in features {
            for name in &feature.health {
                let Some(file) = health_file(name) else {
                    continue;
                };
                if plan.files.contains(&file) || plan.screen_files.contains(&file) {
                    continue;
                }
                match feature.screen {
                    true => plan.screen_files.push(file),
                    false => plan.files.push(file),
                }
            }
        }
        plan
    }

    /// The files this boot waits for: the desktop's too only while the
    /// machine has a screen, asked only once the others are there, so by
    /// then the kernel has found its graphics card (udev settles in
    /// sysinit, before the default runlevel's health).
    fn wanted(&self, has_screen: impl FnOnce() -> bool) -> Vec<PathBuf> {
        let mut wanted = self.files.clone();
        if !self.screen_files.is_empty() && (!healthy(&self.files) || has_screen()) {
            wanted.extend(self.screen_files.iter().cloned());
        }
        wanted
    }
}

fn healthy(files: &[PathBuf]) -> bool {
    files.iter().all(|f| f.exists())
}

/// The health names of `files` not reached yet, for the guard's message.
fn not_reached(files: &[PathBuf]) -> String {
    let names: Vec<String> = files
        .iter()
        .filter(|f| !f.exists())
        .map(
            |f| match SENTINELS.iter().find(|(_, file)| Path::new(file) == f) {
                Some((name, _)) => name.to_string(),
                None => f
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            },
        )
        .collect();
    names.join(", ")
}

/// The programs still running when the time ran out, one line each, so
/// the log shows what the start waited on: the process id, its state
/// (`D` waits on the kernel), the kernel function it waits in and its
/// command line. Kernel threads, which have no command line, are left
/// out, as is the guard itself.
fn still_running(proc_dir: &Path) -> Vec<String> {
    let me = std::process::id().to_string();
    let mut found: Vec<(u32, String)> = Vec::new();
    let Ok(entries) = fs::read_dir(proc_dir) else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(pid) = name.parse::<u32>() else {
            continue;
        };
        if name == me {
            continue;
        }
        let dir = entry.path();
        let cmdline = fs::read(dir.join("cmdline")).unwrap_or_default();
        let words: Vec<String> = cmdline
            .split(|b| *b == 0)
            .filter(|w| !w.is_empty())
            .map(|w| String::from_utf8_lossy(w).into_owned())
            .collect();
        if words.is_empty() {
            continue;
        }
        // The state follows the command's name in brackets, which may
        // hold spaces, so it is read after the last ')'.
        let stat = fs::read_to_string(dir.join("stat")).unwrap_or_default();
        let state = stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .unwrap_or("?")
            .to_string();
        let wchan = fs::read_to_string(dir.join("wchan")).unwrap_or_default();
        let wchan = match wchan.trim() {
            "" | "0" => "-".to_string(),
            w => w.to_string(),
        };
        found.push((pid, format!("{pid} {state} {wchan}: {}", words.join(" "))));
    }
    found.sort();
    found.into_iter().map(|(_, line)| line).collect()
}

/// Words in a kernel message that say a program crashed or was killed.
const KERNEL_TROUBLES: [&str; 6] = [
    "segfault",
    "traps:",
    "general protection",
    "invalid opcode",
    "Killed process",
    "Out of memory",
];

/// The kernel's messages since it started that say a program crashed or
/// was killed, from `/dev/kmsg` records (`PRIORITY,SEQ,TIME,FLAGS;TEXT`),
/// as a program that died early shows nowhere else when a start stalls.
fn kernel_troubles(records: &[String]) -> Vec<String> {
    records
        .iter()
        .filter_map(|r| r.split_once(';').map(|(_, text)| text.trim_end()))
        .filter(|text| KERNEL_TROUBLES.iter().any(|w| text.contains(w)))
        .map(str::to_string)
        .collect()
}

/// Every record the kernel's log still holds, one read each, without
/// waiting for new ones.
fn kernel_records() -> Vec<String> {
    use std::io::{ErrorKind, Read};
    use std::os::unix::fs::OpenOptionsExt;
    let Ok(mut kmsg) = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open("/dev/kmsg")
    else {
        return Vec::new();
    };
    let mut records = Vec::new();
    let mut buf = vec![0u8; 8192];
    loop {
        match kmsg.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => records.push(String::from_utf8_lossy(&buf[..n]).into_owned()),
            // A record overwritten while reading: go on with the next.
            Err(err) if err.raw_os_error() == Some(libc::EPIPE) => continue,
            Err(err) if err.kind() == ErrorKind::WouldBlock => break,
            Err(_) => break,
        }
    }
    records
}

/// The watchdog device, loading softdog when the hardware has none.
fn open_watchdog() -> Option<File> {
    let open = || OpenOptions::new().write(true).open("/dev/watchdog").ok();
    open().or_else(|| {
        let _ = Command::new("modprobe").arg("softdog").status();
        sleep(Duration::from_millis(500));
        open()
    })
}

/// The watchdogs in `class` (`/sys/class/watchdog`) by device name, such
/// as `watchdog1`, with their identity, in order.
fn watchdogs(class: &Path) -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir(class) else {
        return Vec::new();
    };
    let mut found: Vec<(String, String)> = entries
        .filter_map(|e| e.ok())
        .map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let identity = fs::read_to_string(e.path().join("identity")).unwrap_or_default();
            (name, identity.trim().to_string())
        })
        .collect();
    found.sort();
    found
}

/// The first hardware watchdog in `found`: one whose identity sysfs gives
/// and is not softdog's.
fn first_hardware(found: &[(String, String)]) -> Option<&(String, String)> {
    found
        .iter()
        .find(|(_, identity)| !identity.is_empty() && identity != SOFTDOG)
}

/// Opens the first hardware watchdog once one has loaded, stops softdog
/// with the magic close if the guard held it, and sets `on_hardware`; does
/// nothing once the guard pets hardware.
fn take_hardware(watchdog: &mut Option<File>, on_hardware: &mut bool) {
    if *on_hardware {
        return;
    }
    let found = watchdogs(Path::new(WATCHDOG_CLASS));
    let Some((name, identity)) = first_hardware(&found) else {
        return;
    };
    let Ok(hardware) = OpenOptions::new()
        .write(true)
        .open(Path::new("/dev").join(name))
    else {
        // mdev has not made its node yet; the next look tries again.
        return;
    };
    if let Some(mut softdog) = watchdog.replace(hardware) {
        let _ = softdog.write_all(b"V");
    }
    *on_hardware = true;
    println!("edel guard: using the hardware watchdog {identity} ({name})");
}

/// Waits for the slot to become healthy, then confirms it.
pub fn guard() -> Result<()> {
    let os_release = fs::read_to_string("/usr/lib/os-release").unwrap_or_default();
    let plan = health_plan(&os_release);
    let timeout = plan.timeout;
    for name in &plan.unknown {
        eprintln!(
            "warning: edel guard: {name:?} in EDEL_HEALTH is not a health name (a-z, 0-9 and '-'), so it is skipped"
        );
    }
    let mut watchdog = open_watchdog();
    if watchdog.is_none() {
        eprintln!(
            "warning: edel guard: no watchdog yet; if none loads, the guard restarts the machine itself when this slot is not healthy after {timeout} s"
        );
    }
    // /dev/watchdog is watchdog0, the first one registered.
    let mut on_hardware = watchdog.is_some()
        && watchdogs(Path::new(WATCHDOG_CLASS))
            .iter()
            .any(|(name, identity)| name == "watchdog0" && identity != SOFTDOG);
    if on_hardware {
        println!("edel guard: using the hardware watchdog (watchdog0)");
    }
    let mut start = Instant::now();
    let mut stood_down = false;
    let mut said_no_screen = false;
    // The add-ons' feature files are read again only when what is mounted
    // changed, not ten times a second on the boot's critical path.
    let mut known: Option<(String, HealthPlan)> = None;
    loop {
        let mounted = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let plan = match &known {
            Some((seen, plan)) if *seen == mounted => plan.clone(),
            _ => {
                let fresh = plan.with_addons(Path::new(places::ADDONS_RUN));
                known = Some((mounted, fresh.clone()));
                fresh
            }
        };
        // Once it turned the desktop off, the guard waits for it no more.
        let files =
            plan.wanted(|| edel::services::screen_now() && !edel::services::desktop_off_now());
        if !said_no_screen
            && !edel::services::desktop_off_now()
            && files.len() == plan.files.len()
            && healthy(&files)
            && !plan.screen_files.is_empty()
        {
            said_no_screen = true;
            println!(
                "edel guard: this machine has no screen, so the desktop does not start and the guard does not wait for it"
            );
        }
        // Once it stood down, no watchdog is taken again.
        if !stood_down {
            take_hardware(&mut watchdog, &mut on_hardware);
        }
        if let Some(dog) = watchdog.as_mut() {
            let _ = dog.write_all(b".");
        }
        // While the data's passphrase is asked (M8.2), the time is the
        // person's, not the slot's: the clock starts again once it is typed.
        if Path::new(places::UNLOCK_WAITING).exists() {
            start = Instant::now();
        }
        if healthy(&files) {
            let began = Instant::now();
            let wait = network_wait(timeout);
            if !stood_down && leaves_without_network(&mut watchdog, &mut on_hardware, wait) {
                eprintln!(
                    "edel guard: this version of Edel OS came with an update and has no network after {} s; restarting the computer, so Edel OS can go back to the version before; your files are safe",
                    wait.as_secs()
                );
                // The slot works and has been used, so what it wrote is
                // synced first; the watchdog, petted no more, restarts the
                // machine should that hang.
                restart_now();
            }
            // A healthy machine is never reset, even when confirming fails.
            let lines = match when_free(&mut watchdog, confirm) {
                Ok(lines) => lines,
                Err(err) => vec![format!("edel update: could not confirm this slot: {err:#}")],
            };
            if let Some(mut dog) = watchdog.take() {
                // The magic close: stop the watchdog instead of resetting.
                let _ = dog.write_all(b"V");
            }
            calm_lockups(Path::new(LOCKUP_PANICS));
            if let Err(err) = fs::write(CONFIRMED, lines.join("\n") + "\n") {
                eprintln!("warning: edel guard: could not write {CONFIRMED}: {err}");
            }
            // edel-boot-ok shows them, but may have stopped waiting when
            // the guard turned the desktop off or waited for a network.
            if edel::services::desktop_off_now() || began.elapsed() >= BOOT_OK_WAITS {
                for line in &lines {
                    println!("{line}");
                }
            }
            if stood_down {
                let _ = fs::remove_file(places::NO_HEALTHY_SLOT);
                println!("edel guard: this slot became healthy after all and is confirmed");
            }
            if update::awaits_network_verdict() {
                let network = network_comes(&mut None, &mut true, wait);
                if let Some(line) = when_free(&mut None, || update::judge_network(network))? {
                    println!("edel update: {line}");
                }
            }
            return Ok(());
        }
        if !stood_down && start.elapsed() >= Duration::from_secs(timeout) {
            eprintln!(
                "edel guard: health not reached after {timeout} s: {}",
                not_reached(&files)
            );
            for line in still_running(Path::new("/proc")) {
                eprintln!("edel guard: still running: {line}");
            }
            for line in kernel_troubles(&kernel_records()) {
                eprintln!("edel guard: the kernel said: {line}");
            }
            let env = update::boot_env();
            // Only the desktop missing, and no other version to go back
            // to (a first start, say): a restart would start this same
            // one again, so this start goes on without the desktop, on
            // its console, which asks for the first person or shows the
            // login prompt; the next start tries the desktop again.
            let way_back = env
                .as_ref()
                .is_ok_and(|(env, running)| env.ok(running.other()));
            if goes_on_without_desktop(healthy(&plan.files), healthy(&files), way_back) {
                if let Some(mut dog) = watchdog.take() {
                    let _ = dog.write_all(b"V");
                }
                eprintln!(
                    "edel guard: {}",
                    edel::i18n::trf(
                        "the desktop did not start in {seconds} s, and there is no earlier version to go back to, so this start goes on without it, on the text console; the next start tries the desktop again; run edel report and send the file it writes",
                        &[("seconds", &timeout.to_string())],
                    )
                );
                if let Err(err) = crate::machine::go_on_without_desktop() {
                    eprintln!(
                        "warning: edel guard: could not stop the desktop's services: {err:#}"
                    );
                }
                // The next look finds the screen gone, so the slot is
                // healthy without the desktop and confirmed.
                continue;
            }
            let retry = match env {
                // A restart from the ISO starts the same system again
                // (M8.95), so it would only loop.
                _ if edel::install::from_iso() => false,
                // With developer mode's layer on, a restart is no loop: no
                // slot has a try left, so the next start is a safe one,
                // without the layer (M7.1).
                Ok((env, _)) => {
                    may_retry(&env)
                        || layer_is_on(
                            &fs::read_to_string(places::DEVELOPER_NOW).unwrap_or_default(),
                        )
                }
                // GRUB's block unread, its own word still counts: a safe
                // start means no slot had a try left, so a restart would
                // only loop (the review of 2026-10-25).
                Err(err)
                    if crate::data::is_safe_start(
                        &fs::read_to_string("/proc/cmdline").unwrap_or_default(),
                    ) =>
                {
                    eprintln!(
                        "warning: edel guard: could not read how many tries the slots have left, and this is a safe start, so the machine keeps running: {err:#}"
                    );
                    false
                }
                Err(err) => {
                    eprintln!(
                        "warning: edel guard: could not read how many tries the slots have left, so the machine restarts as before: {err:#}"
                    );
                    true
                }
            };
            match on_timeout(watchdog.is_some(), retry) {
                Timeout::LetTheWatchdog => {
                    eprintln!(
                        "edel guard: this version of Edel OS did not finish starting in {timeout} s; the watchdog restarts the computer, so Edel OS can go back to the version before; your files are safe"
                    );
                    // Closing without the magic byte leaves the watchdog
                    // running.
                    edel::exit::now(edel::exit::FAILED);
                }
                Timeout::RestartItself => {
                    eprintln!(
                        "edel guard: this version of Edel OS did not finish starting in {timeout} s; restarting the computer now, so Edel OS can go back to the version before; your files are safe"
                    );
                    restart_now();
                }
                Timeout::StandDown => {
                    if let Some(mut dog) = watchdog.take() {
                        let _ = dog.write_all(b"V");
                    }
                    calm_lockups(Path::new(LOCKUP_PANICS));
                    let missing = not_reached(&files);
                    eprintln!("edel guard: {}", stood_down_text(timeout, &missing));
                    // The facts alone, so edel status says them in the
                    // person's language; /run/edel may not exist yet when
                    // the boot hung before the default runlevel.
                    let note = format!("{timeout}\t{missing}\n");
                    let _ = fs::create_dir_all(places::RUN_DIR);
                    if let Err(err) = fs::write(places::NO_HEALTHY_SLOT, note) {
                        eprintln!(
                            "warning: edel guard: could not write {}: {err}",
                            places::NO_HEALTHY_SLOT
                        );
                    }
                    stood_down = true;
                }
            }
        }
        // Looked at ten times a second, so the slot is confirmed as soon as
        // it is healthy, not up to a second later; petting the watchdog
        // as often costs nothing. Once it stood down, every 2 s is enough.
        sleep(Duration::from_millis(if stood_down { 2000 } else { 100 }));
    }
}

/// Where the kernel keeps whether its lockup detectors panic.
const LOCKUP_PANICS: &str = "/proc/sys/kernel";

/// Turns off the lockup detectors' panic the command line turned on, in
/// `kernel` (`/proc/sys/kernel`): a running machine logs a soft lockup and
/// goes on, as before. The NMI watchdog goes off too, so the processors
/// rest deeper (M7.16d). A kernel without a detector has no file, which is
/// fine.
fn calm_lockups(kernel: &Path) {
    for name in ["softlockup_panic", "hardlockup_panic", "nmi_watchdog"] {
        let path = kernel.join(name);
        // A kernel without the detector shows its file read-only (a
        // virtual machine's nmi_watchdog, with no performance counter),
        // or not at all: nothing there to calm.
        let writable = fs::metadata(&path).is_ok_and(|m| m.permissions().mode() & 0o200 != 0);
        if writable && let Err(err) = fs::write(&path, "0\n") {
            eprintln!(
                "warning: edel guard: could not write {}: {err}",
                path.display()
            );
        }
    }
}

/// Whether a start that is not healthy in time goes on without the
/// desktop: everything but the desktop is there (`base_healthy`, with
/// `all_healthy` false), and no other slot is OK to go back to, so a
/// restart could only start this same version again.
fn goes_on_without_desktop(base_healthy: bool, all_healthy: bool, way_back: bool) -> bool {
    base_healthy && !all_healthy && !way_back
}

/// What the guard does when the slot is not healthy in time.
#[derive(Debug, PartialEq)]
enum Timeout {
    /// Stops petting: the watchdog, hardware or softdog, resets the
    /// machine, even when the kernel itself froze (hardware only).
    LetTheWatchdog,
    /// No watchdog at all: the guard restarts the machine itself.
    RestartItself,
    /// No slot has a try left, so a restart would start this one again:
    /// the machine keeps running (M6.17).
    StandDown,
}

fn on_timeout(has_watchdog: bool, may_retry: bool) -> Timeout {
    if !may_retry {
        Timeout::StandDown
    } else if has_watchdog {
        Timeout::LetTheWatchdog
    } else {
        Timeout::RestartItself
    }
}

/// What the guard and `edel status` say when the guard stood down: the
/// seconds it waited and the health names not reached.
pub fn stood_down_text(seconds: u64, missing: &str) -> String {
    edel::i18n::trf(
        "Edel OS did not finish starting in {seconds} s ({missing} did not start), and no version has a start left, so the computer keeps running as it is; run edel report and send the file it writes",
        &[("seconds", &seconds.to_string()), ("missing", missing)],
    )
}

/// The guard's note, `SECONDS\tNAMES`, as `edel status` says it.
pub fn stood_down_note(note: &str) -> Option<String> {
    let (seconds, missing) = note.trim_end().split_once('\t')?;
    Some(stood_down_text(seconds.parse().ok()?, missing))
}

/// Whether a restart could start a slot afresh: one that is OK and has a
/// try left, GRUB having counted this boot's already. Once none has, GRUB
/// starts a slot without counting, so restarting would only loop.
fn may_retry(env: &Env) -> bool {
    [Slot::A, Slot::B]
        .into_iter()
        .any(|slot| env.ok(slot) && env.tries(slot) < TRIES)
}

/// Whether developer mode's layer is mounted in this boot, from what
/// `places::DEVELOPER_NOW` holds (M7.1).
fn layer_is_on(now: &str) -> bool {
    now.trim() == "on"
}

/// Writes what is cached to the disks, then restarts at once, as a
/// watchdog reset would: through the kernel, not init, which could wait
/// on the service that hung (`reboot -f`).
fn restart_now() -> ! {
    // SAFETY: sync and reboot take no pointers; reboot with RB_AUTOBOOT
    // returns only when it fails, as without the right to restart.
    let err = unsafe {
        libc::sync();
        libc::reboot(libc::RB_AUTOBOOT);
        std::io::Error::last_os_error()
    };
    eprintln!("edel guard: could not restart the machine: {err}");
    edel::exit::now(edel::exit::FAILED);
}

/// How long the `edel-boot-ok` service waits for the slot's confirmation.
const BOOT_OK_WAITS: Duration = Duration::from_secs(30);

/// How long a slot has for its network (M8.96), of the seconds it has for
/// its health: five minutes of the usual two, as a router that restarts
/// with the machine takes a few.
fn network_wait(timeout: u64) -> Duration {
    Duration::from_secs(timeout.saturating_mul(5) / 2)
}

/// Whether the healthy slot is to be left for want of a network (M8.96):
/// an update over the network asks for one, and none came in `wait`. An
/// error anywhere says no, and the slot is confirmed.
fn leaves_without_network(
    watchdog: &mut Option<File>,
    on_hardware: &mut bool,
    wait: Duration,
) -> bool {
    let answer = |answer: Result<bool>| {
        answer.unwrap_or_else(|err| {
            eprintln!("warning: edel guard: could not judge this machine's network, so this slot is confirmed without it: {err:#}");
            false
        })
    };
    if !answer(when_free(watchdog, update::waits_for_network)) {
        return false;
    }
    println!(
        "edel guard: this version came with an update and this machine has no network yet; waiting up to {} s for one",
        wait.as_secs()
    );
    !network_comes(watchdog, on_hardware, wait)
        && answer(when_free(watchdog, update::leaves_without_network))
}

/// Waits up to `wait` for the machine's network, petting the watchdog, and
/// says whether it came. The wait ends early when the note that asked for
/// it is gone: a person confirmed the slot or rolled back.
fn network_comes(watchdog: &mut Option<File>, on_hardware: &mut bool, wait: Duration) -> bool {
    let start = Instant::now();
    loop {
        if edel::network::has_route() {
            return true;
        }
        if start.elapsed() >= wait || Note::read().is_none() {
            return false;
        }
        take_hardware(watchdog, on_hardware);
        if let Some(dog) = watchdog.as_mut() {
            let _ = dog.write_all(b".");
        }
        sleep(Duration::from_secs(1));
    }
}

/// Confirms the running slot; the ISO has one system and no GRUB
/// environment block (M8.95).
fn confirm() -> Result<Vec<String>> {
    if edel::install::from_iso() {
        return Ok(vec![
            "edel guard: this system runs from an ISO, which has one system, so there is nothing to confirm".to_string(),
        ]);
    }
    update::confirm_running()
}

/// Does `job`, which takes the updater's lock, waiting while another
/// updater holds it (an install started before the health files appeared)
/// and petting the watchdog meanwhile: the machine is healthy, so it is
/// never reset here. It waits as long as the lock's holder runs, however
/// long a slow download or a game holds it, and no longer once the holder
/// is gone.
fn when_free<T>(watchdog: &mut Option<File>, job: impl Fn() -> Result<T>) -> Result<T> {
    let lock = Path::new(places::UPDATE_LOCK);
    // A holder that ends between the refusal and the look at the lock
    // leaves it free: one more try then, before an error stands.
    let mut tried_free = false;
    loop {
        // The job mounts and syncs, which a slow disk may take seconds for.
        if let Some(dog) = watchdog.as_mut() {
            let _ = dog.write_all(b".");
        }
        match job() {
            Ok(done) => return Ok(done),
            Err(_) if update::is_held(lock) => {
                tried_free = false;
                sleep(Duration::from_secs(1));
            }
            Err(_) if !tried_free => tried_free = true,
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_that_never_starts_falls_back_to_the_console_only_with_no_way_back() {
        // A first start: the desktop did not come and slot B was never
        // written, so a restart would only start slot A again.
        assert!(goes_on_without_desktop(true, false, false));
        // After an update, the slot before is OK: restart and go back.
        assert!(!goes_on_without_desktop(true, false, true));
        // More than the desktop is missing: the slot itself is broken.
        assert!(!goes_on_without_desktop(false, false, false));
        // Nothing is missing.
        assert!(!goes_on_without_desktop(true, true, false));
    }

    #[test]
    fn a_network_has_five_minutes_of_the_usual_two() {
        assert_eq!(network_wait(120), Duration::from_secs(300));
        assert_eq!(network_wait(30), Duration::from_secs(75));
        assert_eq!(network_wait(u64::MAX).as_secs(), u64::MAX / 2);
    }

    #[test]
    fn a_late_start_names_the_programs_that_crashed() {
        let records = [
            "6,1,100,-;Linux version 7.3.8".to_string(),
            "6,2,2000,-;udevd[1839]: segfault at 0 ip 0000 sp 0000 error 4 in udevd\n".to_string(),
            "3,3,3000,-;Out of memory: Killed process 77 (big)".to_string(),
            "no semicolon here".to_string(),
        ];
        assert_eq!(
            kernel_troubles(&records),
            [
                "udevd[1839]: segfault at 0 ip 0000 sp 0000 error 4 in udevd",
                "Out of memory: Killed process 77 (big)",
            ]
        );
    }

    #[test]
    fn a_late_start_names_what_still_runs() {
        let proc_dir = std::env::temp_dir().join(format!("edel-guard-proc-{}", std::process::id()));
        let _ = fs::remove_dir_all(&proc_dir);
        let process = |pid: &str, cmdline: &[u8], stat: &str, wchan: &str| {
            let dir = proc_dir.join(pid);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("cmdline"), cmdline).unwrap();
            fs::write(dir.join("stat"), stat).unwrap();
            fs::write(dir.join("wchan"), wchan).unwrap();
        };
        process(
            "12",
            b"/sbin/udevd\0--daemon\0",
            "12 (udevd) S 1 0",
            "do_epoll_wait",
        );
        process("7", b"", "7 (kworker/0:1) I 2 0", "0");
        process(
            "140",
            b"/sbin/modprobe\0-b\0pci:v1\0",
            "140 (mod probe) D 12 0",
            "msleep",
        );
        process("3", b"/sbin/init\0", "3 (init) S 0 0", "0");
        fs::create_dir_all(proc_dir.join("self")).unwrap();
        assert_eq!(
            still_running(&proc_dir),
            [
                "3 S -: /sbin/init",
                "12 S do_epoll_wait: /sbin/udevd --daemon",
                "140 D msleep: /sbin/modprobe -b pci:v1",
            ]
        );
        fs::remove_dir_all(&proc_dir).unwrap();
    }

    #[test]
    fn the_guard_waits_for_the_mounted_add_ons_health() {
        let run = std::env::temp_dir().join(format!("edel-guard-addons-{}", std::process::id()));
        let features = run
            .join("desktop")
            .join(edel::features::DIR.trim_start_matches('/'));
        fs::create_dir_all(&features).unwrap();
        fs::create_dir_all(run.join("printing")).unwrap();
        fs::write(
            features.join("compositor.toml"),
            "format = 1\nsummary = \"c\"\nscreen = true\nhealth = [\"compositor\"]\n",
        )
        .unwrap();
        fs::write(
            features.join("sound.toml"),
            "format = 1\nsummary = \"s\"\nhealth = [\"sound\"]\n",
        )
        .unwrap();
        let plan = health_plan("EDEL_HEALTH=\"default-runlevel\"\n").with_addons(&run);
        assert_eq!(plan.screen_files, [health_file("compositor").unwrap()]);
        assert_eq!(
            plan.files,
            [
                health_file("default-runlevel").unwrap(),
                health_file("sound").unwrap()
            ]
        );
        // Nothing mounted, nothing more.
        let none = health_plan("EDEL_HEALTH=\"default-runlevel\"\n").with_addons(&run.join("none"));
        assert_eq!(none.files.len(), 1);
        fs::remove_dir_all(&run).unwrap();
    }

    const OS_RELEASE: &str = "NAME=\"Edel OS\"\nEDEL_HEALTH=\"default-runlevel network Bad_Name\"\nEDEL_HEALTH_TIMEOUT=30\n";

    #[test]
    fn restarts_once_more_only_while_the_layer_is_on() {
        assert!(layer_is_on("on\n"));
        assert!(!layer_is_on("held\n"));
        assert!(!layer_is_on(""));
    }

    #[test]
    fn reads_health_names_and_timeout_and_skips_what_is_no_name() {
        let HealthPlan {
            files,
            timeout,
            unknown,
            ..
        } = health_plan(OS_RELEASE);
        assert_eq!(
            files,
            [
                PathBuf::from(places::DEFAULT_REACHED),
                Path::new(places::HEALTH_DIR).join("network"),
            ]
        );
        assert_eq!(timeout, 30);
        assert_eq!(unknown, ["Bad_Name"]);
        assert_eq!(
            health_file("compositor"),
            Some(PathBuf::from(places::READY_FILE))
        );
        assert!(is_built_in("compositor") && !is_built_in("network"));
        let plan = health_plan("NAME=x\n");
        assert!(plan.files.is_empty() && plan.screen_files.is_empty());
        assert_eq!(plan.timeout, DEFAULT_TIMEOUT);
    }

    #[test]
    fn a_machine_without_a_screen_does_not_wait_for_the_desktop() {
        let dir = std::env::temp_dir().join(format!("edel-guard-screen-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let reached = dir.join("default-reached");
        let ready = dir.join("ready");
        let plan = HealthPlan {
            files: vec![reached.clone()],
            screen_files: vec![ready.clone()],
            timeout: 30,
            unknown: Vec::new(),
        };
        // Before the default runlevel the screen is not asked about.
        assert_eq!(
            plan.wanted(|| panic!("asked too early")),
            [reached.clone(), ready.clone()]
        );
        fs::write(&reached, "").unwrap();
        assert_eq!(plan.wanted(|| true), [reached.clone(), ready.clone()]);
        assert_eq!(plan.wanted(|| false), vec![reached.clone()]);
        let split = health_plan(
            "EDEL_HEALTH=\"default-runlevel compositor\"\nEDEL_HEALTH_SCREEN=\"compositor\"\n",
        );
        assert_eq!(split.files, [PathBuf::from(places::DEFAULT_REACHED)]);
        assert_eq!(split.screen_files, [PathBuf::from(places::READY_FILE)]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_any_watchdog_the_guard_restarts_the_machine_itself() {
        // A hardware watchdog, or softdog only: the watchdog does it.
        assert_eq!(on_timeout(true, true), Timeout::LetTheWatchdog);
        // None, as on linux-virt with no watchdog device.
        assert_eq!(on_timeout(false, true), Timeout::RestartItself);
        // No slot has a try left: nothing restarts, watchdog or not.
        assert_eq!(on_timeout(true, false), Timeout::StandDown);
        assert_eq!(on_timeout(false, false), Timeout::StandDown);
    }

    #[test]
    fn the_note_is_said_again_from_its_facts() {
        assert_eq!(
            stood_down_note("120\tcompositor\n"),
            Some(stood_down_text(120, "compositor"))
        );
        assert!(stood_down_text(120, "compositor").contains("in 120 s (compositor did not start)"));
        assert_eq!(stood_down_note("garbled"), None);
    }

    #[test]
    fn restarts_only_while_some_slot_has_a_try_left() {
        let env = |text: &str| Env::parse(text).unwrap();
        // A stick's third failed boot: slot A used its tries, B is empty.
        assert!(!may_retry(&env(
            "ORDER=A B\nA_OK=1\nA_TRY=3\nB_OK=0\nB_TRY=0\n"
        )));
        // Its first: A may try again.
        assert!(may_retry(&env(
            "ORDER=A B\nA_OK=1\nA_TRY=1\nB_OK=0\nB_TRY=0\n"
        )));
        // An update in B failing: A, the slot to fall back to, has tries.
        assert!(may_retry(&env(
            "ORDER=B A\nA_OK=1\nA_TRY=0\nB_OK=1\nB_TRY=3\n"
        )));
        // Both used their tries, the boot GRUB started anyway.
        assert!(!may_retry(&env(
            "ORDER=B A\nA_OK=1\nA_TRY=3\nB_OK=1\nB_TRY=3\n"
        )));
    }

    #[test]
    fn lockups_stop_panicking_once_the_guard_is_done() {
        let dir = std::env::temp_dir().join(format!("edel-lockups-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("softlockup_panic"), "1\n").unwrap();
        fs::write(dir.join("nmi_watchdog"), "1\n").unwrap();
        // No hardlockup_panic: a kernel without that detector.
        calm_lockups(&dir);
        for name in ["softlockup_panic", "nmi_watchdog"] {
            assert_eq!(fs::read_to_string(dir.join(name)).unwrap(), "0\n");
        }
        assert!(!dir.join("hardlockup_panic").exists());
        // Read-only, as a virtual machine shows nmi_watchdog: left alone.
        fs::write(dir.join("nmi_watchdog"), "1\n").unwrap();
        fs::set_permissions(dir.join("nmi_watchdog"), fs::Permissions::from_mode(0o444)).unwrap();
        calm_lockups(&dir);
        assert_eq!(fs::read_to_string(dir.join("nmi_watchdog")).unwrap(), "1\n");
        fs::remove_dir_all(&dir).unwrap();
        assert!(crate::boot::WATCHDOG_ARGS.contains("softlockup_panic=1 nmi_watchdog=panic"));
    }

    #[test]
    fn takes_the_first_hardware_watchdog() {
        let w = |name: &str, identity: &str| (name.to_string(), identity.to_string());
        // A laptop: softdog first, its hardware watchdog loaded later.
        let laptop = [w("watchdog0", SOFTDOG), w("watchdog1", "iTCO_wdt")];
        assert_eq!(first_hardware(&laptop), Some(&laptop[1]));
        assert_eq!(first_hardware(&laptop[..1]), None);
        // A VM whose kernel has no softdog: i6300esb is the only one.
        let vm = [w("watchdog0", "i6300ESB timer")];
        assert_eq!(first_hardware(&vm), Some(&vm[0]));
        // A watchdog whose identity sysfs cannot give yet is not used.
        assert_eq!(
            first_hardware(&[w("watchdog0", SOFTDOG), w("watchdog1", "")]),
            None
        );
    }

    #[test]
    fn lists_watchdogs_from_sysfs() {
        let class = std::env::temp_dir().join(format!("edel-guard-class-{}", std::process::id()));
        let _ = fs::remove_dir_all(&class);
        for (name, identity) in [
            ("watchdog1", "iTCO_wdt\n"),
            ("watchdog0", "Software Watchdog\n"),
        ] {
            fs::create_dir_all(class.join(name)).unwrap();
            fs::write(class.join(name).join("identity"), identity).unwrap();
        }
        let found = watchdogs(&class);
        fs::remove_dir_all(&class).unwrap();
        assert_eq!(found[0], ("watchdog0".to_string(), SOFTDOG.to_string()));
        assert_eq!(first_hardware(&found).unwrap().1, "iTCO_wdt");
    }

    #[test]
    fn accepts_the_sentinel_files_only_not_softlevel() {
        let run = std::env::temp_dir().join(format!("edel-guard-health-{}", std::process::id()));
        fs::create_dir_all(run.join("openrc")).unwrap();
        fs::create_dir_all(run.join("edel/health")).unwrap();
        // The plan's files, under this test's directory in place of /run.
        let files = health_plan(OS_RELEASE).files;
        let files: Vec<PathBuf> = files
            .iter()
            .map(|f| run.join(f.strip_prefix("/run").unwrap()))
            .collect();
        // OpenRC says the default runlevel started; that is not health.
        fs::write(run.join("openrc/softlevel"), "default").unwrap();
        assert!(!healthy(&files));
        fs::write(run.join("edel/default-reached"), "").unwrap();
        assert!(!healthy(&files), "network is not reached yet");
        assert_eq!(
            not_reached(&[
                PathBuf::from(places::DEFAULT_REACHED),
                run.join("edel/health/network"),
                run.join("edel/health/job"),
            ]),
            "default-runlevel, network, job"
        );
        fs::write(run.join("edel/health/network"), "").unwrap();
        assert!(healthy(&files));
        fs::remove_dir_all(&run).unwrap();
    }
}

//! Who may change the machine, and the password that proves it (roadmap
//! M6.5; ADR-007's levels). doas runs `edel` as root for the admin group with
//! no doas password (`features/machine/etc/doas.d/edel.conf`), so `edel`
//! itself asks for what can break the machine or open it. Root started by
//! doas, which names the person who asked in `DOAS_USER`, must be in the
//! group `admin`; for an install, an update, a rollback or a change of root's
//! ssh keys, that person's own password is asked too. Root with no
//! `DOAS_USER` (a root login, the boot services, CI) is asked nothing. Not
//! root, nothing is asked here: a command that needs root fails later with
//! the message to run it with doas. The stick's account `live` may make the
//! computer's first person with no password while nobody has an account
//! (M6.12, `live_may_set_up`), as the Welcome does.
//!
//! The password comes from standard input with `--password-stdin` (Settings
//! writes it there), else from the terminal with echo off. It is checked by
//! the lock screen's own helper (`edel::password`), so a wrong one changes
//! nothing. No polkit: the admin's password is asked here, by `edel`.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use edel::addon_state;
use edel::i18n::{tr, trf};
use edel::install;
use edel::password::{self, Checked, MAX_BYTES, Password};
use edel::places;
use edel::settings;
use edel::stick_rights;
use edel::users::{self, ADMIN_GROUP};

use crate::machine;
use crate::{
    AppCommands, BackupCommands, BackupDiskCommands, BootCommands, Commands, DesktopCommands,
    ImageCommands, PresetCommands, ReleaseCommands, SettingsCommands, ThemeCommands,
};

/// The terminal a person types a password on, when there is one.
const TERMINAL: &str = "/dev/tty";

/// What a command needs of the person who runs it through doas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Only reads, or changes nothing: anyone doas lets run `edel`.
    Anyone,
    /// Changes the machine: an administrator.
    Admin,
    /// Changes what can break the machine or open it: an administrator, who
    /// also types their own password.
    Password,
}

/// What `edel` does before a command runs as root through doas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    /// Run the command.
    Allow,
    /// Ask the password of the person who ran doas, then run the command.
    AskPassword,
    /// Refuse, with the message to show.
    Refuse(String),
}

/// What `command` needs (the table in the roadmap's M6.5 step). Where a
/// command both reads and writes, the write decides; unsure, it asks more.
pub fn need(command: &Commands) -> Need {
    match command {
        Commands::Update { check: true, .. } => Need::Anyone,
        // A plan changes nothing and says no more than edel status (M8.91).
        Commands::Update { plan: true, .. }
        | Commands::Rollback { plan: true }
        | Commands::FactoryReset { plan: true, .. } => Need::Anyone,
        Commands::Update { .. } | Commands::Rollback { .. } | Commands::FactoryReset { .. } => {
            Need::Password
        }
        // Restore copies as the person who runs it, and a list is read; now
        // takes a point of everyone's files as root, and forget takes a
        // file out of every point for good (M8.82).
        Commands::Backup {
            command: BackupCommands::List | BackupCommands::Restore { .. },
        } => Need::Anyone,
        Commands::Backup {
            command: BackupCommands::Now,
        } => Need::Admin,
        Commands::Backup {
            command: BackupCommands::Forget { .. },
        } => Need::Password,
        // Choosing a disk erases it and keeps its key here: as broken or
        // opened as an install (M8.84, review fix 9).
        Commands::Backup {
            command:
                BackupCommands::Disk {
                    command: BackupDiskCommands::Make { .. },
                },
        }
        | Commands::Backup {
            command: BackupCommands::RestoreMachine { .. },
        } => Need::Password,
        Commands::Backup {
            command:
                BackupCommands::Disk {
                    command: BackupDiskCommands::Forget,
                },
        }
        | Commands::Backup {
            command: BackupCommands::Send { .. } | BackupCommands::Check { .. },
        } => Need::Admin,
        Commands::Backup {
            command:
                BackupCommands::Disk {
                    command: BackupDiskCommands::List,
                },
        } => Need::Anyone,
        Commands::Install { plan: true, .. } | Commands::Install { list: true, .. } => Need::Anyone,
        // It mounts other disks, read-only, to read one file.
        Commands::Install {
            find_settings: true,
            ..
        } => Need::Admin,
        Commands::Install { .. } => Need::Password,
        Commands::Status { .. } => Need::Anyone,
        Commands::Platform { .. } => Need::Anyone,
        Commands::Restart | Commands::Shutdown | Commands::Suspend => Need::Admin,
        // A profile is how hard the machine works, not what can break or
        // open it, and the login feature's rule lets the people at the
        // machine (group seat) set it with no password, so no administrator
        // is asked for it (M7.8).
        Commands::Power { .. } => Need::Anyone,
        // zzz runs it after a resume as whoever suspended, through doas,
        // and it only sets again the limit the machine's settings already
        // chose (M7.16e).
        Commands::Boot {
            command: BootCommands::BatteryCare,
        } => Need::Anyone,
        // The people at the machine answer shell-ui's question with it, and
        // it only lets a download the machine makes anyway start sooner.
        Commands::Boot {
            command: BootCommands::DefaultApps { now: true },
        } => Need::Anyone,
        Commands::Boot { .. } => Need::Admin,
        Commands::Report { esp, .. } => {
            if *esp {
                Need::Admin
            } else {
                Need::Anyone
            }
        }
        // The publisher's tools read and write files the caller names, so
        // as root they could show or change any file (the security audit
        // of 2026-12-19); they never need root, and through doas they take
        // the administrator's password.
        Commands::Release { command } => match command {
            ReleaseCommands::Verify { .. } => Need::Anyone,
            _ => Need::Password,
        },
        Commands::Settings { command } => match command {
            None
            | Some(
                SettingsCommands::Get { .. }
                | SettingsCommands::Diff { .. }
                | SettingsCommands::Export
                | SettingsCommands::Check { .. },
            ) => Need::Anyone,
            Some(
                SettingsCommands::Set { .. }
                | SettingsCommands::Reset { .. }
                | SettingsCommands::Apply { .. }
                | SettingsCommands::Import { .. }
                | SettingsCommands::FirstBoot { .. },
            ) => Need::Admin,
        },
        Commands::Image { command } => match command {
            ImageCommands::Check { .. } | ImageCommands::Deps { .. } => Need::Anyone,
            // It writes a whole system as root from files and settings it
            // is handed, so it can open the machine (review of 2026-10-25).
            ImageCommands::Build(_) => Need::Password,
        },
        Commands::Theme { command } => match command {
            ThemeCommands::List { .. } => Need::Anyone,
            _ => Need::Admin,
        },
        Commands::Preset { command } => match command {
            PresetCommands::List { .. } => Need::Anyone,
            _ => Need::Admin,
        },
        // It only reads the signed list and this machine's add-ons.
        Commands::Addon { .. } => Need::Anyone,
        // Bringing the desktop back is an administrator's change.
        Commands::Desktop {
            command: DesktopCommands::On,
        } => Need::Admin,
        // It takes every window away, so whoever sits at an open session
        // types their password.
        Commands::Desktop {
            command: DesktopCommands::Off,
        } => Need::Password,
        // A web app is the person's own files, in their own home.
        Commands::WebApp { .. } => Need::Anyone,
        // Run as a person, it changes their own apps and asks nothing; run
        // as root, it changes the default apps everyone runs, as edel
        // update does (M7.20).
        Commands::App {
            command: AppCommands::UndoUpdate { plan: true, .. },
        } => Need::Anyone,
        // They look, or plan, and change nothing (M10.19).
        Commands::App {
            command:
                AppCommands::Find { .. }
                | AppCommands::List { .. }
                | AppCommands::Install { plan: true, .. }
                | AppCommands::Remove { plan: true, .. }
                | AppCommands::Update { plan: true, .. },
        } => Need::Anyone,
        // The person's own apps, and the settings through `edel settings
        // set` and `apply`, which ask the same.
        Commands::App {
            command: AppCommands::Install { .. } | AppCommands::Remove { .. },
        } => Need::Admin,
        // Showing and dropping an agent's proposal are the person's own; making
        // it changes the machine, so `--apply` asks the password as every
        // other `edel app` change does.
        Commands::App {
            command: AppCommands::Proposal { apply: None, .. },
        } => Need::Anyone,
        Commands::App { .. } => Need::Password,
    }
}

/// The decision for a run as user `euid`, with `doas_user` as `DOAS_USER`
/// (the person who ran doas, if any), `is_admin` whether that person is in
/// the admin group, and what the command `need`s. Pure, so the table is
/// tested without root.
pub fn decide(euid: u32, doas_user: Option<&str>, is_admin: bool, need: Need) -> Decision {
    let user = match (euid, doas_user) {
        (0, Some(user)) => user,
        _ => return Decision::Allow,
    };
    match (need, is_admin) {
        (Need::Anyone, _) => Decision::Allow,
        (_, false) if user == places::LIVE_USER => Decision::Refuse(
            tr("this is the account for trying Edel OS, and it cannot change this; an administrator can once Edel OS is installed")
                .to_string(),
        ),
        (_, false) => Decision::Refuse(trf(
            "{user} is not in the group {group}, so edel will not change the system for them; ask an administrator to make them one",
            &[("user", user), ("group", ADMIN_GROUP)],
        )),
        (Need::Admin, true) => Decision::Allow,
        (Need::Password, true) => Decision::AskPassword,
    }
}

/// Whether `--password-stdin` was given: the password is read from standard
/// input, not the terminal.
static FROM_STDIN: AtomicBool = AtomicBool::new(false);

/// Whether the person who ran doas may install with no administrator and
/// no password (M6.6a): the stick's own account (`places::LIVE_USER`, which
/// has no password to type and is in no group) on a system that runs from
/// a stick. Whoever sits at a stick's desktop can start any system from it
/// anyway, so a password would prove nothing; the erase itself is asked
/// about by `question_screen` (M8.114). On an installed disk the rule is off.
pub fn live_may_install(doas_user: Option<&str>, from_a_stick: bool, installing: bool) -> bool {
    installing && from_a_stick && doas_user == Some(places::LIVE_USER)
}

/// Whether the person who ran doas may make the computer's first person
/// with no administrator and no password (M6.12), or bring everyone back
/// from a backup disk (M8.84): the account `live`
/// (`places::LIVE_USER`), which logs in by itself on a computer nobody has
/// an account on, while that is still so, for `edel settings first-boot
/// --user`, which Settings' Welcome runs. Whoever sits at such a computer
/// could start any system on it, so asking proves nothing; once a person
/// has an account the rule is off. A stick is never set up so: its Welcome
/// offers the installer, and a program run while trying it must not make
/// itself an administrator there.
pub fn live_may_set_up(
    doas_user: Option<&str>,
    from_a_stick: bool,
    has_person: bool,
    first_person: bool,
) -> bool {
    first_person && !from_a_stick && !has_person && doas_user == Some(places::LIVE_USER)
}

/// Whether the person who ran doas is the stick's own account (`live`),
/// which doas lets run `edel` with no password (`edel-live.conf`).
pub fn asked_by_live() -> bool {
    std::env::var(places::AS_ROOT_USER).ok().as_deref() == Some(places::LIVE_USER)
}

/// Whether the stick's own account may run `command` as root (M8.108, part
/// D): only on a system that runs from a stick, while nobody has an account
/// (`has_person` false), and only `settings set` and `reset` whose every
/// key `stick_rights` allows, `settings apply` without `--boot`, and
/// `restart`. Everything else stays with an administrator.
pub fn live_may_change(
    doas_user: Option<&str>,
    from_a_stick: bool,
    has_person: bool,
    command: &Commands,
) -> bool {
    if doas_user != Some(places::LIVE_USER) || !from_a_stick || has_person {
        return false;
    }
    match command {
        Commands::Restart => true,
        Commands::Settings {
            command: Some(SettingsCommands::Apply { boot: false }),
        } => true,
        Commands::Settings {
            command: Some(SettingsCommands::Set { .. } | SettingsCommands::Reset { .. }),
        } => live_settings_may_change(
            command,
            install::from_iso(),
            &offered_addons(),
            &default_addons(),
        ),
        _ => false,
    }
}

/// The add-ons the image offers, by name, and the ones it carries by default.
fn offered_addons() -> Vec<String> {
    addon_state::offered()
        .into_iter()
        .map(|(name, _)| name)
        .collect()
}

/// The add-ons the image carries by default, as the running slot names them.
fn default_addons() -> Vec<String> {
    addon_state::running_default()
}

/// Whether every key of a `settings set` or `reset` in `command` is one the
/// stick's account may change, as `stick_rights` decides it. A command with
/// any other key is refused whole. Pure, so the rule is tested without a
/// stick.
fn live_settings_may_change(
    command: &Commands,
    iso: bool,
    offered: &[String],
    default: &[String],
) -> bool {
    match command {
        Commands::Settings {
            command: Some(SettingsCommands::Set { assignments }),
        } => assignments
            .iter()
            .all(|assignment| stick_rights::may_set(assignment, iso, offered, default)),
        Commands::Settings {
            command: Some(SettingsCommands::Reset { keys, .. }),
        } => keys.iter().all(|key| stick_rights::may_reset(key)),
        _ => false,
    }
}

/// Runs before `command`, once, after the command line is read: the
/// unsigned-install rule, the stick's install rule, the first person's rule
/// (M6.12), then the rules of [`decide`].
pub fn gate(command: &Commands, password_stdin: bool) -> Result<()> {
    FROM_STDIN.store(password_stdin, Ordering::Relaxed);
    // A terminal tool runs over the system's /usr, and nothing it starts may change the system (M8.108).
    if Path::new(places::IN_A_TOOL).exists() && need(command) != Need::Anyone {
        bail!(
            "{}",
            tr(
                "nothing can change the system from inside a terminal tool; open a new terminal window and run it there"
            )
        );
    }
    if let Commands::Update { unsigned: true, .. } = command {
        developer_mode_needed()?;
    }
    let doas = std::env::var(places::AS_ROOT_USER).ok();
    let installing = matches!(command, Commands::Install { .. });
    if users::current() == Some(0)
        && live_may_install(
            doas.as_deref(),
            installing && edel::install::from_a_stick(),
            installing,
        )
    {
        return Ok(());
    }
    // An unreadable list of accounts counts as somebody having one.
    let has_person =
        fs::read_to_string("/etc/passwd").map_or(true, |passwd| stick_rights::has_person(&passwd));
    if users::current() == Some(0)
        && live_may_change(
            doas.as_deref(),
            install::from_a_stick(),
            has_person,
            command,
        )
    {
        return Ok(());
    }
    let first_person = match command {
        Commands::Settings {
            command:
                Some(SettingsCommands::FirstBoot {
                    user: Some(_),
                    assignments,
                    ..
                }),
        } => assignments
            .iter()
            .all(|one| stick_rights::may_set_first(one, &offered_addons())),
        Commands::Backup {
            command: BackupCommands::RestoreMachine { .. },
        } => true,
        _ => false,
    };
    if first_person
        && users::current() == Some(0)
        && live_may_set_up(
            doas.as_deref(),
            install::from_a_stick(),
            has_person,
            first_person,
        )
    {
        return Ok(());
    }
    enforce(need(command), &format!("edel {}", command.name()), None)
}

/// Asks the password of the administrator who ran doas, before a change
/// that `what` names (such as "changing root's ssh keys"). Nothing is asked
/// when `edel` runs as root with no doas, or as anyone but root.
pub fn confirm(what: &str) -> Result<()> {
    enforce(Need::Password, "edel settings", Some(what))
}

/// Applies [`decide`] to this process: reads what it needs, and bails with
/// the refusal. `note` says what the password is for, shown before the
/// prompt with `prefix`, the command's own (the messages audit's row 47);
/// without one, a person at a terminal is told why a password is asked.
fn enforce(need: Need, prefix: &str, note: Option<&str>) -> Result<()> {
    let euid = users::current().unwrap_or(u32::MAX);
    let doas = std::env::var(places::AS_ROOT_USER)
        .ok()
        .filter(|u| !u.is_empty());
    let is_admin = match (euid, doas.as_deref()) {
        (0, Some(user)) => admin(user)?,
        _ => false,
    };
    match decide(euid, doas.as_deref(), is_admin, need) {
        Decision::Allow => Ok(()),
        Decision::Refuse(message) => {
            Err(edel::exit::Coded::new(edel::exit::REFUSED, message).into())
        }
        Decision::AskPassword => {
            let user = doas.unwrap_or_default();
            match note {
                Some(what) => println!(
                    "{prefix}: {}",
                    trf("{what} needs your password", &[("what", what)])
                ),
                // Settings gives the password on standard input and has
                // said why in its own dialog.
                None if !FROM_STDIN.load(Ordering::Relaxed) => println!(
                    "{prefix}: {}",
                    tr("this changes the system, so it asks your password")
                ),
                None => {}
            }
            ask(&user)
        }
    }
}

/// Whether `user` is in the admin group, as `/etc/group` says. Root is
/// always an administrator.
fn admin(user: &str) -> Result<bool> {
    if user == "root" {
        return Ok(true);
    }
    let group = fs::read_to_string("/etc/group")
        .with_context(|| tr("could not read /etc/group to see who may change the system"))?;
    Ok(machine::members(&group, ADMIN_GROUP)
        .is_some_and(|members| members.iter().any(|m| m == user)))
}

/// Refuses an unsigned install unless developer mode is on (ADR-007): the
/// flag file the setting `system.developer_mode` writes.
fn developer_mode_needed() -> Result<()> {
    if Path::new(places::DEVELOPER_FLAG).exists() {
        return Ok(());
    }
    bail!(
        "{}",
        tr(
            "--unsigned needs developer mode, which is off; turn it on with edel settings set system.developer_mode=true, or leave out --unsigned"
        )
    )
}

/// Reads `user`'s password (from standard input or the terminal) and checks
/// it. A wrong one, or no way to check, bails and changes nothing.
fn ask(user: &str) -> Result<()> {
    let password = if FROM_STDIN.load(Ordering::Relaxed) {
        read_stdin()?
    } else {
        read_terminal(user)?
    };
    let Some(helper) = password::checker() else {
        bail!(
            "{}",
            tr(
                "could not check the password: no password helper (unix_chkpwd, part of linux-pam) is installed; install linux-pam, then run it again"
            )
        );
    };
    match password::check(&helper, user, password) {
        Checked::Right => Ok(()),
        Checked::Wrong => Err(edel::exit::Coded::new(
            edel::exit::WRONG_PASSWORD,
            trf(
                "wrong password for {user}; nothing was changed",
                &[("user", user)],
            ),
        )
        .into()),
        Checked::NoChecker(why) => bail!(
            "{}",
            trf(
                "could not check the password: {why}; nothing was changed",
                &[("why", &why)]
            )
        ),
    }
}

/// Reads one password line from standard input, `--password-stdin`.
fn read_stdin() -> Result<Password> {
    read_password_line(io::stdin().lock()).context(tr(
        "could not read the password from standard input; give it on one line",
    ))
}

/// The password from the first line of `reader`, at most [`MAX_BYTES`] of it
/// and without the newline. The line's bytes are wiped after the copy.
pub fn read_password_line(reader: impl BufRead) -> io::Result<Password> {
    let mut line = Vec::new();
    // One more than the cap, so a longer line is cut where it must be.
    reader
        .take((MAX_BYTES + 2) as u64)
        .read_until(b'\n', &mut line)?;
    let password = password_from_line(&line);
    line.fill(0);
    Ok(password)
}

/// `line` without its newline (`\n` or `\r\n`) as a password.
pub fn password_from_line(line: &[u8]) -> Password {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    Password::from_bytes(line)
}

/// Turns the terminal's echo off while it reads `user`'s password, and turns
/// it back on when the guard is dropped, on every path, errors and panics
/// included. Interrupts are off too, so Ctrl-C arrives as a character and
/// cancels the read instead of ending the program with echo off.
struct Echo {
    tty: File,
    saved: String,
}

impl Echo {
    /// Saves the terminal's settings and turns echo and interrupts off.
    fn off(tty: &File) -> Result<Echo> {
        let saved = stty(tty, &["-g"]).with_context(|| {
            tr("could not read the terminal's settings, so the password is not asked")
        })?;
        let echo = Echo {
            tty: tty.try_clone()?,
            saved: saved.trim().to_string(),
        };
        // Keys one at a time (no line buffering), so Ctrl-C cancels at once;
        // read_terminal handles Backspace and Ctrl-U itself.
        stty(tty, &["-echo", "-isig", "-icanon", "min", "1", "time", "0"]).with_context(|| {
            tr("could not turn off the terminal's echo, so the password is not asked")
        })?;
        Ok(echo)
    }
}

impl Drop for Echo {
    fn drop(&mut self) {
        let restored = self
            .tty
            .try_clone()
            .ok()
            .and_then(|tty| stty(&tty, &[self.saved.as_str()]).ok());
        if restored.is_none() {
            // A terminal that did not take its settings back: the usual
            // ones, which a shell sets again.
            if let Ok(tty) = self.tty.try_clone() {
                let _ = stty(&tty, &["echo", "icanon", "isig"]);
            }
            eprintln!(
                "{}",
                tr("warning: could not turn the terminal's echo back on; run stty echo to fix it")
            );
        }
    }
}

/// Runs `stty` with `args` on the terminal, returning what it printed.
pub(crate) fn stty(tty: &File, args: &[&str]) -> io::Result<String> {
    let output = Command::new("stty")
        .args(args)
        .stdin(Stdio::from(tty.try_clone()?))
        .stderr(Stdio::null())
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "stty exited with {}",
            output.status
        )));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Prompts on the terminal with echo off and reads one line. Ctrl-C cancels.
fn read_terminal(user: &str) -> Result<Password> {
    read_secret(&trf("Password for {user}: ", &[("user", user)]))
}

/// Asks `what`'s passphrase (such as "the data") twice on the terminal, or
/// reads one line of standard input when there is no terminal. `empty_stdin`
/// is what is said when that line holds no passphrase: each caller says its
/// own words (M8.84).
pub fn ask_passphrase(what: &str, empty_stdin: &str) -> Result<Password> {
    if !io::stdin().is_terminal() {
        return passphrase_line(what, empty_stdin);
    }
    loop {
        let first = read_secret(&trf("Passphrase for {what}: ", &[("what", what)]))?;
        if first.letters() == 0 {
            println!("  {}", tr("a passphrase cannot be empty"));
            continue;
        }
        let again = read_secret(tr("The same passphrase again: "))?;
        if first.text() == again.text() {
            return Ok(first);
        }
        println!("  {}", tr("the two passphrases differ; type them again"));
    }
}

/// Asks `what`'s passphrase once, as [`ask_passphrase`] does: one that is
/// set already, so a mistake is found by trying it.
pub fn ask_known_passphrase(what: &str, empty_stdin: &str) -> Result<Password> {
    if !io::stdin().is_terminal() {
        return passphrase_line(what, empty_stdin);
    }
    read_secret(&trf("Passphrase for {what}: ", &[("what", what)]))
}

/// `what`'s passphrase from one line of standard input.
fn passphrase_line(what: &str, empty_stdin: &str) -> Result<Password> {
    let line = read_password_line(io::stdin().lock()).context(trf(
        "could not read {what}'s passphrase from standard input; give it on one line",
        &[("what", what)],
    ))?;
    if line.letters() == 0 {
        bail!("{}", empty_stdin);
    }
    Ok(line)
}

/// Shows `prompt` on the terminal and reads one line with echo off, as a
/// password is read; `edel install` asks the new person's password with it
/// (M6.6b). Ctrl-C cancels.
pub fn read_secret(prompt: &str) -> Result<Password> {
    let no_terminal = || {
        tr(
            "could not read the password: there is no terminal to ask on; run it in a terminal, or give the password on standard input with --password-stdin",
        )
    };
    let tty = File::open(TERMINAL).with_context(no_terminal)?;
    let shown = OpenOptions::new()
        .write(true)
        .open(TERMINAL)
        .with_context(no_terminal)?;
    read_secret_from(tty, shown, prompt)
}

/// Shows `prompt` on `shown` and reads one line from the terminal `tty`
/// with echo off; `edel boot mount-data` asks the data's passphrase on
/// each console with it (M8.2). Ctrl-C cancels.
pub fn read_secret_from(mut tty: File, mut shown: File, prompt: &str) -> Result<Password> {
    let _echo = Echo::off(&tty)?;
    write!(shown, "{prompt}")?;
    shown.flush()?;
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    let mut cancelled = false;
    loop {
        match tty.read(&mut byte)? {
            0 => break,
            _ if byte[0] == b'\n' || byte[0] == b'\r' => break,
            // Ctrl-C with interrupts off.
            _ if byte[0] == 3 => {
                cancelled = true;
                break;
            }
            // Backspace (DEL or Ctrl-H) takes the last byte back, a whole
            // UTF-8 letter's continuation bytes with it; Ctrl-U empties it.
            _ if byte[0] == 0x7f || byte[0] == 0x08 => {
                while line.pop().is_some_and(|b| b & 0xc0 == 0x80) {}
            }
            _ if byte[0] == 0x15 => {
                line.fill(0);
                line.clear();
            }
            _ => {
                if line.len() <= MAX_BYTES + 1 {
                    line.push(byte[0]);
                }
            }
        }
    }
    writeln!(shown)?;
    if cancelled {
        line.fill(0);
        bail!("{}", tr("the password was not given; nothing was changed"));
    }
    let password = password_from_line(&line);
    line.fill(0);
    Ok(password)
}

/// Whether the change to root's ssh keys that `before` and `after` settings
/// files describe is one (the rule of `edel settings set|reset|import`).
pub fn root_keys_change(before: &str, after: &str) -> bool {
    let keys = |text: &str| {
        settings::read(text)
            .ok()
            .and_then(|read| read.file.users.get("root").and_then(|u| u.ssh_keys.clone()))
    };
    keys(before) != keys(after)
}

/// Refuses a person's change that adds an `[install]` table to the settings
/// file of a running stick, or another one (M8.114): the table is for
/// whoever makes the stick or its seed volume. An installed system ignores
/// it, so there it may stand in an imported file.
pub fn no_new_install_table(before: &str, after: &str) -> Result<()> {
    let through_doas = std::env::var(places::AS_ROOT_USER).is_ok_and(|user| !user.is_empty());
    if !through_doas || !edel::install::from_a_stick() || !new_install_table(before, after) {
        return Ok(());
    }
    Err(edel::exit::Coded::new(
        edel::exit::REFUSED,
        tr("the [install] table is set by whoever makes the stick, in the settings file of its seed volume, not on a running stick; take it out of this change; nothing was changed").to_string(),
    )
    .into())
}

fn new_install_table(before: &str, after: &str) -> bool {
    let table = |text: &str| {
        text.parse::<toml::Table>()
            .ok()
            .and_then(|file| file.get("install").cloned())
    };
    let new = table(after);
    new.is_some() && new != table(before)
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;
    use crate::Cli;

    fn need_of(args: &[&str]) -> Need {
        let cli = Cli::try_parse_from(args).unwrap();
        need(&cli.command)
    }

    /// Taking the table out, or leaving it, is a person's to do.
    #[test]
    fn a_person_adds_no_install_table() {
        let none = "format = 1\n";
        let auto = "format = 1\n[install]\ndisk = \"auto\"\n";
        let other = "format = 1\ninstall = { disk = \"sda\", erase = \"yes\" }\n";
        assert!(new_install_table(none, auto));
        assert!(new_install_table("", other));
        assert!(new_install_table(auto, other));
        assert!(!new_install_table(auto, auto));
        assert!(!new_install_table(auto, none));
        assert!(!new_install_table(none, none));
    }

    /// Each command's need, by its shape (the table of M6.5's step).
    #[test]
    fn each_command_needs_what_the_table_says() {
        let cases: &[(&[&str], Need)] = &[
            (&["edel", "update", "--check", "r.toml"], Need::Anyone),
            (&["edel", "backup", "disk", "list"], Need::Anyone),
            (
                &["edel", "backup", "disk", "make", "/dev/sdb"],
                Need::Password,
            ),
            (&["edel", "backup", "disk", "forget"], Need::Admin),
            (&["edel", "backup", "send"], Need::Admin),
            (&["edel", "backup", "send", "--if-due"], Need::Admin),
            (&["edel", "update", "r.toml"], Need::Password),
            (&["edel", "update"], Need::Password),
            (&["edel", "rollback"], Need::Password),
            (&["edel", "factory-reset"], Need::Password),
            (&["edel", "factory-reset", "--yes"], Need::Password),
            (&["edel", "update", "--plan"], Need::Anyone),
            (&["edel", "rollback", "--plan"], Need::Anyone),
            (&["edel", "factory-reset", "--plan"], Need::Anyone),
            (
                &[
                    "edel",
                    "install",
                    "/dev/sda",
                    "--settings",
                    "s.toml",
                    "--plan",
                ],
                Need::Anyone,
            ),
            (
                &[
                    "edel",
                    "install",
                    "/dev/sda",
                    "--settings",
                    "s.toml",
                    "--yes",
                ],
                Need::Password,
            ),
            (&["edel", "install", "--find-settings"], Need::Admin),
            (&["edel", "app", "find", "photo", "editor"], Need::Anyone),
            (&["edel", "app", "list"], Need::Anyone),
            (&["edel", "app", "install", "mpv", "--plan"], Need::Anyone),
            (&["edel", "app", "install", "mpv"], Need::Admin),
            (&["edel", "app", "remove", "mpv", "--plan"], Need::Anyone),
            (&["edel", "app", "remove", "mpv", "--data"], Need::Admin),
            (&["edel", "app", "update", "--plan"], Need::Anyone),
            (&["edel", "app", "update"], Need::Password),
            (&["edel", "app", "update", "mpv"], Need::Password),
            (&["edel", "app", "proposal", "x.y.Z"], Need::Anyone),
            (
                &["edel", "app", "proposal", "x.y.Z", "--drop"],
                Need::Anyone,
            ),
            (
                &["edel", "app", "proposal", "x.y.Z", "--apply", "ab"],
                Need::Password,
            ),
            (&["edel", "status"], Need::Anyone),
            (&["edel", "platform", "status"], Need::Anyone),
            (&["edel", "restart"], Need::Admin),
            (&["edel", "desktop", "on"], Need::Admin),
            (&["edel", "desktop", "off"], Need::Password),
            (&["edel", "shutdown"], Need::Admin),
            (&["edel", "suspend"], Need::Admin),
            (&["edel", "boot", "guard"], Need::Admin),
            (&["edel", "report"], Need::Anyone),
            (&["edel", "report", "--esp"], Need::Admin),
            (&["edel", "report", "--battery", "5"], Need::Anyone),
            (
                &["edel", "release", "verify", "--keys", "k", "f"],
                Need::Anyone,
            ),
            (
                &["edel", "release", "sign", "--key", "k", "f"],
                Need::Password,
            ),
            (&["edel", "release", "keygen", "d", "n"], Need::Password),
            (&["edel", "settings"], Need::Anyone),
            (&["edel", "settings", "get"], Need::Anyone),
            (&["edel", "settings", "diff"], Need::Anyone),
            (&["edel", "settings", "export"], Need::Anyone),
            (&["edel", "settings", "check", "f"], Need::Anyone),
            (
                &["edel", "settings", "set", "network.hostname=x"],
                Need::Admin,
            ),
            (
                &["edel", "settings", "reset", "network.hostname"],
                Need::Admin,
            ),
            (&["edel", "settings", "apply"], Need::Admin),
            (&["edel", "settings", "import", "f"], Need::Admin),
            (
                &["edel", "settings", "first-boot", "--console"],
                Need::Admin,
            ),
            (
                &[
                    "edel",
                    "settings",
                    "first-boot",
                    "--user",
                    "ali",
                    "--new-password-stdin",
                    "region.timezone=Europe/Berlin",
                ],
                Need::Admin,
            ),
            (
                &["edel", "image", "check", "images/edel.toml"],
                Need::Anyone,
            ),
            (
                &["edel", "image", "build", "images/edel.toml"],
                Need::Password,
            ),
            (&["edel", "theme", "list"], Need::Anyone),
            (&["edel", "theme", "save", "mine"], Need::Admin),
            (&["edel", "theme", "export", "mine"], Need::Admin),
            (&["edel", "power", "profile"], Need::Anyone),
            (&["edel", "power", "profile", "balanced"], Need::Anyone),
            (&["edel", "power", "charge-full"], Need::Anyone),
            (&["edel", "boot", "battery-care"], Need::Anyone),
            (&["edel", "boot", "default-apps", "--now"], Need::Anyone),
            (&["edel", "preset", "list"], Need::Anyone),
            (&["edel", "preset", "delete", "mine"], Need::Admin),
            (&["edel", "web-app", "add", "example.org"], Need::Anyone),
            (&["edel", "web-app", "list"], Need::Anyone),
            (&["edel", "web-app", "remove", "example.org"], Need::Anyone),
            (
                &["edel", "app", "undo-update", "org.mozilla.firefox"],
                Need::Password,
            ),
            (
                &["edel", "app", "update", "org.mozilla.firefox"],
                Need::Password,
            ),
        ];
        for (args, want) in cases {
            assert_eq!(need_of(args), *want, "{args:?}");
        }
    }

    #[test]
    fn only_the_sticks_own_account_installs_without_a_password_and_only_from_a_stick() {
        assert!(live_may_install(Some("live"), true, true));
        assert!(
            !live_may_install(Some("live"), false, true),
            "an installed disk"
        );
        assert!(
            !live_may_install(Some("live"), true, false),
            "another command"
        );
        assert!(!live_may_install(Some("ali"), true, true), "a person");
        assert!(
            !live_may_install(None, true, true),
            "a root login decides as before"
        );
        let rule = include_str!("../../../features/login/etc/doas.d/edel-live.conf");
        for command in ["edel", "/usr/bin/edel"] {
            let line = format!(
                "permit nopass {} as root cmd {command}\n",
                places::LIVE_USER
            );
            assert!(
                rule.contains(&line),
                "the login feature's rule names {line}"
            );
        }
    }

    #[test]
    fn first_boot_takes_either_console_or_a_user_with_a_password_line() {
        let refused: [&[&str]; 3] = [
            &["edel", "settings", "first-boot"],
            &[
                "edel",
                "settings",
                "first-boot",
                "--console",
                "--user",
                "ali",
            ],
            &["edel", "settings", "first-boot", "--user", "ali"],
        ];
        for args in refused {
            assert!(Cli::try_parse_from(args).is_err(), "{args:?}");
        }
        let accepted: [&[&str]; 2] = [
            &["edel", "settings", "first-boot", "--console"],
            &[
                "edel",
                "settings",
                "first-boot",
                "--user",
                "ali",
                "--new-password-stdin",
            ],
        ];
        for args in accepted {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
    }

    #[test]
    fn only_live_makes_the_first_person_and_only_while_nobody_has_an_account() {
        assert!(live_may_set_up(Some("live"), false, false, true));
        assert!(
            !live_may_set_up(Some("live"), true, false, true),
            "a stick that is being tried"
        );
        assert!(
            !live_may_set_up(Some("live"), false, true, true),
            "a person has an account"
        );
        assert!(
            !live_may_set_up(Some("live"), false, false, false),
            "another command"
        );
        assert!(
            !live_may_set_up(Some("ali"), false, false, true),
            "a person"
        );
        assert!(!live_may_set_up(None, false, false, true), "a root login");
    }

    #[test]
    fn a_reader_is_let_through_for_anyone_and_a_root_login_asks_nothing() {
        for need in [Need::Anyone, Need::Admin, Need::Password] {
            assert_eq!(decide(1000, None, false, need), Decision::Allow, "not root");
            assert_eq!(decide(0, None, false, need), Decision::Allow, "root login");
        }
        assert_eq!(
            decide(1000, Some("ci"), false, Need::Password),
            Decision::Allow
        );
    }

    #[test]
    fn doas_asks_the_admin_their_password_for_what_can_break_the_machine() {
        assert_eq!(decide(0, Some("ci"), true, Need::Anyone), Decision::Allow);
        assert_eq!(decide(0, Some("ci"), true, Need::Admin), Decision::Allow);
        assert_eq!(
            decide(0, Some("ci"), true, Need::Password),
            Decision::AskPassword
        );
    }

    #[test]
    fn a_person_outside_the_admin_group_is_refused_by_name() {
        assert_eq!(
            decide(0, Some("guest"), false, Need::Anyone),
            Decision::Allow
        );
        match decide(0, Some("guest"), false, Need::Admin) {
            Decision::Refuse(message) => {
                assert!(
                    message.starts_with("guest is not in the group admin"),
                    "{message}"
                );
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            decide(0, Some("guest"), false, Need::Password),
            Decision::Refuse(_)
        ));
    }

    #[test]
    fn a_password_line_loses_its_newline_and_is_capped() {
        let text = |p: &Password| p.text().unwrap_or_default().to_string();
        assert_eq!(text(&password_from_line(b"open\n")), "open");
        assert_eq!(text(&password_from_line(b"open\r\n")), "open");
        assert_eq!(text(&password_from_line(b"open")), "open");
        assert_eq!(text(&password_from_line(b"a b\n")), "a b");
        assert_eq!(password_from_line(&[b'x'; 2000]).letters(), MAX_BYTES);
        assert_eq!(password_from_line(b"\n").letters(), 0);
    }

    #[test]
    fn the_stdin_reader_takes_one_line_and_stops_there() {
        let read = read_password_line(&b"edel-ci-test\nignored\n"[..]).unwrap();
        assert_eq!(read.text(), Some("edel-ci-test"));
        let empty = read_password_line(&b""[..]).unwrap();
        assert_eq!(empty.letters(), 0);
        let long = vec![b'y'; MAX_BYTES * 3];
        assert_eq!(read_password_line(&long[..]).unwrap().letters(), MAX_BYTES);
    }

    #[test]
    fn a_change_of_root_s_ssh_keys_is_seen_and_nothing_else() {
        let none = "format = 1\n";
        let one = "format = 1\n[users.root]\nssh_keys = [\"ssh-ed25519 AAAA ops@edel\"]\n";
        let other = "format = 1\n[users.root]\nssh_keys = [\"ssh-ed25519 BBBB ops@edel\"]\n";
        let ci = "format = 1\n[users.ci]\nssh_keys = [\"ssh-ed25519 AAAA ci@edel\"]\n";
        assert!(root_keys_change(none, one), "a key added");
        assert!(root_keys_change(one, none), "a key removed");
        assert!(root_keys_change(one, other), "a key replaced");
        assert!(!root_keys_change(one, one), "the same keys");
        assert!(!root_keys_change(none, none));
        assert!(!root_keys_change(none, ci), "another person's keys");
        assert!(!root_keys_change("", none), "an empty file has no keys");
    }

    /// The command the words of `edel ...` name, as the command line reads it.
    fn command_of(args: &[&str]) -> Commands {
        Cli::try_parse_from(args).unwrap().command
    }

    /// The image's add-ons for the stick tests: `printing` is offered and
    /// not carried by default; `desktop` and `intel-laptop` are carried.
    fn image_addons() -> (Vec<String>, Vec<String>) {
        (
            ["printing", "desktop", "intel-laptop"]
                .map(String::from)
                .to_vec(),
            ["desktop", "intel-laptop"].map(String::from).to_vec(),
        )
    }

    /// Whether the stick's account may run `args` on a stick with nobody's
    /// account yet, and the image's add-ons, on a disc or not.
    fn live_may(args: &[&str], iso: bool) -> bool {
        let (offered, default) = image_addons();
        let command = command_of(args);
        match command {
            Commands::Settings {
                command: Some(SettingsCommands::Set { .. } | SettingsCommands::Reset { .. }),
            } => live_settings_may_change(&command, iso, &offered, &default),
            _ => live_may_change(Some(places::LIVE_USER), true, false, &command),
        }
    }

    #[test]
    fn each_key_of_the_list_is_allowed_for_live_on_a_stick() {
        for key in stick_rights::KEYS {
            if key == stick_rights::ADDONS {
                continue;
            }
            let assignment = format!("{key}=x");
            assert!(
                live_may(&["edel", "settings", "set", &assignment], false),
                "{key} is allowed"
            );
            assert!(
                live_may(&["edel", "settings", "reset", key], false),
                "reset of {key} is allowed"
            );
        }
    }

    #[test]
    fn keys_outside_the_list_are_refused_for_live() {
        let refused = [
            "users.live.admin=true",
            "system.developer_mode=true",
            "system.profiles+=x",
            "services.ssh=true",
            "backup.disk=x",
            "updates.automatic=x",
            " users.x.admin=true",
            "\"region.timezone\".x=1",
        ];
        for assignment in refused {
            assert!(
                !live_may(&["edel", "settings", "set", assignment], false),
                "{assignment} is refused"
            );
        }
    }

    #[test]
    fn one_refused_key_among_allowed_ones_refuses_the_whole_command() {
        assert!(!live_may(
            &[
                "edel",
                "settings",
                "set",
                "region.timezone=Asia/Tashkent",
                "services.ssh=true"
            ],
            false
        ));
        assert!(live_may(
            &[
                "edel",
                "settings",
                "set",
                "region.timezone=Asia/Tashkent",
                "network.hostname=lab"
            ],
            false
        ));
        assert!(!live_may(
            &[
                "edel",
                "settings",
                "reset",
                "region.timezone",
                "backup.disk"
            ],
            false
        ));
    }

    #[test]
    fn the_add_on_list_takes_only_a_plus_or_minus_of_an_offered_name() {
        for refused in [
            "addons.installed=[]",
            "addons.installed=[\"printing\"]",
            "addons.installed-=desktop",
            "addons.installed-=intel-laptop",
            "addons.installed+=nosuch",
        ] {
            assert!(
                !live_may(&["edel", "settings", "set", refused], false),
                "{refused} is refused"
            );
        }
        assert!(live_may(
            &["edel", "settings", "set", "addons.installed+=printing"],
            false
        ));
        assert!(
            !live_may(
                &["edel", "settings", "set", "addons.installed+=printing"],
                true
            ),
            "the ISO keeps nothing, so no add-on"
        );
    }

    #[test]
    fn only_the_sticks_live_account_may_change_with_nobody_having_an_account() {
        let set = command_of(&["edel", "settings", "set", "network.hostname=lab"]);
        assert!(live_may_change(Some(places::LIVE_USER), true, false, &set));
        assert!(!live_may_change(Some("ali"), true, false, &set), "a person");
        assert!(!live_may_change(None, true, false, &set), "a root login");
        assert!(
            !live_may_change(Some(places::LIVE_USER), false, false, &set),
            "an installed disk"
        );
        assert!(
            !live_may_change(Some(places::LIVE_USER), true, true, &set),
            "a person has an account"
        );
    }

    #[test]
    fn the_stick_account_may_apply_restart_and_never_boot_apply() {
        assert!(live_may(&["edel", "settings", "apply"], false));
        assert!(live_may(&["edel", "restart"], false));
        assert!(!live_may(&["edel", "settings", "apply", "--boot"], false));
    }

    #[test]
    fn the_stick_account_is_refused_every_other_command_that_changes_the_machine() {
        let refused: [&[&str]; 8] = [
            &["edel", "settings", "import", "s.toml"],
            &["edel", "settings", "first-boot", "--console"],
            &["edel", "settings", "apply", "--boot"],
            &["edel", "update"],
            &["edel", "rollback"],
            &["edel", "factory-reset"],
            &["edel", "desktop", "off"],
            &["edel", "theme", "import", "t.tar"],
        ];
        for args in refused {
            assert!(!live_may(args, false), "{args:?} is refused for live");
        }
    }

    #[test]
    fn the_install_rule_is_unchanged_for_live() {
        assert!(live_may_install(Some("live"), true, true));
        assert!(!live_may_install(Some("live"), false, true));
    }
}

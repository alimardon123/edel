//! `edel`: the Edel OS system tool.
//!
//! It builds images, updates and rolls back A/B slots and checks system
//! files. Add-ons (ADR-007) will live here too, so there is one tool to
//! learn. The settings file parser is the library half (`edel::settings`).

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod account_ids;
mod addons;
mod agent_copy;
mod agent_proposal;
mod app_catalogue;
mod app_command;
mod app_info;
mod app_lists;
mod app_progress;
mod app_source;
mod app_tools;
mod app_update;
mod backup;
mod backup_disk;
mod battery_report;
mod bom;
mod boot;
mod cloud;
mod completion;
mod crypt;
mod damage;
mod data;
mod datafs;
mod def;
mod default_apps;
mod deps;
mod desktop;
mod device_key;
mod effects;
mod feature_table;
mod first_boot;
mod grubenv;
mod guard;
mod guide;
mod hardware_table;
mod image;
mod installer;
mod keyring;
mod leave;
mod live;
mod loader;
mod machine;
mod network_update;
mod own_files;
mod privilege;
mod question_screen;
mod release;
mod report;
mod reset;
mod restore_machine;
mod run;
mod settings_source;
mod shell;
mod speaker_boot;
mod states;
mod system_power;
mod trust;
mod update;
mod xattrs;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{FromArgMatches, Parser, Subcommand};
use edel::i18n::{self, trf};
use edel::{places, settings, users};

use crate::def::ImageDef;
use crate::run::Runner;

#[derive(Parser)]
#[command(name = "edel", version, about = "The Edel OS system tool")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
    /// Read your password from standard input, for programs such as Settings that asked for it themselves
    #[arg(long, global = true)]
    password_stdin: bool,
}

/// `edel`'s command table, for what is written from it: the completion
/// (M5.26) and the command reference (M8.10a). Its words are English; the
/// help a person reads is [`translated`].
pub(crate) fn cli_command() -> clap::Command {
    use clap::CommandFactory;
    Cli::command()
}

/// `cmd` with each help text in the person's language, or as it is where
/// no catalogue has it (M5.24b). The words are the ones clap built from
/// the doc comments of [`Commands`] and the rest, which the test of
/// `po/edel.pot` lists (`help_words` there); a hidden command or option, which CI and the
/// boot services use, stays English.
fn translated(cmd: clap::Command) -> clap::Command {
    let say = |text: &clap::builder::StyledStr| i18n::translate(&text.to_string());
    let mut cmd = cmd;
    if let Some(about) = cmd.get_about().and_then(say) {
        cmd = cmd.about(about);
    }
    if let Some(long) = cmd.get_long_about().and_then(say) {
        cmd = cmd.long_about(long);
    }
    let ids: Vec<clap::Id> = cmd
        .get_arguments()
        .filter(|a| !a.is_hide_set())
        .map(|a| a.get_id().clone())
        .collect();
    for id in ids {
        cmd = cmd.mut_arg(id, |arg| {
            let help = arg.get_help().and_then(say);
            let long = arg.get_long_help().and_then(say);
            let arg = match help {
                Some(help) => arg.help(help),
                None => arg,
            };
            match long {
                Some(long) => arg.long_help(long),
                None => arg,
            }
        });
    }
    let names: Vec<String> = cmd
        .get_subcommands()
        .filter(|c| !c.is_hide_set())
        .map(|c| c.get_name().to_string())
        .collect();
    for name in names {
        cmd = cmd.mut_subcommand(name, translated);
    }
    cmd
}

#[derive(Subcommand)]
enum Commands {
    /// Install a newer Edel OS into the other slot from RELEASE, or from this
    /// machine's channel when none is named; it starts at the next restart,
    /// and falls back on its own if it fails
    Update {
        /// The release: its release.toml, a path or an http(s) URL (its .sig
        /// and image beside it), or with --unsigned a slot image or a block
        /// device holding one; without it, the list of the channel this
        /// machine follows (updates.channel), or of --channel
        #[arg(value_name = "RELEASE")]
        location: Option<String>,
        /// Only check the version RELEASE holds against this one; change
        /// nothing
        #[arg(long, conflicts_with = "unsigned")]
        check: bool,
        /// With --check, print it as TOML, for scripts; the guide's
        /// scripts.md lists the keys
        #[arg(long, requires = "check")]
        toml: bool,
        /// Only show what the update would do here, having checked the
        /// release and this machine; change nothing
        #[arg(long, conflicts_with = "check")]
        plan: bool,
        /// Install even when the release is not newer than this system
        #[arg(long)]
        allow_downgrade: bool,
        /// Take a release list for this channel once, rather than the one
        /// this machine follows (updates.channel)
        #[arg(long, value_name = "CHANNEL")]
        channel: Option<String>,
        /// Read RELEASE over plain http (for a local test server)
        #[arg(long)]
        allow_http: bool,
        /// Install a slot image without a signed release.toml (for testing)
        #[arg(long, requires = "location")]
        unsigned: bool,
        /// Do what updates.automatic says: nothing, check, install, or
        /// install and restart inside updates.restart_window, as the
        /// hourly timer does
        #[arg(long, conflicts_with_all = ["check", "unsigned", "allow_downgrade", "plan"])]
        automatic: bool,
    },
    /// Go back to the version in the other slot, the one before the last
    /// update; it starts at the next restart
    Rollback {
        /// Only show which version would start next, changing nothing
        #[arg(long)]
        plan: bool,
    },
    /// Erase every account, every person's files and this machine's
    /// settings, keeping the default apps and the version of Edel OS, and
    /// restart into a first start: the machine as new; encrypted data keeps
    /// its passphrase, so to give the computer away, install Edel OS on it
    /// from a stick instead
    FactoryReset {
        /// Erase without asking for the machine's name, for scripts
        #[arg(long)]
        yes: bool,
        /// Only show what goes and what stays, changing nothing
        #[arg(long, conflicts_with = "yes")]
        plan: bool,
    },
    /// backup: your files' history on a protected install, a point of the
    /// homes every hour kept like a calendar; a file comes back beside the
    /// current one
    Backup {
        #[command(subcommand)]
        command: BackupCommands,
    },
    /// Show whether the machine is up to date, its data encrypted and its
    /// firewall on, then the version running now and the one in the other
    /// slot, the desktop's effect tier while a session runs, and which log
    /// to read when the last boot or desktop session went wrong
    Status {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// platform: what apps can count on from this system, its platform
    /// level, kept by every later release
    Platform {
        #[command(subcommand)]
        command: PlatformCommands,
    },
    /// Restart this machine now: the system's own reboot, through doas when
    /// you are not root
    Restart,
    /// Shut this machine down now: the system's own poweroff, through doas
    /// when you are not root
    Shutdown,
    /// Suspend this machine to memory now; a key or the power button wakes it
    Suspend,
    /// power: how hard the machine works, its power profile; shell-ui sets it
    /// on battery and on the charger, as power.on_battery says
    Power {
        #[command(subcommand)]
        command: PowerCommands,
    },
    /// Steps the boot services run
    #[command(hide = true)]
    Boot {
        #[command(subcommand)]
        command: BootCommands,
    },
    /// Make, sign and check release manifests
    #[command(hide = true)]
    Release {
        #[command(subcommand)]
        command: ReleaseCommands,
    },
    /// Install Edel OS on another disk, erasing it: the running system
    /// becomes slot A, and FILE the new machine's settings
    Install {
        /// The disk, such as /dev/sda; without it, the disks are listed
        /// and one is asked for
        disk: Option<String>,
        /// The settings file the new machine starts with, a path or an
        /// https:// address; without it, a few questions are asked on the
        /// terminal and their answers become it
        #[arg(long, value_name = "FILE")]
        settings: Option<String>,
        /// List the disks Edel OS could install on, and change nothing
        #[arg(long)]
        list: bool,
        /// Look on every other disk, or on the Edel OS stick's own EDEL-ESP
        /// drive, for a settings file to install with (the settings file,
        /// at its top or in EFI/edel) and print it, changing nothing
        #[arg(long)]
        find_settings: bool,
        /// Only show the plan: what would be erased and written; change
        /// nothing
        #[arg(long)]
        plan: bool,
        /// Erase the disk without asking, for unattended installs; without
        /// it and without a terminal, install shows its plan and exits 3
        #[arg(long)]
        yes: bool,
        /// Read the password of the settings file's one person from the
        /// first line of standard input (after the administrator's, with
        /// --password-stdin), as Settings' installer page gives it
        #[arg(long, requires = "settings")]
        new_password_stdin: bool,
        /// Encrypt the data partition with the password the install gives
        /// its person, or a passphrase asked for; laptops and computers
        /// with a screen are encrypted unless --no-encrypt
        #[arg(long, conflicts_with = "no_encrypt")]
        encrypt: bool,
        /// Leave the data partition plain, readable by whoever has the disk
        #[arg(long)]
        no_encrypt: bool,
        /// Protect your files: keep the data partition on btrfs, with
        /// checksums that catch damage and a history of the homes
        /// (ADR-013); without it, ext4 as before
        #[arg(long)]
        protect_files: bool,
        /// Download the newest signed release and install it, instead of
        /// a copy of this system: from --online=LIST, a release.toml address
        /// or path, or without it the list of the channel this stick follows
        #[arg(long, value_name = "LIST", num_args = 0..=1, default_missing_value = "", require_equals = true)]
        online: Option<String>,
        /// Take the --online list and its files over plain http://, for a
        /// local test server; the signature still checks them
        #[arg(long, requires = "online")]
        allow_http: bool,
        /// Install as the settings file's [install] table says, with
        /// nobody at the keyboard, once this slot is confirmed; without
        /// the table, do nothing (docs/FLEET.md)
        #[arg(long, conflicts_with_all = ["disk", "settings", "list", "find_settings", "plan", "yes", "encrypt", "no_encrypt", "protect_files", "online"])]
        unattended: bool,
    },
    /// Print what an issue about this machine needs, as TOML: the release,
    /// kernel, boot time, memory in use, PCI devices, the kernel log, and
    /// the last lines of the system log and of the desktop sessions' logs
    Report {
        /// Write it to /EFI/edel/report.toml on the EFI system partition
        /// instead, where any computer can read it from the disk or stick
        #[arg(long)]
        esp: bool,
        /// Also measure the battery for MINUTES (5 or more) with the computer
        /// left alone and unplugged: watts drawn, how long the processor
        /// rested, what woke it, and how deep the last sleep went
        #[arg(long, value_name = "MINUTES")]
        battery: Option<u64>,
    },
    /// settings: this machine's settings (its configuration), the same
    /// as in the Settings app; alone, it lists the pages
    Settings {
        #[command(subcommand)]
        command: Option<SettingsCommands>,
    },
    /// Build and inspect Edel OS images
    Image {
        #[command(subcommand)]
        command: ImageCommands,
    },
    /// theme: a look as a set of pictures and appearance values, built in
    /// or your own; the Appearance page of Settings shows the same ones
    Theme {
        #[command(subcommand)]
        command: ThemeCommands,
    },
    /// preset: a layout, built in or your own, kept as the layout in use; the
    /// Layout page of Settings shows the same ones
    Preset {
        #[command(subcommand)]
        command: PresetCommands,
    },
    /// addon: software beside the system, such as more fonts or printing,
    /// that comes at the next restart and goes as easily; the same as in the
    /// settings file's addons.installed
    Addon {
        #[command(subcommand)]
        command: AddonCommands,
    },
    /// desktop: turn the desktop off, leaving a text screen from the next
    /// restart, or bring it back; your files and settings stay
    Desktop {
        #[command(subcommand)]
        command: DesktopCommands,
    },
    /// web-app: a website made an app, with its own window, name and icon in
    /// the launcher; it runs in Firefox with a profile of its own
    WebApp {
        #[command(subcommand)]
        command: WebAppCommands,
    },
    /// app: find, install, remove, list and update apps, or put one back on
    /// its version before its last update; the short form, app, is the same
    /// command (your own apps; doas for the default apps)
    App {
        #[command(subcommand)]
        command: AppCommands,
    },
}

#[derive(Subcommand)]
enum AppCommands {
    /// What to say for a command that is not there; bash calls it, so it is
    /// hidden (M8.108)
    #[command(hide = true)]
    NotFound {
        /// The command that was typed
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Find apps to install, by what they are called or what they do
    Find {
        /// Words such as photo editor, or a part of a name
        #[arg(value_name = "WORDS", required = true)]
        words: Vec<String>,
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// Show what an app is: its version, licence, size and what it may
    /// reach, whether you have it or not
    Info {
        /// The app's name, such as firefox, or its id, org.mozilla.firefox
        #[arg(value_name = "NAME")]
        name: String,
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// Install apps: for each administrator when you are one, as
    /// apps.installed in the settings file keeps them, else for you alone
    Install {
        /// The apps' names, such as firefox, or their ids, such as
        /// org.mozilla.firefox; put quotes round a name of several words
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
        /// Only say what it would install, from where and for whom, changing
        /// nothing
        #[arg(long)]
        plan: bool,
    },
    /// Remove apps you have, and take them off apps.installed; their data
    /// stays unless you say --data
    Remove {
        /// The apps' names, such as firefox, or their ids, such as
        /// org.mozilla.firefox; put quotes round a name of several words
        #[arg(value_name = "NAME", required = true)]
        names: Vec<String>,
        /// Delete the apps' data too, which cannot be undone
        #[arg(long)]
        data: bool,
        /// Only say what it would remove, changing nothing
        #[arg(long)]
        plan: bool,
    },
    /// List the apps you have, the default apps among them
    List {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// Update your apps, or one of them, also one that stays on an older
    /// version since undo-update
    Update {
        /// The app's name, such as firefox, or its id; without it, every app
        /// of yours but those that stay on an older version
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// Only say what it would update, changing nothing
        #[arg(long)]
        plan: bool,
    },
    /// Put an app back on its version before its last update, with its data
    /// from just before it, and keep it there until edel app update
    UndoUpdate {
        /// The app's name, such as firefox, or its id, org.mozilla.firefox
        #[arg(value_name = "NAME")]
        id: String,
        /// Only say what an undo would bring back, changing nothing
        #[arg(long)]
        plan: bool,
    },
    /// Make the copy an app works on of its folder, when there is none yet
    Copy {
        /// The app's id, such as org.mozilla.firefox
        #[arg(value_name = "ID")]
        id: String,
    },
    /// List what the app changed in its copy of the folder
    Changes {
        /// The app's id, such as org.mozilla.firefox
        #[arg(value_name = "ID")]
        id: String,
        /// Also show the changes as diffs
        #[arg(long)]
        diff: bool,
    },
    /// Put the app's changes in the folder, except those you changed meanwhile
    Accept {
        /// The app's id, such as org.mozilla.firefox
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Throw the app's changes to the folder away and make a fresh copy
    Discard {
        /// The app's id, such as org.mozilla.firefox
        #[arg(value_name = "ID")]
        id: String,
    },
    /// Show the changes to the system an AI agent proposes, or make or drop them
    Proposal {
        /// The app's id, such as io.github.qwersyk.Newelle
        #[arg(value_name = "ID")]
        id: String,
        /// Make the changes, as shown with this digest; asks your password
        #[arg(long, value_name = "DIGEST", conflicts_with = "drop")]
        apply: Option<String>,
        /// Throw the proposal away, changing nothing
        #[arg(long)]
        drop: bool,
    },
}

#[derive(Subcommand)]
enum AddonCommands {
    /// List the add-ons of this machine's channel, marked installed, built
    /// in or chosen
    List {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
}

#[derive(Subcommand)]
enum DesktopCommands {
    /// Bring the desktop back at the next restart
    On,
    /// Start with a text screen from the next restart, without the desktop
    Off,
}

#[derive(Subcommand)]
enum WebAppCommands {
    /// Make a website an app with its own window, name and icon in the launcher
    Add {
        /// The website, such as example.org or https://example.org
        #[arg(value_name = "URL")]
        url: String,
        /// The app's name in the launcher; the website's host when none is given
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
    },
    /// Remove one of your web apps and its own profile, by its name
    Remove {
        /// The app's name, as web-app list shows it
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// List your web apps, with their websites
    List {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
}

#[derive(Subcommand)]
enum ThemeCommands {
    /// List the built-in themes, then yours, with the one in use marked
    List {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// Keep the theme in use as a theme of yours called NAME, with your
    /// changes on top; the screen stays the same
    Save {
        /// A name of letters, digits and hyphens, such as my-aurora
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Delete one of your themes; the theme in use cannot be deleted
    Delete {
        /// The theme's name, as theme list shows it
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Take your changes off the theme in use, so it shows as it was made
    Reset,
    /// Write a theme, built in or your own, as one NAME.edeltheme file with
    /// its pictures, to give to someone or keep; a file is never written over
    Export {
        /// The theme's name, as theme list shows it
        #[arg(value_name = "NAME")]
        name: String,
        /// The file to write; NAME.edeltheme in this folder when none is given
        #[arg(value_name = "FILE")]
        file: Option<PathBuf>,
    },
    /// Add a theme from a .edeltheme file to your themes, with its pictures;
    /// the theme in use stays as it is, so choose it with settings set
    Import {
        /// The .edeltheme file to read; a file that does not check is refused
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
}

#[derive(Subcommand)]
enum BackupCommands {
    /// Take a point of the homes' history now, letting go of the points the
    /// calendar no longer keeps and, while the disk is nearly full, of the
    /// oldest; each start, the hourly job and edel settings apply run it
    Now,
    /// List the points of your files' history, newest first, and the
    /// subvolumes in your home that history leaves out
    List,
    /// Copy a file or folder back from a point of the history, beside the
    /// current one and never over it, as yourself
    Restore {
        /// The file or folder, such as ~/notes.txt; it may be gone now
        #[arg(value_name = "PATH")]
        path: String,
        /// The point, as edel backup list shows it, or its start in UTC, such
        /// as 2026-12-20 for that day's last point
        #[arg(long, value_name = "TIME")]
        from: String,
    },
    /// Take a file or folder out of every point of the history for good, once
    /// it is deleted from the home
    Forget {
        /// The file or folder, such as /home/ali/old-letter.txt
        #[arg(value_name = "PATH")]
        path: String,
    },
    /// The backup disk: a USB disk the history is sent to, encrypted, so a
    /// lost computer's files are kept and a point can be sent to it again
    Disk {
        #[command(subcommand)]
        command: BackupDiskCommands,
    },
    /// Send the newest point of the history to the backup disk, the part it
    /// lacks only; the hourly job sends with --if-due, which waits for a day
    /// to pass since the last send
    Send {
        /// Send only when the last send is a day old or more, and say nothing
        /// otherwise (the hourly job uses it)
        #[arg(long)]
        if_due: bool,
    },
    /// Check every file for damage: disks can change what they hold without
    /// a word, and this finds it. Damaged files are named by edel backup list
    /// to their owner, and come back from the backup disk when it has them
    Check {
        /// Check only once a month, gently and on mains power, and go on with
        /// a check that was stopped (the hourly job uses it)
        #[arg(long)]
        if_due: bool,
    },
    /// Bring everyone's files, accounts and settings back from the backup
    /// disk DEVICE, on a computer nobody has an account on yet, such as a new
    /// one; asks the disk's passphrase, and the disk goes on as this
    /// computer's backup disk
    RestoreMachine {
        /// The disk, such as /dev/sdb
        #[arg(value_name = "DEVICE")]
        device: String,
    },
}

#[derive(Subcommand)]
enum BackupDiskCommands {
    /// List the disks a backup can go to: removable disks that are not this
    /// system's and have nothing mounted, and which one is this machine's
    List,
    /// Erase DEVICE and make it this machine's backup disk: encrypted, with
    /// the passphrase you type and a key this machine keeps; sends the history
    /// to it at once
    Make {
        /// The disk, such as /dev/sdb (edel backup disk list shows them)
        #[arg(value_name = "DEVICE")]
        device: String,
        /// Erase it without asking to type its name first
        #[arg(long)]
        yes: bool,
    },
    /// Stop using this machine's backup disk: the disk keeps everything and
    /// opens with its passphrase, but this machine no longer sends to it
    Forget,
}

#[derive(Subcommand)]
enum PlatformCommands {
    /// Show this system's platform level: its kernel, Flatpak and portal
    /// versions against the level's floors, and its runtimes
    Status {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
}

#[derive(Subcommand)]
enum PowerCommands {
    /// Show the power profile and the processor's hint, or set both:
    /// power-saver, balanced or performance
    Profile {
        /// The profile to set, as power.on_battery names them
        #[arg(value_name = "NAME")]
        name: Option<String>,
        /// Print them as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long, conflicts_with = "name")]
        toml: bool,
    },
    /// Charge to 100 percent once, for a trip: the charge limit comes back
    /// once it is unplugged, or at the next start
    ChargeFull,
}

#[derive(Subcommand)]
enum PresetCommands {
    /// List the built-in presets, then yours, with the one in use marked
    List {
        /// Print it as TOML, for scripts; the guide's scripts.md lists the keys
        #[arg(long)]
        toml: bool,
    },
    /// Keep the layout in use as a preset of yours called NAME, with your
    /// changes on top; the screen stays the same
    Save {
        /// A name of letters, digits and hyphens, such as my-hive
        #[arg(value_name = "NAME")]
        name: String,
    },
    /// Delete one of your presets; the preset in use cannot be deleted
    Delete {
        /// The preset's name, as preset list shows it
        #[arg(value_name = "NAME")]
        name: String,
    },
}

#[derive(Subcommand)]
enum SettingsCommands {
    /// Show settings with their values and where each comes from: one
    /// key, one page (such as layout), or every page
    Get {
        /// A key such as network.hostname, or a page such as layout
        #[arg(value_name = "KEY|PAGE")]
        what: Option<String>,
        /// Print the settings file's own TOML, for scripts
        #[arg(long)]
        toml: bool,
    },
    /// Change settings, keeping everything else in the file as it was;
    /// the desktop follows its settings at once, apply makes the rest
    /// take effect
    Set {
        /// KEY=VALUE, one or more, such as network.hostname=lab-1
        #[arg(value_name = "KEY=VALUE", required = true)]
        assignments: Vec<String>,
    },
    /// Give settings back to the release, as the Settings app's Reset
    /// does
    Reset {
        /// The keys, such as network.hostname
        #[arg(value_name = "KEY", required = true)]
        keys: Vec<String>,
        /// Delete developer mode's changes with system.developer_mode
        /// without asking
        #[arg(long)]
        yes: bool,
    },
    /// Show what apply would change, changing nothing; exits 1 when
    /// there is anything to change
    Diff {
        /// A settings file; without one, the machine's own
        file: Option<PathBuf>,
    },
    /// Make this machine match its settings: the hostname, people, their
    /// ssh keys and developer mode
    Apply {
        /// Leave setting the running hostname to the hostname service; for
        /// the edel-settings boot service
        #[arg(long, hide = true)]
        boot: bool,
    },
    /// Make FILE this machine's settings and apply it, such as a file
    /// exported on another machine
    Import {
        /// The settings file, a path or an https:// address
        file: String,
    },
    /// Print this machine as a settings file, to keep or to import on
    /// another machine, and the /etc files it changed
    Export,
    /// Check a settings file strictly: every unknown key, value or format,
    /// and every key this release does not act on yet, is refused
    Check {
        /// The settings file, a path or an https:// address; without one,
        /// your own file and the machine's
        file: Option<String>,
    },
    /// Ask for the first person on a console when nobody can log in, as
    /// the consoles do before their login prompt (M6.6b); with --user, make
    /// the computer's first person, as the Welcome does (M6.12)
    #[command(hide = true)]
    FirstBoot {
        /// Ask on this terminal, as init's consoles run it
        #[arg(long, required_unless_present = "user", conflicts_with = "user")]
        console: bool,
        /// Make this person the computer's first, an administrator, while
        /// nobody has an account yet, as the Welcome does (M6.12)
        #[arg(long, value_name = "NAME", requires = "new_password_stdin")]
        user: Option<String>,
        /// Read that person's password from the first line of standard input
        #[arg(long, requires = "user")]
        new_password_stdin: bool,
        /// Settings to set with the person, as KEY=VALUE, as edel settings set takes them
        #[arg(value_name = "KEY=VALUE", requires = "user")]
        assignments: Vec<String>,
    },
}

#[derive(Subcommand)]
enum BootCommands {
    /// Grow the data partition on first boot and mount it at /data
    MountData,
    /// Watch this slot until it is healthy, then confirm it; a slot that
    /// hangs is restarted by the watchdog and falls back
    Guard,
    /// Confirm that the running slot works, as the guard does once the
    /// system is up
    MarkGood,
    /// Started from a USB disk, load the drivers of the computer's own SATA
    /// disks, which the start left for later
    OwnDisks,
    /// On a USB stick, or with nobody set up yet, log the person called
    /// live in to the desktop by itself
    Live,
    /// Install the default apps the data partition lacks once the machine
    /// is online, as a stick does not carry them
    DefaultApps {
        /// Download now, although the connection has limited data: tells the edel-apps service that waits, and ends
        #[arg(long)]
        now: bool,
    },
    /// Keep this start's seconds and memory, with the last session's
    /// frames, to tell when an update made this machine clearly slower
    Started {
        /// Seconds from the kernel's start to the confirmed slot
        seconds: f64,
        /// Memory in use then, in MiB
        memory_mib: f64,
    },
    /// Give this laptop's speakers their tuning profile, when one matches
    /// its model
    Speakers,
    /// Set the battery's charge limit again after a resume, as some laptops
    /// forget it
    BatteryCare,
    /// On a cloud, with no settings file yet, keep the instance's user data
    /// as the settings file and restart to start with it
    Cloud,
    /// At shutdown, end what people's sessions left running and unmount
    /// their FUSE file systems, so the data partition unmounts
    Leave,
    /// From PAM, hand a session its keyring key as it opens and take it
    /// back as it closes; from D-Bus, start the keyring with it
    Keyring,
}

#[derive(Subcommand)]
enum ReleaseCommands {
    /// Make a new signing key pair, NAME.key (secret) and NAME.pub
    Keygen {
        /// Directory for the two files
        dir: PathBuf,
        /// Name of the key, for example edel-1
        name: String,
    },
    /// Write release.toml beside the images it lists
    Make {
        /// The release's version, for example 2026.10.1
        #[arg(long)]
        version: String,
        /// The channel, for example stable
        #[arg(long, default_value = "stable")]
        channel: String,
        /// Name each image by its URL under this address instead of beside
        /// the manifest, for a channel served apart from the images
        #[arg(long, value_name = "URL")]
        base_url: Option<String>,
        /// Write release.toml here instead of beside the images
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,
        /// An add-on, IMAGE.NAME.ext4.gz beside the images, with its feature file IMAGE.NAME.toml beside it; can be given more than once
        #[arg(long = "addon", value_name = "FILE")]
        addons: Vec<PathBuf>,
        /// Another file of the release beside the images, such as a disk, whose sha256 the list carries for the download page; can be given more than once
        #[arg(long = "download", value_name = "FILE")]
        downloads: Vec<PathBuf>,
        /// The update images, all in one directory
        #[arg(required = true)]
        images: Vec<PathBuf>,
    },
    /// Sign a file with a secret key, writing FILE.sig
    Sign {
        /// The secret key file (NAME.key)
        #[arg(long)]
        key: PathBuf,
        /// First set the release list's expires this many days from today
        #[arg(long, value_name = "DAYS")]
        expires_in: Option<u32>,
        /// Refuse, signing nothing, unless the list is for this channel
        #[arg(long)]
        channel: Option<String>,
        /// Refuse, signing nothing, unless the list is of this version
        #[arg(long)]
        version: Option<String>,
        file: PathBuf,
    },
    /// Check FILE.sig against public keys
    Verify {
        /// Directory of public keys (*.pub)
        #[arg(long, default_value = release::KEYS_DIR)]
        keys: PathBuf,
        file: PathBuf,
    },
}

#[derive(Subcommand)]
enum ImageCommands {
    /// Build an image from its definition file (run as root on Alpine)
    Build(Box<BuildArgs>),
    /// Check an image definition without building it
    Check {
        /// Image definition, for example images/edel.toml
        definition: PathBuf,
    },
    /// List the images' packages from Alpine community, docs/backports.md
    Deps {
        /// Package lists the build wrote, for example out/*.packages
        #[arg(required = true)]
        lists: Vec<PathBuf>,
    },
}

#[derive(clap::Args)]
struct BuildArgs {
    /// Image definition, for example images/edel.toml
    definition: PathBuf,
    /// Directory for the finished images and the work area
    #[arg(long, default_value = "out")]
    out: PathBuf,
    /// Another directory to copy over the image, after the definition's
    /// own files; for test images. Can be given more than once.
    #[arg(long = "files", value_name = "DIR")]
    extra_files: Vec<PathBuf>,
    /// A settings file baked in as the image's own, which seeds each
    /// machine's first boot; given more than once, the files are merged
    /// and a later one wins where two set the same key (docs/FLEET.md)
    #[arg(long = "settings", value_name = "FILE")]
    settings: Vec<PathBuf>,
    /// An add-on to build from this image's root, beside the definition's
    /// own; for test images. Can be given more than once.
    #[arg(long = "addon", value_name = "NAME")]
    addons: Vec<String>,
    /// Another directory of feature files to find add-ons in; for test
    /// images.
    #[arg(long = "features", value_name = "DIR")]
    feature_dirs: Vec<PathBuf>,
    /// Build none of the definition's own add-ons, only those --addon
    /// names; for test images, which need no released add-on.
    #[arg(long)]
    no_addons: bool,
    /// Seconds the boot guard waits for health before the watchdog
    /// restarts the machine, instead of the definition's; for test images
    #[arg(long, value_name = "SECS")]
    health_timeout: Option<u64>,
    /// Size of each slot in MiB, instead of the definition's; for test
    /// images, such as the install test's live disk, which has the
    /// desktop stick's small slots
    #[arg(long, value_name = "MIB", value_parser = clap::value_parser!(u64).range(64..))]
    slot_mib: Option<u64>,
    /// Another public key that may sign updates, after the definition's
    /// own; for test images. Can be given more than once.
    #[arg(long = "public-key", value_name = "FILE")]
    public_keys: Vec<PathBuf>,
    /// A tag written into grub.cfg so the boot loader differs from an
    /// untagged build, and onto the slot's command line as edel.tag=TAG; for
    /// test images
    #[arg(long, value_name = "TAG")]
    loader_tag: Option<String>,
    /// The release version written into the image, such as 2026.10.3;
    /// without it the image keeps its development version
    #[arg(long, value_name = "VERSION")]
    version: Option<String>,
    /// The channel written into the image, such as preview or stable
    #[arg(long, default_value = "dev")]
    channel: String,
    /// An apk cache to share between the images of one build, so they
    /// all install from one package index
    #[arg(long, value_name = "DIR")]
    apk_cache: Option<PathBuf>,
    /// Our own apk repository, such as out/packages/packages from
    /// ci/packages.sh, with its signing keys in its keys folder; apk takes
    /// packages from it before Alpine's, and the image keeps neither
    #[arg(long, value_name = "DIR")]
    repository: Option<PathBuf>,
    /// Where the default apps come from: a .flatpakrepo file's address or
    /// a Flatpak repository's, such as file:///src/out/apps-repo for a
    /// test; Flathub when not given
    #[arg(long, value_name = "URL")]
    apps_from: Option<String>,
    /// The address machines update the default apps from, when it is not
    /// where the build took them, as for a test image built from a local
    /// repository that its VM reaches over HTTP
    #[arg(long, value_name = "URL")]
    apps_url: Option<String>,
    /// A default app to install instead of the definition's list; for test
    /// images. Can be given more than once.
    #[arg(long = "app", value_name = "ID")]
    apps: Vec<String>,
    /// A default app this image drops, kept for each person who used it,
    /// instead of the definition's; for test images. Can be given more
    /// than once.
    #[arg(long = "dropped-app", value_name = "ID")]
    dropped_apps: Vec<String>,
    /// Skip the .gz copy of a VM image's disk (the slot's .gz, the
    /// update image, is always made); for test images
    #[arg(long)]
    no_compress: bool,
    /// Only show the plan: every step, changing nothing
    #[arg(long)]
    plan: bool,
}

fn main() -> std::process::ExitCode {
    // `edel status | grep -q ...` stops reading early: end without a panic.
    edel::exit::quiet_on_closed_pipe();
    // The language `region.language` names, for every word below.
    i18n::init("edel");
    let mut cmd = translated(cli_command());
    // Only on a machine that has it, as a checkout has none (M8.91).
    if Path::new(places::GUIDE_DIR).exists() {
        cmd = cmd.after_help(trf(
            "The guide to this version, for reading offline and for scripts and agents: {path}",
            &[("path", places::GUIDE_DIR)],
        ));
    }
    let matches = cmd.get_matches();
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(err) => err.exit(),
    };
    let name = cli.command.name();
    // Who may change the machine, and their password, before anything runs (M6.5).
    if let Err(err) = privilege::gate(&cli.command, cli.password_stdin) {
        eprintln!("{}", failure_line(name, &err));
        return std::process::ExitCode::from(edel::exit::code_of(&err));
    }
    match run(cli.command) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{}", failure_line(name, &err));
            std::process::ExitCode::from(edel::exit::code_of(&err))
        }
    }
}

/// What a failed command prints (docs/MESSAGES.md): its prefix, then the
/// message and its causes on one line, the most specific last, in place of
/// Rust's `Error:` and its `Caused by:` list.
fn failure_line(name: &str, err: &anyhow::Error) -> String {
    format!("edel {name}: {err:#}")
}

impl Commands {
    /// The word after `edel` that the command was started with.
    fn name(&self) -> &'static str {
        match self {
            Commands::Image { .. } => "image",
            Commands::Boot { .. } => "boot",
            Commands::Release { .. } => "release",
            Commands::Update { .. } => "update",
            Commands::Rollback { .. } => "rollback",
            Commands::FactoryReset { .. } => "factory-reset",
            Commands::Backup { .. } => "backup",
            Commands::Status { .. } => "status",
            Commands::Platform { .. } => "platform",
            Commands::Restart => "restart",
            Commands::Shutdown => "shutdown",
            Commands::Suspend => "suspend",
            Commands::Power { .. } => "power",
            Commands::Install { .. } => "install",
            Commands::Report { .. } => "report",
            Commands::Settings { .. } => "settings",
            Commands::Theme { .. } => "theme",
            Commands::Preset { .. } => "preset",
            Commands::WebApp { .. } => "web-app",
            Commands::App { .. } => "app",
            Commands::Addon { .. } => "addon",
            Commands::Desktop { .. } => "desktop",
        }
    }
}

/// The add-ons `edel image build --addon` names (M7.2a), found beside the
/// definition and in the `--features` directories, each checked by the
/// rules the definition's own add-ons meet.
fn resolve_addons(
    definition: &Path,
    image: &ImageDef,
    names: &[String],
    dirs: &[PathBuf],
) -> Result<Vec<def::Listed>> {
    if names.is_empty() {
        return Ok(Vec::new());
    }
    let def_dir = definition
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut all = def::feature_dirs(def_dir)?;
    all.extend(dirs.iter().cloned());
    let mut found = def::find_features(&all)?;
    let known: Vec<String> = found.keys().cloned().collect();
    let mut listed: Vec<def::Listed> = Vec::new();
    for name in names {
        let addon = def::take_addon(image, &listed, name, &mut found, &known)?;
        listed.push(addon);
    }
    Ok(listed)
}

fn run(command: Commands) -> Result<()> {
    match command {
        Commands::Image { command } => match command {
            ImageCommands::Build(args) => {
                let BuildArgs {
                    definition,
                    out,
                    extra_files,
                    settings,
                    health_timeout,
                    slot_mib,
                    public_keys,
                    loader_tag,
                    version,
                    channel,
                    apk_cache,
                    repository,
                    apps_from,
                    apps_url,
                    apps,
                    dropped_apps,
                    no_compress,
                    plan,
                    addons,
                    feature_dirs,
                    no_addons,
                } = *args;
                if let Some(id) = apps
                    .iter()
                    .chain(&dropped_apps)
                    .find(|id| !edel::apps::is_flatpak_id(id))
                {
                    anyhow::bail!(
                        "{}",
                        trf(
                            "{id} is not a Flatpak app id, such as org.gnome.TextEditor",
                            &[("id", &format!("{id:?}"))]
                        )
                    );
                }
                if let Some(v) = version.as_deref().filter(|v| !image::is_version(v)) {
                    anyhow::bail!(
                        "{}",
                        trf(
                            "version {version} is not numbers joined by dots, such as 2026.10.3",
                            &[("version", &format!("{v:?}"))]
                        )
                    );
                }
                let mut def = ImageDef::load(&definition)?;
                if no_addons {
                    def.addons.clear();
                }
                let extra_addons = resolve_addons(&definition, &def, &addons, &feature_dirs)?;
                let def_dir = definition.parent().map(PathBuf::from).unwrap_or_default();
                // The fleet's settings files are merged and checked before
                // anything is built, so a plan refuses a bad file too (M7.3).
                let settings = if settings.is_empty() {
                    None
                } else {
                    let mut named = Vec::new();
                    for path in &settings {
                        let text = std::fs::read_to_string(path).with_context(|| {
                            trf(
                                "could not read {path}",
                                &[("path", &path.display().to_string())],
                            )
                        })?;
                        named.push((path.display().to_string(), text));
                    }
                    let merged = edel::fleet::merge(&named)?;
                    let mut problems = settings::check(&merged)?;
                    // A stick that installs itself must leave someone able
                    // to log in, as nobody is at its keyboard (M7.3).
                    if edel::fleet::unattended(&merged).is_ok_and(|asked| asked.is_some())
                        && !edel::fleet::someone_can_log_in(&settings::read(&merged)?.file)
                    {
                        problems.push(format!("users: {}", edel::fleet::nobody_can_log_in()));
                    }
                    if !problems.is_empty() {
                        let paths = settings
                            .iter()
                            .map(|p| p.display().to_string())
                            .collect::<Vec<_>>()
                            .join(", ");
                        anyhow::bail!(
                            "{}\n{}",
                            trf(
                                "the settings files {paths} have problems, so nothing was built; fix these (edel settings check shows them again):",
                                &[("paths", &paths)]
                            ),
                            problems.join("\n")
                        );
                    }
                    Some(merged)
                };
                // apk and mount get absolute paths, so nothing depends on
                // which directory a tool happens to run in.
                let out = if plan {
                    out
                } else {
                    std::fs::create_dir_all(&out)?;
                    std::fs::canonicalize(&out)?
                };
                // apk opens a relative cache directory inside the new root.
                let apk_cache = match apk_cache {
                    Some(cache) if !plan => {
                        std::fs::create_dir_all(&cache)?;
                        Some(std::fs::canonicalize(&cache)?)
                    }
                    other => other,
                };
                let repository = match repository {
                    Some(dir) if !plan => Some(std::fs::canonicalize(&dir).with_context(|| {
                        format!(
                            "{}: no such repository; run sh ci/packages.sh",
                            dir.display()
                        )
                    })?),
                    other => other,
                };
                image::Build {
                    def: &def,
                    def_dir,
                    extra_files,
                    settings,
                    extra_addons,
                    health_timeout,
                    slot_mib,
                    extra_keys: public_keys,
                    loader_tag,
                    version,
                    channel,
                    apk_cache,
                    repository,
                    apps_from: apps_from.unwrap_or_else(|| edel::apps::FLATHUB_REMOTE.to_string()),
                    apps_url,
                    // A test's own list takes the place of both.
                    apps_own: if apps.is_empty() {
                        def.apps_own.clone()
                    } else {
                        Vec::new()
                    },
                    apps: if apps.is_empty() {
                        def.apps.clone()
                    } else {
                        apps
                    },
                    apps_dropped: if dropped_apps.is_empty() {
                        def.apps_dropped.clone()
                    } else {
                        dropped_apps
                    },
                    compress: !no_compress,
                    out,
                    runner: Runner { dry_run: plan },
                }
                .run()
            }
            ImageCommands::Check { definition } => {
                let def = ImageDef::load(&definition)?;
                println!(
                    "{}: ok ({} features, {} packages)",
                    def.stem(),
                    def.features.len(),
                    def.packages.len()
                );
                Ok(())
            }
            ImageCommands::Deps { lists } => deps::deps(&lists),
        },
        Commands::Boot { command } => match command {
            BootCommands::MountData => data::mount_data(),
            BootCommands::Guard => guard::guard(),
            BootCommands::MarkGood => update::mark_good(),
            BootCommands::OwnDisks => {
                boot::load_own_disks();
                Ok(())
            }
            BootCommands::Live => live::live(),
            BootCommands::DefaultApps { now: true } => default_apps::now(),
            BootCommands::DefaultApps { now: false } => default_apps::when_online(),
            BootCommands::Started {
                seconds,
                memory_mib,
            } => edel::slower::started(seconds, memory_mib),
            BootCommands::Leave => leave::leave(),
            BootCommands::Keyring => keyring::boot(),
            BootCommands::Speakers => speaker_boot::speakers(),
            BootCommands::BatteryCare => system_power::battery_care(),
            BootCommands::Cloud => cloud::boot(),
        },
        Commands::Release { command } => match command {
            ReleaseCommands::Keygen { dir, name } => release::keygen(&dir, &name),
            ReleaseCommands::Make {
                version,
                channel,
                base_url,
                out,
                addons,
                downloads,
                images,
            } => release::make(
                &version,
                &channel,
                release::base_fixes_until().as_deref(),
                base_url.as_deref(),
                out.as_deref(),
                &images,
                &addons,
                &downloads,
            )
            .map(|_| ()),
            ReleaseCommands::Sign {
                key,
                expires_in,
                channel,
                version,
                file,
            } => release::sign(&key, &file, expires_in, &release::Want { channel, version }),
            ReleaseCommands::Verify { keys, file } => release::verify(&keys, &file),
        },
        Commands::Update {
            location,
            check,
            toml,
            plan,
            allow_downgrade,
            channel,
            allow_http,
            unsigned,
            automatic,
        } => {
            let accept = release::Accept {
                allow_downgrade,
                channel,
                allow_http,
            };
            if automatic {
                return update::automatic(location, &accept);
            }
            let location = match location {
                Some(location) => location,
                None => {
                    let location = release::default_location(&accept)?;
                    let said = format!(
                        "edel update: {}",
                        trf("checking {location}", &[("location", &location)])
                    );
                    // A script reads standard output, which holds the form alone.
                    if toml {
                        eprintln!("{said}");
                    } else {
                        println!("{said}");
                    }
                    location
                }
            };
            if check {
                release::check(&location, &accept, toml)
            } else {
                // A release that is the running version is no failure:
                // edel update says so and ends well (M8.15).
                // Nor is a release updates.version holds back (M8.41).
                let run = if plan { update::plan } else { update::install };
                let system = run(&location, &accept, unsigned).or_else(|err| {
                    let err = match err.downcast::<release::Held>() {
                        Ok(held) => {
                            println!("edel update: {held}");
                            return Ok(());
                        }
                        Err(err) => err,
                    };
                    let up = err.downcast::<release::UpToDate>()?;
                    println!("edel update: {up}");
                    Ok(())
                });
                // The default apps follow the system, whether or not it had
                // a newer release (M6.2); their failure never hides the
                // system's own result.
                if !unsigned && !plan {
                    if let Err(err) = default_apps::follow() {
                        eprintln!("warning: {err:#}");
                    }
                }
                system
            }
        }
        Commands::Rollback { plan } => update::rollback(plan),
        Commands::FactoryReset { yes, plan } => reset::factory_reset(yes, plan),
        Commands::Backup { command } => match command {
            BackupCommands::Now => backup::now(),
            BackupCommands::List => backup::list(),
            BackupCommands::Restore { path, from } => backup::restore(&path, &from),
            BackupCommands::Forget { path } => backup::forget(&path),
            BackupCommands::Disk { command } => match command {
                BackupDiskCommands::List => backup_disk::list(),
                BackupDiskCommands::Make { device, yes } => backup_disk::make(&device, yes),
                BackupDiskCommands::Forget => backup_disk::forget(),
            },
            BackupCommands::Send { if_due } => backup_disk::send(if_due),
            BackupCommands::Check { if_due } => damage::check(if_due),
            BackupCommands::RestoreMachine { device } => restore_machine::restore_machine(&device),
        },
        Commands::Status { toml } => update::status(toml),
        Commands::Platform { command } => match command {
            PlatformCommands::Status { toml } => update::platform_status(toml),
        },
        Commands::Restart => system_power::run(system_power::Action::Restart),
        Commands::Shutdown => system_power::run(system_power::Action::ShutDown),
        Commands::Suspend => system_power::run(system_power::Action::Suspend),
        Commands::Install {
            unattended: true, ..
        } => installer::unattended(),
        Commands::Power { command } => match command {
            PowerCommands::Profile { name, toml } => system_power::profile(name.as_deref(), toml),
            PowerCommands::ChargeFull => system_power::charge_full(),
        },
        Commands::Install { list: true, .. } => installer::list(),
        Commands::Install {
            find_settings: true,
            ..
        } => installer::find_settings(),
        Commands::Install {
            disk,
            settings,
            plan,
            yes,
            new_password_stdin,
            encrypt,
            no_encrypt,
            protect_files,
            online,
            allow_http,
            ..
        } => {
            let settings = settings
                .as_deref()
                .map(settings_source::local)
                .transpose()?;
            installer::install(
                disk.as_deref(),
                settings.as_ref().map(settings_source::Local::path),
                plan,
                yes,
                new_password_stdin,
                match (encrypt, no_encrypt) {
                    (true, _) => installer::Encrypt::On,
                    (_, true) => installer::Encrypt::Off,
                    _ => installer::Encrypt::Default,
                },
                protect_files,
                online.map(|list| installer::Online {
                    list: Some(list).filter(|list| !list.is_empty()),
                    allow_http,
                }),
            )
        }
        Commands::Report { esp, battery } => report::report(esp, battery),
        Commands::Settings { command } => match command {
            None => {
                machine::pages();
                Ok(())
            }
            Some(SettingsCommands::Get { what, toml }) => machine::get(what.as_deref(), toml),
            Some(SettingsCommands::Set { assignments }) => machine::set(&assignments),
            Some(SettingsCommands::Reset { keys, yes }) => machine::reset(&keys, yes),
            Some(SettingsCommands::Diff { file }) => {
                if machine::diff(file.as_deref())? {
                    edel::exit::now(edel::exit::FAILED);
                }
                Ok(())
            }
            Some(SettingsCommands::Apply { boot }) => machine::apply(boot),
            Some(SettingsCommands::Import { file }) => {
                machine::import(&settings_source::local(&file)?)
            }
            Some(SettingsCommands::Export) => machine::export(),
            Some(SettingsCommands::Check { file: Some(file) }) => {
                check_system_file(&settings_source::local(&file)?)
            }
            Some(SettingsCommands::Check { file: None }) => check_own_files(),
            Some(SettingsCommands::FirstBoot {
                user: Some(user),
                assignments,
                ..
            }) => first_boot::first_person(&user, &assignments),
            Some(SettingsCommands::FirstBoot { .. }) => first_boot::console(),
        },
        Commands::Addon { command } => match command {
            AddonCommands::List { toml } => addons::list(toml),
        },
        Commands::Desktop { command } => desktop::turn(matches!(command, DesktopCommands::On)),
        Commands::Theme { command } => match command {
            ThemeCommands::List { toml } => machine::theme_list(toml),
            ThemeCommands::Save { name } => machine::theme_save(&name),
            ThemeCommands::Delete { name } => machine::theme_delete(&name),
            ThemeCommands::Reset => machine::theme_reset(),
            ThemeCommands::Export { name, file } => machine::theme_export(&name, file.as_deref()),
            ThemeCommands::Import { file } => machine::theme_import(&file),
        },
        Commands::Preset { command } => match command {
            PresetCommands::List { toml } => machine::preset_list(toml),
            PresetCommands::Save { name } => machine::preset_save(&name),
            PresetCommands::Delete { name } => machine::preset_delete(&name),
        },
        Commands::App { command } => {
            let root = users::current() == Some(0);
            match command {
                AppCommands::NotFound { name } => {
                    app_lists::not_found(&name);
                    edel::exit::now(127)
                }
                AppCommands::Find { words, toml } => app_command::find(&words, toml),
                AppCommands::Info { name, toml } => app_command::info(&name, toml),
                AppCommands::Install { names, plan } => app_command::install(&names, plan),
                AppCommands::Remove { names, data, plan } => {
                    app_command::remove(&names, data, plan)
                }
                AppCommands::List { toml } => app_command::list(toml),
                AppCommands::Update { name: None, plan } => app_command::update_all(plan),
                AppCommands::Update {
                    name: Some(name),
                    plan: true,
                } => app_command::plan_update(&name),
                AppCommands::Update {
                    name: Some(name), ..
                } => app_update::update(&app_command::id_of(&name)?, root),
                AppCommands::UndoUpdate { id, plan: true } => {
                    app_update::plan(&app_command::id_of(&id)?)
                }
                AppCommands::UndoUpdate { id, .. } => {
                    app_update::undo(&app_command::id_of(&id)?, root)
                }
                AppCommands::Copy { id } => agent_copy::copy(&id),
                AppCommands::Changes { id, diff } => agent_copy::changes(&id, diff),
                AppCommands::Accept { id } => agent_copy::accept(&id),
                AppCommands::Discard { id } => agent_copy::discard(&id),
                AppCommands::Proposal {
                    id,
                    apply: Some(digest),
                    ..
                } => agent_proposal::apply(&id, &digest),
                AppCommands::Proposal { id, drop: true, .. } => agent_proposal::throw_away(&id),
                AppCommands::Proposal { id, .. } => agent_proposal::show(&id),
            }
        }
        Commands::WebApp { command } => {
            refuse_root()?;
            match command {
                WebAppCommands::Add { url, name } => web_app_add(&url, name.as_deref()),
                WebAppCommands::Remove { name } => web_app_remove(&name),
                WebAppCommands::List { toml } => web_app_list(toml),
            }
        }
    }
}

/// Web apps are the person's own files: run as root, they would be root's,
/// in root's home, so the command refuses (M6.4).
fn refuse_root() -> Result<()> {
    if users::current() == Some(0) {
        bail!(
            "{}",
            i18n::tr(
                "edel web-app writes the files of the person who runs it, and root has no desktop of its own; run it as that person, without doas"
            )
        );
    }
    Ok(())
}

/// `edel web-app add URL [--name NAME]`: the web app is made, and the
/// launcher lists it at once.
fn web_app_add(url: &str, name: Option<&str>) -> Result<()> {
    let app = edel::web_apps::add(url, name)?;
    println!(
        "{}",
        trf(
            "added web app {name} ({id}); it is in the launcher",
            &[("name", &app.name), ("id", &app.id)],
        )
    );
    Ok(())
}

/// `edel web-app remove NAME`: the desktop file and the profile go.
fn web_app_remove(name: &str) -> Result<()> {
    let app = edel::web_apps::remove(name)?;
    println!("{}", trf("removed web app {name}", &[("name", &app.name)]));
    Ok(())
}

/// `edel web-app list`: one line per web app, its name then its website.
fn web_app_list(as_toml: bool) -> Result<()> {
    let apps = edel::web_apps::list();
    if as_toml {
        let web_app = apps
            .into_iter()
            .map(|app| states::WebApp {
                id: app.id,
                name: app.name,
                url: app.url,
            })
            .collect();
        return states::print(&states::WebApps { web_app });
    }
    if apps.is_empty() {
        println!(
            "{}",
            i18n::tr("no web apps yet; make one with edel web-app add URL")
        );
    }
    for app in apps {
        println!("{}  {}", app.name, app.url);
    }
    Ok(())
}

/// `edel settings check` with no file: the person's own file and the
/// machine's, those that exist, so a person who just edited theirs needs
/// no path (the messages audit's row 52). Fails when either has a problem.
fn check_own_files() -> Result<()> {
    let files: Vec<PathBuf> = places::person_settings()
        .into_iter()
        .chain([places::machine_settings()])
        .filter(|path| path.exists())
        .collect();
    if files.is_empty() {
        println!(
            "{}",
            i18n::tr(
                "no settings file yet, so there is nothing to check; every setting is at its default"
            )
        );
        return Ok(());
    }
    let mut failed = None;
    for path in &files {
        let source = settings_source::local(&path.to_string_lossy())?;
        if let Err(e) = check_system_file(&source) {
            eprintln!("edel settings: {e:#}");
            failed = Some(e);
        }
    }
    match failed {
        Some(_) => edel::exit::now(edel::exit::FAILED),
        None => Ok(()),
    }
}

/// `edel settings check FILE`: prints one line per problem and fails when
/// there is any (ADR-008, section 2).
fn check_system_file(source: &settings_source::Local) -> Result<()> {
    let file = source.path();
    let shown = source.shown().to_string();
    let text = std::fs::read_to_string(file)
        .with_context(|| trf("could not read {path}", &[("path", &shown)]))?;
    let mut problems = match settings::check(&text) {
        Ok(problems) => problems,
        Err(e) if e.is::<settings::Mistake>() => return Err(settings::named(e, file, false)),
        Err(e) => return Err(e.context(trf("could not check {path}", &[("path", &shown)]))),
    };
    // On a machine, `[services]` names only features it can switch (M6.10).
    let installed = edel::services::installed();
    if !installed.is_empty() {
        if let Ok(read) = settings::read(&text) {
            problems.extend(edel::services::problems(&read.file.services, &installed));
        }
    }
    if problems.is_empty() {
        println!("{}", trf("{path}: ok", &[("path", &shown)]));
        return Ok(());
    }
    for problem in &problems {
        println!("{problem}");
    }
    bail!("{}", problem_count(&shown, problems.len()))
}

/// The last line of a failed `edel settings check`: how many problems the
/// lines above are, and what to do about them.
fn problem_count(path: &str, count: usize) -> String {
    if count == 1 {
        trf(
            "{path} has 1 problem, listed above; fix it and run edel settings check again",
            &[("path", path)],
        )
    } else {
        trf(
            "{path} has {count} problems, listed above; fix them and run edel settings check again",
            &[("path", path), ("count", &count.to_string())],
        )
    }
}

#[cfg(test)]
mod tests {
    use clap::error::ErrorKind;
    use clap::{CommandFactory, Parser};

    use super::{Cli, Commands, cli_command, failure_line, problem_count, translated};

    /// A failed command prints one line, `edel NAME: ` and then the cause
    /// chain, the most specific last (docs/MESSAGES.md).
    #[test]
    fn a_failure_is_one_line_with_the_commands_prefix() {
        let err = anyhow::anyhow!("No such file or directory (os error 2)")
            .context("could not read /etc/edel/ali.toml");
        assert_eq!(
            failure_line("settings", &err),
            "edel settings: could not read /etc/edel/ali.toml: No such file or directory (os error 2)"
        );
        for (args, name) in [
            (&["edel", "update", "release.toml"][..], "update"),
            (&["edel", "rollback"], "rollback"),
            (&["edel", "status"], "status"),
            (&["edel", "restart"], "restart"),
            (&["edel", "shutdown"], "shutdown"),
            (&["edel", "suspend"], "suspend"),
            (&["edel", "report"], "report"),
            (&["edel", "settings", "export"], "settings"),
            (&["edel", "boot", "guard"], "boot"),
        ] {
            let cli = Cli::try_parse_from(args).unwrap();
            assert_eq!(Commands::name(&cli.command), name);
        }
    }

    #[test]
    fn a_failed_check_counts_its_problems_and_says_what_to_do() {
        let file = "/tmp/ali.toml";
        assert_eq!(
            problem_count(file, 1),
            "/tmp/ali.toml has 1 problem, listed above; fix it and run edel settings check again"
        );
        assert_eq!(
            problem_count(file, 3),
            "/tmp/ali.toml has 3 problems, listed above; fix them and run edel settings check again"
        );
    }

    /// The help lists what people run (ADR-008's easy to use decision);
    /// the boot services' and CI's own commands still work, unlisted.
    #[test]
    fn help_lists_what_people_run() {
        let help = Cli::command().render_help().to_string();
        for shown in [
            "update", "rollback", "status", "restart", "shutdown", "suspend", "install", "report",
            "settings", "image",
        ] {
            assert!(
                help.contains(&format!("  {shown} ")),
                "{shown} missing:\n{help}"
            );
        }
        for hidden in ["boot", "release"] {
            assert!(
                !help.contains(&format!("  {hidden} ")),
                "{hidden} listed:\n{help}"
            );
            let asked = Cli::try_parse_from(["edel", hidden, "--help"]);
            assert!(asked.is_err_and(|e| e.kind() == ErrorKind::DisplayHelp));
        }
    }

    /// Showing first reads plainly (Alimardon's choice): update checks,
    /// install and image build show their plan.
    #[test]
    fn show_first_flags() {
        for args in [
            &["edel", "update", "--check", "release.toml"][..],
            &[
                "edel",
                "install",
                "/dev/sda",
                "--settings",
                "s.toml",
                "--plan",
            ],
            &["edel", "image", "build", "images/edel.toml", "--plan"],
        ] {
            assert!(Cli::try_parse_from(args).is_ok(), "{args:?}");
        }
        let both = Cli::try_parse_from(["edel", "update", "--check", "--unsigned", "slot.img"]);
        assert!(both.is_err());
        // --online's list comes only after =, so a disk after it stays
        // the disk (M8.17b).
        let online = |args: &[&str]| match Cli::try_parse_from(args).unwrap().command {
            Commands::Install { disk, online, .. } => (disk, online),
            _ => unreachable!(),
        };
        assert_eq!(
            online(&["edel", "install", "--online", "/dev/sda"]),
            (Some("/dev/sda".into()), Some(String::new()))
        );
        assert_eq!(
            online(&[
                "edel",
                "install",
                "/dev/sda",
                "--online=https://x/release.toml"
            ]),
            (
                Some("/dev/sda".into()),
                Some("https://x/release.toml".into())
            )
        );
    }

    /// Every help text a person reads from `edel --help`: what clap built
    /// from the doc comments, for the commands and options that are shown.
    fn help_words(cmd: &clap::Command, words: &mut Vec<String>) {
        let mut add = |text: Option<&clap::builder::StyledStr>| {
            if let Some(text) = text.map(ToString::to_string).filter(|t| !t.is_empty()) {
                if !words.contains(&text) {
                    words.push(text);
                }
            }
        };
        add(cmd.get_about());
        add(cmd.get_long_about());
        for arg in cmd.get_arguments().filter(|a| !a.is_hide_set()) {
            add(arg.get_help());
            add(arg.get_long_help());
        }
        for sub in cmd.get_subcommands().filter(|c| !c.is_hide_set()) {
            help_words(sub, words);
        }
    }

    /// `po/edel.pot` lists what the sources mark and what the help says
    /// (the other parts' templates are checked in `edel::i18n`); with
    /// EDEL_WRITE_DOCS set it is written afresh.
    #[test]
    fn i18n_template_of_edel_is_its_source_and_its_help() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut words = edel::i18n::gather(&root, &["crates/edel/src"]);
        let mut help = Vec::new();
        help_words(&cli_command(), &mut help);
        for word in help {
            if !words.contains(&word) {
                words.push(word);
            }
        }
        edel::i18n::check_template(&root, "edel", &words, "crates/edel/src and the help");
    }

    /// In a made-up language the help comes out translated, word for
    /// word, and stays English where the catalogue lacks it.
    #[test]
    fn i18n_help_is_translated_and_falls_back_to_english() {
        let catalogue = edel::i18n::parse_po(
            "msgid \"Go back to the version in the other slot, the one before the last update; it starts at the next restart\"\n\
             msgstr \"xx rollback\"\n\n\
             msgid \"Only check the version RELEASE holds against this one; change nothing\"\n\
             msgstr \"xx check\"\n",
        );
        edel::i18n::with_catalogue(catalogue, || {
            let cmd = translated(cli_command());
            let rollback = cmd.find_subcommand("rollback").unwrap();
            assert_eq!(rollback.get_about().unwrap().to_string(), "xx rollback");
            let update = cmd.find_subcommand("update").unwrap();
            let check = update.get_arguments().find(|a| a.get_id() == "check");
            assert_eq!(check.unwrap().get_help().unwrap().to_string(), "xx check");
            // Not in the catalogue: English.
            let status = cmd.find_subcommand("status").unwrap();
            assert!(
                status
                    .get_about()
                    .unwrap()
                    .to_string()
                    .starts_with("Show whether the machine is up to date")
            );
            // The command reference is written from the English table.
            let english = cli_command();
            let about = english.find_subcommand("rollback").unwrap().get_about();
            assert!(about.unwrap().to_string().starts_with("Go back"));
        });
        // Outside, nothing changes.
        let plain = translated(cli_command());
        let rollback = plain.find_subcommand("rollback").unwrap();
        assert!(
            rollback
                .get_about()
                .unwrap()
                .to_string()
                .starts_with("Go back")
        );
    }

    /// The docs site's command reference (M8.10a), written from this
    /// command table, so the page says what `--help` says.
    const COMMANDS_FILE: &str =
        concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/guide/commands.md");

    /// The page as the repository keeps it: the guide's, under a note for
    /// whoever would edit it.
    fn command_reference() -> String {
        format!(
            "<!-- Written by a cargo test from edel's own command table,\n     \
             crates/edel/src/main.rs; never edit it by hand: change the\n     \
             table and run EDEL_WRITE_DOCS=1 cargo test -p edel command_reference. -->\n\n{}",
            crate::guide::commands()
        )
    }

    #[test]
    fn the_command_reference_is_the_command_table() {
        let reference = command_reference();
        if std::env::var_os("EDEL_WRITE_DOCS").is_some() {
            std::fs::write(COMMANDS_FILE, &reference).unwrap();
        }
        let shipped = std::fs::read_to_string(COMMANDS_FILE).unwrap_or_default();
        assert!(
            shipped == reference,
            "docs/guide/commands.md differs from the command table; run EDEL_WRITE_DOCS=1 cargo test -p edel command_reference"
        );
        assert!(reference.contains("## `edel update [RELEASE] [OPTIONS]`"));
        // clap's own number for a wrong command line is the one the table says.
        let wrong = match Cli::try_parse_from(["edel", "nothing"]) {
            Err(err) => err.exit_code(),
            Ok(_) => 0,
        };
        assert_eq!(wrong, i32::from(edel::exit::USAGE));
        assert!(
            !reference.contains("edel boot"),
            "a hidden command is listed"
        );
    }
}

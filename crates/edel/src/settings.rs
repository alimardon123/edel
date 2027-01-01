//! The settings file: one TOML file that describes a whole machine
//! (ADR-006), named in `edel::places` (ADR-008's same names decision). This is the one parser for it: `edel` today, and the
//! compositor, shell-ui and Settings later, read it with the same code and
//! the same key table, so this module needs no network or signing (ADR-008).
//!
//! Checkers are strict and readers on a machine are lenient (ADR-008,
//! section 2). [`check`] refuses an unknown key, value or format. [`read`]
//! keeps every other key, drops what it cannot use and reports it, because
//! an old slot reads files a newer release wrote and cannot be patched.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use toml::{Table, Value};
use toml_edit::DocumentMut;

use crate::i18n::{n_, tr, trf};
use crate::key_help::{Belongs, DecidedBy, Help};

/// The settings file format this release reads and writes. Once Edel OS is
/// released, a key is never removed or renamed within a format:
/// `tests/keys.txt` lists every key a format has had, and a cargo test
/// holds the structs to it. Until the first release, keys are renamed
/// freely, as nobody runs Edel OS yet (Alimardon, 2026-10-10).
pub const FORMAT: i64 = 1;

/// The most a settings file read for someone else may hold (a download, a
/// file read through doas, or one on a disk somebody plugged in): a whole
/// machine's file is a few kilobytes, so anything near this is the wrong
/// file.
pub const MOST_BYTES: u64 = 1 << 20;

/// One page of the Settings app and the section of the settings file it
/// shows: `edel settings` lists them in this order, and `edel settings get
/// SECTION` shows one in the app's words (ADR-008's same names decision).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub section: &'static str,
    pub title: &'static str,
    /// What the page holds, in a few words
    pub about: &'static str,
    /// The group the page stands under (a `GROUPS` name)
    pub group: &'static str,
    /// Its icon, one of our own (`design/icons`); None for a section the
    /// Settings app has no page for
    pub icon: Option<&'static str>,
    /// The feature it talks to, without which it is hidden (M5.6b)
    pub needs: Option<&'static str>,
}

/// A heading the pages stand under, in the sidebar and in `edel settings`
/// (M5.32b): few pages to a group, so the list reads at a glance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Group {
    /// The word the code and the tests use
    pub name: &'static str,
    /// What the heading says
    pub title: &'static str,
}

/// The groups of the Settings app, in its order; each page names one.
pub const GROUPS: &[Group] = &[
    Group {
        name: "desktop",
        title: n_("Desktop"),
    },
    Group {
        name: "connections",
        title: n_("Connections"),
    },
    Group {
        name: "devices",
        title: n_("Devices"),
    },
    Group {
        name: "personal",
        title: n_("Personal"),
    },
    Group {
        name: "system",
        title: n_("System"),
    },
];

/// The Settings app's pages, in its order (the mockups' order, Alimardon
/// 2026-10-08, and their groups, M5.32b: the page people open most first,
/// the desktop's pages, then the connections, the devices, the person's
/// own and the system's). Every section of the file is one of them, and a
/// page may have no section of the file (Bluetooth, whose state is BlueZ's
/// own). Settings (M5.6) reads the same table.
pub const PAGES: &[Page] = &[
    Page {
        section: "appearance",
        title: n_("Appearance"),
        about: n_("colours, accent, shape, fonts and motion"),
        group: "desktop",
        icon: Some("page-appearance"),
        needs: Some("shell"),
    },
    Page {
        section: "layout",
        title: n_("Layout"),
        about: n_("the preset, tiling and title bars"),
        group: "desktop",
        icon: Some("page-layout"),
        // The layout is the desktop's: no desktop, no Layout page.
        needs: Some("shell"),
    },
    Page {
        section: "panels",
        title: n_("Panels"),
        about: n_("the panels and docks, the tray and the pinned apps"),
        group: "desktop",
        icon: Some("page-panels"),
        // The panels, the workspaces and the look are the desktop's
        // as well (M5.2q): pages of their own beside Layout.
        needs: Some("shell"),
    },
    Page {
        section: "workspaces",
        title: n_("Workspaces"),
        about: n_("how many, their names and the apps that open on each"),
        group: "desktop",
        icon: Some("page-workspaces"),
        needs: Some("shell"),
    },
    Page {
        section: "lock_screen",
        title: n_("Lock screen"),
        about: n_("its look, widgets and wallpaper"),
        group: "desktop",
        icon: Some("page-lock-screen"),
        // The lock screen is shell-ui's look, so the desktop's (M5.10c5c).
        needs: Some("shell"),
    },
    Page {
        // The connections and Wi-Fi passwords are NetworkManager's own
        // state, never in the file (ADR-006, M5.8a); the file holds the
        // device's name.
        section: "network",
        title: n_("Network"),
        about: n_("wired and Wi-Fi connections, and the device's name"),
        group: "connections",
        icon: Some("page-network"),
        // Network talks to NetworkManager through nmcli, Bluetooth to
        // BlueZ through bluetoothctl; no such feature, no page (M5.8a).
        needs: Some("network"),
    },
    Page {
        // BlueZ's own state, like Sound's: no key, and `edel settings get
        // bluetooth` says so (M5.8a).
        section: "bluetooth",
        title: n_("Bluetooth"),
        about: n_("pairing and connecting headphones, mice and other devices"),
        group: "connections",
        icon: Some("page-bluetooth"),
        needs: Some("bluetooth"),
    },
    Page {
        section: "displays",
        title: n_("Displays"),
        about: n_("each screen's place, scale and resolution"),
        group: "devices",
        icon: Some("page-displays"),
        // The screens are the compositor's too.
        needs: Some("shell"),
    },
    Page {
        // The sound system's own state, not a section of the file: the
        // volume and the chosen devices are WirePlumber's (M5.7b). The one
        // key is low latency (M7.6b); `edel settings get sound` says so.
        section: "sound",
        title: n_("Sound"),
        about: n_("the output and input devices, their volume, and low latency"),
        group: "devices",
        icon: Some("page-sound"),
        // Sound talks to PipeWire through wpctl; no sound feature, no page.
        needs: Some("sound"),
    },
    Page {
        section: "power",
        title: n_("Power"),
        about: n_("the lid, the power button and the screen lock"),
        group: "devices",
        icon: Some("page-power"),
        // Power talks to UPower through upower (M5.8b).
        needs: Some("power"),
    },
    Page {
        // Banners and the notification centre are shell-ui's (M5.9b).
        section: "notifications",
        title: n_("Notifications"),
        about: n_("banners and do not disturb"),
        group: "personal",
        icon: Some("page-notifications"),
        // Notifications are shell-ui's, so the desktop's (M5.9b).
        needs: Some("shell"),
    },
    Page {
        section: "shortcuts",
        title: n_("Shortcuts"),
        about: n_("the keys for each action"),
        group: "personal",
        icon: Some("page-shortcuts"),
        needs: None,
    },
    Page {
        section: "region",
        title: n_("Region"),
        about: n_("language, keyboard and time zone"),
        group: "personal",
        icon: Some("page-region"),
        needs: None,
    },
    Page {
        section: "default_apps",
        title: n_("Default apps"),
        about: n_("the browser, files, editor, terminal and mail"),
        group: "personal",
        icon: Some("page-default-apps"),
        needs: None,
    },
    Page {
        section: "startup",
        title: n_("Startup"),
        about: n_("apps that start after login"),
        group: "personal",
        icon: Some("page-startup"),
        needs: None,
    },
    Page {
        section: "apps",
        title: n_("Apps"),
        about: n_("what each app may use"),
        group: "personal",
        icon: Some("page-apps"),
        needs: None,
    },
    Page {
        // Where apps may find this computer (M6.14c).
        section: "location",
        title: n_("Location"),
        about: n_("where apps may find this computer"),
        group: "personal",
        icon: Some("page-location"),
        // Where apps may find this computer (M6.14c): the person's switch
        // and the machine's city and online lookup, shown where the
        // location feature is.
        needs: Some("location"),
    },
    Page {
        section: "addons",
        title: n_("Add-ons"),
        about: n_("signed extras to the system"),
        group: "system",
        icon: Some("page-addons"),
        needs: None,
    },
    Page {
        section: "services",
        title: n_("Services"),
        about: n_("optional services, on or off"),
        group: "system",
        // The app has no page of the services yet.
        icon: None,
        needs: None,
    },
    Page {
        section: "users",
        title: n_("Users"),
        about: n_("the people who log in, and their ssh keys"),
        group: "system",
        icon: Some("page-users"),
        needs: None,
    },
    Page {
        section: "backup",
        title: n_("Backup"),
        about: n_("your files' history, to bring back a file or folder"),
        group: "system",
        icon: Some("page-backup"),
        needs: None,
    },
    Page {
        section: "updates",
        title: n_("Updates"),
        about: n_("when updates are installed"),
        group: "system",
        icon: Some("page-updates"),
        needs: None,
    },
    Page {
        section: "system",
        title: n_("System"),
        about: n_("developer mode and profiles"),
        group: "system",
        icon: Some("page-system"),
        needs: None,
    },
];

/// Whether the settings file has no key under `section`, as a page such as
/// Bluetooth has none (M5.7b).
pub fn no_keys(section: &str) -> bool {
    !KEYS
        .iter()
        .any(|k| k.path.split('.').next() == Some(section))
}

/// The page holding `section`.
pub fn page(section: &str) -> Option<&'static Page> {
    PAGES.iter().find(|p| p.section == section)
}

/// Sections with no page of their own, each shown on another section's
/// page (`themes` on Appearance, `clipboard` on Shortcuts).
pub const SHOWN_ON: &[(&str, &str)] = &[
    ("themes", "appearance"),
    ("presets", "layout"),
    ("clipboard", "shortcuts"),
    ("desktop", "appearance"),
];

/// The page a settings key is shown on: its section's page, or the page
/// its section is shown on ([`SHOWN_ON`]).
pub fn page_of(key: &str) -> Option<&'static Page> {
    let section = key.split('.').next()?;
    let section = SHOWN_ON
        .iter()
        .find(|(from, _)| *from == section)
        .map_or(section, |(_, page)| page);
    page(section)
}

/// What a key's value must be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text in quotes
    Text,
    /// `true` or `false`
    Flag,
    /// A list of texts
    Texts,
    /// A whole number, 0 or more
    Whole,
    /// A number such as `1.25`
    Number,
    /// Two whole numbers, `[x, y]`
    Pair,
    /// One of these texts
    OneOf(&'static [&'static str]),
    /// One of these whole numbers
    WholeOf(&'static [i64]),
    /// A whole number from the first to the last, both included
    /// (M5.2i, the workspace count)
    WholeFromTo(i64, i64),
    /// A hostname: letters, digits and hyphens, up to 63
    Hostname,
    /// A login shell: an absolute path with no `:` and no control
    /// characters, which `/etc/passwd` could not hold
    Shell,
    /// Keys for a shortcut, such as `"Super+Q"`, or `""` for none
    /// ([`crate::shortcuts::parse`])
    Keys,
    /// Panels, as a preset's `[[panels]]` (M5.4e,
    /// [`crate::presets::check_panels`])
    Panels,
    /// The lock screen's widgets, as `[[lock_screen.widgets]]` tables
    /// ([`crate::lock_screen::check`], M5.10c5)
    LockParts,
    /// The desktop's widgets, as `[[appearance.widgets]]` tables: only the
    /// clock and the date stand there ([`crate::lock_screen::check_desktop`],
    /// M8.21 part 21j1)
    DesktopWidgets,
    /// A screen's resolution, `WIDTHxHEIGHT` such as `"1920x1080"`
    Resolution,
    /// Keyboard layouts as xkb names them, such as `"us,ru"` or
    /// `"de(nodeadkeys)"` ([`crate::keyboard::normalize`], M5.21)
    Keyboard,
    /// A time zone tzdata names, such as `Europe/Berlin`, checked against the
    /// zone files when the machine has them ([`crate::timezones::known_in`])
    TimeZone,
    /// A list of Flatpak app ids, such as `["io.mpv.Mpv"]`
    /// ([`crate::apps::is_flatpak_id`], M6.1)
    AppIds,
    /// A list of add-on names, such as `["fonts-cjk"]`: feature names
    /// ([`crate::features::is_name`], M7.2a)
    Addons,
    /// A list of profile names, such as `["gaming"]`, each checked against
    /// the release's profiles by [`crate::profiles::problems`] (M7.6)
    Profiles,
    /// What the profiles named should not bring, such as
    /// `["com.valvesoftware.Steam"]`: each a Flatpak app id or an add-on
    /// name ([`crate::profiles::applied`], M7.6c)
    Without,
    /// A list of host names, such as `["pool.ntp.org"]`: dot-separated
    /// names of letters, digits and hyphens, at most [`MOST_HOSTS`]
    /// (M1.13)
    Hosts,
    /// A release channel's name, such as `"stable"` ([`is_channel`], M5.8c)
    Channel,
    /// A release version, such as `"2027.10.1"`
    /// ([`crate::version::is_version`], M8.41)
    Version,
    /// Hours of the day in local time, such as `"02:00-04:00"`, which may
    /// pass midnight ([`hours`], M7.5)
    Hours,
    /// An xcursor theme's folder name, one this machine has under
    /// [`crate::places::ICON_THEME_DIRS`] (M5.12b5, [`cursor_themes`])
    CursorTheme,
    /// An icon theme's folder name, one this machine has under
    /// [`crate::places::ICON_THEME_DIRS`] with an `index.theme` that makes
    /// an icon theme (M8.21 part g, [`icon_themes`])
    IconTheme,
    /// Apps and the workspace each opens on, such as `{ "org.mozilla.firefox" = 2 }` (M5.2l)
    AppWorkspaces,
    /// Apps and the keys that open each, such as `{ "org.gnome.Calculator" = "Super+C" }`
    /// ([`crate::shortcuts::app_entry`], M8.115)
    AppKeys,
    /// Flatpak apps and one of these choices each, such as
    /// `{ "org.gnome.Snapshot" = "never" }` ([`crate::app_permissions`], M6.14a)
    AppChoices(&'static [&'static str]),
    /// Flatpak apps and one folder in the home each, such as
    /// `{ "io.github.qwersyk.Newelle" = "~/Projects" }`
    /// ([`crate::app_permissions::folder_ok`], M8.89)
    AppFolder,
    /// A wallpaper: a wallpaper's name such as `"hills"`, a picture's
    /// path, a colour `"#rrggbb"` or `"none"` ([`crate::wallpapers`],
    /// M5.10c4b)
    Wallpaper,
    /// A lock screen's look: a built-in look's name or one of the file's
    /// own `[lock_screen.looks]`, checked against the file by [`check`] and
    /// [`set`] (M5.10c5c)
    LockLook,
    /// A lock screen's wallpaper, as [`crate::lock_screen::parse_background`]
    /// reads it (M5.10c5c)
    LockBackground,
    /// The person's own looks, as `[lock_screen.looks.NAME]` tables
    /// ([`crate::lock_screen::check_looks`], M5.10c5c)
    LockLooks,
    /// An accent: one of the release's named accents, `wallpaper`, or a
    /// colour `#rrggbb` ([`crate::tokens::is_accent`], M5.12b1)
    Accent,
    /// A colour, `#rrggbb` or `#rrggbbaa` (M5.12b1)
    Colour,
    /// A theme's name: a built-in theme's or one of the file's own
    /// `[themes]`, checked against the file by [`check`] and [`set`]
    /// (M5.12b6a)
    Theme,
    /// The person's pictures on top of the theme in use: a list of
    /// wallpaper references, each as `appearance.wallpaper` takes it, at
    /// most [`crate::themes::MOST_PICTURES`], none twice (M5.12b6, part c2)
    Pictures,
    /// A person's own theme, as a `[themes.NAME]` table: its title, its
    /// pictures and the appearance values it sets ([`crate::themes`],
    /// M5.12b6a)
    OwnTheme,
    /// A layout preset's name: a built-in preset's, or one of the file's own
    /// `[presets]`, checked against the file by [`crate::presets::problems`]
    /// (M5.17)
    Preset,
    /// A person's own layout preset, as a `[presets.NAME]` table: the built-in
    /// preset it starts from and the `[layout]` keys it sets ([`crate::presets`],
    /// M5.17)
    OwnPreset,
    /// One wallpaper per workspace, in order: each entry a wallpaper as
    /// `appearance.wallpaper` takes it, or `""` for Appearance's
    /// (M5.12b5, `workspaces.wallpapers`)
    WallpaperList,
}

/// The most host names a [`Kind::Hosts`] list holds.
pub const MOST_HOSTS: usize = 4;

/// One key of the settings file. `*` in a path stands for any name, such as a
/// user or an output.
#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub path: &'static str,
    pub kind: Kind,
    /// Whether this release acts on the key. Keys that later steps fill in
    /// are parsed now, so adding them is not a format bump; `check` refuses
    /// them with "not supported yet" and the boot apply skips them.
    pub supported: bool,
    /// What the key means, its default and who decides it (M6.11), which
    /// `edel settings get` and the generated docs show.
    pub about: Help,
}

const fn now(path: &'static str, kind: Kind, about: Help) -> Key {
    Key {
        path,
        kind,
        supported: true,
        about,
    }
}

const fn later(path: &'static str, kind: Kind, about: Help) -> Key {
    Key {
        path,
        kind,
        supported: false,
        about,
    }
}

/// The layout presets (ADR-002).
pub const PRESETS: &[&str] = &[
    "classic",
    "mac-like",
    "windows-like",
    "hive",
    "zen",
    "tablet",
    "phone",
];

/// Every key of format 1. Append only; `tests/keys.txt` must list each one.
pub const KEYS: &[Key] = &[
    later(
        "system.variant",
        Kind::OneOf(&["container", "server", "desktop", "phone"]),
        Help {
            help: n_(
                "What kind of system this is: a container, a server, a desktop or a phone; this release does not act on it yet.",
            ),
            default: "the image's",
            from: DecidedBy::Image,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "system.developer_mode",
        Kind::Flag,
        Help {
            help: n_(
                "Developer mode, which lets people change the system's own parts, such as its kernel; off unless a person turns it on.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "system.profiles",
        Kind::Profiles,
        Help {
            help: n_(
                "Ready-made sets of apps and add-ons for one kind of work, such as gaming. What you set yourself always comes first.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "users.*.admin",
        Kind::Flag,
        Help {
            help: n_("Whether this person is an administrator, who may change the whole machine."),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "users.*.ssh_keys",
        Kind::Texts,
        Help {
            help: n_(
                "The public keys that may log in to this person's account over ssh, one line each.",
            ),
            default: "the file as it is",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "users.*.login_shell",
        Kind::Shell,
        Help {
            help: n_(
                "The program this person's login starts, given as a full path such as /bin/ash.",
            ),
            default: r#""/bin/sh""#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "network.hostname",
        Kind::Hostname,
        Help {
            help: n_(
                "The name this computer has on the network: letters, digits and hyphens, up to 63.",
            ),
            default: r#""edel""#,
            from: DecidedBy::Image,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The language people read the desktop in (M5.24a): a catalogue's
    // name, such as `de` or `pt_BR`; English without it.
    now(
        "region.language",
        Kind::Text,
        Help {
            help: n_(
                "The language the desktop's own words and Settings are shown in, such as de or pt_BR.",
            ),
            default: "English",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "region.keyboard",
        Kind::Keyboard,
        Help {
            help: n_(
                "The keyboard layouts, up to four, such as us or us,ru; Super+Space goes to the next one.",
            ),
            default: r#""us""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The key repeat and Num Lock (M8.64): how long a held key waits and
    // how often it repeats, and whether Num Lock is on at login.
    now(
        "region.repeat_delay",
        Kind::WholeFromTo(150, 2000),
        Help {
            help: n_("How long a held key waits before it repeats, in milliseconds."),
            default: "600",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "region.repeat_rate",
        Kind::WholeFromTo(0, 100),
        Help {
            help: n_("How many times a second a held key repeats; 0 stops repeating."),
            default: "25",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "region.num_lock",
        Kind::Flag,
        Help {
            help: n_("Whether Num Lock is on after logging in."),
            default: "on, except on a laptop's own screen",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "region.timezone",
        Kind::TimeZone,
        Help {
            help: n_("The time zone the clock shows, such as Europe/London."),
            default: r#""UTC""#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The servers the clock is set from (M1.13); `pool.ntp.org` without.
    now(
        "region.time_servers",
        Kind::Hosts,
        Help {
            help: n_(
                "The servers the clock is set from, one to four host names, such as pool.ntp.org.",
            ),
            default: r#"["pool.ntp.org"]"#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "layout.preset",
        Kind::Preset,
        Help {
            help: n_(
                "The layout preset that arranges the panel, windows and workspaces, such as classic, mac-like or zen.",
            ),
            default: r#""classic""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "layout.tiling",
        Kind::Flag,
        Help {
            help: n_(
                "Whether windows tile across the screen (true) or float freely (false); the preset decides when this is missing.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "layout.title_bars",
        Kind::OneOf(&["always", "floating-only", "never"]),
        Help {
            help: n_(
                "Where windows get a title bar: always, only on floating windows, or never (Zen has none).",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    later(
        "layout.device_type",
        Kind::OneOf(&["desktop", "tablet", "phone"]),
        Help {
            help: n_(
                "What kind of device this is: a desktop, a tablet or a phone; this release does not act on it yet.",
            ),
            default: "detected",
            from: DecidedBy::Hardware,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "layout.window_buttons",
        Kind::OneOf(&["left", "right"]),
        Help {
            help: n_(
                "The side of each title bar where close, minimize and maximize sit: left or right.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Each title bar button shown or hidden (M5.18a).
    now(
        "layout.close_button",
        Kind::Flag,
        Help {
            help: n_(
                "Whether each title bar shows its close button; Super+Q closes a window whether or not it shows.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "layout.minimize_button",
        Kind::Flag,
        Help {
            help: n_("Whether each title bar shows its minimize button."),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "layout.maximize_button",
        Kind::Flag,
        Help {
            help: n_(
                "Whether each title bar shows its maximize button; a hidden button's room goes to the title.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // How tiling lays windows out (M5.16a, scroll M5.16c, full M9.4b).
    now(
        "layout.tiling_style",
        Kind::OneOf(&["stack", "split", "scroll", "full"]),
        Help {
            help: n_(
                "How tiling lays windows out: stack, split (as Hyprland tiles), scroll (as niri tiles) or full (one window at a time, as on a phone).",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The app menu's shape (M8.110e).
    now(
        "layout.app_menu",
        Kind::OneOf(&["classic", "centred", "large"]),
        Help {
            help: n_(
                "The app menu's shape: classic (at the menu button), centred (in the panel's middle) or large (in the middle of the screen).",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // What the app menu shows under the favourites (M8.110d).
    now(
        "layout.recent_files",
        Kind::Flag,
        Help {
            help: n_("Whether the app menu shows the files changed last."),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The Panels page (M5.2q): the panels in place of the preset's
    // (M5.4e), the tray's apps kept in the panel by their item's Id, the
    // rest behind its arrow (M5.9g), and the apps the apps widget pins, in
    // order, by id or role (M5.31d).
    now(
        "panels.list",
        Kind::Panels,
        Help {
            help: n_(
                "The panels along the screen's edges, each with its widgets, in place of the preset's.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "panels.tray",
        Kind::Texts,
        Help {
            help: n_(
                "The tray apps kept in the panel, by their tray id; the other apps wait behind the tray's arrow.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "panels.pinned",
        Kind::Texts,
        Help {
            help: n_(
                "The apps the apps widget pins, in order, by app id or role such as browser; \"NAME: APP, APP\" is a folder of apps.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "panels.favourites",
        Kind::Texts,
        Help {
            help: n_(
                "The app menu's favourites, in order, by app id or role such as browser; \"NAME: APP, APP\" is a folder of apps.",
            ),
            default: "the pinned apps",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The Workspaces page (M5.2q): their count, whether empty ones come
    // and go (M5.2i), whether each screen shows its own (M5.2k), their
    // names, the first workspace's first, and the apps that always open on
    // their own (M5.2l).
    now(
        "workspaces.count",
        Kind::WholeFromTo(1, crate::presets::MOST_WORKSPACES as i64),
        Help {
            help: n_(
                "How many workspaces there are, from 1 to 9, one for each of Super+1 to Super+9.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "workspaces.dynamic",
        Kind::Flag,
        Help {
            help: n_("Whether empty workspaces come and go, so the count follows the windows."),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "workspaces.per_screen",
        Kind::Flag,
        Help {
            help: n_(
                "Whether each screen shows its own workspace, so Super+1 to Super+9 switch only the screen under the pointer.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "workspaces.names",
        Kind::Texts,
        Help {
            help: n_(
                "The names of the workspaces, the first one's first; an empty text leaves a workspace as its number.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // One wallpaper per workspace (M5.12b5): `""` is Appearance's.
    now(
        WORKSPACE_WALLPAPERS,
        Kind::WallpaperList,
        Help {
            help: n_(
                "A wallpaper for each workspace, the first one's first; an empty text uses Appearance's wallpaper.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "workspaces.apps",
        Kind::AppWorkspaces,
        Help {
            help: n_(
                "The apps that always open on one workspace, by app id and number, such as Firefox on 2.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The side of the screen the overview's strip of workspaces lies on
    // (M5.2j-b); the windows take the rest.
    now(
        "workspaces.overview_strip",
        Kind::OneOf(&["left", "right", "top", "bottom"]),
        Help {
            help: n_(
                "The side of the screen where the workspace overview's strip lies: left, right, top or bottom.",
            ),
            default: r#""left""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "displays.*.position",
        Kind::Pair,
        Help {
            help: n_("Where this screen sits among the others, as [x, y] in whole numbers."),
            default: "each screen's own",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.places.*",
        Kind::Pair,
        Help {
            help: n_(
                "Where this screen sits, as [x, y], when the screens named, joined by +, are the ones connected.",
            ),
            default: "its position",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.scale",
        Kind::Number,
        Help {
            help: n_("How big things are on this screen, such as 1.25 for 125 percent."),
            default: "each screen's own",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.resolution",
        Kind::Resolution,
        Help {
            help: n_("The resolution of this screen as WIDTHxHEIGHT, such as 1920x1080."),
            default: "each screen's own",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.refresh_rate",
        Kind::Number,
        Help {
            help: n_("How many times a second this screen redraws, such as 60."),
            default: "the resolution's best",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.enabled",
        Kind::Flag,
        Help {
            help: n_("Whether this screen is on; a screen that is off shows nothing."),
            default: "true",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "displays.*.rotation",
        Kind::WholeOf(&[0, 90, 180, 270]),
        Help {
            help: n_("How far this screen's picture is turned: 0, 90, 180 or 270 degrees."),
            default: "0",
            from: DecidedBy::Hardware,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The theme in use (M5.12b6a): a built-in theme's name or one of the
    // file's own `[themes]`; the theme's values apply under the ones here.
    now(
        "appearance.theme",
        Kind::Theme,
        Help {
            help: n_(
                "The theme in use: a built-in one (edel, aurora, earth or ocean) or one of your own.",
            ),
            default: r#""edel""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.wallpaper",
        Kind::Wallpaper,
        Help {
            help: n_(
                "The wallpaper behind the windows: a name such as hills, a picture's path, a colour or none.",
            ),
            default: r#""hills""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // What lies behind the windows in dark mode, when it differs from
    // `appearance.wallpaper` (M5.10c4d): a person's own pair is two paths.
    now(
        "appearance.wallpaper_dark",
        Kind::Wallpaper,
        Help {
            help: n_("The wallpaper for dark mode, when it differs from the light one."),
            default: "the wallpaper's",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The person's pictures on top of the theme in use (M5.12b6, part c2):
    // references as `appearance.wallpaper` takes them, never copies.
    now(
        "appearance.pictures",
        Kind::Pictures,
        Help {
            help: n_(
                "The pictures of the theme in use, shown on top of its own; at most 32, none twice.",
            ),
            default: "the theme's",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The panel's workspace switcher: its look, how many numbers show at
    // once and what the strip's ends show where more lie (M5.2m, on the
    // Appearance page since M5.2q).
    now(
        "appearance.switcher_look",
        Kind::OneOf(&["numbers", "button"]),
        Help {
            help: n_(
                "How the workspace switcher looks: round numbers, or a button with a line for each workspace.",
            ),
            default: r#""numbers""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.switcher_shown",
        Kind::WholeFromTo(1, crate::presets::MOST_WORKSPACES as i64),
        Help {
            help: n_("How many workspace numbers the switcher shows at once, from 1 to 9."),
            default: "3",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.switcher_ends",
        Kind::OneOf(&["fade", "arrows", "counts"]),
        Help {
            help: n_(
                "What the switcher's ends show when more workspaces lie beyond them: fade, arrows or counts.",
            ),
            default: r#""arrows""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.mode",
        Kind::OneOf(&["light", "dark", "auto"]),
        Help {
            help: n_(
                "Light or dark colours for title bars, panels and apps; auto is dark from sunset to sunrise at Location's place, else light.",
            ),
            default: r#""auto""#,
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The high-contrast look (M6.9): strong edges and the plainest colours in
    // both schemes, laid over every colour the person chose; absent is normal.
    now(
        "appearance.contrast",
        Kind::OneOf(&["normal", "high"]),
        Help {
            help: n_(
                "High contrast gives strong edges and plain colours in both schemes; normal is the usual look.",
            ),
            default: r#""normal""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.accent",
        Kind::Accent,
        Help {
            help: n_(
                "The accent colour for the shown workspace, buttons and marks: a named accent, wallpaper, or a colour.",
            ),
            default: r#""blue""#,
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // A person's own colours (M5.12b1): any colour token by name, in both
    // schemes, or the light or the dark scheme's alone on top.
    now(
        "appearance.colours.*",
        Kind::Colour,
        Help {
            help: n_("One colour of the look, by its token name, in both schemes."),
            default: "the token's",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.colours.light.*",
        Kind::Colour,
        Help {
            help: n_("One colour of the light scheme alone, over the colours both schemes share."),
            default: "the token's",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.colours.dark.*",
        Kind::Colour,
        Help {
            help: n_("One colour of the dark scheme alone, over the colours both schemes share."),
            default: "the token's",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The windows' shape (M5.12b2): the corners, the gaps between tiled
    // windows and at the screen's edge (when it differs), the border, the
    // title bar's height and the panels' opacity, each in its range.
    now(
        "appearance.radius",
        Kind::WholeFromTo(0, 24),
        Help {
            help: n_(
                "The corner radius of windows, in logical pixels from 0 to 24; 0 makes every corner square.",
            ),
            default: "the token size.radius_window",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.gaps",
        Kind::WholeFromTo(0, 64),
        Help {
            help: n_("The gap between tiled windows, in logical pixels from 0 to 64."),
            default: "the token size.gap",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.gaps_outer",
        Kind::WholeFromTo(0, 64),
        Help {
            help: n_(
                "The gap between tiled windows and the screen's edge, in logical pixels from 0 to 64.",
            ),
            default: "the token size.gap_outer",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.border_width",
        Kind::WholeFromTo(0, 10),
        Help {
            help: n_(
                "The border round each window with a title bar, in logical pixels from 0 to 10.",
            ),
            default: "the token size.border",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.title_bar_height",
        Kind::WholeFromTo(24, 48),
        Help {
            help: n_("The height of each title bar, in logical pixels from 24 to 48."),
            default: "the token size.title_bar",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.panel_opacity",
        Kind::WholeFromTo(20, 100),
        Help {
            help: n_("How solid the panels are, in percent from 20 to 100."),
            default: "the token size.panel_opacity",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The windows' depth (M5.12b3): the opacity of the focused window and of
    // the others, and the shadow's blur and darkness, each in its range.
    now(
        "appearance.window_opacity",
        Kind::WholeFromTo(20, 100),
        Help {
            help: n_("How solid the focused window is, in percent from 20 to 100."),
            default: "the token size.window_opacity",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.window_opacity_unfocused",
        Kind::WholeFromTo(20, 100),
        Help {
            help: n_("How solid every other window is, in percent from 20 to 100."),
            default: "the token size.window_opacity_unfocused",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.shadow_size",
        Kind::WholeFromTo(0, 64),
        Help {
            help: n_(
                "How far the shadow under each window spreads, in logical pixels from 0 to 64; 0 is none.",
            ),
            default: "the token size.shadow_blur",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.shadow_darkness",
        Kind::WholeFromTo(0, 100),
        Help {
            help: n_("How dark the shadow under each window is, in percent from 0 to 100."),
            default: "the alpha of colour.shadow",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The glass behind see-through panels (M5.12b3): how strongly the
    // wallpaper blurs there, 0 showing it sharp.
    now(
        "appearance.blur",
        Kind::WholeFromTo(0, 100),
        Help {
            help: n_(
                "How strongly the wallpaper blurs behind see-through panels, in percent; 0 shows it sharp.",
            ),
            default: "the token size.blur",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The glass (M8.21 part 21m): how the shell's surfaces are drawn and
    // their colour.
    now(
        "appearance.glass",
        Kind::OneOf(&["glass", "tinted", "solid"]),
        Help {
            help: n_(
                "How the shell's surfaces are drawn: frosted glass over a blur, a tint without the blur, or solid.",
            ),
            default: r#""glass""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.glass_colour",
        Kind::OneOf(&["neutral", "accent", "wallpaper"]),
        Help {
            help: n_(
                "What colour the glass takes: the release's grey, the accent colour, or the wallpaper's own colour.",
            ),
            default: r#""neutral""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The text (M5.12b5): the interface and monospace fonts by family name,
    // and every text size in percent of the release's.
    now(
        FONT,
        Kind::Text,
        Help {
            help: n_("The font for the interface's text, by its family name."),
            default: r#""Inter Variable""#,
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        MONOSPACE_FONT,
        Kind::Text,
        Help {
            help: n_("The font apps use for code and terminals, by its family name."),
            default: r#""Noto Sans Mono""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        TEXT_SIZE,
        Kind::WholeFromTo(80, 150),
        Help {
            help: n_("How big every text is, in percent of the release's size, from 80 to 150."),
            default: "100",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The pointer and the icons (M5.12b5 part A, M8.21 part g): the
    // cursor's size in logical pixels, its theme, the apps' icon theme, and
    // the icons' size in percent.
    now(
        CURSOR_SIZE,
        Kind::WholeFromTo(16, 96),
        Help {
            help: n_("The pointer's height in logical pixels, from 16 to 96."),
            default: "24",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        CURSOR_THEME,
        Kind::CursorTheme,
        Help {
            help: n_(
                "The pointer's theme, by the folder name of an installed cursor theme; default is the drawn arrow.",
            ),
            default: r#""default""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        ICON_THEME,
        Kind::IconTheme,
        Help {
            help: n_(
                "The apps' icon theme, by the folder name of an installed icon theme; the panel and apps draw app icons from it, and the shell's own icons stay Edel's.",
            ),
            default: r#""Edel""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        ICON_SIZE,
        Kind::WholeFromTo(75, 150),
        Help {
            help: n_(
                "How big the icons in the panel and the bar are, in percent of the release's, from 75 to 150.",
            ),
            default: "100",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.animations",
        Kind::OneOf(&["full", "reduced", "off"]),
        Help {
            help: n_("How much things move: full, reduced (fades only) or off."),
            default: r#""full""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // How fast everything moves, as a share of the release's speed (M5.12b4):
    // 200 halves every length, 50 doubles it. The curve is a feel: each
    // names the curve every kind of animation (windows, workspaces, popups)
    // follows (M8.21 part 21e); there are no per-kind keys, as one preset
    // is simpler and every kind still follows it.
    now(
        "appearance.animation_speed",
        Kind::WholeFromTo(25, 400),
        Help {
            help: n_(
                "How fast things move, in percent of the release's speed, from 25 to 400; 200 is twice as fast.",
            ),
            default: "100",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "appearance.animation_curve",
        Kind::OneOf(CURVES),
        Help {
            help: n_(
                "How animations feel: smooth, snappy (quicker) or springy (windows and pop-ups overshoot a little).",
            ),
            default: r#""smooth""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The desktop's widgets (M8.21 part 21j1): absent is none.
    now(
        crate::lock_screen::DESKTOP_WIDGETS,
        Kind::DesktopWidgets,
        Help {
            help: n_(
                "The widgets on the desktop, over the wallpaper and under the windows, and where each one stands, as a list of tables.",
            ),
            default: "none",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Whether the desktop shows the files on it (M8.51): the preset decides
    // when the key is missing, and the Desktop group's switch shows it.
    now(
        DESKTOP_FILES,
        Kind::Flag,
        Help {
            help: n_(
                "Whether the desktop shows the files on it; the preset decides when this is missing.",
            ),
            default: "the preset's",
            from: DecidedBy::Preset,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // How big the desktop's icons are (M8.51).
    now(
        DESKTOP_ICON_SIZE,
        Kind::OneOf(&["small", "normal", "large"]),
        Help {
            help: n_("How big the desktop's icons are: small, normal or large."),
            default: r#""normal""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The lock and login screens' widgets, each placed by an anchor and an
    // offset (M5.10c5); absent is the classic arrangement.
    now(
        "lock_screen.widgets",
        Kind::LockParts,
        Help {
            help: n_(
                "The widgets on the lock and login screens and where each one stands, as a list of tables.",
            ),
            default: "the look's",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The look that picks every widget and the wallpaper at once (M5.10c5c),
    // the wallpaper behind them, whether the count of unread notifications
    // shows, and the person's own looks made by Save as.
    now(
        "lock_screen.look",
        Kind::LockLook,
        Help {
            help: n_(
                "The look of the lock and login screens: classic, magazine, minimal or one of your own.",
            ),
            default: r#""classic""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "lock_screen.wallpaper",
        Kind::LockBackground,
        Help {
            help: n_(
                "What lies behind the lock screen's widgets: the backdrop, the desktop wallpaper blurred or sharp, a colour or a picture.",
            ),
            default: "the look's",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // How much the wallpaper is darkened, in percent (M5.10c7g): absent is
    // the look's own, else the background's default.
    now(
        "lock_screen.dim",
        Kind::WholeFromTo(0, crate::lock_screen::MOST_DIM as i64),
        Help {
            help: n_(
                "How much the lock screen's wallpaper is darkened, in percent from 0 to 80, so the words read.",
            ),
            default: "30, or 40 for a sharp wallpaper or picture",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "lock_screen.notifications",
        Kind::OneOf(crate::lock_screen::NOTIFICATIONS),
        Help {
            help: n_(
                "Whether the lock screen shows how many notifications are unread: count, or none to hide it.",
            ),
            default: r#""count""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "lock_screen.looks",
        Kind::LockLooks,
        Help {
            help: n_(
                "Your own lock screen looks, each with its widgets and wallpaper, chosen by name.",
            ),
            default: "none",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The person's own themes (M5.12b6a), each a table of pictures and
    // appearance values, checked as a whole by `normalize`.
    now(
        "themes.*",
        Kind::OwnTheme,
        Help {
            help: n_(
                "One of your own themes: its title, its pictures and the appearance values it sets.",
            ),
            default: "none",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The person's own layout presets (M5.17), each a table of `[layout]`'s keys
    // and the built-in preset it starts from.
    now(
        "presets.*",
        Kind::OwnPreset,
        Help {
            help: n_(
                "One of your own layout presets: the built-in preset it starts from and the layout keys it sets.",
            ),
            default: "none",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "shortcuts.apps",
        Kind::AppKeys,
        Help {
            help: n_(
                "The apps your own shortcuts open, by app id and keys, such as the calculator on Super+C.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "shortcuts.*",
        Kind::Keys,
        Help {
            help: n_(
                "The keys for one action, such as Super+X, or empty for none; the Shortcuts page lists the actions.",
            ),
            default: "each action's own keys, docs/SHORTCUTS.md",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        CLIPBOARD_HISTORY,
        Kind::Flag,
        Help {
            help: n_(
                "Keeps the last texts and pictures you copied, in memory only, for Super+V; false keeps nothing.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "default_apps.browser",
        Kind::Text,
        Help {
            help: n_(
                "The app that opens web pages and web links, by its desktop file id without .desktop.",
            ),
            default: "the first installed browser",
            from: DecidedBy::Image,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "default_apps.files",
        Kind::Text,
        Help {
            help: n_("The app that opens folders, by its desktop file id without .desktop."),
            default: "the first installed file manager",
            from: DecidedBy::Image,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "default_apps.editor",
        Kind::Text,
        Help {
            help: n_(
                "The app that opens plain text files, by its desktop file id without .desktop.",
            ),
            default: "the first installed editor",
            from: DecidedBy::Image,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "default_apps.terminal",
        Kind::Text,
        Help {
            help: n_(
                "The app the terminal shortcut opens, by its desktop file id without .desktop.",
            ),
            default: "the first installed terminal, else foot",
            from: DecidedBy::Image,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "default_apps.mail",
        Kind::Text,
        Help {
            help: n_(
                "The app that opens mail and mail links, by its desktop file id without .desktop.",
            ),
            default: "the first installed mail app",
            from: DecidedBy::Image,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "startup.apps",
        Kind::Texts,
        Help {
            help: n_(
                "The apps that start once the desktop is on screen, in the order listed, by desktop file id.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        LID_CLOSE,
        Kind::OneOf(&["suspend", "lock", "nothing", "poweroff"]),
        Help {
            help: n_(
                "What closing the lid does: suspend (locking first), lock, nothing or power off; nothing happens while two or more screens are lit.",
            ),
            default: LID_CLOSE_DEFAULT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        LOCK_AFTER_MINUTES,
        Kind::WholeFromTo(0, 1440),
        Help {
            help: n_("How many minutes without input before the screen locks, 0 for never."),
            default: LOCK_AFTER_MINUTES_DEFAULT_TEXT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        SCREEN_OFF_MINUTES,
        Kind::WholeFromTo(0, 1440),
        Help {
            help: n_(
                "Minutes without use before the screens turn off; the backlight dims 30 seconds before. 0 never turns them off.",
            ),
            default: SCREEN_OFF_MINUTES_DEFAULT_TEXT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        SLEEP_AFTER_MINUTES,
        Kind::WholeFromTo(0, 1440),
        Help {
            help: n_(
                "Minutes without use on battery before the computer sleeps. 0 never sleeps on its own.",
            ),
            default: SLEEP_AFTER_MINUTES_DEFAULT_TEXT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        POWER_BUTTON,
        Kind::OneOf(&["suspend", "poweroff", "ask", "nothing"]),
        Help {
            help: n_(
                "What the power button does: suspend (the screen locks first), power off, ask (the screen locks and its power menu opens) or nothing.",
            ),
            default: POWER_BUTTON_DEFAULT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        ON_BATTERY,
        Kind::OneOf(&["power-saver", "balanced", "performance"]),
        Help {
            help: n_(
                "How hard the machine works on battery: power-saver, balanced or performance; plugged in, it is balanced, or performance when chosen here.",
            ),
            default: ON_BATTERY_DEFAULT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        SAVER,
        Kind::OneOf(&["auto", "on", "off"]),
        Help {
            help: n_(
                "Battery saver: auto turns it on at 20 percent or less on battery, on keeps it on, off never; it lightens effects and runs power-saver.",
            ),
            default: SAVER_DEFAULT,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        GAME_MODE,
        Kind::OneOf(&["plugged-in", "always", "off"]),
        Help {
            help: n_(
                "When a fullscreen game gets variable refresh: plugged-in (or with no battery), always or off; Super+G turns it on or off until you log out.",
            ),
            default: GAME_MODE_DEFAULT,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        BATTERY_CARE,
        Kind::Flag,
        Help {
            help: n_(
                "Stop charging at 80 percent where the laptop offers a limit, so the battery keeps more of its health over the years.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "services.*",
        Kind::Flag,
        Help {
            help: n_(
                "Turns one switchable feature, such as ssh or bluetooth, on or off by its name.",
            ),
            default: "the image's",
            from: DecidedBy::Image,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The release lists `edel update` takes (M3.8); absent, the image's.
    now(
        "updates.channel",
        Kind::Channel,
        Help {
            help: n_(
                "The release channel whose updates this machine takes, such as stable or preview.",
            ),
            default: "the image's",
            from: DecidedBy::Image,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The one hold (M8.41): the running version's branch is kept, its
    // fixes still taken, until its fixes end.
    now(
        "updates.version",
        Kind::Version,
        Help {
            help: n_(
                "The version to stay on, such as 2027.10.1: edel update takes its fixes but no newer branch until this version's fixes end.",
            ),
            default: "follows the channel",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "backup.disk",
        Kind::Text,
        Help {
            help: n_(
                "The backup disk this machine sends its files' history to, by its encryption UUID; edel backup disk make sets it.",
            ),
            default: "no disk",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "updates.automatic",
        Kind::OneOf(&["off", "check", "install", "install-and-restart"]),
        Help {
            help: n_(
                "Whether updates are checked, installed, or installed and restarted by themselves, once an hour; a machine with a screen only says a restart is due.",
            ),
            default: "off",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "updates.restart_window",
        Kind::Hours,
        Help {
            help: n_(
                "The hours when an update may restart the machine by itself, in local time, such as 02:00-04:00; without it, any hour.",
            ),
            default: "any hour",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "apps.installed",
        Kind::AppIds,
        Help {
            help: n_(
                "The apps installed for each administrator, by app id such as io.mpv.Mpv; from our own store where it has the app, else Flathub.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // What each app may use (M6.14a), the person's, laid onto Flatpak's
    // own state by shell-ui.
    now(
        "apps.camera",
        Kind::AppChoices(crate::app_permissions::CAMERA_CHOICES),
        Help {
            help: n_(
                "Which apps may use the camera, by Flatpak app id: allow, ask every time or never.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.microphone",
        Kind::AppChoices(crate::app_permissions::ALLOW_OR_NEVER),
        Help {
            help: n_("Which apps may use the microphone, by Flatpak app id: allow or never."),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.screenshots",
        Kind::AppChoices(crate::app_permissions::ALLOW_OR_NEVER),
        Help {
            help: n_(
                "Which apps may take a screenshot without asking, by Flatpak app id: allow or never.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.notifications",
        Kind::AppChoices(crate::app_permissions::ALLOW_OR_NEVER),
        Help {
            help: n_("Which apps may show notifications, by Flatpak app id: allow or never."),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.files",
        Kind::AppChoices(crate::app_permissions::FILES_CHOICES),
        Help {
            help: n_(
                "Which apps reach your files by themselves (allow) or only the ones you pick (ask), by Flatpak app id; an AI agent asks unless allowed.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.folder",
        Kind::AppFolder,
        Help {
            help: n_(
                "The one folder in your home an AI agent works on as its own copy, by app id, such as \"~/Projects\"; edel app accept puts its changes in place.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.keys",
        Kind::AppChoices(crate::app_permissions::ALLOW_OR_NEVER),
        Help {
            help: n_(
                "Which apps may use the keys your SSH and GPG agents hold, by Flatpak app id: allow or never; an AI agent never unless allowed.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "apps.logins",
        Kind::AppChoices(crate::app_permissions::ALLOW_OR_NEVER),
        Help {
            help: n_(
                "Which apps may read your saved logins, by Flatpak app id: allow or never; an AI agent never unless allowed, its own logins stay its own.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "addons.installed",
        Kind::Addons,
        Help {
            help: n_(
                "The add-ons this machine has, by name; apply fetches one added, installs its apps now and starts it at the next restart; each is in edel addon list.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // Banners stay away while the notification list still fills (M5.9b).
    now(
        "notifications.do_not_disturb",
        Kind::Flag,
        Help {
            help: n_(
                "Whether banners stay away; notifications still arrive and are listed in the notification centre.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Where banners appear (M5.9j): by the status area, or a corner or the
    // top's middle.
    now(
        "notifications.position",
        Kind::OneOf(&[
            "auto",
            "top-right",
            "top-left",
            "bottom-right",
            "bottom-left",
            "top",
        ]),
        Help {
            help: n_(
                "Where banners appear: by the status area, in a corner, or at the top's middle.",
            ),
            default: r#""auto""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // What the notifications button shows while some are unread (M5.9k).
    now(
        "notifications.badge",
        Kind::OneOf(&["dot", "count", "none"]),
        Help {
            help: n_(
                "What the notifications button shows while some are unread: a dot, the count, or nothing.",
            ),
            default: r#""dot""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Where the notification list opens (M5.9l): hung on the button that
    // opened it, or a sheet along the left or the right side.
    now(
        "notifications.list",
        Kind::OneOf(&["button", "left", "right"]),
        Help {
            help: n_(
                "Where the notification list opens: hung on its button, or as a sheet on the left or right.",
            ),
            default: r#""button""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The Task Manager's View menu (M8.109).
    now(
        "task_manager.category_order",
        Kind::OneOf(&["name", "processor", "memory", "disk", "network", "graphics"]),
        Help {
            help: n_(
                "What the Task Manager sorts each category by when it opens: the name, or the largest use of the processor, memory, disk, network or graphics first.",
            ),
            default: r#""processor""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "task_manager.category_totals",
        Kind::Flag,
        Help {
            help: n_(
                "Whether the Task Manager shows beside each category's name what the category uses together.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "task_manager.tiles_sort_the_list",
        Kind::Flag,
        Help {
            help: n_(
                "Whether a click on one of the Task Manager's tiles also sorts its list by what the tile shows.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Our files app's home page (M10.29), chosen in its own menus.
    now(
        "files.home_recent",
        Kind::Flag,
        Help {
            help: n_("Whether the home page of our files app shows the files you used last."),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "files.home_folders",
        Kind::Flag,
        Help {
            help: n_("Whether the home page of our files app shows your folders."),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "files.home_disks",
        Kind::Flag,
        Help {
            help: n_(
                "Whether the home page of our files app shows the disks and servers with the room on them.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The terminal's settings (M8.117), chosen in its own menus.
    now(
        "terminal.text_size",
        Kind::WholeFromTo(8, 32),
        Help {
            help: n_("The size of the terminal's text, in logical pixels from 8 to 32."),
            default: "the token size.text",
            from: DecidedBy::Token,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.colours",
        Kind::OneOf(&[
            "desktop",
            "dark",
            "tokyo-night",
            "catppuccin",
            "solarized",
            "gruvbox",
            "dracula",
            "nord",
        ]),
        Help {
            help: n_(
                "The terminal's colours: the desktop's own, its dark ones always, or a well-known set, light or dark as the desktop is where it has both.",
            ),
            default: r#""desktop""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.cursor",
        Kind::OneOf(&["block", "bar", "underline"]),
        Help {
            help: n_("The shape of the terminal's cursor."),
            default: r#""block""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.coloured_prompt",
        Kind::Flag,
        Help {
            help: n_(
                "Whether the terminal's prompt is a coloured bar with your name, the folder and the Git branch; a prompt of your own stays as it is.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.status_line",
        Kind::Flag,
        Help {
            help: n_(
                "Whether the line at the bottom of the terminal says the folder, the Git branch and how the last command ended.",
            ),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.opacity",
        Kind::WholeFromTo(50, 100),
        Help {
            help: n_(
                "How solid the terminal's background is, in percent from 50 to 100; below 100 what is behind it shows through.",
            ),
            default: "100",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "terminal.copy_on_select",
        Kind::Flag,
        Help {
            help: n_("Whether selecting text in the terminal copies it at once."),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // The input method for typing languages a keyboard has no keys for
    // (M6.8): fcitx5, started with the session; absent or none runs none.
    now(
        "region.input_method",
        Kind::OneOf(&["none", "fcitx5"]),
        Help {
            help: n_(
                "The input method for typing languages a keyboard has no keys for: fcitx5 or none.",
            ),
            default: r#""none""#,
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // What apps may know of this computer's place (M6.14c): each app's
    // choice, then the person's switch, the machine's place and its
    // online lookup.
    now(
        "apps.location",
        Kind::AppChoices(crate::app_permissions::CAMERA_CHOICES),
        Help {
            help: n_(
                "Which apps may know where this computer is, by Flatpak app id: allow, ask every time or never.",
            ),
            default: "{}",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    // Location (M6.14c): the person's switch, the machine's place and its
    // online lookup.
    now(
        "location.enabled",
        Kind::Flag,
        Help {
            help: n_("Off gives every app nothing, whatever each app may use."),
            default: "true",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
    now(
        "location.place",
        Kind::TimeZone,
        Help {
            help: n_("The city apps are told, named by its time zone, such as Asia/Tashkent."),
            default: "the time zone's city",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "location.online",
        Kind::Flag,
        Help {
            help: n_(
                "Find the place from nearby Wi-Fi networks through BeaconDB, a community service, which is sent their hardware addresses.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // The stick that installs itself (M7.3): read by `edel install --unattended` only.
    now(
        "install.disk",
        Kind::Text,
        Help {
            help: n_(
                "The disk a stick installs itself on: auto, the one fixed disk large enough, or a /dev/disk/by-id/ name.",
            ),
            default: r#""auto""#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "install.erase",
        Kind::OneOf(&["empty-only", "yes"]),
        Help {
            help: n_(
                "Whether an unattended install erases only an empty disk, or any disk after a ten second countdown.",
            ),
            default: r#""empty-only""#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    now(
        "install.then",
        Kind::OneOf(&["poweroff", "reboot"]),
        Help {
            help: n_(
                "What the machine does once a stick has installed itself: power off or restart.",
            ),
            default: r#""poweroff""#,
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // What the profiles named leave out (M7.6c): written by `-=` and `+=`
    // on a list a profile adds to, never by hand.
    now(
        "system.profiles_without",
        Kind::Without,
        Help {
            help: n_(
                "The apps and add-ons the profiles should not bring, which taking one out with -= writes and adding it again with += takes off.",
            ),
            default: "[]",
            from: DecidedBy::Release,
            belongs: Belongs::Device,
            retired: None,
        },
    ),
    // Sound with little delay, for music and recording (M7.6b): the
    // compositor links the low-latency PipeWire file in while it is on.
    now(
        LOW_LATENCY,
        Kind::Flag,
        Help {
            help: n_(
                "Sound arrives within about 5 ms, for music and recording, at a little more power while it plays; it applies from the next login.",
            ),
            default: "false",
            from: DecidedBy::Release,
            belongs: Belongs::Person,
            retired: None,
        },
    ),
];

/// A whole machine. Every key is optional: an absent key means the release
/// decides (ADR-008, section 3), so nothing here has a default of its own.
/// Each section is a page of the Settings app ([`PAGES`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsFile {
    pub format: i64,
    #[serde(default, skip_serializing_if = "is_default")]
    pub layout: Layout,
    #[serde(default, skip_serializing_if = "is_default")]
    pub panels: Panels,
    #[serde(default, skip_serializing_if = "is_default")]
    pub workspaces: Workspaces,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub displays: BTreeMap<String, Display>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub sound: Sound,
    #[serde(default, skip_serializing_if = "is_default")]
    pub appearance: Appearance,
    #[serde(default, skip_serializing_if = "is_default")]
    pub lock_screen: LockScreen,
    /// The person's own themes, each a `[themes.NAME]` table (M5.12b6a)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub themes: BTreeMap<String, OwnTheme>,
    /// The person's own layout presets, each a `[presets.NAME]` table (M5.17)
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub presets: BTreeMap<String, OwnPreset>,
    /// Action name to keys, such as `close_window = "Super+Q"`, and the apps
    /// their own keys open (M8.115)
    #[serde(default, skip_serializing_if = "is_default")]
    pub shortcuts: crate::shortcuts::Written,
    /// The clipboard history (M7.13), whether shell-ui keeps what was copied
    #[serde(default, skip_serializing_if = "is_default")]
    pub clipboard: Clipboard,
    #[serde(default, skip_serializing_if = "is_default")]
    pub region: Region,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub users: BTreeMap<String, User>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub network: Network,
    #[serde(default, skip_serializing_if = "is_default")]
    pub default_apps: DefaultApps,
    #[serde(default, skip_serializing_if = "is_default")]
    pub startup: Startup,
    #[serde(default, skip_serializing_if = "is_default")]
    pub power: Power,
    #[serde(default, skip_serializing_if = "is_default")]
    pub notifications: Notifications,
    /// The desktop's files and icons (M8.51)
    #[serde(default, skip_serializing_if = "is_default")]
    pub desktop: Desktop,
    #[serde(default, skip_serializing_if = "is_default")]
    pub task_manager: TaskManager,
    /// Our files app's home page (M10.29), chosen in its own menus
    #[serde(default, skip_serializing_if = "is_default")]
    pub files: Files,
    /// The terminal's settings (M8.117), chosen in the terminal's own menus
    #[serde(default, skip_serializing_if = "is_default")]
    pub terminal: Terminal,
    #[serde(default, skip_serializing_if = "is_default")]
    pub location: Location,
    /// Feature name to on or off, such as `ssh = false`
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub services: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub updates: Updates,
    #[serde(default, skip_serializing_if = "is_default")]
    pub backup: Backup,
    #[serde(default, skip_serializing_if = "is_default")]
    pub apps: Apps,
    #[serde(default, skip_serializing_if = "is_default")]
    pub addons: Addons,
    #[serde(default, skip_serializing_if = "is_default")]
    pub system: System,
    /// The `[install]` table: a stick that installs itself (M7.3)
    #[serde(default, skip_serializing_if = "is_default")]
    pub install: Install,
}

impl Default for SettingsFile {
    /// A file in this release's format with every key absent.
    fn default() -> Self {
        SettingsFile {
            format: FORMAT,
            layout: Layout::default(),
            panels: Panels::default(),
            workspaces: Workspaces::default(),
            displays: BTreeMap::new(),
            sound: Sound::default(),
            appearance: Appearance::default(),
            lock_screen: LockScreen::default(),
            themes: BTreeMap::new(),
            presets: BTreeMap::new(),
            shortcuts: crate::shortcuts::Written::default(),
            clipboard: Clipboard::default(),
            region: Region::default(),
            users: BTreeMap::new(),
            network: Network::default(),
            default_apps: DefaultApps::default(),
            startup: Startup::default(),
            power: Power::default(),
            notifications: Notifications::default(),
            task_manager: TaskManager::default(),
            files: Files::default(),
            terminal: Terminal::default(),
            desktop: Desktop::default(),
            location: Location::default(),
            services: BTreeMap::new(),
            updates: Updates::default(),
            backup: Backup::default(),
            apps: Apps::default(),
            addons: Addons::default(),
            system: System::default(),
            install: Install::default(),
        }
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// The System page: what kind of system this is, developer mode
/// (ADR-007) and profiles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct System {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub developer_mode: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<String>>,
    /// What the profiles named should not bring (M7.6c)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles_without: Option<Vec<String>>,
}

/// One person on the Users page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct User {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub admin: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssh_keys: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_shell: Option<String>,
}

/// The Network page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Network {
    /// The row "Device name (hostname)"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hostname: Option<String>,
}

/// The Region page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Region {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    /// Host names the clock is set from (M1.13); absent is `pool.ntp.org`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_servers: Option<Vec<String>>,
    /// The input method, `fcitx5` or `none` (M6.8); absent runs none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_method: Option<String>,
    /// How long a held key waits before it repeats, in milliseconds
    /// (M8.64); absent is 600 ([`crate::keyboard::REPEAT_DELAY_MS`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat_delay: Option<u32>,
    /// How many times a second a held key repeats (M8.64); absent is 25,
    /// and 0 stops repeating ([`crate::keyboard::REPEAT_RATE`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repeat_rate: Option<u32>,
    /// Whether Num Lock is on at login (M8.64); absent is on, except on a
    /// laptop's own screen (the compositor decides).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_lock: Option<bool>,
}

/// The Layout page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiling: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_bars: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    /// The title bar buttons' side (M5.4b); absent is the preset's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_buttons: Option<String>,
    /// Whether every title bar shows its close, minimize and maximize
    /// buttons (M5.18a); absent shows each.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub close_button: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimize_button: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximize_button: Option<bool>,
    /// How tiling lays windows out (M5.16a); absent is `stack`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiling_style: Option<String>,
    /// The app menu's shape (M8.110e); absent is the preset's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_menu: Option<String>,
    /// Whether the app menu shows the files changed last (M8.110d); absent
    /// shows them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent_files: Option<bool>,
}

/// One of the person's own layout presets (M5.17): a `[presets.NAME]` table,
/// the built-in preset it starts from (`preset`, absent is Classic) and the
/// `[layout]` keys it sets, as the table's own keys. The keys a reader
/// applies are [`Layout`]'s, checked the same way ([`crate::presets`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnPreset {
    #[serde(default = "own_preset_base")]
    pub preset: String,
    #[serde(flatten)]
    pub layout: Layout,
}

fn own_preset_base() -> String {
    crate::presets::DEFAULT.to_string()
}

/// The Panels page (M5.2q).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Panels {
    /// The panels in place of the preset's (M5.4e); absent is the
    /// preset's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<Vec<crate::presets::Panel>>,
    /// The tray's apps kept in the panel, by their item's `Id`, in the
    /// panel's order; absent keeps none in the panel, so every app waits
    /// behind the tray's arrow (M5.9g).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tray: Option<Vec<String>>,
    /// The apps the apps widget pins, in order, each an app's id or a role
    /// such as `terminal` (M5.31d); absent is the layout preset's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<Vec<String>>,
    /// The favourites of the app menu, in order, each an app's id or a role
    /// such as `terminal` (M8.110); absent is the apps pinned to the panel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub favourites: Option<Vec<String>>,
}

/// The Workspaces page (M5.2q).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Workspaces {
    /// How many workspaces, 1 to the preset's most (M5.2i); absent is the
    /// preset's count. Dynamic workspaces ignore it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    /// Whether an empty workspace always waits at the end and other empty
    /// ones close (M5.2i); absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dynamic: Option<bool>,
    /// Whether each screen shows its own workspace, so Super+1 to Super+9
    /// switch only the screen the pointer is on, instead of every screen
    /// switching together (M5.2k); absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub per_screen: Option<bool>,
    /// The workspaces' names, the first workspace's first, an empty text
    /// meaning no name (M5.2i).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    /// The wallpaper of each workspace, the first workspace's first, each
    /// as `appearance.wallpaper` takes it and `""` for Appearance's
    /// (M5.12b5); absent is Appearance's for every workspace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpapers: Option<Vec<String>>,
    /// Apps that always open on their own workspace, each app's id and
    /// the workspace's number from 1 (M5.2l); absent opens every app on
    /// the workspace in use.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apps: Option<BTreeMap<String, i64>>,
    /// The side of the screen the overview's strip of workspaces lies on,
    /// `left`, `right`, `top` or `bottom` (M5.2j-b); absent is
    /// [`OVERVIEW_STRIP_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview_strip: Option<String>,
}

/// One screen on the Displays page, by its connector's name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Display {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[i64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f64>,
    /// `WIDTHxHEIGHT`, such as `1920x1080`; absent is the screen's own
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution: Option<String>,
    /// In Hz, such as `60` or `59.94`; absent is the resolution's best
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<u32>,
    /// Where this screen sits when a given set of screens is connected
    /// (M8.57c), by [`display_set`]'s name of the set; over `position`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<String, [i64; 2]>,
}

/// The name `[displays.NAME]` gives a screen that tells who made it
/// (M8.57c): its maker, model and serial number from its EDID, joined by
/// `-`, with every character but letters, digits and `_` made `_`, so the
/// name is a bare TOML key and one word in `edel settings set`. The same
/// monitor has the same name on every machine and every port; a screen
/// without an EDID is named by its connector, such as `eDP-1`.
pub fn display_key(make: &str, model: &str, serial: &str) -> String {
    [make, model, serial]
        .iter()
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("-")
}

/// The name of a set of connected screens, by their `[displays]` names
/// (M8.57c): sorted and joined by `+`, so the same screens make the same
/// name whatever order they light in.
pub fn display_set<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut names: Vec<&str> = names.into_iter().collect();
    names.sort_unstable();
    names.dedup();
    names.join("+")
}

/// A screen's keys (M8.57c): those under its EDID name `key` over those
/// under its `connector`'s, key by key, so a file written before monitors
/// had names still applies, and a change made since under the name wins.
pub fn display_for(
    displays: &BTreeMap<String, Display>,
    key: Option<&str>,
    connector: &str,
) -> Option<Display> {
    let named = key.and_then(|k| displays.get(k));
    let port = displays.get(connector);
    let (top, under) = match (named, port) {
        (None, None) => return None,
        (Some(one), None) | (None, Some(one)) => return Some(one.clone()),
        (Some(top), Some(under)) => (top, under),
    };
    let mut places = under.places.clone();
    places.extend(top.places.clone());
    Some(Display {
        position: top.position.or(under.position),
        scale: top.scale.or(under.scale),
        resolution: top.resolution.clone().or_else(|| under.resolution.clone()),
        refresh_rate: top.refresh_rate.or(under.refresh_rate),
        enabled: top.enabled.or(under.enabled),
        rotation: top.rotation.or(under.rotation),
        places,
    })
}

impl Display {
    /// Where the screen sits in `set` (M8.57c): its place in that set,
    /// else its one `position`.
    pub fn place_in(&self, set: &str) -> Option<[i64; 2]> {
        self.places.get(set).copied().or(self.position)
    }

    /// The mode to ask the screen for, `WIDTHxHEIGHT` or
    /// `WIDTHxHEIGHT@HZ`, from the resolution and the refresh rate.
    pub fn mode(&self) -> Option<String> {
        let resolution = self.resolution.as_deref()?;
        Some(match self.refresh_rate {
            Some(hz) => format!("{resolution}@{hz}"),
            None => resolution.to_string(),
        })
    }
}

/// The Appearance page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Appearance {
    /// The theme in use (M5.12b6a): a built-in theme's name, or one of the
    /// file's own `[themes]`; absent is the release's own, `edel`. The
    /// values the theme sets apply under the ones written here
    /// ([`crate::themes::themed`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// What lies behind the windows in dark mode, when it differs from
    /// `wallpaper`: a person's own pair is two paths (M5.10c4d).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wallpaper_dark: Option<String>,
    /// The person's pictures on top of the theme in use, as references
    /// (M5.12b6, part c2): a wallpaper's name, a picture's path or a colour,
    /// each as `wallpaper` takes it. Absent is the theme's own list, and an
    /// empty list shows no picture ([`crate::themes::pictures_of`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pictures: Option<Vec<String>>,
    /// Light, dark or automatic
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// `normal` or `high` (M6.9): high contrast lays the high-contrast colours
    /// of `design/tokens.toml` over every colour, in both schemes; absent is
    /// normal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accent: Option<String>,
    /// A person's own colours, any colour token by name (M5.12b1); absent
    /// is the release's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colours: Option<Colours>,
    /// The windows' corner radius in logical pixels, 0 to 24 (M5.12b2); the
    /// other corners scale with it. Absent is the release's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub radius: Option<u32>,
    /// The gap between tiled windows, logical pixels, 0 to 64 (M5.12b2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps: Option<u32>,
    /// The gap between tiled windows and the screen's edge, 0 to 64 (M5.12b2);
    /// absent is `gaps`' value.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps_outer: Option<u32>,
    /// The border round each window with a title bar, 0 to 10 logical pixels
    /// (M5.12b2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_width: Option<u32>,
    /// The title bar's height, 24 to 48 logical pixels (M5.12b2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title_bar_height: Option<u32>,
    /// The panels' opacity in percent, 20 to 100 (M5.12b2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub panel_opacity: Option<u32>,
    /// The focused window's opacity in percent, 20 to 100, its title bar and
    /// border with it (M5.12b3); absent is 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_opacity: Option<u32>,
    /// Every other window's opacity in percent, 20 to 100 (M5.12b3); absent
    /// is 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_opacity_unfocused: Option<u32>,
    /// The shadow's blur in logical pixels, 0 to 64 (M5.12b3); 0 draws no
    /// shadow. Absent is the release's 24.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow_size: Option<u32>,
    /// The shadow's darkness in percent, 0 to 100, in both schemes (M5.12b3);
    /// absent is the scheme's own colour.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow_darkness: Option<u32>,
    /// How strongly the wallpaper blurs behind see-through panels, 0 to 100
    /// (M5.12b3); 0 shows it sharp. Absent is the release's 50.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blur: Option<u32>,
    /// The interface font's family (M5.12b5); absent is the tokens' own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// The monospace font's family (M5.12b5); absent is
    /// [`crate::tokens::MONOSPACE`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub monospace_font: Option<String>,
    /// Every text size in percent, 80 to 150 (M5.12b5); absent is 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_size: Option<u32>,
    /// The cursor's height in logical pixels, 16 to 96 (M5.12b5 part A);
    /// absent is [`CURSOR_SIZE_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_size: Option<u32>,
    /// The cursor's xcursor theme (M5.12b5 part A); absent is
    /// [`CURSOR_THEME_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor_theme: Option<String>,
    /// The apps' icon theme (M8.21 part g); absent is [`ICON_THEME_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_theme: Option<String>,
    /// The icons' size in percent, 75 to 150 (M5.12b5 part A); absent is
    /// [`ICON_SIZE_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<u32>,
    /// Full, reduced or off
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animations: Option<String>,
    /// How fast things move, percent of the release's speed (M5.12b4); absent
    /// is 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_speed: Option<u32>,
    /// How each animation eases, `smooth`, `snappy` or `springy` (M5.12b4);
    /// absent is smooth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animation_curve: Option<String>,
    /// The workspace switcher's look, `numbers` or `button` (M5.2m); absent
    /// is [`SWITCHER_LOOK_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switcher_look: Option<String>,
    /// How many workspaces the switcher shows at once, 1 to the preset's
    /// most (M5.2m); absent is [`SWITCHER_SHOWN_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switcher_shown: Option<u32>,
    /// What the switcher's strip shows where more workspaces lie: `fade`,
    /// `arrows` or `counts` (M5.2m); absent is [`SWITCHER_ENDS_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub switcher_ends: Option<String>,
    /// How the shell's surfaces are drawn, `glass`, `tinted` or `solid`
    /// (M8.21 part 21m); absent is [`GLASS_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass: Option<String>,
    /// The glass's colour, `neutral`, `accent` or `wallpaper` (M8.21 part
    /// 21m); absent is [`GLASS_COLOUR_DEFAULT`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub glass_colour: Option<String>,
    /// The desktop's widgets (M8.21 part 21j1): absent is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widgets: Option<Vec<crate::lock_screen::Placed>>,
}

/// A person's own colours (M5.12b1): any colour token by name, for both
/// schemes, and the light and dark scheme's own on top of them. The shared
/// names are the flattened table, so `[appearance.colours]` holds
/// `panel = "#1e1e2e"` and `[appearance.colours.dark]` holds the dark one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Colours {
    #[serde(flatten)]
    pub both: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub light: Option<BTreeMap<String, String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dark: Option<BTreeMap<String, String>>,
}

/// One of the person's own themes (M5.12b6a): a `[themes.NAME]` table, its
/// pictures and the appearance values it sets, as the keys of the table
/// itself (`accent = "wallpaper"`, `[themes.NAME.colours]`). A built-in
/// theme is read the same way from its file ([`crate::themes`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnTheme {
    /// Shown instead of the name made readable; absent is that name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The wallpapers of the theme, each as `appearance.wallpaper` takes it;
    /// a copy is never made, so a line here is the picture.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    #[serde(flatten)]
    pub values: Appearance,
}

/// The person's colours over the machine's (M5.12b1): each colour name
/// the person sets wins, the others stay the machine's, in `both`, `light`
/// and `dark` alike. None when neither file sets colours. A thin wrapper
/// over [`Layers`], which lays the colour tables by name.
pub fn colours_over(machine: Option<&Colours>, person: Option<&Colours>) -> Option<Colours> {
    let file = |colours: Option<&Colours>| SettingsFile {
        appearance: Appearance {
            colours: colours.cloned(),
            ..Appearance::default()
        },
        ..SettingsFile::default()
    };
    Layers::of(Some(&file(machine)), Some(&file(person)))
        .merged()
        .appearance
        .colours
        .clone()
}

/// The six keys of the windows' shape (M5.12b2), each a whole number in its
/// key table range ([`whole_range`]).
pub const SHAPE_KEYS: &[&str] = &[
    "appearance.radius",
    "appearance.gaps",
    "appearance.gaps_outer",
    "appearance.border_width",
    "appearance.title_bar_height",
    "appearance.panel_opacity",
];

/// The five keys of the windows' depth (M5.12b3), each a whole number in its
/// key table range: the focused and the other windows' opacity, the shadow's
/// blur and darkness, and the glass behind see-through panels. Not in
/// [`SHAPE_KEYS`], whose grid Settings draws for the six shape keys alone.
pub const DEPTH_KEYS: &[&str] = &[
    "appearance.window_opacity",
    "appearance.window_opacity_unfocused",
    "appearance.shadow_size",
    "appearance.shadow_darkness",
    "appearance.blur",
];

/// The interface font's family, as fontconfig names it (M5.12b5).
pub const FONT: &str = "appearance.font";
/// The font apps use for code and terminals (M5.12b5); absent is
/// [`crate::tokens::MONOSPACE`].
pub const MONOSPACE_FONT: &str = "appearance.monospace_font";
/// Every text size in percent of the release's, 80 to 150 (M5.12b5).
pub const TEXT_SIZE: &str = "appearance.text_size";
/// The cursor's height in logical pixels, 16 to 96; absent is
/// [`CURSOR_SIZE_DEFAULT`] (M5.12b5 part A).
pub const CURSOR_SIZE: &str = "appearance.cursor_size";
/// The cursor's xcursor theme, a folder name [`cursor_themes`] lists;
/// absent is [`CURSOR_THEME_DEFAULT`] (M5.12b5 part A).
pub const CURSOR_THEME: &str = "appearance.cursor_theme";
/// The icons' size in percent of the release's, 75 to 150; absent is 100
/// (M5.12b5 part A).
pub const ICON_SIZE: &str = "appearance.icon_size";
/// The cursor's size when no file sets it, in logical pixels.
pub const CURSOR_SIZE_DEFAULT: u32 = 24;
/// The cursor theme when no file sets it: the xcursor standard's own.
pub const CURSOR_THEME_DEFAULT: &str = "default";
/// The icons' size when no file sets it, in percent of the release's.
pub const ICON_SIZE_DEFAULT: u32 = 100;
/// The apps' icon theme, a folder name [`icon_themes`] lists; absent is
/// [`ICON_THEME_DEFAULT`] (M8.21 part g). The shell's own icons stay Edel's.
pub const ICON_THEME: &str = "appearance.icon_theme";
/// The release's own icon theme, `features/shell/usr/share/icons/Edel`,
/// which inherits Adwaita and hicolor, so apps keep their own icons (M8.21
/// part g).
pub const ICON_THEME_DEFAULT: &str = "Edel";

/// The three keys of the text (M5.12b5), read by [`crate::tokens::Text`].
pub const TEXT_KEYS: &[&str] = &[FONT, MONOSPACE_FONT, TEXT_SIZE];

/// The cursor's theme names this machine has, `default` first, then the
/// others under [`crate::places::ICON_THEME_DIRS`] that have a `cursors`
/// folder, sorted and without repeats (M5.12b5 part A). Settings lists them
/// and the checker takes a theme only from this list.
pub fn cursor_themes() -> Vec<String> {
    let mut names: Vec<String> = crate::places::ICON_THEME_DIRS
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|entry| entry.path().join("cursors").is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != CURSOR_THEME_DEFAULT)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names.insert(0, CURSOR_THEME_DEFAULT.to_string());
    names
}

/// What is wrong with `name` as a cursor theme on this machine, if anything:
/// a name with a `/` or a leading dot is never a folder name; a theme this
/// machine lacks is refused with the ones it has (the names come from
/// [`cursor_themes`]). `default` is always taken, as the release's own.
pub fn cursor_theme_problem(name: &str) -> Option<String> {
    if name == CURSOR_THEME_DEFAULT || cursor_themes().iter().any(|t| t == name) {
        return None;
    }
    let names = cursor_themes().join(", ");
    Some(trf(
        "{name} is not a cursor theme this machine has; the ones it has are {names} (to use the release's, run edel settings reset on this key)",
        &[("name", &format!("{name:?}")), ("names", &names)],
    ))
}

/// The icon themes this machine has, [`ICON_THEME_DEFAULT`] first, then the
/// others under [`crate::places::ICON_THEME_DIRS`] whose `index.theme` makes
/// an icon theme ([`crate::icon_theme::is_icon_theme`]), sorted and without
/// repeats (M8.21 part g). Settings lists them and the checker takes a theme
/// only from this list, as [`cursor_themes`] does.
pub fn icon_themes() -> Vec<String> {
    let mut names: Vec<String> = crate::places::ICON_THEME_DIRS
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .filter(|entry| {
            crate::icon_theme::read(&entry.path())
                .is_some_and(|index| crate::icon_theme::is_icon_theme(&index))
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name != ICON_THEME_DEFAULT)
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names.insert(0, ICON_THEME_DEFAULT.to_string());
    names
}

/// What is wrong with `name` as an icon theme on this machine, if anything:
/// the same rule as [`cursor_theme_problem`], with [`icon_themes`] as the
/// list. `Edel` is always taken, as the release's own.
pub fn icon_theme_problem(name: &str) -> Option<String> {
    if name == ICON_THEME_DEFAULT || icon_themes().iter().any(|t| t == name) {
        return None;
    }
    let names = icon_themes().join(", ");
    Some(trf(
        "{name} is not an icon theme this machine has; the ones it has are {names} (to use the release's, run edel settings reset on this key)",
        &[("name", &format!("{name:?}")), ("names", &names)],
    ))
}

/// The icon theme a value names when it is a folder name the machine may
/// hold: not empty, with no `/` and not starting with a dot. Anything else,
/// and an absent value, is [`ICON_THEME_DEFAULT`]. The one copy of the rule
/// every reader calls, lenient so a theme the machine lacks draws hicolor's
/// icons (M8.21 part g).
pub fn icon_theme_or_default(value: Option<&str>) -> &str {
    match value {
        Some(name) if !name.is_empty() && !name.contains('/') && !name.starts_with('.') => name,
        _ => ICON_THEME_DEFAULT,
    }
}

/// The apps' icon theme the machine's and the person's files choose (M8.21
/// part g): the one reader shell-ui, the compositor and Settings call. A
/// theme the machine lacks is not refused here, so it draws hicolor's icons
/// through the theme's inheritance; the checker refuses it when it is set.
pub fn icon_theme_in(machine: Option<&str>, person: Option<&str>) -> String {
    icon_theme_or_default(chosen(ICON_THEME, machine, person).as_deref()).to_string()
}

/// The desktop's widgets the machine's and the person's files choose (M8.21
/// part 21j1), as [`Layers`] gives them: the person's list over the
/// machine's, a profile's, own preset's or theme's list counting too. A
/// list that fails [`crate::lock_screen::check_desktop`] counts as none, so
/// the desktop shows nothing rather than a half-read arrangement.
pub fn desktop_widgets_in(
    machine: Option<&str>,
    person: Option<&str>,
) -> Vec<crate::lock_screen::Placed> {
    let parts = Layers::read(machine, person)
        .merged()
        .appearance
        .widgets
        .clone()
        .unwrap_or_default();
    if crate::lock_screen::check_desktop(&parts).is_ok() {
        parts
    } else {
        Vec::new()
    }
}

/// The least and most a whole-number key takes, from its entry in [`KEYS`]
/// (M5.12b2): the one place a reader finds a range, so the tokens and the
/// file's own check agree. None for a key that is not a whole number range.
pub fn whole_range(key: &str) -> Option<(i64, i64)> {
    KEYS.iter()
        .find(|k| k.path == key)
        .and_then(|k| match k.kind {
            Kind::WholeFromTo(least, most) => Some((least, most)),
            _ => None,
        })
}

/// Whether any of the text keys differ between two appearances (M5.12b5),
/// for the compositor and shell-ui to read the text again.
pub fn text_changed(old: &Appearance, new: &Appearance) -> bool {
    old.font != new.font
        || old.monospace_font != new.monospace_font
        || old.text_size != new.text_size
}

/// Whether any of the windows' shape keys differ between two appearances
/// (M5.12b2), for the compositor to re-lay its windows when the file changes.
pub fn shape_changed(old: &Appearance, new: &Appearance) -> bool {
    old.radius != new.radius
        || old.gaps != new.gaps
        || old.gaps_outer != new.gaps_outer
        || old.border_width != new.border_width
        || old.title_bar_height != new.title_bar_height
        || old.panel_opacity != new.panel_opacity
        || old.window_opacity != new.window_opacity
        || old.window_opacity_unfocused != new.window_opacity_unfocused
        || old.shadow_size != new.shadow_size
        || old.shadow_darkness != new.shadow_darkness
        || old.blur != new.blur
}

/// The Lock screen page (M5.10c5): the widgets the lock and login screens
/// show and where each stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LockScreen {
    /// The widgets in place of the classic arrangement, each with its anchor
    /// and offset ([`crate::lock_screen::check`]); absent is the classic one.
    #[serde(rename = "widgets", skip_serializing_if = "Option::is_none")]
    pub parts: Option<Vec<crate::lock_screen::Placed>>,
    /// A look: `classic`, `magazine`, `minimal` or one of `looks` (M5.10c5c);
    /// absent is `classic`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<String>,
    /// What lies behind the widgets: `backdrop`, `blurred`, `sharp`, a colour
    /// `#rrggbb` or a picture's full path ([`crate::lock_screen::parse_background`]);
    /// absent is the look's.
    #[serde(rename = "wallpaper", skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// How much the wallpaper is darkened, in percent, 0 to 80 (M5.10c7g);
    /// absent is the look's own, else the background's default
    /// ([`crate::lock_screen::default_dim`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dim: Option<u32>,
    /// `count`, the unread notifications' number, or `none`; absent is `count`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications: Option<String>,
    /// The person's own looks, each a `[lock_screen.looks.NAME]` table
    /// (M5.10c5c), made by Save as on the Lock screen page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks: Option<BTreeMap<String, OwnLook>>,
}

/// One of the person's own looks: the widgets it places and what lies behind
/// them ([`LockScreen::looks`]). A look is a preset of the lock: choosing it
/// brings both (Alimardon, 2026-10-11).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnLook {
    #[serde(rename = "widgets")]
    pub parts: Vec<crate::lock_screen::Placed>,
    /// As `lock_screen.wallpaper` takes it; absent is the blurred
    /// wallpaper, as for every look but classic.
    #[serde(default, rename = "wallpaper", skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// As `lock_screen.dim` takes it (M5.10c7g); absent is the background's
    /// default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim: Option<u32>,
}

/// The Default apps page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DefaultApps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terminal: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mail: Option<String>,
}

/// The default apps a file sets (M6.10), as (role, desktop file id) pairs in
/// [`apps::DEFAULT_APP_KEYS`]' order; an empty id is none. Shared by
/// `edel settings apply` (the system's `mimeapps.list`) and the compositor
/// (the shortcuts that open them).
pub fn default_app_roles(defaults: &DefaultApps) -> Vec<(&'static str, &str)> {
    let values = [
        ("files", &defaults.files),
        ("browser", &defaults.browser),
        ("editor", &defaults.editor),
        ("terminal", &defaults.terminal),
        ("mail", &defaults.mail),
    ];
    crate::apps::DEFAULT_APP_KEYS
        .iter()
        .filter_map(|(role, _)| {
            let (_, id) = values.iter().find(|(r, _)| r == role)?;
            let id = id.as_deref().filter(|id| !id.is_empty())?;
            Some((*role, id))
        })
        .collect()
}

/// The Startup page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Startup {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apps: Option<Vec<String>>,
}

/// The Power page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Power {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lid_close: Option<String>,
    /// Minutes without input before the screen locks; 0 never locks
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_after_minutes: Option<u32>,
    /// Minutes without input before the screens turn off; 0 never turns them off
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_off_minutes: Option<u32>,
    /// Minutes without input on battery before the computer sleeps; 0 never sleeps
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sleep_after_minutes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power_button: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_battery: Option<String>,
    /// The battery saver (M8.31): auto, on or off
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saver: Option<String>,
    /// When a fullscreen game gets variable refresh (M7.7)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub game_mode: Option<String>,
    /// Stop charging at 80 percent where the laptop offers a limit (M7.16e);
    /// absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery_care: Option<bool>,
}

/// The Sound page's one key (M7.6b); the volume and the devices are
/// WirePlumber's own state, never in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// Whether sound plays with little delay, PipeWire's quantum from
    /// `places::LOW_LATENCY`; absent is off, PipeWire's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub low_latency: Option<bool>,
}

/// The clipboard history (M7.13), shown on the Shortcuts page beside its
/// shortcut.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Clipboard {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<bool>,
}

/// The Notifications page (M5.9b).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notifications {
    /// Whether banners stay away while the notification centre still
    /// lists what arrives; absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub do_not_disturb: Option<bool>,
    /// Where banners appear: `auto` (by the status area), a corner, or
    /// `top`; absent is `auto` (M5.9j).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<String>,
    /// What the notifications button shows while some are unread: `dot`,
    /// `count` or `none`; absent is `dot` (M5.9k).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    /// Where the notification list opens: `button` (hung on the button
    /// that opened it), `left` or `right` (a sheet along that side); absent
    /// is `button` (M5.9l).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list: Option<String>,
}

/// The Task Manager's View menu (M8.109), which is where these are chosen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TaskManager {
    /// What each category is sorted by when the window opens; absent is
    /// `processor`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_order: Option<String>,
    /// Whether each category shows what it uses together; absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub category_totals: Option<bool>,
    /// Whether a click on a tile also sorts the list; absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiles_sort_the_list: Option<bool>,
}

/// What the home page of our files app shows (M10.29). Each is absent where
/// the release decides, which shows it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Files {
    /// Whether it shows the files used last; absent is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_recent: Option<bool>,
    /// Whether it shows the person's folders; absent is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_folders: Option<bool>,
    /// Whether it shows the disks and servers; absent is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_disks: Option<bool>,
}

/// The terminal's settings (M8.117): its text, colours, cursor, prompt,
/// background and copying. Each is absent where the release decides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Terminal {
    /// The size of the terminal's text in logical pixels, 8 to 32; absent
    /// is the token's `size.text`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_size: Option<u32>,
    /// The colours: `desktop`, light or dark as the desktop is, `dark`, its
    /// dark ones always, or a well-known set; absent is `desktop`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colours: Option<String>,
    /// The cursor's shape: `block`, `bar` or `underline`; absent is `block`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    /// Whether the prompt is a coloured bar with the folder, branch and
    /// time; absent is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub coloured_prompt: Option<bool>,
    /// Whether the line at the bottom says the folder, the branch and how
    /// the last command ended; absent is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_line: Option<bool>,
    /// How solid the background is, in percent, 50 to 100; absent is 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<u32>,
    /// Whether selecting text copies it at once; absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copy_on_select: Option<bool>,
}

/// The desktop's files and icons (M8.51): whether the files show on the
/// desktop, which the preset in use decides while the file does not say,
/// and how big its icons are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Desktop {
    /// Whether the desktop shows the files on it; absent is the preset's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<bool>,
    /// `small`, `normal` or `large`; absent is `normal`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_size: Option<String>,
}

/// The Location page (M6.14c): whether apps may know where this computer
/// is, the place it is in and whether it is found from the Wi-Fi networks
/// around it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Location {
    /// Whether apps may know where this computer is at all; absent is on.
    /// Off gives every app nothing, whatever each app's choice is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// The city apps are told this computer is in, named by its time zone
    /// such as `Asia/Tashkent`; absent is the time zone's city.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
    /// Whether the place is found from the Wi-Fi networks around the
    /// computer, through BeaconDB; absent is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub online: Option<bool>,
}

/// The Backup page (M8.84): the backup disk this machine sends to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<String>,
}

/// The Updates page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Updates {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub automatic: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restart_window: Option<String>,
}

/// The Apps page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Apps {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Vec<String>>,
    /// What each app may use (M6.14a): app id and choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microphone: Option<BTreeMap<String, String>>,
    /// Which apps may know where this computer is (M6.14c): app id and
    /// choice.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screenshots: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notifications: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<BTreeMap<String, String>>,
    /// The one folder an AI agent may reach (M8.89): app id and `~/NAME`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<BTreeMap<String, String>>,
    /// Which apps may use the SSH and GPG agents' keys (M8.89).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<BTreeMap<String, String>>,
    /// Which apps may read the saved logins (M8.89).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logins: Option<BTreeMap<String, String>>,
}

impl Apps {
    /// The choices the file makes, by key, as
    /// [`crate::app_permissions::entries`] takes them.
    pub fn choices(&self) -> crate::app_permissions::Choices {
        [
            ("apps.camera", &self.camera),
            ("apps.microphone", &self.microphone),
            ("apps.location", &self.location),
            ("apps.screenshots", &self.screenshots),
            ("apps.notifications", &self.notifications),
            ("apps.files", &self.files),
            ("apps.folder", &self.folder),
            ("apps.keys", &self.keys),
            ("apps.logins", &self.logins),
        ]
        .into_iter()
        .filter_map(|(key, table)| table.clone().map(|t| (key, t)))
        .collect()
    }
}

/// The Add-ons page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Addons {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed: Option<Vec<String>>,
}

/// The `[install]` table (M7.3): a stick that installs itself. Only
/// `edel install --unattended` reads it, export never writes it, and
/// it has no Settings page, as it is an instruction to a stick rather
/// than a setting of a machine (docs/FLEET.md).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Install {
    /// `auto`, or a `/dev/disk/by-id/` name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disk: Option<String>,
    /// `empty-only` or `yes`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub erase: Option<String>,
    /// `poweroff` or `reboot`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub then: Option<String>,
}

/// The `install.disk` value that picks the one disk a stick may install on (M7.3).
pub const AUTO_DISK: &str = "auto";

/// The name under `/dev/disk/by-id/` that `disk` gives, when it names a
/// disk that way: one name after the folder, with no `/` (M7.3).
pub fn by_id_name(disk: &str) -> Option<&str> {
    disk.strip_prefix(crate::places::DISKS_BY_ID)?
        .strip_prefix('/')
        .filter(|name| !name.is_empty() && !name.contains('/'))
}

/// Whether `disk` names a disk by its `/dev/disk/by-id/` name (M7.3).
pub fn is_by_id(disk: &str) -> bool {
    by_id_name(disk).is_some()
}

/// Something a reader left out: an unknown key, or a value of the wrong
/// kind. The key's default is used instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub key: String,
    pub message: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.key, self.message)
    }
}

/// A file as a lenient reader sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct Read {
    /// Every key that could be used
    pub file: SettingsFile,
    /// What was left out, and why
    pub problems: Vec<Problem>,
    /// Keys that were read but that no part of this release acts on yet
    pub later: Vec<String>,
}

/// A settings file that is not TOML: the line and column toml stopped on,
/// and toml's own words for the mistake (MESSAGES.md; the messages audit's
/// rows 48 and 49). One owner of these words: every reader and writer
/// shows them from here. Where the caller knows the file's path, [`named`]
/// puts it in.
#[derive(Debug)]
pub struct Mistake {
    line: usize,
    column: usize,
    why: String,
}

impl Mistake {
    /// Where `span`, a byte range of `text` as toml gives it, starts, and
    /// toml's `why`. With no span the mistake is placed at the first line.
    fn new(text: &str, span: Option<Range<usize>>, why: &str) -> Self {
        let offset = span.map_or(0, |span| span.start);
        let before = text.get(..offset).unwrap_or(text);
        Self {
            line: before.matches('\n').count() + 1,
            column: before
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .chars()
                .count()
                + 1,
            why: why.to_string(),
        }
    }

    /// The mistake, in `path` when the caller knows it; `changing` when a
    /// change was refused for it, which then names the check to run.
    fn said(&self, path: Option<&Path>, changing: bool) -> String {
        let line = self.line.to_string();
        let column = self.column.to_string();
        let path = path.map(|p| p.display().to_string());
        let mut words = vec![
            ("line", line.as_str()),
            ("column", column.as_str()),
            ("why", self.why.as_str()),
        ];
        match (&path, changing) {
            (Some(path), true) => {
                words.push(("path", path));
                trf(
                    "{path} has a mistake on line {line}, column {column} ({why}), so this change was not saved; fix that line, then run edel settings check {path}",
                    &words,
                )
            }
            (Some(path), false) => {
                words.push(("path", path));
                trf(
                    "{path} has a mistake on line {line}, column {column} ({why}); fix that line",
                    &words,
                )
            }
            (None, _) => trf(
                "the settings file has a mistake on line {line}, column {column} ({why}); fix that line",
                &words,
            ),
        }
    }

    /// What a reader says of a file it does not use at all (row 49): the
    /// release's settings apply in its place.
    fn unread(&self, path: &Path) -> String {
        let path = path.display().to_string();
        trf(
            "{path} has a mistake on line {line}, so none of its settings are used and the release's are; fix that line, or run edel settings check {path}",
            &[("path", &path), ("line", &self.line.to_string())],
        )
    }
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.said(None, false))
    }
}

impl std::error::Error for Mistake {}

/// The error for a settings file whose text toml cannot read, from toml's
/// span and message for the mistake.
pub fn mistake(text: &str, span: Option<Range<usize>>, why: &str) -> anyhow::Error {
    anyhow::Error::new(Mistake::new(text, span, why))
}

/// Names the file in a mistake made by [`mistake`], and says the change
/// was not saved when `changing`; any other error is returned as it is.
pub fn named(error: anyhow::Error, path: &Path, changing: bool) -> anyhow::Error {
    match error.downcast_ref::<Mistake>() {
        Some(mistake) => anyhow!("{}", mistake.said(Some(path), changing)),
        None => error,
    }
}

/// Reads a settings file leniently: unknown keys and values of the wrong
/// kind are left out and reported, and every other key is kept. Only a file
/// that is not TOML, or not in this release's format, is refused.
pub fn read(text: &str) -> Result<Read> {
    let table: Table = toml::from_str(text).map_err(|e| mistake(text, e.span(), e.message()))?;
    let format = format_of(&table)?;
    if format != FORMAT {
        bail!(
            "{}",
            trf(
                "the file is format {format}, and this release reads format {current}",
                &[
                    ("format", &format.to_string()),
                    ("current", &FORMAT.to_string())
                ]
            )
        );
    }
    read_table(&table)
}

/// `edel settings check`: what a strict checker refuses in a file, one line
/// per problem; empty when the file is fine. Keys no part acts on yet are
/// refused too, so a file never promises what the machine will not do.
pub fn check(text: &str) -> Result<Vec<String>> {
    let read = read(text)?;
    let mut lines: Vec<String> = read.problems.iter().map(|p| p.to_string()).collect();
    lines.extend(
        read.later
            .iter()
            .map(|key| format!("{key}: {}", tr("not supported yet"))),
    );
    // A key a release stopped using is still read; its note says so (M6.11).
    lines.extend(retired_notes(text, crate::key_help::find));
    // Across keys: unknown actions, two on one key, a way out unbound.
    lines.extend(crate::shortcuts::check(&read.file.shortcuts));
    // Across keys: a look that is neither built in nor the file's own (M5.10c5c).
    lines.extend(look_problem(&read.file).map(|m| format!("lock_screen.look: {m}")));
    // Across keys: the colours name colour tokens and keep every pair readable (M5.12b1).
    lines.extend(colour_problems(&read.file));
    // Across keys: each widget's colour reads over what lies behind it (M5.33d).
    lines.extend(widget_colour_problems(&read.file));
    // Across keys: each theme is a name of its own that no built-in takes,
    // and the theme in use is one of them (M5.12b6a).
    lines.extend(crate::themes::problems(&read.file));
    // Across keys: each own preset names a name of its own and a built-in
    // preset to start from, and the preset in use is one of them (M5.17).
    lines.extend(crate::presets::problems(&read.file));
    // Each profile named is one this release has (M7.6).
    lines.extend(crate::profiles::problems(&read.file));
    // Across keys: the install disk is auto or a by-id name, and erase = "yes" names one (M7.3).
    lines.extend(install_problems(&read.file));
    Ok(lines)
}

/// The problems the `[install]` table causes (M7.3), one line each, the
/// key first: the disk is `auto` or a `/dev/disk/by-id/` name, and
/// `erase = "yes"` needs such a name, so that only that disk is erased.
fn install_problems(file: &SettingsFile) -> Vec<String> {
    let mut lines = Vec::new();
    // `let` chains need Rust 1.88; this crate's rust-version is 1.85.
    if let Some(disk) = file.install.disk.as_deref() {
        if disk != AUTO_DISK && !is_by_id(disk) {
            lines.push(format!(
                "install.disk: {}",
                trf(
                    "{value} is neither auto nor a /dev/disk/by-id/ name",
                    &[("value", &format!("{disk:?}"))]
                )
            ));
        }
    }
    if file.install.erase.as_deref() == Some("yes")
        && !file.install.disk.as_deref().is_some_and(is_by_id)
    {
        lines.push(format!(
            "install.erase: {}",
            tr(
                "erase = \"yes\" needs install.disk to be a /dev/disk/by-id/ name, so only that disk is ever erased"
            )
        ));
    }
    lines
}

/// Why the file's `lock_screen.look` names no look (M5.10c5c), if it does
/// not: a built-in one, or one of its own `[lock_screen.looks]`.
fn look_problem(file: &SettingsFile) -> Option<String> {
    let look = file.lock_screen.look.as_deref()?;
    crate::lock_screen::check_look(look, file.lock_screen.looks.as_ref()).err()
}

/// The problems the file's accent and colours cause (M5.12b1), one line
/// each, the key first. A name that is no colour token is said with the
/// nearest one (`"panl" is not a colour; did you mean panel?`). Then each
/// pair of the release that the colours leave under its ratio, in either
/// scheme: `appearance.accent` when the accent alone leaves it, else
/// `appearance.colours`, with [`crate::tokens::Tokens::contrast_problems`]'s
/// words.
fn colour_problems(file: &SettingsFile) -> Vec<String> {
    let mut lines = Vec::new();
    let built = crate::tokens::Tokens::built_in();
    if let Some(colours) = &file.appearance.colours {
        let tables = [
            ("appearance.colours", Some(&colours.both)),
            ("appearance.colours.light", colours.light.as_ref()),
            ("appearance.colours.dark", colours.dark.as_ref()),
        ];
        for (section, table) in tables {
            for name in table.into_iter().flat_map(|table| table.keys()) {
                if built.colour(name).is_some() {
                    continue;
                }
                let message = match nearest_value(name, crate::tokens::COLOUR_NAMES) {
                    Some(near) => trf(
                        "{name} is not a colour; did you mean {near}?",
                        &[("name", &format!("{name:?}")), ("near", near)],
                    ),
                    None => trf(
                        "{name} is not a colour; try a colour such as {names}, or see edel settings get appearance",
                        &[
                            ("name", &format!("{name:?}")),
                            (
                                "names",
                                &crate::tokens::COLOUR_NAMES[..COLOUR_EXAMPLES].join(", "),
                            ),
                        ],
                    ),
                };
                lines.push(format!("{section}.{name}: {message}"));
            }
        }
    }
    let accent = file.appearance.accent.as_deref();
    let colours = file.appearance.colours.as_ref();
    for scheme in [crate::tokens::Scheme::Light, crate::tokens::Scheme::Dark] {
        let base = crate::tokens::Tokens::built_in_scheme(scheme);
        let accent_alone = base
            .clone()
            .with_appearance(accent, None, scheme, None)
            .0
            .contrast_problems();
        let (tokens, _) = base.with_appearance(accent, colours, scheme, None);
        for problem in tokens.contrast_problems() {
            let key = if accent_alone.contains(&problem) {
                "appearance.accent"
            } else {
                "appearance.colours"
            };
            let line = format!("{key}: {problem}");
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    lines
}

/// The problems the widgets' colours cause (M5.33d), one line each, the key
/// first: each colour that reads on the desktop's widgets, the lock
/// screen's, and each of the person's own looks' (`lock_screen.looks`), over
/// what lies behind it. An accent that the wallpaper gives is skipped, since
/// its colour is not known until the picture is read.
fn widget_colour_problems(file: &SettingsFile) -> Vec<String> {
    use crate::lock_screen::{Background, MOST_DIM, applied, default_dim, parse_background};
    use crate::tokens::{Scheme, Tokens};
    use crate::widgets::{ACCENT, Behind, Surface, behind, desktop_of, problem};
    let scheme = file
        .appearance
        .mode
        .as_deref()
        .and_then(Scheme::parse)
        .unwrap_or_default();
    let tokens = Tokens::built_in_scheme(scheme)
        .with_appearance(
            file.appearance.accent.as_deref(),
            file.appearance.colours.as_ref(),
            scheme,
            None,
        )
        .0;
    let accent_is_wallpaper =
        file.appearance.accent.as_deref() == Some(crate::tokens::WALLPAPER_ACCENT);
    let desktop = desktop_of(crate::wallpapers::value_for(
        file.appearance.wallpaper.as_deref(),
        file.appearance.wallpaper_dark.as_deref(),
        scheme == Scheme::Dark,
    ));
    // The checker reads no pictures (the CLI has no `pictures` feature).
    let no_picture = |_: &std::path::Path| None;
    let mut lines = Vec::new();
    let mut add = |key: String, parts: &[crate::lock_screen::Placed], behind: Behind| {
        for p in parts {
            let Some(colour) = p.colour.as_deref() else {
                continue;
            };
            if accent_is_wallpaper && colour == ACCENT {
                continue;
            }
            if let Some(message) = problem(p.part.widget(), colour, &tokens, behind.surface) {
                lines.push(format!("{key}: {message}"));
            }
        }
    };
    if let Some(parts) = &file.appearance.widgets {
        let on_desktop = behind(
            Surface::Desktop,
            &Background::Sharp,
            0,
            &desktop,
            &tokens,
            no_picture,
        );
        add("appearance.widgets".into(), parts, on_desktop);
    }
    if let Some(parts) = &file.lock_screen.parts {
        let lock = applied(&file.lock_screen, false);
        let on_lock = behind(
            Surface::LockScreen,
            &lock.background,
            lock.dim,
            &desktop,
            &tokens,
            no_picture,
        );
        add("lock_screen.widgets".into(), parts, on_lock);
    }
    for (name, own) in file.lock_screen.looks.iter().flatten() {
        let background = own
            .background
            .as_deref()
            .and_then(parse_background)
            .unwrap_or(Background::Blurred);
        let dim = file
            .lock_screen
            .dim
            .or(own.dim)
            .unwrap_or_else(|| default_dim(&background))
            .min(MOST_DIM);
        let on_look = behind(
            Surface::LockScreen,
            &background,
            dim,
            &desktop,
            &tokens,
            no_picture,
        );
        add(
            format!("lock_screen.looks: the look {name:?}"),
            &own.parts,
            on_look,
        );
    }
    lines
}

/// How many colour names a problem line shows, as examples (M5.12b1).
const COLOUR_EXAMPLES: usize = 3;

/// Reads the machine's settings file the way an unattended reader must
/// (ADR-008): a file in a newer format is not read; the file's `.v<N>`
/// beside it, left by `edel migrate` for this release's format, is read
/// instead. Without one this fails, and the caller applies nothing.
pub fn read_on_machine(path: &Path) -> Result<Read> {
    let text = fs::read_to_string(path).with_context(|| could_not_read(path))?;
    let table: Table = toml::from_str(&text).map_err(|e| {
        anyhow!(
            "{}",
            Mistake::new(&text, e.span(), e.message()).unread(path)
        )
    })?;
    let format = format_of(&table)?;
    if format <= FORMAT {
        return read(&text);
    }
    let older = versioned(path, FORMAT);
    let Ok(text) = fs::read_to_string(&older) else {
        bail!(
            "{}",
            trf(
                "{path} is format {format}, newer than this release reads, and there is no {older} beside it; nothing is applied",
                &[
                    ("path", &path.display().to_string()),
                    ("format", &format.to_string()),
                    ("older", &older.display().to_string())
                ]
            )
        );
    };
    let mut read = read(&text).with_context(|| could_not_read(&older))?;
    read.problems.insert(
        0,
        Problem {
            key: "format".into(),
            message: trf(
                "format {format} is newer than this release, so {older} was read instead",
                &[
                    ("format", &format.to_string()),
                    ("older", &older.display().to_string()),
                ],
            ),
        },
    );
    Ok(read)
}

/// `could not read PATH`, the start of a failure to read a file.
fn could_not_read(path: &Path) -> String {
    trf(
        "could not read {path}",
        &[("path", &path.display().to_string())],
    )
}

/// The `format` of a settings file's text.
pub fn format(text: &str) -> Result<i64> {
    let table: Table = toml::from_str(text).map_err(|e| mistake(text, e.span(), e.message()))?;
    format_of(&table)
}

/// Where a key's value comes from, in the order every reader resolves it
/// (ADR-008): the person's own line, what the person's profile, own preset
/// or theme gives, the machine's own line, what the machine's gives, else
/// the release decides. Settings shows it on each row (M5.6b), as
/// `edel settings get` does.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The person's own file sets it.
    Person(Value),
    /// The machine's file sets it, and the person's does not.
    Machine(Value),
    /// Neither file sets it, and a profile one of them names gives it, as
    /// [`in_use`] lays it under the file (the architecture review of
    /// 2026-10-31: readers that skipped this showed a value the desktop
    /// does not use).
    Profile(Value),
    /// Neither file sets it, and the own layout preset (M5.17) that one of
    /// them names gives it, as [`in_use`] applies it.
    Preset(Value),
    /// Neither file sets it, and the theme one of them names gives it, built
    /// in or the person's own (M5.12b6a), as [`in_use`] applies it.
    Theme(Value),
    /// None of those: the release decides.
    Release,
}

/// The machine's and the person's settings files as the desktop applies
/// them (ADR-008, ADR-010): each read leniently, the person's laid over the
/// machine's key by key through [`in_use`]. The one owner of "the person's
/// file over the machine's" (the architecture review of 2026-10-31); the
/// free functions [`source`], [`chosen`], [`texts`] and [`flag`] answer
/// through it whenever a file names a profile, an own preset, a theme or a
/// picture.
pub struct Layers {
    /// The machine's file, read leniently, not yet laid through [`in_use`].
    machine: SettingsFile,
    /// The person's file, read the same way.
    person: SettingsFile,
    /// The two texts as TOML, the person's then the machine's, for the lines
    /// [`Layers::source`] labels as theirs; none where a text is missing or
    /// [`read`] refuses it.
    raw: [Option<Table>; 2],
    /// The two files through [`in_use`], the person's then the machine's,
    /// made once: what the desktop applies.
    applied: [SettingsFile; 2],
    /// The person's applied file laid over the machine's, made once:
    /// [`Layers::merged`].
    merged: SettingsFile,
}

impl Layers {
    /// Both files read: a missing text, or one [`read`] refuses, sets nothing.
    pub fn read(machine: Option<&str>, person: Option<&str>) -> Layers {
        let (machine, machine_raw) = read_one(machine);
        let (person, person_raw) = read_one(person);
        Layers::build(machine, person, [person_raw, machine_raw])
    }

    /// Both files as [`read`] reads them, when a reader holds them already.
    /// [`in_use`] is applied here; it is idempotent, so a file already applied
    /// (a compositor's, say) gives the same values. The texts are not kept,
    /// so [`Layers::source`] knows no line of either file: a reader that
    /// needs where a value comes from calls [`Layers::read`].
    pub fn of(machine: Option<&SettingsFile>, person: Option<&SettingsFile>) -> Layers {
        Layers::build(
            machine.cloned().unwrap_or_default(),
            person.cloned().unwrap_or_default(),
            [None, None],
        )
    }

    /// The one construction of both readers: each file through [`in_use`],
    /// then the person's over the machine's.
    fn build(machine: SettingsFile, person: SettingsFile, raw: [Option<Table>; 2]) -> Layers {
        let applied = [in_use(&person), in_use(&machine)];
        let merged = over(&applied[0], &applied[1]);
        Layers {
            machine,
            person,
            raw,
            applied,
            merged,
        }
    }

    /// The person's file as the desktop applies it, laid over the machine's
    /// as the desktop applies that ([`lay_under`]): the one file every reader
    /// of a value asks for what it is set to.
    pub fn merged(&self) -> &SettingsFile {
        &self.merged
    }

    /// The machine's file as the desktop applies it: what applies when the
    /// person sets nothing.
    pub fn machine(&self) -> &SettingsFile {
        &self.applied[1]
    }

    /// Where `key` comes from, in the order of [`Source`].
    pub fn source(&self, key: &str) -> Source {
        if let Some(value) = self.raw[0].as_ref().and_then(|t| table_value(t, key)) {
            return Source::Person(value);
        }
        if let Some(source) = given(&self.person, key) {
            return source;
        }
        if let Some(value) = self.raw[1].as_ref().and_then(|t| table_value(t, key)) {
            return Source::Machine(value);
        }
        given(&self.machine, key).unwrap_or(Source::Release)
    }

    /// The value the desktop uses for `key`, as text; none when neither file
    /// sets it.
    pub fn chosen(&self, key: &str) -> Option<String> {
        self.value(key).map(text_of)
    }

    /// The value the desktop uses for `key` as a list of texts; none when
    /// neither file sets it, or the value is not a list of texts. An empty
    /// list is a list.
    pub fn texts(&self, key: &str) -> Option<Vec<String>> {
        match self.value(key)? {
            Value::Array(items) => items
                .into_iter()
                .map(|item| match item {
                    Value::String(s) => Some(s),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }

    /// The value the desktop uses for `key` as a flag; none when neither
    /// file sets it, or the value is not `true` or `false`.
    pub fn flag(&self, key: &str) -> Option<bool> {
        match self.value(key)? {
            Value::Boolean(on) => Some(on),
            _ => None,
        }
    }

    /// `key` as the person's file in use sets it, else as the machine's.
    fn value(&self, key: &str) -> Option<Value> {
        self.applied.iter().find_map(|file| value_at(file, key))
    }
}

/// A settings text read for [`Layers`]: the file as [`read`] leaves it, and
/// the text as TOML. Empty when the text is missing or [`read`] refuses it.
fn read_one(text: Option<&str>) -> (SettingsFile, Option<Table>) {
    let Some(text) = text else {
        return (SettingsFile::default(), None);
    };
    match read(text) {
        Ok(read) => (read.file, toml::from_str(text).ok()),
        Err(_) => (SettingsFile::default(), None),
    }
}

/// The value at the dotted `key` of a settings table, as the text wrote it.
fn table_value(table: &Table, key: &str) -> Option<Value> {
    let mut parts = key.split('.');
    let mut value = table.get(parts.next()?)?;
    for part in parts {
        value = value.as_table()?.get(part)?;
    }
    Some(value.clone())
}

/// A value as the text the readers show: a string as it is, else its TOML.
fn text_of(value: Value) -> String {
    match value {
        Value::String(text) => text,
        other => other.to_string(),
    }
}

/// What one file's profile, own preset or theme gives `key` when the file's
/// own line does not set it, as [`in_use`] lays them under the file. Each
/// layer is laid on the one before, the order the desktop applies them.
fn given(file: &SettingsFile, key: &str) -> Option<Source> {
    let own = |layer: &SettingsFile| value_at(layer, key).filter(|_| value_at(file, key).is_none());
    let profiled = crate::profiles::applied(file);
    if let Some(value) = own(&profiled) {
        return Some(Source::Profile(value));
    }
    let presetted = crate::presets::applied(&profiled);
    if let Some(value) = own(&presetted) {
        return Some(Source::Preset(value));
    }
    own(&crate::themes::themed(&presetted)).map(Source::Theme)
}

/// Whether no text names a profile, an own preset, a theme or a picture:
/// then the files' own lines are all that applies, and the raw tables answer.
/// A menu asks at each drawing, so this is the common case. `theme` counts
/// only where it is not the end of `icon_theme` or `cursor_theme`: [`read`]
/// drops an icon theme the machine lacks, which the raw line keeps.
fn plain(text: &str) -> bool {
    let theme = text
        .match_indices("theme")
        .any(|(at, _)| !text[..at].ends_with('_'));
    !theme
        && ["profiles", "presets", "pictures"]
            .iter()
            .all(|word| !text.contains(word))
}

/// Whether every given text is [`plain`].
fn all_plain(machine: Option<&str>, person: Option<&str>) -> bool {
    [machine, person].into_iter().flatten().all(plain)
}

/// Where `key` comes from as the files' own lines say it, the person's
/// first; for texts that are [`plain`], where [`Layers`] gives the same.
fn raw_source(key: &str, machine: Option<&str>, person: Option<&str>) -> Source {
    let line = |text: Option<&str>| -> Option<Value> {
        let table: Table = toml::from_str(text?).ok()?;
        table_value(&table, key)
    };
    match (line(person), line(machine)) {
        (Some(v), _) => Source::Person(v),
        (None, Some(v)) => Source::Machine(v),
        (None, None) => Source::Release,
    }
}

/// Where `key` (such as `layout.preset`) comes from, given the machine's
/// and the person's files' text; a file that is missing or not TOML sets
/// nothing. See [`Layers::source`].
pub fn source(key: &str, machine: Option<&str>, person: Option<&str>) -> Source {
    if all_plain(machine, person) {
        return raw_source(key, machine, person);
    }
    Layers::read(machine, person).source(key)
}

/// The values a choice key takes, as the key table lists them, so every
/// part that offers them (Settings' rows, the panel's menus) offers the
/// ones `edel settings set` takes; none for another kind of key.
pub fn choices(key: &str) -> &'static [&'static str] {
    match KEYS.iter().find(|k| k.path == key) {
        Some(Key {
            kind: Kind::OneOf(values),
            ..
        }) => values,
        // The built-in presets; the person's own come from the file (M5.17).
        Some(Key {
            kind: Kind::Preset, ..
        }) => crate::presets::NAMES,
        // The release's profiles (M7.6).
        Some(Key {
            kind: Kind::Profiles,
            ..
        }) => &crate::profiles::NAMES,
        _ => &[],
    }
}

/// The value at the dotted `path` of `part`'s table form (`window_buttons`,
/// `colours.panel`); none when a name on the way is missing.
pub fn value_at(part: &impl Serialize, path: &str) -> Option<Value> {
    let mut value = Value::try_from(part).ok()?;
    for name in path.split('.') {
        value = value.as_table()?.get(name)?.clone();
    }
    Some(value)
}

/// The file as the desktop applies it (M5.17, M5.12b6a, M7.6): the
/// profiles it names laid under its keys ([`crate::profiles::applied`]),
/// then its own layout preset in use ([`crate::presets::applied`]), then
/// its theme ([`crate::themes::themed`]). [`Layers`] calls this on each file
/// a reader asks about, so readers take values through it (ADR-010); the
/// writers never do, so they write the file as it is. It is idempotent: a
/// file it has applied comes back as it is.
pub fn in_use(file: &SettingsFile) -> SettingsFile {
    crate::themes::themed(&crate::presets::applied(&crate::profiles::applied(file)))
}

/// The person's applied file laid over the machine's applied file, the one
/// merge of the two ([`Layers::merged`]).
fn over(person: &SettingsFile, machine: &SettingsFile) -> SettingsFile {
    // Both files are the same struct, so both convert; should one not, the
    // person's file stands as it is, which is what the desktop reads without
    // the machine's.
    let (Ok(Value::Table(mut own)), Ok(Value::Table(under))) =
        (Value::try_from(person), Value::try_from(machine))
    else {
        return person.clone();
    };
    lay_under(&mut own, under, "");
    // The laid table holds only values the struct read or wrote, so it reads
    // back as the struct; the person's file is kept should it not.
    Value::Table(own)
        .try_into()
        .unwrap_or_else(|_| person.clone())
}

/// Lays `under` beneath `own`, table by table: a key `own` has stays, and a
/// table both have is laid through key by key. `at` is the dotted path of
/// `own` (`""` at the top). A table [`replaced_whole`] names is not laid
/// through: `own`'s table stays as it is, whole.
pub(crate) fn lay_under(own: &mut Table, under: Table, at: &str) {
    lay(own, under, at, true);
}

/// [`lay_under`] with no table kept whole: how themes and own presets lay
/// their values under the ones they change (M5.12b6a, M5.17).
pub(crate) fn lay_under_all(own: &mut Table, under: Table) {
    lay(own, under, "", false);
}

fn lay(own: &mut Table, under: Table, at: &str, stops: bool) {
    for (key, value) in under {
        let path = if at.is_empty() {
            key.clone()
        } else {
            format!("{at}.{key}")
        };
        match own.get_mut(&key) {
            Some(Value::Table(inner)) => match value {
                Value::Table(theirs) if !(stops && replaced_whole(&path)) => {
                    lay(inner, theirs, &path, stops);
                }
                _ => {}
            },
            Some(_) => {}
            None => {
                own.insert(key, value);
            }
        }
    }
}

/// Whether the table at the dotted `path` is kept whole by [`lay_under`],
/// derived from [`KEYS`]: the path of a key whose table is one value
/// (`workspaces.apps`, `shortcuts.apps`, the person's own themes and presets), and each look
/// under a key of [`Kind::LockLooks`] (`lock_screen.looks.NAME`). A key's
/// `*` matches one name. Other tables, such as `displays.NAME`, `shortcuts`
/// and `colours`, are laid through key by key.
fn replaced_whole(path: &str) -> bool {
    let parts: Vec<String> = path.split('.').map(str::to_string).collect();
    KEYS.iter().any(|key| {
        if matches(key.path, &parts, false) {
            return matches!(
                key.kind,
                Kind::AppWorkspaces | Kind::AppKeys | Kind::OwnTheme | Kind::OwnPreset
            );
        }
        key.kind == Kind::LockLooks
            && parts.len() == key.path.split('.').count() + 1
            && matches(key.path, &parts[..parts.len() - 1], false)
    })
}

/// The text the machine's own settings file sets `key` to, read now (M8.84,
/// `backup.disk`); None when the file, the key or a text value is not there.
pub fn text_on_machine(key: &str) -> Option<String> {
    let path = crate::places::found(&crate::places::machine_settings());
    let text = std::fs::read_to_string(path).ok()?;
    match Layers::read(Some(&text), None).value(key)? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

/// The value the machine's own settings file chooses for `key`, read now;
/// None when the file or the key is not there.
pub fn on_machine(key: &str) -> Option<String> {
    let path = crate::places::found(&crate::places::machine_settings());
    chosen(key, std::fs::read_to_string(path).ok().as_deref(), None)
}

/// `key`'s value as the files say it now: the person's file over the
/// machine's, as a string; none when neither sets it.
pub fn chosen(key: &str, machine: Option<&str>, person: Option<&str>) -> Option<String> {
    if all_plain(machine, person) {
        return match raw_source(key, machine, person) {
            Source::Person(value) | Source::Machine(value) => Some(text_of(value)),
            _ => None,
        };
    }
    Layers::read(machine, person).chosen(key)
}

/// The key what closing the lid does is kept under (M7.8), the one name
/// shell-ui, Settings and `edel settings` share; its values are [`choices`]'.
pub const LID_CLOSE: &str = "power.lid_close";

/// The key what the power button does is kept under (M7.8); its values are
/// [`choices`]'.
pub const POWER_BUTTON: &str = "power.power_button";

/// The key the minutes without input before the screen locks are kept under
/// (M7.8), 0 for never.
pub const LOCK_AFTER_MINUTES: &str = "power.lock_after_minutes";

/// The key the minutes without input before the screens turn off are kept
/// under (M7.16b), 0 for never; the backlight dims 30 seconds before.
pub const SCREEN_OFF_MINUTES: &str = "power.screen_off_minutes";

/// The key the minutes without input on battery before the computer sleeps
/// are kept under (M7.16b), 0 for never.
pub const SLEEP_AFTER_MINUTES: &str = "power.sleep_after_minutes";

/// The key how hard the machine works on battery is kept under (M7.8); its
/// values are [`choices`]'. Plugged in, the machine works at Balanced, or at
/// Performance when this is set to that.
pub const ON_BATTERY: &str = "power.on_battery";

/// What closing the lid does when the file does not say (M7.8): suspend,
/// which locks the screen first.
pub const LID_CLOSE_DEFAULT: &str = "suspend";

/// What the power button does when the file does not say (M7.8): suspend,
/// as the lid does.
pub const POWER_BUTTON_DEFAULT: &str = "suspend";

/// The minutes without input before the screen locks when the file does not
/// say (M7.8): five.
pub const LOCK_AFTER_MINUTES_DEFAULT: u32 = 5;

/// [`LOCK_AFTER_MINUTES_DEFAULT`] as the key table and the docs write it.
pub const LOCK_AFTER_MINUTES_DEFAULT_TEXT: &str = "5";

/// The minutes without input before the screens turn off when the file does
/// not say (M7.16b): five.
pub const SCREEN_OFF_MINUTES_DEFAULT: u32 = 5;

/// [`SCREEN_OFF_MINUTES_DEFAULT`] as the key table and the docs write it.
pub const SCREEN_OFF_MINUTES_DEFAULT_TEXT: &str = "5";

/// The minutes without input on battery before the computer sleeps when the
/// file does not say (M7.16b): fifteen.
pub const SLEEP_AFTER_MINUTES_DEFAULT: u32 = 15;

/// [`SLEEP_AFTER_MINUTES_DEFAULT`] as the key table and the docs write it.
pub const SLEEP_AFTER_MINUTES_DEFAULT_TEXT: &str = "15";

/// How hard the machine works on battery when the file does not say (M7.8):
/// balanced.
pub const ON_BATTERY_DEFAULT: &str = "balanced";

/// The key the battery saver is kept under (M8.31): `auto`, `on` or `off`;
/// on, the shell draws Lite effects, the machine runs at the power-saver
/// profile and the update check waits; its values are [`choices`]'.
pub const SAVER: &str = "power.saver";

/// When the file does not say (M8.31): on by itself on battery at
/// [`SAVER_AT_PERCENT`] or less.
pub const SAVER_DEFAULT: &str = "auto";

/// The battery's charge, in percent, at or under which `auto` turns the
/// saver on (M8.31); no key, as one more choice would only crowd the page.
pub const SAVER_AT_PERCENT: u32 = 20;

/// The key when game mode is on is kept under (M7.7): `plugged-in`,
/// `always` or `off`; its values are [`choices`]'. In game mode a fullscreen
/// window gets variable refresh where the screen offers it; Super+G turns
/// it on or off over the key until the next login, and the gaming profile
/// (M7.6) sets it to `always`.
pub const GAME_MODE: &str = "power.game_mode";

/// When game mode is on when the file does not say (M7.7): while the
/// machine is plugged in, or has no battery.
pub const GAME_MODE_DEFAULT: &str = "plugged-in";

/// The key battery care is kept under (M7.16e): on stops charging at 80
/// percent where the firmware offers a limit (`battery_care`).
pub const BATTERY_CARE: &str = "power.battery_care";

/// Battery care when the file does not say (M7.16e): off, so the battery
/// charges to 100 percent as it always has.
pub const BATTERY_CARE_DEFAULT: bool = false;

/// Whether battery care is on: the file's choice, else
/// [`BATTERY_CARE_DEFAULT`] (M7.16e).
pub fn battery_care_on(file: &SettingsFile) -> bool {
    file.power.battery_care.unwrap_or(BATTERY_CARE_DEFAULT)
}

/// Whether shell-ui keeps the last texts and pictures copied, in memory
/// only, for Super+V (M7.13); absent is on.
pub const CLIPBOARD_HISTORY: &str = "clipboard.history";

/// The key banners and sounds are kept away with (M5.9b), the one name
/// shell-ui, Settings and `edel settings` share.
pub const DO_NOT_DISTURB: &str = "notifications.do_not_disturb";

/// The key that says whether apps may know where this computer is (M6.14c),
/// the one name shell-ui, Settings and `edel settings` share.
pub const LOCATION_ENABLED: &str = "location.enabled";

/// The key that asks for sound with little delay (M7.6b), the one name
/// the compositor, Settings and `edel settings` share: while it is true
/// the compositor links `places::LOW_LATENCY` into the person's PipeWire
/// drop-in folder before PipeWire starts; absent or false leaves
/// PipeWire's own quantum.
pub const LOW_LATENCY: &str = "sound.low_latency";

/// Whether sound plays with little delay (M7.6b): the person's file over
/// the machine's, as [`Layers`] applies them, so a profile's line counts;
/// off when neither says. The compositor and Settings both ask this.
pub fn low_latency(machine: Option<&SettingsFile>, person: Option<&SettingsFile>) -> bool {
    Layers::of(machine, person)
        .merged()
        .sound
        .low_latency
        .unwrap_or(false)
}

/// Whether apps may know where this computer is: the file's choice, and on
/// when the file names none (M6.14c).
pub fn location_enabled(file: &SettingsFile) -> bool {
    file.location.enabled.unwrap_or(true)
}

/// The key that says where banners appear (M5.9j), the one name shell-ui,
/// Settings and `edel settings` share; its values are [`choices`]'.
pub const NOTIFICATION_POSITION: &str = "notifications.position";

/// The key that says what the notifications button shows while some are
/// unread (M5.9k), the one name shell-ui, Settings and `edel settings`
/// share; its values are [`choices`]'.
pub const NOTIFICATION_BADGE: &str = "notifications.badge";

/// The key that says whether the desktop shows the files on it (M8.51), the
/// one name shell-ui, Settings and `edel settings` share.
pub const DESKTOP_FILES: &str = "desktop.files";

/// The key that says how big the desktop's icons are (M8.51), the one name
/// shell-ui, Settings and `edel settings` share; its values are [`choices`]'.
pub const DESKTOP_ICON_SIZE: &str = "desktop.icon_size";

/// The key that says where the notification list opens (M5.9l), the one
/// name shell-ui, Settings and `edel settings` share; its values are
/// [`choices`]'.
pub const NOTIFICATION_LIST: &str = "notifications.list";

/// What the Task Manager sorts each category by when it opens (M8.109),
/// chosen in its own View menu; its values are [`choices`]'.
pub const TASK_MANAGER_ORDER: &str = "task_manager.category_order";

/// Whether the Task Manager shows each category's totals.
pub const TASK_MANAGER_TOTALS: &str = "task_manager.category_totals";

/// Whether a click on one of the Task Manager's tiles also sorts its list.
pub const TASK_MANAGER_TILES: &str = "task_manager.tiles_sort_the_list";

/// Whether the home page of our files app (M10.29) shows the files used last.
pub const FILES_HOME_RECENT: &str = "files.home_recent";

/// Whether it shows the person's folders.
pub const FILES_HOME_FOLDERS: &str = "files.home_folders";

/// Whether it shows the disks and servers.
pub const FILES_HOME_DISKS: &str = "files.home_disks";

/// The size of the terminal's text (M8.117), in logical pixels.
pub const TERMINAL_TEXT_SIZE: &str = "terminal.text_size";

/// The terminal's colours (M8.117); its values are [`choices`]'.
pub const TERMINAL_COLOURS: &str = "terminal.colours";

/// The shape of the terminal's cursor (M8.117); its values are [`choices`]'.
pub const TERMINAL_CURSOR: &str = "terminal.cursor";

/// Whether the terminal's prompt is the coloured bar (M8.117).
pub const TERMINAL_COLOURED_PROMPT: &str = "terminal.coloured_prompt";

/// Whether the terminal's bottom line says the folder and branch (M8.117).
pub const TERMINAL_STATUS_LINE: &str = "terminal.status_line";

/// How solid the terminal's background is (M8.117), in percent.
pub const TERMINAL_OPACITY: &str = "terminal.opacity";

/// Whether selecting text in the terminal copies it at once (M8.117).
pub const TERMINAL_COPY_ON_SELECT: &str = "terminal.copy_on_select";

/// The key that says how much things move (M5.11b): `full`, the default,
/// `reduced` or `off`; the lock screen's field shakes only at `full`
/// (M5.10c).
pub const ANIMATIONS: &str = "appearance.animations";

/// The key that says how fast things move (M5.12b4), as a percent of the
/// release's speed: 100, the default, is as made; 200 is twice as fast.
pub const ANIMATION_SPEED: &str = "appearance.animation_speed";

/// The key that says how each animation eases (M5.12b4): `smooth`, the
/// default, `snappy` or `springy`; its values are [`CURVES`].
pub const ANIMATION_CURVE: &str = "appearance.animation_curve";

/// The easing curves `appearance.animation_curve` takes (M5.12b4).
pub const CURVES: &[&str] = &["smooth", "snappy", "springy"];

/// The speed `appearance.animation_speed` is when the file does not say,
/// as a percent of the release's (M5.12b4): as made.
pub const ANIMATION_SPEED_DEFAULT: u32 = 100;

/// The motion `appearance.animations` is when the file does not say (M5.12b4).
pub const ANIMATIONS_DEFAULT: &str = "full";

/// The curve `appearance.animation_curve` is when the file does not say
/// (M5.12b4).
pub const ANIMATION_CURVE_DEFAULT: &str = "smooth";

/// The key the tray's apps kept in the panel are listed under (M5.9g), the
/// one name shell-ui, Settings and `edel settings` share.
pub const TRAY_IN_PANEL: &str = "panels.tray";

/// The keys the workspace switcher's look, shown count and ends are kept
/// under (M5.2m, on the Appearance page since M5.2q), the one names
/// shell-ui, Settings and `edel settings` share.
pub const SWITCHER_LOOK: &str = "appearance.switcher_look";
pub const SWITCHER_SHOWN: &str = "appearance.switcher_shown";
pub const SWITCHER_ENDS: &str = "appearance.switcher_ends";
/// What the switcher shows when neither file sets its keys (M5.2m): the
/// numbers, three at once, an arrow where more lie. shell-ui draws these
/// and Settings shows them.
pub const SWITCHER_LOOK_DEFAULT: &str = "numbers";
pub const SWITCHER_SHOWN_DEFAULT: u32 = 3;
pub const SWITCHER_ENDS_DEFAULT: &str = "arrows";

/// The keys the glass is kept under (M8.21 part 21m): how the shell's
/// surfaces are drawn, and their colour. shell-ui and Settings share the
/// names.
pub const GLASS: &str = "appearance.glass";
pub const GLASS_COLOUR: &str = "appearance.glass_colour";
/// What the glass is when neither file sets its keys (M8.21 part 21m):
/// frosted glass, in the release's grey.
pub const GLASS_DEFAULT: &str = "glass";
pub const GLASS_COLOUR_DEFAULT: &str = "neutral";

/// The key the overview's strip of workspaces is kept under (M5.2j-b), the
/// one name shell-ui, Settings and `edel settings` share, and what it shows
/// when no file sets it: the strip on the left.
pub const OVERVIEW_STRIP: &str = "workspaces.overview_strip";
pub const OVERVIEW_STRIP_DEFAULT: &str = "left";

/// The key the workspaces' names are kept under, one per place (M5.2p): the
/// names the switcher shows, which a drag of a switcher button reorders.
pub const WORKSPACE_NAMES: &str = "workspaces.names";

/// The key each workspace's own wallpaper is kept under, one per place
/// (M5.12b5), which moves with its workspace as the names do.
pub const WORKSPACE_WALLPAPERS: &str = "workspaces.wallpapers";

/// `key`'s value as a list of texts, the person's file over the machine's;
/// none when neither sets it, or what they say is not a list of texts. An
/// empty list is a list: `[]` over a machine's list says none.
pub fn texts(key: &str, machine: Option<&str>, person: Option<&str>) -> Option<Vec<String>> {
    let list = |value: Value| match value {
        Value::Array(items) => items
            .into_iter()
            .map(|item| match item {
                Value::String(s) => Some(s),
                _ => None,
            })
            .collect(),
        _ => None,
    };
    if all_plain(machine, person) {
        return match raw_source(key, machine, person) {
            Source::Person(value) | Source::Machine(value) => list(value),
            _ => None,
        };
    }
    Layers::read(machine, person).texts(key)
}

/// The apps kept in the panel after `app` is kept (appended, once) or taken
/// out of it (M5.9h): the one rule the panel's drag and Settings' Tray card
/// both follow.
pub fn tray_list_with(current: &[String], app: &str, keep: bool) -> Vec<String> {
    let mut list = current.to_vec();
    if keep {
        if !list.iter().any(|a| a == app) {
            list.push(app.to_string());
        }
    } else {
        list.retain(|a| a != app);
    }
    list
}

/// The value to write for the tray list `list` in the person's file, as a
/// TOML array; none when `list` is what applies without the person's file
/// (the machine's, or none), since writers never write a default (ADR-008).
pub fn tray_value(list: &[String], machine: Option<&str>) -> Option<String> {
    let without = texts(TRAY_IN_PANEL, machine, None).unwrap_or_default();
    (list != without.as_slice())
        .then(|| Value::Array(list.iter().map(|a| Value::String(a.clone())).collect()).to_string())
}

/// `key`'s value as a flag, the person's file over the machine's; none
/// when neither sets it, or what they say is not `true` or `false`.
pub fn flag(key: &str, machine: Option<&str>, person: Option<&str>) -> Option<bool> {
    if all_plain(machine, person) {
        return match raw_source(key, machine, person) {
            Source::Person(Value::Boolean(on)) | Source::Machine(Value::Boolean(on)) => Some(on),
            _ => None,
        };
    }
    Layers::read(machine, person).flag(key)
}

/// Sets `key` to `value` in the settings file at `path`, or takes it out
/// with none, starting a file when there is none, through a rename so a
/// reader never sees half a file: what Settings and the panel write with.
pub fn write(path: &Path, key: &str, value: Option<&str>) -> Result<()> {
    edit(path, |text| with_key(text, key, value))
}

/// A settings file's `text` with `key` set to `value`, or taken out with
/// none.
pub fn with_key(text: &str, key: &str, value: Option<&str>) -> Result<String> {
    match value {
        Some(value) => set(text, key, value),
        None => unset(text, key),
    }
}

/// Sets or takes out several keys in the settings file at `path` in one
/// write, in the order given, each checked as [`set`] and [`unset`] check
/// it, so a change that clashes with one still to come must come after it.
/// The Shortcuts page moves a chord and clears the action that held it this
/// way (M5.13b).
pub fn write_all(path: &Path, edits: &[(&str, Option<&str>)]) -> Result<()> {
    edit(path, |text| {
        let mut text = text.to_string();
        for (key, value) in edits {
            text = with_key(&text, key, *value)?;
        }
        Ok(text)
    })
}

/// Changes the settings file at `path` with `change`, which gets its text
/// ([`text_to_edit`]) and gives the new one, all of it while holding the
/// file's lock, so two writers at once (Settings, the panel, the overview,
/// `edel settings set`) each see the other's change rather than one
/// losing it (the whole-system review of 2026-10-25).
pub fn edit(path: &Path, change: impl FnOnce(&str) -> Result<String>) -> Result<()> {
    let _held = hold(path)?;
    let text = text_to_edit(path)?;
    let edited = change(&text)?;
    if edited == text && path.exists() {
        return Ok(());
    }
    replace_text(path, &edited)
}

/// The text a writer of the settings file at `path` starts from: the
/// file's, or the format line alone when there is none or it is blank. A
/// file that is there but cannot be read (a byte that is not UTF-8, a disk
/// error) is refused, never replaced by one holding only the new line.
pub fn text_to_edit(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) if !is_blank(&text) => Ok(text),
        Ok(_) => Ok(format!("format = {FORMAT}\n")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(format!("format = {FORMAT}\n")),
        Err(e) => Err(e).with_context(|| not_replaced(path)),
    }
}

/// Whether a settings file's text sets nothing: empty, or only blank lines
/// and comments, as a first write cut short by a power cut leaves it.
fn is_blank(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .all(|line| line.is_empty() || line.starts_with('#'))
}

/// `could not read PATH, so it was left as it was`: why a writer refused.
fn not_replaced(path: &Path) -> String {
    trf(
        "could not read {path}, so it was left as it was; fix or move it, then try again",
        &[("path", &path.display().to_string())],
    )
}

/// How long a writer waits for another's write of the same file to end,
/// which takes milliseconds, before it says so rather than freeze a panel.
const HOLD_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// How old a lock is when its writer is taken to have died (a power cut, a
/// killed process), so the next writer takes it over.
const HOLD_STALE: std::time::Duration = std::time::Duration::from_secs(10);

/// The lock of a settings file, held from a writer's read to its rename;
/// taken out when dropped.
struct Held(PathBuf);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The lock every writer of the settings file at `path` holds from its read
/// to its rename: a file beside it, made only if it is not there
/// (`create_new`), so one writer at a time has it, and there only while a
/// write lasts. Its folder is made first.
fn hold(path: &Path) -> Result<Held> {
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        fs::create_dir_all(dir).with_context(|| {
            trf(
                "could not make {path}",
                &[("path", &dir.display().to_string())],
            )
        })?;
    }
    let lock = PathBuf::from(format!("{}.edel-lock", path.display()));
    let start = std::time::Instant::now();
    loop {
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock)
        {
            Ok(_) => return Ok(Held(lock)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                let stale = fs::metadata(&lock)
                    .and_then(|meta| meta.modified())
                    .ok()
                    .and_then(|made| made.elapsed().ok())
                    .is_some_and(|age| age > HOLD_STALE);
                if stale {
                    let _ = fs::remove_file(&lock);
                } else if start.elapsed() < HOLD_WAIT {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                } else {
                    bail!(
                        "{}",
                        trf(
                            "another program is still changing {path}; try again",
                            &[("path", &path.display().to_string())]
                        )
                    );
                }
            }
            Err(e) => {
                return Err(e).with_context(|| {
                    trf(
                        "could not write {path}",
                        &[("path", &path.display().to_string())],
                    )
                });
            }
        }
    }
}

/// Writes a settings file's whole text to `path` (its folder made first),
/// through a file beside it that is synced and renamed over it, so a reader
/// never sees half a file and a power cut leaves the old file or the new
/// one. Every write of a settings file goes through it (ADR-010): the
/// writers above, Settings' theme edits, `edel settings` and the installer.
/// It holds the file's lock as [`edit`] does; a writer that read the file
/// itself is refused when the file there cannot be read.
pub fn write_text(path: &Path, edited: &str) -> Result<()> {
    let _held = hold(path)?;
    replace_text(path, edited)
}

/// [`write_text`] for a writer that holds the lock. A file that is there
/// and cannot be read is kept; a blank or missing one gets the format line
/// before the new text when that has none, so the file stays readable; a
/// file that is a link (a dotfiles manager's) is written where it points,
/// so the link stays.
fn replace_text(path: &Path, edited: &str) -> Result<()> {
    let target = match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
        }
        _ => path.to_path_buf(),
    };
    let blank = match fs::read_to_string(&target) {
        Ok(text) => is_blank(&text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => return Err(e).with_context(|| not_replaced(path)),
    };
    let no_format = edited
        .parse::<DocumentMut>()
        .is_ok_and(|doc| !doc.contains_key("format"));
    let edited = match blank && no_format {
        true => format!("format = {FORMAT}\n{edited}"),
        false => edited.to_string(),
    };
    // Each writer's own new file, so even one that took a dead writer's
    // lock never writes into another's; a full disk stops the write
    // halfway (M8.11): the file kept as it was, and the half-written one
    // taken out, not left to fill the disk more.
    crate::files::replace(&target, edited.as_bytes()).with_context(|| {
        trf(
            "could not write {path}",
            &[("path", &path.display().to_string())],
        )
    })
}

/// Makes the settings file at `from` the one at `to`, its own copy. A file
/// in a newer format brings the `.v<N>` this release reads beside it, so
/// this release reads it at `to` too (ADR-008): what `edel settings apply`
/// keeps as the machine's file and `edel install` copies onto a new disk.
pub fn copy_file(from: &Path, to: &Path) -> Result<()> {
    let text = fs::read_to_string(from).with_context(|| could_not_read(from))?;
    if format(&text).is_ok_and(|f| f > FORMAT) {
        let older = versioned(from, FORMAT);
        let older_text = fs::read_to_string(&older).with_context(|| could_not_read(&older))?;
        write_text(&versioned(to, FORMAT), &older_text)?;
    }
    write_text(to, &text).with_context(|| {
        trf(
            "could not save {path}",
            &[("path", &to.display().to_string())],
        )
    })
}

/// Moves the settings file at `from` to `to`, with every `.v<N>` beside it,
/// the older formats first, so a file is never left without the format
/// this release reads.
pub fn move_file(from: &Path, to: &Path) -> Result<()> {
    for format in 1..=FORMAT {
        let old = versioned(from, format);
        if old.exists() {
            fs::rename(&old, versioned(to, format))?;
        }
    }
    fs::rename(from, to).with_context(|| {
        trf(
            "could not rename {from} to {to}",
            &[
                ("from", &from.display().to_string()),
                ("to", &to.display().to_string()),
            ],
        )
    })
}

/// `edel settings set KEY=VALUE` on a file's text (ADR-008, writers): checks
/// the key and value as strictly as `check`, then changes that one value in
/// place, so comments, order and keys this release does not know survive
/// byte for byte. VALUE is TOML when it reads as TOML (`true`, `2`,
/// `["a"]`, `"x"`) and plain text otherwise, so `hostname=lab-1` works.
pub fn set(text: &str, key: &str, value: &str) -> Result<String> {
    if let Some(message) = retired_message(key, crate::key_help::find(key)) {
        bail!("{message}");
    }
    let path: Vec<&str> = key.split('.').collect();
    let entry = known_key(key, &path)?;
    let value = normalize(entry.kind, &value_from_arg(value)).map_err(|m| anyhow!("{key}: {m}"))?;
    if !entry.supported {
        bail!(
            "{}",
            trf(
                "{key}: not supported yet; this release does not act on it, so it cannot be set",
                &[("key", key)]
            )
        );
    }
    let new = toml_edit_value(&value)?;
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| mistake(text, e.span(), e.message()))?;
    let (last, parents) = path.split_last().context(tr(
        "no key given; write KEY=VALUE, such as network.hostname=lab-1",
    ))?;
    let mut table = doc.as_table_mut();
    for (i, part) in parents.iter().enumerate() {
        let item = table.entry(part).or_insert_with(|| {
            let mut new = toml_edit::Table::new();
            // Only the table holding the key gets a [header].
            new.set_implicit(i + 1 < parents.len());
            toml_edit::Item::Table(new)
        });
        table = item.as_table_mut().with_context(|| {
            trf(
                "{table} is not a table in the file; change {key} by hand",
                &[("table", &path[..=i].join(".")), ("key", key)],
            )
        })?;
    }
    match table.get_mut(last).and_then(toml_edit::Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(last, toml_edit::Item::Value(new));
        }
    }
    let text = doc.to_string();
    // A shortcut must leave the table whole: no two actions on one key.
    if path.first() == Some(&"shortcuts") {
        let lines = crate::shortcuts::check(&read(&text)?.file.shortcuts);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
    }
    // A look names a built-in look or one of the file's own (M5.10c5c).
    if key == "lock_screen.look" {
        if let Some(message) = look_problem(&read(&text)?.file) {
            bail!("{key}: {message}");
        }
    }
    // A colour names a colour token and keeps every pair readable (M5.12b1).
    if key == "appearance.accent" || key.starts_with("appearance.colours") {
        let lines = colour_problems(&read(&text)?.file);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
    }
    // A widget's colour reads over what lies behind it (M5.33d).
    if matches!(
        key,
        "lock_screen.widgets" | "lock_screen.looks" | "appearance.widgets"
    ) {
        let lines = widget_colour_problems(&read(&text)?.file);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
    }
    // A theme is named, and the theme in use is one of them (M5.12b6a).
    if key == "appearance.theme" || key.starts_with("themes.") {
        let lines = crate::themes::problems(&read(&text)?.file);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
    }
    // Each profile named is one this release has (M7.6), and what they
    // leave out keeps only the items they still bring (M7.6c).
    if key == "system.profiles" {
        let file = read(&text)?.file;
        let lines = crate::profiles::problems(&file);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
        let without = file.system.profiles_without.as_deref().unwrap_or_default();
        let kept = crate::profiles::left_out(&file);
        if kept.len() < without.len() {
            return match kept.is_empty() {
                true => unset(&text, WITHOUT),
                false => {
                    let array = Value::Array(kept.into_iter().map(Value::String).collect());
                    set(&text, WITHOUT, &array.to_string())
                }
            };
        }
    }
    // A preset is named, and the preset in use is one of them (M5.17).
    if key == "layout.preset" || key.starts_with("presets.") {
        let lines = crate::presets::problems(&read(&text)?.file);
        if !lines.is_empty() {
            bail!("{}", lines.join("; "));
        }
    }
    Ok(text)
}

/// Why `set` refuses `key` because a release stopped using it (M6.11), if
/// it did: `line` is the key's line in [`crate::key_help`].
fn retired_message(key: &str, line: Option<&crate::key_help::Help>) -> Option<String> {
    let version = line?.retired?;
    Some(trf(
        "{key}: no longer used since {version}; edel settings reset {key} takes it out",
        &[("key", key), ("version", version)],
    ))
}

/// The notes `check` gives for the keys a file holds that a release stopped
/// using (M6.11): `find` gives each key's line, as [`crate::key_help::find`].
fn retired_notes(
    text: &str,
    find: impl Fn(&str) -> Option<&'static crate::key_help::Help>,
) -> Vec<String> {
    let Ok(table) = toml::from_str::<Table>(text) else {
        return Vec::new();
    };
    let mut keys = Vec::new();
    present_keys(&table, "", &mut keys);
    keys.iter()
        .filter_map(|key| {
            let version = find(key)?.retired?;
            Some(trf(
                "{key}: no longer used since {version}",
                &[("key", key), ("version", version)],
            ))
        })
        .collect()
}

/// Every key a table holds, dotted, the tables' own names left out.
fn present_keys(table: &Table, prefix: &str, out: &mut Vec<String>) {
    for (name, value) in table {
        let key = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        match value {
            Value::Table(inner) => present_keys(inner, &key, out),
            _ => out.push(key),
        }
    }
}

/// Whether `kind` takes a list, which `KEY+=VALUE` and `KEY-=VALUE` edit
/// (M6.11): a list of texts, of Flatpak ids, of host names or of pictures.
fn is_list(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Texts
            | Kind::AppIds
            | Kind::Addons
            | Kind::Profiles
            | Kind::Without
            | Kind::Hosts
            | Kind::Pictures
    )
}

/// The value at `path` in `table`, if the file has it.
fn list_value_at<'a>(table: &'a Table, path: &[&str]) -> Option<&'a Value> {
    let (last, parents) = path.split_last()?;
    let mut here = table;
    for part in parents {
        here = here.get(*part)?.as_table()?;
    }
    here.get(*last)
}

/// `edel settings set KEY+=VALUE` (adds) and `KEY-=VALUE` (removes) on a
/// file's text (M6.11). Adding puts VALUE at the end of the list unless it is
/// there already; removing takes out its one item, which must be there. The
/// whole new list is written through [`set`], so it is checked as
/// `KEY=[...]` would be, and an empty list removes the key, as [`unset`]
/// does.
///
/// On a list the file's profiles add to (M7.6c), taking out an item a
/// profile brings also writes it to [`WITHOUT`], so the profile no longer
/// brings it, and adding it again takes it off there; the file's own list
/// gains it only when no profile brings it.
pub fn edit_list(text: &str, key: &str, value: &str, add: bool) -> Result<String> {
    // The slot's default add-ons are the system's to read (`os`); a part
    // built without it edits no add-ons.
    #[cfg(feature = "os")]
    let default = crate::addon_state::running_default();
    #[cfg(not(feature = "os"))]
    let default: Vec<String> = Vec::new();
    #[cfg(feature = "os")]
    let packs = crate::addon_state::packs(&default);
    #[cfg(not(feature = "os"))]
    let packs: Vec<String> = Vec::new();
    edit_list_with(text, key, value, add, &default, &packs)
}

/// [`edit_list`] with the slot's default add-ons and the hardware packs
/// among them given. A pack follows the machine's hardware, so it is never
/// written into the file's own list: taking one out writes it to
/// [`WITHOUT`], as for an item a profile brings.
fn edit_list_with(
    text: &str,
    key: &str,
    value: &str,
    add: bool,
    default: &[String],
    packs: &[String],
) -> Result<String> {
    let kept: Vec<String> = default
        .iter()
        .filter(|name| !packs.contains(name))
        .cloned()
        .collect();
    let text = &with_default_list(text, key, &kept)?;
    let item = list_item(value);
    let pack = key == "addons.installed" && packs.contains(&item);
    let file = (key != WITHOUT)
        .then(|| read(text).ok())
        .flatten()
        .map(|read| read.file)
        .filter(|file| pack || crate::profiles::brings(file, key, &item));
    let Some(file) = file else {
        return edit_own_list(text, key, value, add);
    };
    let quoted = format!("{item:?}");
    let without = file.system.profiles_without.unwrap_or_default();
    if add {
        return match without.contains(&item) {
            true => edit_own_list(text, WITHOUT, &quoted, false),
            false => Ok(text.to_string()),
        };
    }
    let table: Table = toml::from_str(text).map_err(|e| mistake(text, e.span(), e.message()))?;
    let path: Vec<&str> = key.split('.').collect();
    let own = list_value_at(&table, &path)
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().any(|v| v.as_str() == Some(item.as_str())));
    let text = match own {
        true => edit_own_list(text, key, &quoted, false)?,
        false => text.to_string(),
    };
    edit_own_list(&text, WITHOUT, &quoted, true)
}

/// `text` with the slot's default add-ons (`default`) written as its own
/// `addons.installed` when `key` is that list and the file names none of
/// its own (M8.17c): a change to the list starts from what the machine
/// has, so adding printing to a stick keeps its desktop. Any other key, or
/// a file with its own list, is unchanged.
fn with_default_list(text: &str, key: &str, default: &[String]) -> Result<String> {
    if key != "addons.installed" || default.is_empty() {
        return Ok(text.to_string());
    }
    let Ok(read) = read(text) else {
        return Ok(text.to_string());
    };
    if read.file.addons.installed.is_some() {
        return Ok(text.to_string());
    }
    let without = read.file.system.profiles_without.unwrap_or_default();
    let mut text = text.to_string();
    for name in default.iter().filter(|n| !without.contains(n)) {
        text = edit_own_list(&text, key, name, true)?;
    }
    Ok(text)
}

/// The key that names what the profiles leave out (M7.6c).
pub const WITHOUT: &str = "system.profiles_without";

/// A list item as the arguments of `set` read it: a quoted text and a bare
/// word both give the text.
fn list_item(value: &str) -> String {
    match value_from_arg(value) {
        Value::String(text) => text,
        _ => value.to_string(),
    }
}

/// [`edit_list`] on the file's own list alone.
fn edit_own_list(text: &str, key: &str, value: &str, add: bool) -> Result<String> {
    let path: Vec<&str> = key.split('.').collect();
    let entry = known_key(key, &path)?;
    if !is_list(entry.kind) {
        bail!(
            "{}",
            trf(
                "{key}: += and -= work on lists only; this key holds one value, so use {key}=VALUE",
                &[("key", key)]
            )
        );
    }
    let item = list_item(value);
    let table: Table = toml::from_str(text).map_err(|e| mistake(text, e.span(), e.message()))?;
    let mut list: Vec<String> = match list_value_at(&table, &path) {
        None => Vec::new(),
        Some(Value::Array(items)) if items.iter().all(Value::is_str) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_string))
            .collect(),
        Some(_) => bail!(
            "{}",
            trf(
                "{key} is not a list in the file; change it by hand",
                &[("key", key)]
            )
        ),
    };
    if add {
        if !list.contains(&item) {
            list.push(item);
        }
    } else {
        if !list.contains(&item) {
            bail!(
                "{}",
                trf(
                    "{key}: {item} is not in the list",
                    &[("key", key), ("item", &format!("{item:?}"))]
                )
            );
        }
        list.retain(|kept| *kept != item);
    }
    if list.is_empty() {
        return unset(text, key);
    }
    let array = Value::Array(list.into_iter().map(Value::String).collect());
    set(text, key, &array.to_string())
}

/// `edel settings reset KEY` on a file's text: removes the key, and tables
/// left empty by it, so the release decides again (ADR-008). Every other
/// byte stays. A key this release does not know can be removed too. A
/// user's table stays when its last key goes, so apply still looks after
/// the user and takes back what the key gave, such as admin.
pub fn unset(text: &str, key: &str) -> Result<String> {
    unset_all(text, &[key])
}

/// `text` with every line of `over` whose key `takes` accepts laid over
/// it, as readers lay a person's file over the machine's: a value, a list
/// or a list of tables replaces the one at the same key, and a table is
/// walked key by key. Everything else in `text`, its comments and keys this
/// release does not know included, stays as it is. What `edel settings
/// export` writes a person's own settings into the machine's with.
pub fn lay_over(text: &str, over: &str, takes: impl Fn(&str) -> bool) -> Result<String> {
    let parse = |text: &str| {
        text.parse::<DocumentMut>()
            .map_err(|e: toml_edit::TomlError| mistake(text, e.span(), e.message()))
    };
    let mut doc = parse(text)?;
    let over = parse(over)?;
    let mut leaves = Vec::new();
    leaves_of(over.as_table(), &mut Vec::new(), &mut leaves);
    for (path, item) in leaves {
        let key = path.join(".");
        if key == "format" || !takes(&key) {
            continue;
        }
        let (last, parents) = path.split_last().expect("a leaf has a key");
        let mut table = doc.as_table_mut();
        for (i, part) in parents.iter().enumerate() {
            let fresh = || {
                let mut new = toml_edit::Table::new();
                new.set_implicit(i + 1 < parents.len());
                toml_edit::Item::Table(new)
            };
            let entry = table.entry(part).or_insert_with(fresh);
            if !entry.is_table() {
                *entry = fresh();
            }
            table = entry.as_table_mut().expect("made a table above");
        }
        table.insert(last, item.clone());
    }
    Ok(doc.to_string())
}

/// Each key of `table` below `path` that holds no table of its own, with
/// its item, in the file's order.
fn leaves_of<'a>(
    table: &'a toml_edit::Table,
    path: &mut Vec<String>,
    leaves: &mut Vec<(Vec<String>, &'a toml_edit::Item)>,
) {
    for (key, item) in table.iter() {
        path.push(key.to_string());
        // A table kept whole (`shortcuts.apps`) is one leaf, so the export
        // replaces it whole as the desktop does (M8.115).
        match item.as_table() {
            Some(inner) if !replaced_whole(&path.join(".")) => leaves_of(inner, path, leaves),
            _ => leaves.push((path.clone(), item)),
        }
        path.pop();
    }
}

/// `edel settings reset KEY...` on a file's text: removes each key the
/// file holds, as `unset` does. A key already at its default is passed
/// over while another one is removed, so resetting a group needs no care
/// for which of its keys are set; only when none is in the file does it
/// refuse, as there is nothing to reset.
pub fn unset_all(text: &str, keys: &[&str]) -> Result<String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| mistake(text, e.span(), e.message()))?;
    let mut removed = false;
    for key in keys {
        removed |= remove_key(&mut doc, key)?;
    }
    // With no profile named, none leaves anything out (M7.6c).
    if keys.contains(&"system.profiles") {
        remove_key(&mut doc, WITHOUT)?;
    }
    if !removed {
        match keys {
            [key] => bail!(
                "{}",
                trf(
                    "{key} is not in the file, so it already has its default; there is nothing to reset",
                    &[("key", key)]
                )
            ),
            _ => bail!(
                "{}",
                trf(
                    "none of {keys} is in the file, so they already have their defaults; there is nothing to reset",
                    &[("keys", &keys.join(", "))]
                )
            ),
        }
    }
    Ok(doc.to_string())
}

/// Removes `key` from `doc`; whether it was there.
fn remove_key(doc: &mut DocumentMut, key: &str) -> Result<bool> {
    let path: Vec<&str> = key.split('.').collect();
    Ok(match path.as_slice() {
        ["users", name, last] => doc
            .get_mut("users")
            .and_then(|users| users.as_table_like_mut()?.get_mut(name))
            .and_then(|user| user.as_table_like_mut())
            .is_some_and(|user| user.remove(last).is_some()),
        _ => remove_path(doc.as_table_mut(), &path)?,
    })
}

fn remove_path(table: &mut toml_edit::Table, path: &[&str]) -> Result<bool> {
    let [first, rest @ ..] = path else {
        return Ok(false);
    };
    if rest.is_empty() {
        return Ok(table.remove(first).is_some());
    }
    let Some(inner) = table.get_mut(first) else {
        return Ok(false);
    };
    let inner = inner.as_table_mut().with_context(|| {
        trf(
            "{table} is not a table in the file; change it by hand",
            &[("table", first)],
        )
    })?;
    let removed = remove_path(inner, rest)?;
    if removed && inner.is_empty() {
        table.remove(first);
    }
    Ok(removed)
}

/// The key table's entry for `path`, or why a writer refuses it.
fn known_key(key: &str, path: &[&str]) -> Result<&'static Key> {
    let names: Vec<String> = path.iter().map(|p| p.to_string()).collect();
    if path.first() == Some(&"users") && path.len() > 1 && !is_user_name(path[1]) {
        bail!(
            "{}",
            trf(
                "{key}: {why}",
                &[("key", key), ("why", &not_a_username(path[1]))]
            )
        );
    }
    // A scheme's table holds colours, not one colour (M5.12b1).
    if path.len() == 3
        && path[..2] == ["appearance", "colours"]
        && matches!(path[2], "light" | "dark")
    {
        bail!(
            "{}",
            trf(
                "{key} is a table of colours; set one colour in it, such as {key}.panel",
                &[("key", key)]
            )
        );
    }
    KEYS.iter()
        .find(|k| matches(k.path, &names, false))
        .ok_or_else(|| anyhow!("{}", no_such_key(key)))
}

/// What `get` and `set` say of a key no page or key has (row 51): the
/// nearest key when one is close, else where the keys are listed. The one
/// text for both commands, so the same mistake reads the same.
pub fn no_such_key(key: &str) -> String {
    match nearest_key(key) {
        Some(near) => trf(
            "{key}: no such key or page; did you mean {near}? edel settings lists the pages",
            &[("key", key), ("near", &near)],
        ),
        None => trf(
            "{key}: no such key or page; edel settings lists the pages",
            &[("key", key)],
        ),
    }
}

/// What is said of a key no page has, by `check` and `apply`: the nearest
/// key when one is close, else where the keys are listed.
fn unknown_key(key: &str) -> String {
    match nearest_key(key) {
        Some(near) => trf("unknown key; did you mean {near}?", &[("near", &near)]),
        None => {
            tr("unknown key; edel settings lists the pages, and edel settings get PAGE their keys")
                .to_string()
        }
    }
}

/// The known key nearest to the mistyped `key`, such as `layout.preset` for
/// `shell.presset`, when one is close enough to be meant; a name standing
/// for `*`, such as a user's or a screen's, is kept as typed.
pub fn nearest_key(key: &str) -> Option<String> {
    let typed: Vec<&str> = key.split('.').collect();
    KEYS.iter()
        .filter_map(|k| {
            let parts: Vec<&str> = k.path.split('.').collect();
            (parts.len() == typed.len()).then(|| {
                parts
                    .iter()
                    .zip(&typed)
                    .map(|(p, t)| if *p == "*" { *t } else { *p })
                    .collect::<Vec<_>>()
                    .join(".")
            })
        })
        .chain(PAGES.iter().map(|p| p.section.to_string()))
        .map(|candidate| (distance(key, &candidate), candidate))
        .filter(|(d, candidate)| *d > 0 && *d <= (candidate.len() / 4).max(2))
        .min_by_key(|(d, _)| *d)
        .map(|(_, candidate)| candidate)
}

/// The value among `allowed` nearest to the mistyped `value`.
pub(crate) fn nearest_value<'a>(value: &str, allowed: &[&'a str]) -> Option<&'a str> {
    allowed
        .iter()
        .map(|a| (distance(value, a), *a))
        .filter(|(d, a)| *d > 0 && *d <= (a.len() / 3).max(2))
        .min_by_key(|(d, _)| *d)
        .map(|(_, a)| a)
}

/// How many letters to add, drop or change to turn `a` into `b`
/// (Levenshtein's distance).
pub fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let replaced = previous + usize::from(ca != *cb);
            previous = row[j + 1];
            row[j + 1] = replaced.min(row[j] + 1).min(previous + 1);
        }
    }
    row[b.len()]
}

fn value_from_arg(raw: &str) -> Value {
    toml::from_str::<Table>(&format!("v = {raw}"))
        .ok()
        .and_then(|mut t| t.remove("v"))
        .unwrap_or_else(|| Value::String(raw.to_string()))
}

fn toml_edit_value(value: &Value) -> Result<toml_edit::Value> {
    let mut table = Table::new();
    table.insert("v".into(), value.clone());
    let doc: DocumentMut = toml::to_string(&table)?.parse()?;
    // A list of tables, such as panels.list, comes back as [[v]]
    // tables; it is written inline, on the key's one line.
    doc.get("v")
        .cloned()
        .and_then(|item| item.into_value().ok())
        .map(|mut v| {
            if let toml_edit::Value::Array(items) = &mut v {
                items.fmt();
                for item in items.iter_mut() {
                    if let toml_edit::Value::InlineTable(table) = item {
                        table.fmt();
                    }
                }
            }
            v.decor_mut().clear();
            v
        })
        .context(tr("cannot write the value"))
}

/// The settings file `path` with `.v1` added, for format 1.
pub fn versioned(path: &Path, format: i64) -> PathBuf {
    PathBuf::from(format!("{}.v{format}", path.display()))
}

fn format_of(table: &Table) -> Result<i64> {
    match table.get("format") {
        Some(Value::Integer(format)) if *format >= 1 => Ok(*format),
        Some(other) => bail!(
            "{}",
            trf(
                "format must be a whole number from 1, not {value}",
                &[("value", &other.to_string())]
            )
        ),
        None => bail!(
            "{}",
            trf(
                "the file has no format; add format = {current} at the top",
                &[("current", &FORMAT.to_string())]
            )
        ),
    }
}

fn read_table(table: &Table) -> Result<Read> {
    let mut problems = Vec::new();
    let mut later = Vec::new();
    let kept = clean(table, &[], &mut problems, &mut later);
    let mut ignored = Vec::new();
    let file: SettingsFile =
        serde_ignored::deserialize(Value::Table(kept), |path| ignored.push(path.to_string()))
            .context(tr("the key table and the structs disagree"))?;
    // The key table already left out unknown keys; anything ignored here is
    // a key the table lists but the structs lack, which a test prevents.
    problems.extend(ignored.into_iter().map(|key| Problem {
        message: unknown_key(&key),
        key,
    }));
    // A preset starting from a built-in preset this release lacks is read as
    // Classic, and the file says so (M5.17).
    for (name, own) in &file.presets {
        if !crate::presets::is_built_in(&own.preset) && !file.presets.contains_key(&own.preset) {
            problems.push(Problem {
                key: format!("presets.{name}.preset"),
                message: crate::presets::lacks_note(&own.preset),
            });
        }
    }
    Ok(Read {
        file,
        problems,
        later,
    })
}

/// Keeps the keys of `table` (found at `at`) that the key table knows with
/// a value of the right kind, and reports the rest.
fn clean(
    table: &Table,
    at: &[String],
    problems: &mut Vec<Problem>,
    later: &mut Vec<String>,
) -> Table {
    let mut kept = Table::new();
    for (name, value) in table {
        let mut path = at.to_vec();
        path.push(name.clone());
        let shown = path.join(".");
        if at.is_empty() && name == "format" {
            kept.insert(name.clone(), value.clone());
        } else if at.is_empty() && name == "presets" {
            // The person's own layout presets, each checked as its own table (M5.17).
            match value {
                Value::Table(inner) => {
                    let mut own = Table::new();
                    for (preset, value) in inner {
                        match value {
                            Value::Table(table) => {
                                let table = clean_own(preset, table, problems, later);
                                own.insert(preset.clone(), Value::Table(table));
                            }
                            _ => problems.push(Problem {
                                key: format!("presets.{preset}"),
                                message: tr("expected a table").into(),
                            }),
                        }
                    }
                    kept.insert(name.clone(), Value::Table(own));
                }
                _ => problems.push(Problem {
                    key: shown,
                    message: tr("expected a table").into(),
                }),
            }
        } else if at == ["users"] && !is_user_name(name) {
            problems.push(Problem {
                key: shown,
                message: not_a_username(name),
            });
        } else if at == ["appearance", "colours"] && matches!(name.as_str(), "light" | "dark") {
            // A scheme's own table of colours, read as its own keys (M5.12b1).
            match value {
                Value::Table(inner) => {
                    let inner = clean(inner, &path, problems, later);
                    kept.insert(name.clone(), Value::Table(inner));
                }
                _ => problems.push(Problem {
                    key: shown,
                    message: tr("expected a table").into(),
                }),
            }
        } else if KEYS
            .iter()
            .any(|k| k.kind == Kind::AppKeys && matches(k.path, &path, false))
        {
            // Each app's keys are checked alone, so one bad line leaves the rest (M8.115).
            match value {
                Value::Table(apps) => {
                    let mut kept_apps = Table::new();
                    for (app, text) in apps {
                        match app_keys(app, text) {
                            Ok(value) => {
                                kept_apps.insert(app.clone(), value);
                            }
                            Err(message) => problems.push(Problem {
                                key: format!("{shown}.{app}"),
                                message,
                            }),
                        }
                    }
                    kept.insert(name.clone(), Value::Table(kept_apps));
                }
                _ => problems.push(Problem {
                    key: shown,
                    message: tr(
                        "apps and their keys, such as { \"org.gnome.Calculator\" = \"Super+C\" }",
                    )
                    .into(),
                }),
            }
        } else if let Some(key) = KEYS.iter().find(|k| matches(k.path, &path, false)) {
            match normalize(key.kind, value) {
                Ok(value) => {
                    if !key.supported {
                        later.push(shown);
                    }
                    kept.insert(name.clone(), value);
                }
                Err(message) => problems.push(Problem {
                    key: shown,
                    message,
                }),
            }
        } else if KEYS.iter().any(|k| matches(k.path, &path, true)) {
            match value {
                Value::Table(inner) => {
                    let inner = clean(inner, &path, problems, later);
                    kept.insert(name.clone(), Value::Table(inner));
                }
                _ => problems.push(Problem {
                    key: shown,
                    message: tr("expected a table").into(),
                }),
            }
        } else {
            problems.push(Problem {
                message: unknown_key(&shown),
                key: shown,
            });
        }
    }
    kept
}

/// Keeps the keys of one of the person's own presets (`[presets.NAME]`, M5.17):
/// `preset`, the built-in it starts from, and the `[layout]` keys, which
/// [`clean`] checks as the layout's own, so a preset's value gets the same
/// check a layout's does. `name` names the table in the problems' keys.
fn clean_own(
    name: &str,
    table: &Table,
    problems: &mut Vec<Problem>,
    later: &mut Vec<String>,
) -> Table {
    let mut kept = Table::new();
    let mut layout = Table::new();
    for (key, value) in table {
        if key != "preset" {
            layout.insert(key.clone(), value.clone());
        } else if value.as_str().is_some_and(crate::themes::is_name) {
            kept.insert(key.clone(), value.clone());
        } else {
            problems.push(Problem {
                key: format!("presets.{name}.preset"),
                message: tr("a built-in preset's name in quotes, such as \"hive\"").into(),
            });
        }
    }
    let mut wrapped = Table::new();
    wrapped.insert("layout".into(), Value::Table(layout));
    let mut found = Vec::new();
    if let Some(Value::Table(cleaned)) = clean(&wrapped, &[], &mut found, later).remove("layout") {
        for (key, value) in cleaned {
            kept.insert(key, value);
        }
    }
    problems.extend(found.into_iter().map(|problem| {
        Problem {
            key: problem
                .key
                .replacen("layout.", &format!("presets.{name}."), 1),
            message: problem.message,
        }
    }));
    kept
}

/// Whether `path` is the key `pattern` or, with `prefix`, a table on the
/// way to it.
fn matches(pattern: &str, path: &[String], prefix: bool) -> bool {
    let parts: Vec<&str> = pattern.split('.').collect();
    let fits = if prefix {
        parts.len() > path.len()
    } else {
        parts.len() == path.len()
    };
    fits && parts
        .iter()
        .zip(path)
        .all(|(p, name)| *p == "*" || p == name)
}

/// What a refused `network.hostname` says, the same for every writer and
/// reader (row 54).
fn hostname_refusal(value: &Value) -> String {
    trf(
        "{value} is not a computer name; give letters, digits and hyphens, up to 63, such as lab-1",
        &[("value", &value.to_string())],
    )
}

/// `value` if it is of `kind` (a whole number becomes a number where one
/// is expected), else what is wrong with it.
fn normalize(kind: Kind, value: &Value) -> Result<Value, String> {
    let fail = |expected: &str| {
        Err(trf(
            "expected {expected}, not {value}",
            &[("expected", expected), ("value", &value.to_string())],
        ))
    };
    match (kind, value) {
        (Kind::Text, Value::String(_)) | (Kind::Flag, Value::Boolean(_)) => Ok(value.clone()),
        (Kind::Text, _) => fail(tr("text in quotes")),
        (Kind::Flag, _) => fail(tr("true or false")),
        (Kind::Texts, Value::Array(items)) if items.iter().all(Value::is_str) => Ok(value.clone()),
        (Kind::Texts, _) => fail(tr("a list of texts in quotes")),
        (Kind::Whole, Value::Integer(n)) if u32::try_from(*n).is_ok() => Ok(value.clone()),
        (Kind::Whole, _) => fail(tr("a whole number from 0")),
        (Kind::Number, Value::Float(n)) if n.is_finite() => Ok(value.clone()),
        (Kind::Number, Value::Integer(n)) => Ok(Value::Float(*n as f64)),
        (Kind::Number, _) => fail(tr("a number")),
        (Kind::Pair, Value::Array(items))
            if items.len() == 2 && items.iter().all(Value::is_integer) =>
        {
            Ok(value.clone())
        }
        (Kind::Pair, _) => fail(tr("two whole numbers, such as [0, 0]")),
        (Kind::OneOf(allowed), Value::String(s)) if allowed.contains(&s.as_str()) => {
            Ok(value.clone())
        }
        (Kind::OneOf(allowed), Value::String(s)) => Err(match nearest_value(s, allowed) {
            Some(near) => trf(
                "unknown value {value}; did you mean {near}? Use {allowed}",
                &[
                    ("value", &format!("{s:?}")),
                    ("near", near),
                    ("allowed", &or_list(allowed)),
                ],
            ),
            None => trf(
                "unknown value {value}; use {allowed}",
                &[("value", &format!("{s:?}")), ("allowed", &or_list(allowed))],
            ),
        }),
        (Kind::OneOf(allowed), _) => fail(&or_list(allowed)),
        (Kind::WholeOf(allowed), Value::Integer(n)) if allowed.contains(n) => Ok(value.clone()),
        (Kind::WholeFromTo(least, most), Value::Integer(n)) if (least..=most).contains(n) => {
            Ok(value.clone())
        }
        (Kind::WholeFromTo(least, most), _) => fail(&trf(
            "a whole number from {least} to {most}",
            &[("least", &least.to_string()), ("most", &most.to_string())],
        )),
        (Kind::WholeOf(allowed), _) => {
            let allowed: Vec<String> = allowed.iter().map(|n| n.to_string()).collect();
            let allowed: Vec<&str> = allowed.iter().map(String::as_str).collect();
            fail(&or_list(&allowed))
        }
        (Kind::Hostname, Value::String(s)) if is_hostname(s) => Ok(value.clone()),
        (Kind::Hostname, _) => Err(hostname_refusal(value)),
        (Kind::Shell, Value::String(s)) if is_shell_path(s) => Ok(value.clone()),
        (Kind::Shell, _) => fail(tr("a login shell's full path, such as \"/bin/sh\"")),
        (Kind::Keys, Value::String(s)) => crate::shortcuts::normalize(s).map(Value::String),
        (Kind::Keys, _) => fail(tr("keys in quotes, such as \"Super+Q\"")),
        (Kind::Panels, Value::Array(_)) => {
            let panels: Vec<crate::presets::Panel> =
                value.clone().try_into().map_err(|e: toml::de::Error| {
                    trf(
                        "expected panels as a preset writes them: {why}",
                        &[("why", e.message())],
                    )
                })?;
            crate::presets::check_panels(&panels).map_err(|e| e.to_string())?;
            Ok(value.clone())
        }
        (Kind::LockParts, Value::Array(_)) => {
            let parts: Vec<crate::lock_screen::Placed> =
                value.clone().try_into().map_err(|e: toml::de::Error| {
                    trf(
                        "expected widgets as the lock screen writes them: {why}",
                        &[("why", e.message())],
                    )
                })?;
            crate::lock_screen::check(&parts)?;
            Ok(value.clone())
        }
        (Kind::LockParts, _) => fail(tr(
            "a list of widgets, such as [{ widget = \"person\", at = \"centre\" }]",
        )),
        (Kind::DesktopWidgets, Value::Array(_)) => {
            let parts: Vec<crate::lock_screen::Placed> =
                value.clone().try_into().map_err(|e: toml::de::Error| {
                    trf(
                        "expected widgets as the desktop writes them: {why}",
                        &[("why", e.message())],
                    )
                })?;
            crate::lock_screen::check_desktop(&parts)?;
            Ok(value.clone())
        }
        (Kind::DesktopWidgets, _) => fail(tr(
            "a list of widgets, such as [{ widget = \"clock\", at = \"top_right\" }]",
        )),
        (Kind::LockLook, Value::String(s)) if crate::lock_screen::is_look_name(s) => {
            Ok(value.clone())
        }
        (Kind::LockLook, Value::String(s)) => Err(trf(
            "{value} is not a look's name; use letters, digits and hyphens, such as \"minimal\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::LockLook, _) => fail(tr("a look's name in quotes, such as \"minimal\"")),
        (Kind::LockBackground, Value::String(s))
            if crate::lock_screen::parse_background(s).is_some() =>
        {
            Ok(value.clone())
        }
        (Kind::LockBackground, Value::String(s)) => Err(trf(
            "{value} is not a wallpaper for the lock screen; give backdrop, blurred, sharp, a colour such as \"#1f2b48\", or a picture's full path such as \"/home/you/lock.png\" (to show the look's, run edel settings reset on this key)",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::LockBackground, _) => fail(tr(
            "a wallpaper in quotes, such as \"blurred\" or \"#1f2b48\"",
        )),
        (Kind::LockLooks, Value::Table(_)) => {
            let looks: BTreeMap<String, OwnLook> =
                value.clone().try_into().map_err(|e: toml::de::Error| {
                    trf(
                        "expected looks as the lock screen writes them: {why}",
                        &[("why", e.message())],
                    )
                })?;
            crate::lock_screen::check_looks(&looks)?;
            Ok(value.clone())
        }
        (Kind::LockLooks, _) => fail(tr(
            "looks as tables, such as { home = { widgets = [{ widget = \"person\", at = \"centre\" }] } }",
        )),
        (Kind::Theme, Value::String(s)) if crate::themes::is_name(s) => Ok(value.clone()),
        (Kind::Theme, Value::String(s)) => Err(trf(
            "{value} is not a theme's name; use letters, digits and hyphens, such as \"aurora\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Theme, _) => fail(tr("a theme's name in quotes, such as \"aurora\"")),
        (Kind::OwnTheme, Value::Table(table)) => {
            crate::themes::check_table(table)?;
            // The values are checked as the appearance keys are, so a
            // theme's radius is the same whole number a file's would be.
            let mut values = Table::new();
            for (key, value) in table {
                if key != "title" && key != "pictures" {
                    values.insert(key.clone(), value.clone());
                }
            }
            let mut wrapped = Table::new();
            wrapped.insert("appearance".into(), Value::Table(values));
            let (mut problems, mut later) = (Vec::new(), Vec::new());
            clean(&wrapped, &[], &mut problems, &mut later);
            match problems.first() {
                Some(problem) => Err(problem.to_string()),
                None => Ok(value.clone()),
            }
        }
        (Kind::OwnTheme, _) => fail(tr(
            "a theme as a table, such as { pictures = [\"aurora\"], accent = \"wallpaper\" }",
        )),
        (Kind::Preset, Value::String(s)) if crate::themes::is_name(s) => Ok(value.clone()),
        (Kind::Preset, Value::String(s)) => Err(trf(
            "{value} is not a preset's name; use letters, digits and hyphens, such as \"my-hive\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Preset, _) => fail(tr("a preset's name in quotes, such as \"hive\"")),
        (Kind::OwnPreset, Value::Table(table)) => {
            let mut problems = Vec::new();
            clean_own("", table, &mut problems, &mut Vec::new());
            match problems.first() {
                Some(problem) => Err(problem.message.clone()),
                None => Ok(value.clone()),
            }
        }
        (Kind::OwnPreset, _) => fail(tr(
            "a preset as a table, such as { preset = \"hive\", window_buttons = \"left\" }",
        )),
        (Kind::Resolution, Value::String(r)) if is_resolution(r) => Ok(value.clone()),
        (Kind::Resolution, _) => fail(tr("a resolution such as \"1920x1080\"")),
        (Kind::Keyboard, Value::String(s)) => {
            let rules = std::fs::read_to_string(crate::keyboard::RULES).ok();
            crate::keyboard::normalize(s, rules.as_deref()).map(Value::String)
        }
        (Kind::Keyboard, _) => fail(tr(
            "keyboard layouts in quotes, such as \"us\" or \"us,ru\"",
        )),
        (Kind::TimeZone, Value::String(s))
            if crate::timezones::known_in(Path::new(crate::places::ZONEINFO_DIR), s) =>
        {
            Ok(value.clone())
        }
        (Kind::TimeZone, Value::String(s)) => Err(trf(
            "{value} is not a time zone this machine knows; time zones are names such as \"Europe/Berlin\" or \"Asia/Tashkent\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::TimeZone, _) => fail(tr("a time zone in quotes, such as \"Europe/Berlin\"")),
        (Kind::Hosts, Value::Array(items)) => {
            let mut names = Vec::new();
            for item in items {
                match item.as_str() {
                    Some(name) if is_host(name) => names.push(name),
                    _ => {
                        return Err(trf(
                            "{item} is not a host name; use a name such as \"pool.ntp.org\" (letters, digits, hyphens and dots)",
                            &[("item", &item.to_string())],
                        ));
                    }
                }
            }
            if names.is_empty() || names.len() > MOST_HOSTS {
                return Err(trf(
                    "expected one to {most} host names, not {count} (to use the release's, run edel settings reset on this key)",
                    &[
                        ("most", &MOST_HOSTS.to_string()),
                        ("count", &names.len().to_string()),
                    ],
                ));
            }
            Ok(value.clone())
        }
        (Kind::Hosts, _) => fail(tr("a list of host names, such as [\"pool.ntp.org\"]")),
        (Kind::AppIds, Value::Array(items)) => {
            for item in items {
                match item.as_str() {
                    Some(id) if crate::apps::is_flatpak_id(id) => {}
                    _ => {
                        return Err(trf(
                            "{item} is not a Flatpak app id; an id is the app's reverse-DNS name, three or more parts joined by dots, such as \"io.mpv.Mpv\"",
                            &[("item", &item.to_string())],
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::AppIds, _) => fail(tr("a list of Flatpak app ids, such as [\"io.mpv.Mpv\"]")),
        (Kind::Addons, Value::Array(items)) => {
            for item in items {
                match item.as_str() {
                    Some(name) if crate::features::is_name(name) => {}
                    _ => {
                        return Err(trf(
                            "{item} is not an add-on name; a name is lowercase letters, digits and hyphens, such as \"fonts-cjk\" (edel addon list shows them)",
                            &[("item", &item.to_string())],
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::Addons, _) => fail(tr("a list of add-on names, such as [\"fonts-cjk\"]")),
        (Kind::Profiles, Value::Array(items))
            if items
                .iter()
                .all(|i| i.as_str().is_some_and(crate::features::is_name)) =>
        {
            Ok(value.clone())
        }
        (Kind::Profiles, _) => fail(tr("a list of profile names, such as [\"gaming\"]")),
        (Kind::Without, Value::Array(items))
            if items.iter().all(|i| {
                i.as_str()
                    .is_some_and(|i| crate::apps::is_flatpak_id(i) || crate::features::is_name(i))
            }) =>
        {
            Ok(value.clone())
        }
        (Kind::Without, _) => fail(tr(
            "a list of the app ids and add-on names the profiles bring, such as [\"com.valvesoftware.Steam\"]",
        )),
        (Kind::Channel, Value::String(s)) if is_channel(s) => Ok(value.clone()),
        (Kind::Channel, Value::String(s)) => Err(trf(
            "{value} is not a channel name; use lowercase letters, digits and hyphens, such as \"stable\" or \"preview\" (to follow the channel this image was built for, run edel settings reset on this key)",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Channel, _) => fail(tr("a channel name in quotes, such as \"stable\"")),
        (Kind::Version, Value::String(s)) if crate::version::is_version(s) => Ok(value.clone()),
        (Kind::Version, Value::String(s)) => Err(trf(
            "{value} is not a version; write one such as \"2027.10.1\", as edel status shows",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Version, _) => fail(tr("a version in quotes, such as \"2027.10.1\"")),
        (Kind::Hours, Value::String(s)) if hours(s).is_some() => Ok(value.clone()),
        (Kind::Hours, Value::String(s)) => Err(trf(
            "{value} is not a span of hours; write the start and the end in 24-hour time, such as \"02:00-04:00\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Hours, _) => fail(tr("a span of hours in quotes, such as \"02:00-04:00\"")),
        (Kind::CursorTheme, Value::String(s)) => match cursor_theme_problem(s) {
            None => Ok(value.clone()),
            Some(problem) => Err(problem),
        },
        (Kind::CursorTheme, _) => fail(tr("a cursor theme's name in quotes, such as \"default\"")),
        (Kind::IconTheme, Value::String(s)) => match icon_theme_problem(s) {
            None => Ok(value.clone()),
            Some(problem) => Err(problem),
        },
        (Kind::IconTheme, _) => fail(tr("an icon theme's name in quotes, such as \"Edel\"")),
        (Kind::Wallpaper, Value::String(s)) if crate::wallpapers::is_form(s) => Ok(value.clone()),
        (Kind::Wallpaper, Value::String(s)) => Err(wallpaper_problem(s)),
        (Kind::Wallpaper, _) => fail(tr(
            "a wallpaper's name, a picture's path or a colour in quotes, such as \"hills\"",
        )),
        // Each entry is checked as `appearance.wallpaper` is, with its
        // number; `""` is Appearance's and needs no check.
        (Kind::WallpaperList, Value::Array(items)) => {
            for (at, item) in items.iter().enumerate() {
                match item.as_str() {
                    Some("") => {}
                    Some(s) if crate::wallpapers::is_form(s) => {}
                    Some(s) => {
                        return Err(trf(
                            "entry {number}: {problem}",
                            &[
                                ("number", &(at + 1).to_string()),
                                ("problem", &wallpaper_problem(s)),
                            ],
                        ));
                    }
                    None => {
                        return fail(tr(
                            "a list of wallpapers in quotes, one per workspace, such as [\"\", \"#336699\"]",
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::WallpaperList, _) => fail(tr(
            "a list of wallpapers in quotes, one per workspace, such as [\"\", \"#336699\"]",
        )),
        (Kind::Pictures, Value::Array(items)) => {
            let mut pictures = Vec::new();
            for item in items {
                match item.as_str() {
                    Some(picture) => pictures.push(picture.to_string()),
                    None => return fail(tr("a list of pictures in quotes, such as [\"aurora\"]")),
                }
            }
            crate::themes::check_pictures(&pictures)?;
            Ok(value.clone())
        }
        (Kind::Pictures, _) => fail(tr(
            "a list of pictures in quotes, such as [\"aurora\", \"/home/you/sea.jpg\"]",
        )),
        (Kind::Panels, _) => fail(tr(
            "a list of panels, such as [{ edge = \"bottom\", end = [\"clock\"] }]",
        )),
        (Kind::AppWorkspaces, Value::Table(apps)) => {
            for (app, number) in apps {
                if !is_app_id(app) {
                    return Err(trf(
                        "{app} is not an app id; use the id an app's window gives, such as \"org.mozilla.firefox\"",
                        &[("app", &format!("{app:?}"))],
                    ));
                }
                match number {
                    Value::Integer(n)
                        if (1..=crate::presets::MOST_WORKSPACES as i64).contains(n) => {}
                    _ => {
                        return Err(trf(
                            "{app} has workspace {value}; use a whole number from 1 to {most}",
                            &[
                                ("app", &format!("{app:?}")),
                                ("value", &number.to_string()),
                                ("most", &crate::presets::MOST_WORKSPACES.to_string()),
                            ],
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::AppWorkspaces, _) => fail(tr(
            "apps and their workspace numbers, such as { \"org.mozilla.firefox\" = 2 }",
        )),
        (Kind::AppKeys, Value::Table(apps)) => {
            let mut written = Table::new();
            for (app, text) in apps {
                written.insert(app.clone(), app_keys(app, text)?);
            }
            Ok(Value::Table(written))
        }
        (Kind::AppKeys, _) => fail(tr(
            "apps and their keys, such as { \"org.gnome.Calculator\" = \"Super+C\" }",
        )),
        (Kind::AppChoices(allowed), Value::Table(apps)) => {
            for (app, choice) in apps {
                if !crate::apps::is_flatpak_id(app) {
                    return Err(trf(
                        "{app} is not a Flatpak app id; use one such as \"org.mozilla.firefox\"",
                        &[("app", &format!("{app:?}"))],
                    ));
                }
                match choice {
                    Value::String(s) if allowed.contains(&s.as_str()) => {}
                    _ => {
                        return Err(trf(
                            "{app} has {value}; choose {choices}",
                            &[
                                ("app", &format!("{app:?}")),
                                ("value", &choice.to_string()),
                                ("choices", &or_list(allowed)),
                            ],
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::AppFolder, Value::Table(apps)) => {
            for (app, folder) in apps {
                if !crate::apps::is_flatpak_id(app) {
                    return Err(trf(
                        "{app} is not a Flatpak app id; use one such as \"org.mozilla.firefox\"",
                        &[("app", &format!("{app:?}"))],
                    ));
                }
                match folder {
                    Value::String(f) if crate::app_permissions::folder_ok(f) => {}
                    _ => {
                        return Err(trf(
                            "{app} has {value}; use a folder in your home such as \"~/Projects\"",
                            &[("app", &format!("{app:?}")), ("value", &folder.to_string())],
                        ));
                    }
                }
            }
            Ok(value.clone())
        }
        (Kind::AppFolder, _) => fail(tr(
            "apps and one folder each, such as { \"io.github.qwersyk.Newelle\" = \"~/Projects\" }",
        )),
        (Kind::AppChoices(allowed), _) => fail(&trf(
            "apps and their choice, such as { \"org.mozilla.firefox\" = \"{first}\" }",
            &[("first", allowed[0])],
        )),
        (Kind::Accent, Value::String(s)) if crate::tokens::is_accent(s) => Ok(value.clone()),
        (Kind::Accent, Value::String(s)) => Err(trf(
            "{value} is not an accent; choose {choices} or a colour such as \"#d0363f\"",
            &[("value", &format!("{s:?}")), ("choices", &accent_choices())],
        )),
        (Kind::Accent, _) => fail(tr(
            "an accent's name or a colour in quotes, such as \"blue\"",
        )),
        (Kind::Colour, Value::String(s)) if crate::tokens::Colour::parse(s).is_some() => {
            Ok(value.clone())
        }
        (Kind::Colour, Value::String(s)) => Err(trf(
            "{value} is not a colour; use #rrggbb or #rrggbbaa, such as \"#1e1e2e\"",
            &[("value", &format!("{s:?}"))],
        )),
        (Kind::Colour, _) => fail(tr("a colour in quotes, such as \"#1e1e2e\"")),
    }
}

/// Why `value` is no wallpaper, in the words `appearance.wallpaper` gives
/// (M5.12b5): the one message both that key and each entry of
/// `workspaces.wallpapers` show.
fn wallpaper_problem(value: &str) -> String {
    trf(
        "{value} is not a wallpaper; give a wallpaper's name such as \"hills\", a picture's path, a colour such as \"#1f2b48\", or \"none\" (to show the release's, run edel settings reset on this key)",
        &[("value", &format!("{value:?}"))],
    )
}

/// The accents a person may choose, as an accent's message names them: the
/// release's names in the file's order, then `wallpaper` (M5.12b1).
pub(crate) fn accent_choices() -> String {
    let mut names: Vec<String> = crate::tokens::accents()
        .into_iter()
        .map(|(name, _, _)| name)
        .collect();
    names.push(crate::tokens::WALLPAPER_ACCENT.to_string());
    names.join(", ")
}

/// An app id as a window gives it (M5.2l): text with no whitespace or
/// control characters, such as `org.mozilla.firefox`.
pub fn is_app_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| !c.is_whitespace() && !c.is_control())
}

/// One app's entry in `[shortcuts.apps]` (M8.115) as the file holds it: its
/// keys, written the one way, or why they are refused
/// ([`crate::shortcuts::app_entry`]). A text is required.
fn app_keys(app: &str, text: &Value) -> Result<Value, String> {
    let Value::String(text) = text else {
        return Err(
            tr("apps and their keys, such as { \"org.gnome.Calculator\" = \"Super+C\" }").into(),
        );
    };
    crate::shortcuts::app_entry(app, text).map(|keys| Value::String(keys.to_string()))
}

/// A single DNS label, as `hostname` and `/etc/hostname` take it.
pub fn is_hostname(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// The longest channel name.
pub const MOST_CHANNEL: usize = 32;

/// The span `text` names, `"HH:MM-HH:MM"` in 24-hour time, as minutes
/// after midnight, start and end; None when it is not one. An end before
/// the start passes midnight; start and end the same is no span.
pub fn hours(text: &str) -> Option<(u16, u16)> {
    let clock = |t: &str| -> Option<u16> {
        let (h, m) = t.split_once(':')?;
        if h.len() != 2 || m.len() != 2 {
            return None;
        }
        let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    };
    let (start, end) = text.split_once('-')?;
    let (start, end) = (clock(start)?, clock(end)?);
    (start != end).then_some((start, end))
}

/// Whether `minute`, minutes after midnight, is inside the span `hours`
/// gives: from its start up to, not including, its end.
pub fn in_hours(span: (u16, u16), minute: u16) -> bool {
    let (start, end) = span;
    if start < end {
        (start..end).contains(&minute)
    } else {
        minute >= start || minute < end
    }
}

/// A release channel's name (M5.8c): it is written into the address of the
/// channel's release list, so only lowercase letters, digits and hyphens,
/// not starting or ending with a hyphen, up to [`MOST_CHANNEL`].
pub fn is_channel(name: &str) -> bool {
    (1..=MOST_CHANNEL).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// The channels Edel OS publishes (`docs/RELEASE.md`): `stable` moves with
/// each tagged release, `preview` with each merge. Settings offers these;
/// a machine may follow another a fleet or a test serves, by name.
pub const CHANNELS: &[&str] = &["stable", "preview"];

/// The channel a machine with none chosen and none built in follows.
pub const DEFAULT_CHANNEL: &str = "stable";

/// The channel a machine follows (M5.8c): `updates.channel` in the
/// machine's file, else `image`, the one its image was built for
/// (os-release's `EDEL_CHANNEL`), else [`DEFAULT_CHANNEL`]. It is a key of
/// the machine's, never a person's: the updater runs as root, and a line
/// in one person's file would show a channel the machine does not follow.
/// A name [`is_channel`] refuses is skipped, as every reader on a machine
/// skips what it cannot use.
pub fn channel(machine: Option<&str>, image: Option<&str>) -> String {
    chosen("updates.channel", machine, None)
        .filter(|c| is_channel(c))
        .or_else(|| image.filter(|c| !c.is_empty()).map(String::from))
        .unwrap_or_else(|| DEFAULT_CHANNEL.into())
}

/// A host name as a time server is named: dot-separated labels (each
/// as [`is_hostname`] takes one), at most 253 bytes.
pub fn is_host(name: &str) -> bool {
    name.len() <= 253 && name.split('.').all(is_hostname)
}

/// A login shell `/etc/passwd` can hold: an absolute path of at most 255
/// bytes, with no `:` (the field separator) and no control characters.
pub fn is_shell_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 255
        && !path.contains(':')
        && !path.chars().any(char::is_control)
}

/// `WIDTHxHEIGHT` in pixels, such as `1920x1080`.
fn is_resolution(text: &str) -> bool {
    text.split_once('x').is_some_and(|(w, h)| {
        [w, h].iter().all(|n| {
            !n.is_empty()
                && n.len() <= 5
                && n.bytes().all(|b| b.is_ascii_digit())
                && !n.starts_with('0')
        })
    })
}

/// Why `name` is not a username, the one text for that mistake in the
/// settings file, `edel install`, Settings and the first boot.
pub fn not_a_username(name: &str) -> String {
    let rule = tr("use up to 32 lowercase letters, digits, - and _, starting with a letter or _");
    if name.is_empty() {
        trf("choose a username: {rule}", &[("rule", rule)])
    } else {
        trf(
            "{name} is not a username: {rule}",
            &[("name", &format!("{name:?}")), ("rule", rule)],
        )
    }
}

/// A name busybox `adduser` accepts and every tool handles.
pub fn is_user_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    matches!(bytes.next(), Some(b'a'..=b'z' | b'_'))
        && name.len() <= 32
        && bytes.all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-'))
}

/// "light, dark or auto"
pub(crate) fn or_list(items: &[&str]) -> String {
    match items.split_last() {
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => trf(
            "{others} or {last}",
            &[("others", &rest.join(", ")), ("last", last)],
        ),
        None => String::new(),
    }
}

/// Writes `text` as the slot's own settings file under the image root
/// `root` (M7.3, `edel image build --settings`), mode 0644.
pub fn write_slot_copy(root: &Path, text: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let slot = crate::places::slot_settings();
    let file = root.join(slot.strip_prefix("/").unwrap_or(&slot));
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir).with_context(|| {
            trf(
                "could not create {path}",
                &[("path", &dir.display().to_string())],
            )
        })?;
    }
    fs::write(&file, text).with_context(|| {
        trf(
            "could not write {path}",
            &[("path", &file.display().to_string())],
        )
    })?;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).with_context(|| {
        trf(
            "could not set the mode of {path}",
            &[("path", &file.display().to_string())],
        )
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_file_takes_its_older_formats_along() {
        let dir = std::env::temp_dir().join(format!("edel-move-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("old.toml"), dir.join(crate::places::SETTINGS));
        write_text(&from, "format = 99\n").unwrap();
        write_text(&versioned(&from, FORMAT), &format!("format = {FORMAT}\n")).unwrap();
        move_file(&from, &to).unwrap();
        assert!(!from.exists() && !versioned(&from, FORMAT).exists());
        assert_eq!(fs::read_to_string(&to).unwrap(), "format = 99\n");
        assert!(versioned(&to, FORMAT).exists());
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            2,
            "only the file and its older format"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_hardware_pack_is_never_written_into_the_add_ons_list() {
        let default = vec!["desktop".to_string(), "wifi-realtek".to_string()];
        let packs = vec!["wifi-realtek".to_string()];
        let key = "addons.installed";
        let added =
            edit_list_with("format = 1\n", key, "\"printing\"", true, &default, &packs).unwrap();
        let file = read(&added).unwrap().file;
        assert_eq!(
            file.addons.installed,
            Some(vec!["desktop".to_string(), "printing".to_string()])
        );
        // Taking the pack out leaves it out, as for what a profile brings.
        let out = edit_list_with(&added, key, "\"wifi-realtek\"", false, &default, &packs).unwrap();
        let file = read(&out).unwrap().file;
        assert_eq!(file.system.profiles_without, Some(packs.clone()));
        let back = edit_list_with(&out, key, "\"wifi-realtek\"", true, &default, &packs).unwrap();
        assert_eq!(read(&back).unwrap().file.system.profiles_without, None);
    }

    #[test]
    fn a_writer_keeps_a_file_it_cannot_read_and_mends_a_blank_one() {
        let dir = std::env::temp_dir().join(format!("edel-unread-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::places::SETTINGS);
        // A byte that is not UTF-8: every setting would have gone.
        let odd = b"format = 1\n[layout]\npreset = \"hive\" # caf\xe9\n";
        fs::write(&path, odd).unwrap();
        let refused = write(&path, "appearance.mode", Some("\"dark\"")).unwrap_err();
        assert!(
            format!("{refused:#}").contains("left as it was"),
            "{refused:#}"
        );
        assert!(write_text(&path, "format = 1\n").is_err());
        assert_eq!(fs::read(&path).unwrap(), odd);
        // A blank file, as a cut first write leaves it, gets its format line.
        fs::write(&path, "\n").unwrap();
        write(&path, "appearance.mode", Some("\"dark\"")).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(read(&text).is_ok(), "{text}");
        fs::write(&path, "").unwrap();
        write_text(&path, "[appearance]\nmode = \"light\"\n").unwrap();
        assert!(read(&fs::read_to_string(&path).unwrap()).is_ok());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_settings_file_that_is_a_link_stays_a_link() {
        let dir = std::env::temp_dir().join(format!("edel-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("dotfiles")).unwrap();
        let real = dir.join("dotfiles").join(crate::places::SETTINGS);
        fs::write(&real, "format = 1\n").unwrap();
        let path = dir.join(crate::places::SETTINGS);
        std::os::unix::fs::symlink(&real, &path).unwrap();
        write(&path, "appearance.mode", Some("\"dark\"")).unwrap();
        assert!(
            fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(fs::read_to_string(&real).unwrap().contains("dark"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_writers_at_once_both_keep_their_change() {
        let dir = std::env::temp_dir().join(format!("edel-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(crate::places::SETTINGS);
        let writers: Vec<_> = (0..8)
            .map(|i| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let app = format!("\"org.example.App{i}\"");
                    edit(&path, |text| edit_list(text, "startup.apps", &app, true)).unwrap();
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap();
        }
        let file = read(&fs::read_to_string(&path).unwrap()).unwrap().file;
        assert_eq!(file.startup.apps.map(|apps| apps.len()), Some(8));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_person_s_lines_are_laid_over_the_machine_s_and_the_rest_kept() {
        let machine = "format = 1\n# kept\nfuture.key = 3\n[network]\nhostname = \"lab\"\n[layout]\npreset = \"hive\"\n";
        let person = "format = 1\n[layout]\npreset = \"mac-like\"\n[appearance]\nmode = \"dark\"\n[network]\nhostname = \"mine\"\n";
        let follows = |key: &str| key.starts_with("layout.") || key.starts_with("appearance.");
        let laid = lay_over(machine, person, follows).unwrap();
        assert!(
            laid.contains("# kept") && laid.contains("future.key = 3"),
            "{laid}"
        );
        let doc: DocumentMut = laid.parse().unwrap();
        assert_eq!(doc["layout"]["preset"].as_str(), Some("mac-like"));
        assert_eq!(doc["appearance"]["mode"].as_str(), Some("dark"));
        // A machine key in the person's file is not theirs to give.
        assert_eq!(doc["network"]["hostname"].as_str(), Some("lab"));
    }

    #[test]
    fn a_failed_write_keeps_the_file_and_leaves_no_half_file() {
        // The rename fails as a full disk's write would: the file's place
        // is a folder. Nothing is left beside it.
        let dir = std::env::temp_dir().join(format!("edel-write-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join(crate::places::SETTINGS);
        fs::create_dir_all(&path).unwrap();
        assert!(write_text(&path, "hostname = \"lab\"\n").is_err());
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "no new file, no lock"
        );
        assert!(path.is_dir());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_span_of_hours_may_pass_midnight() {
        assert_eq!(hours("02:00-04:00"), Some((120, 240)));
        assert_eq!(hours("23:30-01:15"), Some((1410, 75)));
        for bad in [
            "2:00-4:00",
            "02:00",
            "24:00-01:00",
            "02:60-03:00",
            "02:00-02:00",
            "x",
        ] {
            assert_eq!(hours(bad), None, "{bad}");
        }
        assert!(in_hours((120, 240), 120) && in_hours((120, 240), 239));
        assert!(!in_hours((120, 240), 240) && !in_hours((120, 240), 60));
        assert!(in_hours((1410, 75), 1420) && in_hours((1410, 75), 10));
        assert!(!in_hours((1410, 75), 75) && !in_hours((1410, 75), 600));
    }

    #[test]
    fn a_change_to_the_add_ons_starts_from_the_slots_default() {
        let default = ["desktop".to_string()];
        let text = with_default_list("format = 1\n", "addons.installed", &default).unwrap();
        assert_eq!(
            read(&text).unwrap().file.addons.installed.unwrap(),
            ["desktop"]
        );
        let own = "format = 1\n[addons]\ninstalled = []\n";
        assert_eq!(
            with_default_list(own, "addons.installed", &default).unwrap(),
            own
        );
        let other = "format = 1\n";
        assert_eq!(
            with_default_list(other, "apps.installed", &default).unwrap(),
            other
        );
        let without = "format = 1\n[system]\nprofiles_without = [\"desktop\"]\n";
        assert_eq!(
            with_default_list(without, "addons.installed", &default).unwrap(),
            without
        );
    }

    #[test]
    fn default_app_roles_leave_out_the_unset_and_the_empty_ones() {
        let file = read(
            "format = 1\n[default_apps]\nbrowser = \"org.mozilla.firefox\"\nfiles = \"\"\nmail = \"org.example.Mail\"\n",
        )
        .unwrap()
        .file;
        assert_eq!(
            default_app_roles(&file.default_apps),
            [
                ("browser", "org.mozilla.firefox"),
                ("mail", "org.example.Mail")
            ]
        );
    }

    /// The example in ADR-006, so the decision record and the parser agree.
    fn adr_006_example() -> &'static str {
        let adr = include_str!("../../../docs/ADR-006-atomic-updates-and-replication.md");
        let start = adr.find("```toml\n").expect("ADR-006 has a toml example") + 8;
        let len = adr[start..].find("```").expect("the example ends");
        &adr[start..start + len]
    }

    #[test]
    fn a_value_comes_from_the_person_then_the_machine_then_the_release() {
        let machine = "format = 1\n[layout]\npreset = \"hive\"\n";
        let person = "format = 1\n[layout]\ntiling = false\n";
        assert_eq!(
            source("layout.preset", Some(machine), Some(person)),
            Source::Machine(Value::String("hive".into()))
        );
        assert_eq!(
            source("layout.tiling", Some(machine), Some(person)),
            Source::Person(Value::Boolean(false))
        );
        assert_eq!(source("panels.list", Some(machine), None), Source::Release);
        assert_eq!(
            source("layout.preset", Some("not toml ["), None),
            Source::Release
        );
    }

    #[test]
    fn a_file_laid_over_an_empty_one_and_an_empty_one_over_it_give_the_file() {
        let text = toml::to_string(&with_keys(KEYS.iter().map(|k| k.path))).unwrap();
        let empty = format!("format = {FORMAT}\n");
        let applied = in_use(&read(&text).unwrap().file);
        assert_eq!(Layers::read(None, Some(&text)).merged(), &applied);
        assert_eq!(Layers::read(Some(&text), Some(&empty)).merged(), &applied);
    }

    #[test]
    fn the_persons_workspace_apps_replace_the_machines_whole() {
        let machine = "format = 1\n[workspaces.apps]\n\"org.mozilla.firefox\" = 1\n";
        let person = "format = 1\n[workspaces.apps]\n\"org.gimp.GIMP\" = 2\n";
        let layers = Layers::read(Some(machine), Some(person));
        assert_eq!(
            value_at(layers.merged(), "workspaces.apps"),
            Some(value_from_arg(r#"{ "org.gimp.GIMP" = 2 }"#))
        );
    }

    #[test]
    fn a_display_is_merged_field_by_field() {
        let machine = "format = 1\n[displays.DP-1]\nscale = 1.25\n";
        let person = "format = 1\n[displays.DP-1]\nposition = [0, 0]\n";
        let layers = Layers::read(Some(machine), Some(person));
        assert_eq!(
            value_at(layers.merged(), "displays.DP-1.scale"),
            Some(Value::Float(1.25))
        );
        assert_eq!(
            value_at(layers.merged(), "displays.DP-1.position"),
            Some(value_from_arg("[0, 0]"))
        );
    }

    #[test]
    fn shortcuts_are_merged_by_name() {
        let machine = "format = 1\n[shortcuts]\nclose_window = \"Super+W\"\n";
        let person = "format = 1\n[shortcuts]\nopen_terminal = \"Super+T\"\n";
        let layers = Layers::read(Some(machine), Some(person));
        assert_eq!(
            value_at(layers.merged(), "shortcuts.close_window"),
            Some(Value::String("Super+W".into()))
        );
        assert_eq!(
            value_at(layers.merged(), "shortcuts.open_terminal"),
            Some(Value::String("Super+T".into()))
        );
    }

    #[test]
    fn a_list_the_person_sets_replaces_the_machines_whole() {
        let machine = "format = 1\n[apps]\ninstalled = [\"io.mpv.Mpv\"]\n";
        let person = "format = 1\n[apps]\ninstalled = [\"org.gimp.GIMP\"]\n";
        let layers = Layers::read(Some(machine), Some(person));
        assert_eq!(
            value_at(layers.merged(), "apps.installed"),
            Some(value_from_arg(r#"["org.gimp.GIMP"]"#))
        );
    }

    #[test]
    fn only_the_tables_the_keys_keep_whole_are_replaced_whole() {
        for path in [
            "workspaces.apps",
            "shortcuts.apps",
            "lock_screen.looks.home",
            "themes.earth",
            "presets.mine",
        ] {
            assert!(replaced_whole(path), "{path} is kept whole");
        }
        for path in [
            "lock_screen.looks",
            "displays.DP-1",
            "shortcuts",
            "appearance.colours",
            "apps.camera",
            "appearance",
            "layout",
        ] {
            assert!(!replaced_whole(path), "{path} is merged by name");
        }
    }

    #[test]
    fn a_profile_gives_what_neither_file_sets_as_the_desktop_applies_it() {
        // The architecture review of 2026-10-31: the desktop played games
        // with game mode "always" from the gaming profile while Settings and
        // `edel settings get` said "plugged-in", and picking "plugged-in"
        // wrote nothing.
        let machine = "format = 1\n[system]\nprofiles = [\"gaming\"]\n";
        let applied = in_use(&read(machine).unwrap().file);
        let given = value_at(&applied, "power.game_mode").expect("the gaming profile sets it");
        assert_eq!(
            source("power.game_mode", Some(machine), None),
            Source::Profile(given.clone())
        );
        assert_eq!(
            chosen("power.game_mode", Some(machine), None),
            given.as_str().map(String::from)
        );
        // A file's own line wins over the profile.
        let person = "format = 1\n[power]\ngame_mode = \"off\"\n";
        assert_eq!(
            source("power.game_mode", Some(machine), Some(person)),
            Source::Person(Value::String("off".into()))
        );
        // A file naming no profile is as before.
        assert_eq!(
            source("power.game_mode", Some("format = 1\n"), None),
            Source::Release
        );
    }

    #[test]
    fn a_persons_own_preset_comes_before_a_machine_line() {
        let machine = "format = 1\n[layout]\ntiling = false\n";
        let person = "format = 1\n[layout]\npreset = \"mine\"\n\n[presets.mine]\npreset = \"classic\"\ntiling = true\n";
        assert_eq!(
            source("layout.tiling", Some(machine), Some(person)),
            Source::Preset(Value::Boolean(true))
        );
        assert_eq!(
            chosen("layout.tiling", Some(machine), Some(person)).as_deref(),
            Some("true")
        );
        // The machine's line still answers when the person's preset says nothing.
        assert_eq!(
            source("layout.tiling", Some(machine), None),
            Source::Machine(Value::Boolean(false))
        );
    }

    #[test]
    fn a_built_in_theme_gives_its_values_as_the_theme() {
        let person = "format = 1\n[appearance]\ntheme = \"earth\"\n";
        let given = match source("appearance.radius", None, Some(person)) {
            Source::Theme(value) => value,
            other => panic!("expected the theme's value, got {other:?}"),
        };
        assert_eq!(given, Value::Integer(12));
        assert_eq!(
            chosen("appearance.radius", None, Some(person)),
            Some("12".to_string())
        );
    }

    #[test]
    fn plain_files_answer_the_same_through_both_paths() {
        let machine = "format = 1\n[layout]\ntiling = false\n[sound]\nlow_latency = true\n";
        let person = "format = 1\n[layout]\npreset = \"hive\"\n";
        let texts = [
            (Some(machine), None),
            (None, Some(person)),
            (Some(machine), Some(person)),
            (Some("not toml ["), None),
        ];
        for (machine, person) in texts {
            let layers = Layers::read(machine, person);
            for key in [
                "layout.tiling",
                "layout.preset",
                "sound.low_latency",
                "panels.list",
            ] {
                assert_eq!(source(key, machine, person), layers.source(key), "{key}");
            }
        }
    }

    #[test]
    fn layers_of_the_read_files_is_layers_read() {
        let machine = "format = 1\n[appearance]\ntheme = \"earth\"\n[sound]\nlow_latency = true\n";
        let person = "format = 1\n[layout]\npreset = \"hive\"\n[appearance]\nradius = 3\n";
        let read = Layers::read(Some(machine), Some(person));
        let of = Layers::of(
            Some(&super::read(machine).unwrap().file),
            Some(&super::read(person).unwrap().file),
        );
        assert_eq!(read.merged(), of.merged());
        assert_eq!(read.machine(), of.machine());
    }

    #[test]
    fn in_use_applies_each_file_once_whatever_the_file_names() {
        // A profile, an own preset and a theme, all named by the one file.
        let text = "format = 1\n[system]\nprofiles = [\"creative\"]\n[layout]\npreset = \"mine\"\n[presets.mine]\npreset = \"hive\"\ntiling = true\n[appearance]\ntheme = \"earth\"\n";
        let file = super::read(text).unwrap().file;
        let once = in_use(&file);
        assert_eq!(in_use(&once), once);
    }

    #[test]
    fn an_own_themes_widgets_reach_the_desktop_through_layers() {
        let widgets = "widgets = [{ at = \"centre\", widget = \"clock\" }]";
        let theme =
            format!("format = 1\n[appearance]\ntheme = \"mine\"\n[themes.mine]\n{widgets}\n");
        assert_eq!(desktop_widgets_in(None, Some(&theme)).len(), 1);
        let plain = format!("format = 1\n[appearance]\n{widgets}\n");
        assert_eq!(desktop_widgets_in(None, Some(&plain)).len(), 1);
        assert!(desktop_widgets_in(None, None).is_empty());
    }

    #[test]
    fn a_persons_own_preset_gives_the_layout_value_and_the_lines_without_one() {
        let mine = "format = 1\n# my desk\n[appearance]\naccent = \"blue\"\n\n[layout]\npreset = \"mine\"\ntiling = true\n\n[presets.mine]\npreset = \"hive\"\nwindow_buttons = \"left\"\n";
        assert_eq!(
            chosen("layout.window_buttons", None, Some(mine)).as_deref(),
            Some("left")
        );
        assert_eq!(
            chosen("layout.preset", None, Some(mine)).as_deref(),
            Some("hive")
        );
        assert_eq!(
            chosen(
                "layout.window_buttons",
                None,
                Some("format = 1\n[layout]\nwindow_buttons = \"right\"\n")
            ),
            Some("right".to_string())
        );
    }

    #[test]
    fn a_theme_gives_its_value_and_none_without_a_theme() {
        let person = "format = 1\n[appearance]\ntheme = \"aurora\"\n";
        assert_eq!(
            chosen("appearance.accent", None, Some(person)).as_deref(),
            Some("wallpaper")
        );
        assert_eq!(
            chosen("appearance.accent", None, Some("format = 1\n")),
            None
        );
    }

    fn sample(kind: Kind) -> Value {
        match kind {
            Kind::Text => Value::String("x".into()),
            Kind::Flag => Value::Boolean(true),
            Kind::Texts => Value::Array(vec![Value::String("x".into())]),
            Kind::Whole => Value::Integer(1),
            Kind::Number => Value::Float(1.5),
            Kind::Pair => Value::Array(vec![Value::Integer(0), Value::Integer(-1)]),
            Kind::OneOf(allowed) => Value::String(allowed[0].into()),
            Kind::WholeOf(allowed) => Value::Integer(allowed[0]),
            Kind::WholeFromTo(least, _) => Value::Integer(least),
            Kind::Hostname => Value::String("x".into()),
            Kind::Shell => Value::String("/bin/sh".into()),
            Kind::Keys => Value::String("Super+X".into()),
            Kind::Panels => value_from_arg(r#"[{ edge = "bottom", end = ["clock"] }]"#),
            Kind::LockParts => value_from_arg(r#"[{ widget = "person", at = "centre" }]"#),
            Kind::DesktopWidgets => value_from_arg(r#"[{ widget = "clock", at = "top_right" }]"#),
            Kind::Resolution => Value::String("1920x1080".into()),
            Kind::Keyboard => Value::String("us".into()),
            Kind::TimeZone => Value::String("Europe/Berlin".into()),
            Kind::Hosts => Value::Array(vec![Value::String("pool.ntp.org".into())]),
            Kind::AppIds => value_from_arg(r#"["io.mpv.Mpv"]"#),
            Kind::Addons => value_from_arg(r#"["fonts-cjk"]"#),
            Kind::Profiles => value_from_arg(r#"["gaming"]"#),
            Kind::Without => value_from_arg(r#"["com.valvesoftware.Steam"]"#),
            Kind::Channel => Value::String("stable".into()),
            Kind::Version => Value::String("2027.10.1".into()),
            Kind::Hours => Value::String("02:00-04:00".into()),
            Kind::CursorTheme => Value::String("default".into()),
            Kind::IconTheme => Value::String(ICON_THEME_DEFAULT.into()),
            Kind::Wallpaper => Value::String("hills".into()),
            Kind::WallpaperList => value_from_arg(r##"["", "#336699"]"##),
            Kind::Pictures => value_from_arg(r#"["hills"]"#),
            Kind::AppWorkspaces => value_from_arg(r#"{ "org.mozilla.firefox" = 2 }"#),
            Kind::AppKeys => value_from_arg(r#"{ "org.gnome.Calculator" = "Super+C" }"#),
            Kind::AppFolder => value_from_arg(r#"{ "io.github.qwersyk.Newelle" = "~/Projects" }"#),
            Kind::AppChoices(allowed) => value_from_arg(&format!(
                r#"{{ "org.mozilla.firefox" = "{}" }}"#,
                allowed[0]
            )),
            Kind::LockLook => Value::String("minimal".into()),
            Kind::LockBackground => Value::String("blurred".into()),
            Kind::Accent => Value::String("blue".into()),
            Kind::Colour => Value::String("#1e1e2e".into()),
            Kind::Theme => Value::String("edel".into()),
            Kind::OwnTheme => value_from_arg(r#"{ pictures = ["hills"], accent = "blue" }"#),
            Kind::Preset => Value::String("hive".into()),
            Kind::OwnPreset => value_from_arg(r#"{ preset = "hive", window_buttons = "left" }"#),
            Kind::LockLooks => {
                value_from_arg(r#"{ home = { widgets = [{ widget = "person", at = "centre" }] } }"#)
            }
        }
    }

    /// A table that sets each of `paths` to a sample value, with `*` as `x`.
    fn with_keys<'a>(paths: impl IntoIterator<Item = &'a str>) -> Table {
        let mut root = Table::new();
        root.insert("format".into(), Value::Integer(FORMAT));
        for path in paths {
            let key = KEYS.iter().find(|k| k.path == path).expect("a known key");
            let parts: Vec<&str> = path
                .split('.')
                .map(|p| if p == "*" { "x" } else { p })
                .collect();
            let mut table = &mut root;
            for part in &parts[..parts.len() - 1] {
                table = table
                    .entry(part.to_string())
                    .or_insert_with(|| Value::Table(Table::new()))
                    .as_table_mut()
                    .expect("a table");
            }
            table.insert(parts[parts.len() - 1].into(), sample(key.kind));
        }
        root
    }

    fn keys_txt() -> Vec<&'static str> {
        include_str!("../tests/keys.txt")
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .collect()
    }

    const MIXED: &str = r#"
format = 1

[network]
hostname = "lab-1"

[appearance]
acent = "red"
mode = "sepia"
cursor_size = 11

[power]
lock_after_minutes = 11

[system]
variant = "server"
"#;

    #[test]
    fn parses_the_adr_006_example() {
        let read = read(adr_006_example()).unwrap();
        assert_eq!(read.problems, []);
        assert_eq!(read.file.network.hostname.as_deref(), Some("ali-laptop"));
        assert_eq!(read.file.users["ali"].admin, Some(true));
        assert_eq!(
            read.file.addons.installed,
            Some(vec!["virtualization".into()])
        );
        assert_eq!(read.file.layout.preset.as_deref(), Some("classic"));
    }

    #[test]
    fn check_names_an_unknown_key() {
        let lines = check(MIXED).unwrap();
        assert!(
            lines.contains(
                &"appearance.acent: unknown key; did you mean appearance.accent?".to_string()
            ),
            "{lines:?}"
        );
    }

    #[test]
    fn check_lists_the_allowed_values() {
        let lines = check(MIXED).unwrap();
        assert!(lines.contains(
            &"appearance.mode: unknown value \"sepia\"; use light, dark or auto".to_string()
        ));
        assert!(lines.contains(&"system.variant: not supported yet".to_string()));
        assert!(!lines.iter().any(|line| line.starts_with("network.")));
    }

    #[test]
    fn check_refuses_a_newer_format() {
        let error = check("format = 2\n").unwrap_err().to_string();
        assert!(error.contains("format 2"), "{error}");
        assert!(check("[network]\nhostname = \"a\"\n").is_err());
    }

    #[test]
    fn a_lenient_read_keeps_the_rest_and_reports() {
        let read = read(MIXED).unwrap();
        assert_eq!(read.file.network.hostname.as_deref(), Some("lab-1"));
        assert_eq!(read.file.appearance.mode, None);
        assert_eq!(read.file.appearance.cursor_size, None);
        let keys: Vec<&str> = read.problems.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "appearance.acent",
                "appearance.cursor_size",
                "appearance.mode"
            ]
        );
    }

    #[test]
    fn a_monitor_is_named_by_who_made_it_and_a_set_by_its_screens() {
        assert_eq!(
            display_key("DEL", "DELL U2720Q", "ABC.123"),
            "DEL-DELL_U2720Q-ABC_123"
        );
        assert_eq!(display_key("BOE", "0a1b", ""), "BOE-0a1b");
        assert_eq!(display_set(["eDP-1", "DEL-U2720Q"]), "DEL-U2720Q+eDP-1");
        assert_eq!(display_set(["DEL-U2720Q", "eDP-1"]), "DEL-U2720Q+eDP-1");
    }

    #[test]
    fn a_screen_sits_at_its_place_in_the_set_else_at_its_position() {
        let read = read(
            "format = 1\n[displays.eDP-1]\nposition = [0, 0]\n[displays.eDP-1.places]\n\"DEL-U2720Q+eDP-1\" = [2560, 0]\n",
        )
        .unwrap();
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        let screen = &read.file.displays["eDP-1"];
        assert_eq!(screen.place_in("DEL-U2720Q+eDP-1"), Some([2560, 0]));
        assert_eq!(screen.place_in("HDMI-A-1+eDP-1"), Some([0, 0]));
        let wrong = read_text_problems("format = 1\n[displays.eDP-1.places]\n\"A+eDP-1\" = 3\n");
        assert!(
            wrong.contains(
                &"displays.eDP-1.places.A+eDP-1: expected two whole numbers, such as [0, 0], not 3"
                    .into()
            ),
            "{wrong:?}"
        );
    }

    #[test]
    fn a_monitor_s_name_wins_over_its_port_key_by_key() {
        let file = read(
            "format = 1\n[displays.Virtual-1]\nscale = 2.0\nrotation = 90\n[displays.RHT-QEMU_Monitor]\nscale = 1.5\n",
        )
        .unwrap()
        .file;
        let both = display_for(&file.displays, Some("RHT-QEMU_Monitor"), "Virtual-1").unwrap();
        assert_eq!((both.scale, both.rotation), (Some(1.5), Some(90)));
        let port = display_for(&file.displays, None, "Virtual-1").unwrap();
        assert_eq!(port.scale, Some(2.0));
        assert_eq!(display_for(&file.displays, Some("X"), "HDMI-A-1"), None);
    }

    fn read_text_problems(text: &str) -> Vec<String> {
        read(text)
            .unwrap()
            .problems
            .iter()
            .map(|p| p.to_string())
            .collect()
    }

    #[test]
    fn values_of_the_wrong_kind_fall_back() {
        let read = read(
            "format = 1\n[users.ci]\nadmin = \"yes\"\nlogin_shell = \"/bin/sh\"\n[displays.DP-1]\nrotation = 45\n[network]\nhostname = [1]\n",
        )
        .unwrap();
        assert_eq!(read.file.users["ci"].admin, None);
        assert_eq!(
            read.file.users["ci"].login_shell.as_deref(),
            Some("/bin/sh")
        );
        assert_eq!(read.file.network.hostname, None);
        let shown: Vec<String> = read.problems.iter().map(|p| p.to_string()).collect();
        assert!(shown.contains(&"users.ci.admin: expected true or false, not \"yes\"".into()));
        assert!(
            shown.contains(&"displays.DP-1.rotation: expected 0, 90, 180 or 270, not 45".into())
        );
    }

    /// A preset this release lacks (M5.4a): check and set refuse it and
    /// list the ones it has, while a reader on a machine leaves it out and
    /// says so, so the desktop starts Classic (ADR-008).
    #[test]
    fn panels_are_checked_as_a_presets_and_read_as_tables_or_inline() {
        let set_one = set(
            "format = 1\n",
            "panels.list",
            r#"[{ edge = "bottom", end = ["clock"] }]"#,
        )
        .unwrap();
        assert_eq!(
            set_one,
            "format = 1\n\n[panels]\nlist = [{ edge = \"bottom\", end = [\"clock\"] }]\n"
        );
        let tables = "format = 1\n[[panels.list]]\nedge = \"top\"\nstart = [\"menu\"]\n\n[[panels.list]]\nedge = \"bottom\"\nstyle = \"dock\"\ncentre = [\"apps\"]\n";
        assert!(check(tables).unwrap().is_empty());
        let panels = read(tables).unwrap().file.panels.list.unwrap();
        assert_eq!(panels.len(), 2);
        assert_eq!(panels[1].style, crate::presets::Style::Dock);
        // Two along one edge, a name no widget could have, a key a panel
        // lacks: refused by set, left out and reported by a lenient read.
        for (bad, why) in [
            (
                r#"[{ edge = "top" }, { edge = "top" }]"#,
                "two panels along the top edge",
            ),
            (
                r#"[{ edge = "top", end = ["Clock!"] }]"#,
                "is not a widget name",
            ),
            (
                r#"[{ edge = "top", colour = "red" }]"#,
                "expected panels as a preset writes them",
            ),
            (r#""clock""#, "expected a list of panels"),
            // A size this release lacks names the sizes it has (M5.31c).
            (
                r#"[{ edge = "bottom", size = "huge" }]"#,
                "unknown variant `huge`, expected one of `small`, `medium`, `large`",
            ),
            (
                r#"[{ edge = "bottom", style = "dock", floating = true }]"#,
                "a dock floats already; take floating out of the bottom panel",
            ),
        ] {
            let error = set("format = 1\n", "panels.list", bad).unwrap_err();
            assert!(error.to_string().contains(why), "{bad}: {error}");
            let file = format!("format = 1\n[panels]\nlist = {bad}\n");
            let read = read(&file).unwrap();
            assert_eq!(read.file.panels.list, None, "{bad}");
            assert_eq!(read.problems[0].key, "panels.list");
        }
    }

    /// The lock screen's parts (M5.10c5) are checked like the panels: a good
    /// list is set and read back as tables, and a bad one is refused by set
    /// and left out, with its message, by a lenient read.
    #[test]
    fn lock_parts_are_checked_and_read_as_tables_or_inline() {
        let set_one = set(
            "format = 1\n",
            "lock_screen.widgets",
            r#"[{ widget = "person", at = "centre" }]"#,
        )
        .unwrap();
        assert_eq!(
            set_one,
            "format = 1\n\n[lock_screen]\nwidgets = [{ at = \"centre\", widget = \"person\" }]\n"
        );
        let tables = "format = 1\n[[lock_screen.widgets]]\nwidget = \"clock\"\nat = \"top\"\ny = 0.14\n\n[[lock_screen.widgets]]\nwidget = \"person\"\nat = \"centre\"\ny = 0.21\n\n[[lock_screen.widgets]]\nwidget = \"message\"\nat = \"bottom_right\"\ntext = \"Hello\"\n";
        assert!(check(tables).unwrap().is_empty());
        let parts = read(tables).unwrap().file.lock_screen.parts.unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].part, crate::lock_screen::Part::Clock);
        assert_eq!(parts[2].text.as_deref(), Some("Hello"));
        // No person, two persons, an offset past the screen, a message with
        // no words, a picture with a relative path: each refused by set with
        // its message, and left out by a lenient read.
        for (bad, why) in [
            (
                r#"[{ widget = "clock", at = "top" }]"#,
                "the lock screen needs the person",
            ),
            (
                r#"[{ widget = "person", at = "centre" }, { widget = "person", at = "bottom" }]"#,
                "the person stands once; take out the second",
            ),
            (
                r#"[{ widget = "person", at = "centre", x = 2 }]"#,
                "the person's offset x is 2",
            ),
            (
                r#"[{ widget = "message", at = "bottom" }, { widget = "person", at = "centre" }]"#,
                "the message needs text",
            ),
            (
                r#"[{ widget = "person", at = "centre" }, { widget = "picture", at = "top", path = "lock.png" }]"#,
                "\"lock.png\" is not a picture path",
            ),
            (r#""clock""#, "expected a list of widgets"),
        ] {
            let error = set("format = 1\n", "lock_screen.widgets", bad).unwrap_err();
            assert!(error.to_string().contains(why), "{bad}: {error}");
            let file = format!("format = 1\n[lock_screen]\nwidgets = {bad}\n");
            let read = read(&file).unwrap();
            assert_eq!(read.file.lock_screen.parts, None, "{bad}");
            assert_eq!(read.problems[0].key, "lock_screen.widgets");
        }
    }

    /// The desktop's widgets (M8.21 part 21j1) are set and read back, the
    /// person's list wins over the machine's, and a list that is not the
    /// desktop's (a person, say) is refused by set and reads as none.
    #[test]
    fn desktop_widgets_are_set_read_back_and_checked() {
        let default = crate::lock_screen::desktop_default();
        let value = crate::lock_screen::widgets_value(&default).unwrap();
        let text = set("format = 1\n", crate::lock_screen::DESKTOP_WIDGETS, &value).unwrap();
        assert!(check(&text).unwrap().is_empty(), "{text}");
        assert_eq!(desktop_widgets_in(None, Some(&text)), default);
        let machine = set(
            "format = 1\n",
            "appearance.widgets",
            r#"[{ widget = "date", at = "bottom" }]"#,
        )
        .unwrap();
        assert_eq!(desktop_widgets_in(Some(&machine), Some(&text)), default);
        let only_machine = desktop_widgets_in(Some(&machine), None);
        assert_eq!(only_machine.len(), 1);
        assert_eq!(only_machine[0].part, crate::lock_screen::Part::Date);
        let person = set(
            "format = 1\n",
            "appearance.widgets",
            r#"[{ widget = "person", at = "centre" }]"#,
        )
        .unwrap_err();
        assert!(
            person
                .to_string()
                .contains("the person does not stand on the desktop"),
            "{person}"
        );
        let bad =
            "format = 1\n[appearance]\nwidgets = [{ widget = \"person\", at = \"centre\" }]\n";
        assert!(desktop_widgets_in(None, Some(bad)).is_empty());
        let none = set(&text, "appearance.widgets", "[]").unwrap();
        assert!(desktop_widgets_in(None, Some(&none)).is_empty());
    }

    /// The lock screen's looks, background and count (M5.10c5c) are set and
    /// read back, and a bad value is refused by set with its message and
    /// left out by a lenient read.
    #[test]
    fn lock_looks_are_set_read_back_and_checked() {
        let set_then_read = |text: &str, key: &str, value: &str| {
            let text = set(text, key, value).unwrap();
            assert!(check(&text).unwrap().is_empty(), "{text}");
            read(&text).unwrap().file.lock_screen
        };
        let look = set_then_read("format = 1\n", "lock_screen.look", "\"minimal\"");
        assert_eq!(look.look.as_deref(), Some("minimal"));
        let background = set_then_read("format = 1\n", "lock_screen.wallpaper", "\"#1f2b48\"");
        assert_eq!(background.background.as_deref(), Some("#1f2b48"));
        let picture = set_then_read(
            "format = 1\n",
            "lock_screen.wallpaper",
            "\"/home/you/lock.jpg\"",
        );
        assert_eq!(picture.background.as_deref(), Some("/home/you/lock.jpg"));
        let dim = set_then_read("format = 1\n", "lock_screen.dim", "40");
        assert_eq!(dim.dim, Some(40));
        let count = set_then_read("format = 1\n", "lock_screen.notifications", "none");
        assert_eq!(count.notifications.as_deref(), Some("none"));
        let own = set_then_read(
            "format = 1\n",
            "lock_screen.looks",
            r#"{ home = { widgets = [{ widget = "person", at = "centre" }] } }"#,
        );
        assert_eq!(own.looks.unwrap().len(), 1);
        // A look of the file's own is set, once the file has it.
        let file = "format = 1\n[lock_screen.looks.home]\nwidgets = [{ widget = \"person\", at = \"centre\" }]\n";
        let chosen = set(file, "lock_screen.look", "\"home\"").unwrap();
        assert_eq!(
            read(&chosen).unwrap().file.lock_screen.look.as_deref(),
            Some("home")
        );
        // Refused by set, with its message.
        for (key, bad, why) in [
            ("lock_screen.look", "\"my look\"", "is not a look's name"),
            (
                "lock_screen.look",
                "\"gallery\"",
                "\"gallery\" is not a look; choose classic, magazine or minimal",
            ),
            ("lock_screen.look", "\"home\"", "\"home\" is not a look"),
            (
                "lock_screen.wallpaper",
                "lock.png",
                "lock.png\" is not a wallpaper",
            ),
            (
                "lock_screen.wallpaper",
                "\"navy\"",
                "\"navy\" is not a wallpaper",
            ),
            (
                "lock_screen.notifications",
                "some",
                "unknown value \"some\"",
            ),
            (
                "lock_screen.looks",
                r#"{ home = { widgets = [{ widget = "clock", at = "top" }] } }"#,
                "the lock screen needs the person",
            ),
            (
                "lock_screen.looks",
                r#"{ minimal = { widgets = [{ widget = "person", at = "centre" }] } }"#,
                "\"minimal\" is a built-in look",
            ),
            ("lock_screen.dim", "81", "a whole number from 0 to 80"),
            ("lock_screen.dim", "\"40\"", "a whole number from 0 to 80"),
            ("lock_screen.looks", "\"home\"", "looks as tables"),
        ] {
            let error = set("format = 1\n", key, bad).unwrap_err();
            assert!(error.to_string().contains(why), "{key} {bad}: {error}");
        }
        // A look the file does not have is reported by check, and a lenient
        // read keeps no bad wallpaper.
        let lines = check("format = 1\n[lock_screen]\nlook = \"gallery\"\n").unwrap();
        assert_eq!(
            lines,
            ["lock_screen.look: \"gallery\" is not a look; choose classic, magazine or minimal"]
        );
        let read = read("format = 1\n[lock_screen]\nwallpaper = \"lock.png\"\n").unwrap();
        assert_eq!(read.file.lock_screen.background, None);
        assert_eq!(read.problems[0].key, "lock_screen.wallpaper");
    }

    #[test]
    fn the_title_bars_key_takes_never_and_refuses_the_rest() {
        // M5.18b: never is one of the key's values, as always and
        // floating-only are, and any other word is refused with them.
        let never = set("format = 1\n", "layout.title_bars", "never").unwrap();
        assert_eq!(never, "format = 1\n\n[layout]\ntitle_bars = \"never\"\n");
        assert!(check(&never).unwrap().is_empty());
        let refused = set("format = 1\n", "layout.title_bars", "sometimes").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "layout.title_bars: unknown value \"sometimes\"; use always, floating-only or never"
        );
        assert_eq!(
            choices("layout.title_bars"),
            crate::presets::TitleBars::ALL.map(|t| t.name())
        );
    }

    #[test]
    fn a_preset_this_release_lacks_is_refused_or_reported() {
        let file = "format = 1\n[layout]\npreset = \"watch\"\n";
        let lines = check(file).unwrap();
        assert_eq!(
            lines,
            [
                "layout.preset: \"watch\" is not a preset; choose classic, mac-like, windows-like, hive, zen, tablet or phone"
            ]
        );
        let error = set("format = 1\n", "layout.preset", "watch").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("choose classic, mac-like, windows-like, hive, zen, tablet or phone"),
            "{error}"
        );
        // A name is read as written; the check names the preset it is not (M5.17).
        let read = read(file).unwrap();
        assert_eq!(read.file.layout.preset.as_deref(), Some("watch"));
        assert!(read.problems.is_empty(), "{:?}", read.problems);
        let set_hive = set("format = 1\n", "layout.preset", "hive").unwrap();
        assert_eq!(set_hive, "format = 1\n\n[layout]\npreset = \"hive\"\n");
        assert!(check(&set_hive).unwrap().is_empty());
    }

    static RETIRED: crate::key_help::Help = crate::key_help::Help {
        help: "an old key",
        default: "1",
        from: crate::key_help::DecidedBy::Release,
        belongs: crate::key_help::Belongs::Device,
        retired: Some("0.9"),
    };

    static CURRENT: crate::key_help::Help = crate::key_help::Help {
        help: "a key",
        default: "1",
        from: crate::key_help::DecidedBy::Release,
        belongs: crate::key_help::Belongs::Device,
        retired: None,
    };

    #[test]
    fn a_retired_key_is_refused_by_set_with_the_release_that_stopped_it() {
        assert_eq!(
            retired_message("old.key", Some(&RETIRED)).as_deref(),
            Some("old.key: no longer used since 0.9; edel settings reset old.key takes it out")
        );
        assert_eq!(retired_message("new.key", Some(&CURRENT)), None);
        assert_eq!(retired_message("network.hostname", None), None);
    }

    #[test]
    fn check_notes_a_retired_key_the_file_holds() {
        let find = |key: &str| (key == "old.key").then_some(&RETIRED);
        let notes = retired_notes("format = 1\n[old]\nkey = 2\n", find);
        assert_eq!(notes, ["old.key: no longer used since 0.9"]);
        assert!(retired_notes("format = 1\n[new]\nkey = 2\n", find).is_empty());
        assert!(retired_notes("not toml [", find).is_empty());
    }

    #[test]
    fn plus_and_minus_add_to_and_remove_from_a_list() {
        let added = edit_list("format = 1\n", "startup.apps", "org.mozilla.firefox", true).unwrap();
        assert_eq!(
            added,
            "format = 1\n\n[startup]\napps = [\"org.mozilla.firefox\"]\n"
        );
        // Adding the same item again changes nothing.
        assert_eq!(
            edit_list(&added, "startup.apps", "org.mozilla.firefox", true).unwrap(),
            added
        );
        let two = edit_list(&added, "startup.apps", "org.example.Mail", true).unwrap();
        assert!(
            two.ends_with("apps = [\"org.mozilla.firefox\", \"org.example.Mail\"]\n"),
            "{two}"
        );
        let one = edit_list(&two, "startup.apps", "org.mozilla.firefox", false).unwrap();
        assert!(one.ends_with("apps = [\"org.example.Mail\"]\n"), "{one}");
        // Removing the last item removes the key, and the table it left empty.
        let gone = edit_list(&one, "startup.apps", "org.example.Mail", false).unwrap();
        assert_eq!(gone, "format = 1\n");
    }

    #[test]
    fn plus_and_minus_refuse_a_key_that_is_not_a_list() {
        let error = edit_list(EDITED, "network.hostname", "lab", true)
            .unwrap_err()
            .to_string();
        assert!(error.contains("lists only"), "{error}");
        assert!(error.contains("network.hostname=VALUE"), "{error}");
    }

    #[test]
    fn minus_refuses_an_item_the_list_does_not_hold() {
        let error = edit_list("format = 1\n", "startup.apps", "org.example.Mail", false)
            .unwrap_err()
            .to_string();
        assert_eq!(
            error,
            "startup.apps: \"org.example.Mail\" is not in the list"
        );
    }

    #[test]
    fn taking_out_a_profiles_item_leaves_it_out_and_adding_it_takes_that_off() {
        const GAMING: &str = "format = 1\n[system]\nprofiles = [\"gaming\"]\n";
        const STEAM: &str = "com.valvesoftware.Steam";
        let out = edit_list(GAMING, "apps.installed", STEAM, false).unwrap();
        let file = read(&out).unwrap().file;
        assert_eq!(file.system.profiles_without.unwrap(), [STEAM]);
        assert_eq!(file.apps.installed, None, "the file's own list is not made");
        // Again changes nothing, and adding it back takes the key out.
        assert_eq!(
            edit_list(&out, "apps.installed", STEAM, false).unwrap(),
            out
        );
        let back = edit_list(&out, "apps.installed", STEAM, true).unwrap();
        assert_eq!(back, GAMING);
        // Listed in the file too, it goes from both.
        let own = edit_list(GAMING, "apps.installed", STEAM, true).unwrap();
        assert_eq!(own, GAMING, "the profile brings it already");
        let both = format!("{GAMING}[apps]\ninstalled = [\"{STEAM}\", \"io.mpv.Mpv\"]\n");
        let file = read(&edit_list(&both, "apps.installed", STEAM, false).unwrap())
            .unwrap()
            .file;
        assert_eq!(file.apps.installed.unwrap(), ["io.mpv.Mpv"]);
        assert_eq!(file.system.profiles_without.unwrap(), [STEAM]);
        // Another list holding the same id is the file's own.
        assert!(edit_list(GAMING, "startup.apps", STEAM, false).is_err());
    }

    #[test]
    fn a_new_profile_keeps_only_what_it_still_brings_left_out() {
        let text = "format = 1\n[system]\nprofiles = [\"office\"]\n\
                    profiles_without = [\"printing\", \"org.libreoffice.LibreOffice\"]\n";
        let developer = set(text, "system.profiles", r#"["developer", "office"]"#).unwrap();
        let file = read(&developer).unwrap().file;
        assert_eq!(
            file.system.profiles_without.unwrap(),
            ["printing", "org.libreoffice.LibreOffice"]
        );
        let gaming = read(&set(text, "system.profiles", r#"["gaming"]"#).unwrap())
            .unwrap()
            .file;
        assert_eq!(gaming.system.profiles_without, None);
        let reset = read(&unset(text, "system.profiles").unwrap()).unwrap().file;
        assert_eq!(reset.system, System::default());
        assert!(set(text, WITHOUT, r#"["not an id!"]"#).is_err());
    }

    const EDITED: &str = "format = 1\nfuture.key = 1 # kept\n\n[network]\nhostname = \"ci-seeded\"  # mine\n\n# The person who runs CI\n[users.ci]\nadmin = true\n";

    #[test]
    fn set_changes_one_value_and_keeps_every_other_byte() {
        let changed = set(EDITED, "network.hostname", "other").unwrap();
        assert_eq!(changed, EDITED.replace("\"ci-seeded\"", "\"other\""));
        let added = set(&changed, "users.ali.admin", "true").unwrap();
        assert!(added.starts_with(&changed), "{added}");
        assert!(added.ends_with("\n[users.ali]\nadmin = true\n"), "{added}");
        let developer = set(EDITED, "system.developer_mode", "false").unwrap();
        assert!(
            developer.ends_with("[system]\ndeveloper_mode = false\n"),
            "{developer}"
        );
    }

    #[test]
    fn a_moved_chord_and_its_cleared_holder_are_one_write() {
        let dir = std::env::temp_dir().join(format!("edel-write-all-{}", std::process::id()));
        let path = dir.join(crate::places::SETTINGS);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, "format = 1\n").unwrap();
        // The holder is cleared first, so the chord it held is free to move to.
        write_all(
            &path,
            &[
                ("shortcuts.show_workspaces", Some("")),
                ("shortcuts.close_window", Some("Super+W")),
            ],
        )
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            "format = 1\n\n[shortcuts]\nshow_workspaces = \"\"\nclose_window = \"Super+W\"\n"
        );
        // Taking one out again leaves the other line as it is.
        write_all(&path, &[("shortcuts.close_window", None)]).unwrap();
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("show_workspaces = \"\"")
        );
        // A clash that is not cleared first is refused, and nothing is written.
        assert!(write_all(&path, &[("shortcuts.open_terminal", Some("Super+Q"))]).is_err());
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("open_terminal")
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn shortcuts_are_written_one_way_and_never_clash() {
        let text = "format = 1\n";
        let set_one = set(text, "shortcuts.close_window", "super+x").unwrap();
        assert_eq!(
            set_one,
            "format = 1\n\n[shortcuts]\nclose_window = \"Super+X\"\n"
        );
        assert!(check(&set_one).unwrap().is_empty());
        let clash = set(text, "shortcuts.open_terminal", "Super+Q")
            .unwrap_err()
            .to_string();
        assert_eq!(
            clash,
            "shortcuts.open_terminal: Super+Q is already close_window's"
        );
        let unbound = set(text, "shortcuts.lock_screen", "")
            .unwrap_err()
            .to_string();
        assert!(
            unbound.contains("a way out must keep its keys"),
            "{unbound}"
        );
        let unknown = set(text, "shortcuts.cloze", "Super+X")
            .unwrap_err()
            .to_string();
        assert!(unknown.contains("unknown action"), "{unknown}");
        assert!(set(text, "shortcuts.close_window", "Super+Q+W").is_err());
        // check says the same of a file written by hand.
        let lines = check("format = 1\n[shortcuts]\nopen_terminal = \"super+q\"\n").unwrap();
        assert_eq!(
            lines,
            ["shortcuts.open_terminal: Super+Q is already close_window's"]
        );
    }

    #[test]
    fn apps_have_keys_of_their_own_written_one_way() {
        let text = "format = 1\n";
        let calc = "{ \"org.gnome.Calculator\" = \"super+c\" }";
        let written = set(text, "shortcuts.apps", calc).unwrap();
        let apps = read(&written).unwrap().file.shortcuts.apps;
        assert_eq!(
            apps.as_ref().and_then(|a| a.get("org.gnome.Calculator")),
            Some(&"Super+C".to_string()),
            "{written}"
        );
        assert!(check(&written).unwrap().is_empty());
        assert!(
            set(text, "shortcuts.apps", "{}").is_ok(),
            "no apps is a table too"
        );
        let refused = |value: &str| set(text, "shortcuts.apps", value).unwrap_err().to_string();
        assert!(refused("\"org.gnome.Calculator\"").contains("apps and their keys"));
        assert!(refused("{ \"org.gnome.Calculator\" = 3 }").contains("apps and their keys"));
        assert!(refused("{ \"org.gnome.Calculator\" = \"Super\" }").contains("as in Super+C"));
        assert!(refused("{ \"org.gnome.Calculator\" = \"A\" }").contains("for typing"));
        assert!(refused("{ \"org.gnome.Calculator\" = \"\" }").contains("has no keys"));
        assert!(refused("{ \"\" = \"Super+C\" }").contains("is not an app id"));
        assert_eq!(
            refused("{ \"org.gnome.Calculator\" = \"Super+Q\" }"),
            "shortcuts.apps: Super+Q for org.gnome.Calculator is already close_window's"
        );
        // A key the file sets for an action is refused for the app, whichever is set first.
        let taken = set(text, "shortcuts.toggle_tiling", "Super+C").unwrap();
        assert!(set(&taken, "shortcuts.apps", calc).is_err());
        assert_eq!(
            set(&written, "shortcuts.open_terminal", "Super+C")
                .unwrap_err()
                .to_string(),
            "shortcuts.apps: Super+C for org.gnome.Calculator is already open_terminal's"
        );
        // Taken away, the app's keys are gone and nothing else changes.
        let removed = unset_all(&written, &["shortcuts.apps"]).unwrap();
        assert!(read(&removed).unwrap().file.shortcuts.apps.is_none());
    }

    #[test]
    fn one_bad_app_leaves_the_good_ones_and_says_which() {
        let text = "format = 1\n[shortcuts.apps]\n\"org.good.One\" = \"Super+C\"\n\"org.bad.Two\" = \"Super\"\n";
        let read = read(text).unwrap();
        let apps = read.file.shortcuts.apps.unwrap();
        assert_eq!(apps.keys().collect::<Vec<_>>(), ["org.good.One"]);
        assert!(
            read.problems
                .iter()
                .any(|p| p.key == "shortcuts.apps.org.bad.Two"
                    && p.message.contains("as in Super+C")),
            "{:?}",
            read.problems
        );
    }

    #[test]
    fn the_persons_apps_replace_the_machines_whole_in_use_and_in_export() {
        let machine = "format = 1\n[shortcuts.apps]\n\"org.gnome.Calculator\" = \"Super+C\"\n";
        let person = "format = 1\n[shortcuts.apps]\n\"org.x.Y\" = \"Super+T\"\n";
        let layers = Layers::read(Some(machine), Some(person));
        let apps = layers.merged().shortcuts.apps.clone().unwrap();
        assert_eq!(apps.keys().collect::<Vec<_>>(), ["org.x.Y"]);
        // A person's empty table takes the machine's apps away.
        let none = "format = 1\n[shortcuts]\napps = {}\n";
        let layers = Layers::read(Some(machine), Some(none));
        assert!(layers.merged().shortcuts.apps.as_ref().unwrap().is_empty());
        // The export writes the person's table whole over the machine's.
        let out = lay_over(machine, person, |_| true).unwrap();
        let apps = read(&out).unwrap().file.shortcuts.apps.unwrap();
        assert_eq!(apps.keys().collect::<Vec<_>>(), ["org.x.Y"], "{out}");
    }

    #[test]
    fn a_mistake_in_the_file_names_its_line_and_the_file() {
        let text = "format = 1\n[layout]\ntiling = \n";
        let plain = read(text).unwrap_err().to_string();
        assert!(
            plain.starts_with("the settings file has a mistake on line 3, column "),
            "{plain}"
        );
        assert!(plain.ends_with("); fix that line"), "{plain}");
        let path = crate::places::settings_in(Path::new("/data/edel"));
        let shown = path.display().to_string();
        let named_text = named(read(text).unwrap_err(), &path, true).to_string();
        assert!(
            named_text.starts_with(&format!("{shown} has a mistake on line 3, column ")),
            "{named_text}"
        );
        assert!(
            named_text.ends_with(&format!(
                "fix that line, then run edel settings check {shown}"
            )),
            "{named_text}"
        );
        // A writer refuses the same file with the same words.
        let refused = set(text, "layout.tiling", "true").unwrap_err().to_string();
        assert!(refused.contains("on line 3, column "), "{refused}");
    }

    #[test]
    fn a_machine_file_that_is_not_toml_is_not_used_and_says_where() {
        let dir = std::env::temp_dir().join(format!("edel-mistake-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = crate::places::settings_in(&dir);
        fs::write(&path, "format = 1\n[network]\nhostname = \n").unwrap();
        let error = read_on_machine(&path).unwrap_err().to_string();
        let shown = path.display().to_string();
        assert_eq!(
            error,
            format!(
                "{shown} has a mistake on line 3, so none of its settings are used and the release's are; fix that line, or run edel settings check {shown}"
            )
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_such_key_reads_the_same_for_get_and_set() {
        assert_eq!(
            no_such_key("layout.presset"),
            "layout.presset: no such key or page; did you mean layout.preset? edel settings lists the pages"
        );
        assert_eq!(
            no_such_key("nothing.near"),
            "nothing.near: no such key or page; edel settings lists the pages"
        );
    }

    #[test]
    fn set_refuses_what_check_refuses() {
        let error = |key, value| set(EDITED, key, value).unwrap_err().to_string();
        assert_eq!(
            error("network.hostnme", "a"),
            "network.hostnme: no such key or page; did you mean network.hostname? edel settings lists the pages"
        );
        assert!(error("nothing.near", "a").contains("edel settings lists the pages"));
        assert!(error("appearance.mode", "drak").contains("did you mean dark?"));
        assert_eq!(
            nearest_key("layout.presset").as_deref(),
            Some("layout.preset")
        );
        assert_eq!(
            nearest_key("displays.eDP-1.scal").as_deref(),
            Some("displays.eDP-1.scale")
        );
        assert_eq!(nearest_key("network.hostname"), None);
        // Every section is one page of the Settings app, and back.
        for key in KEYS {
            // Themes and presets have no page of their own: they are the
            // Appearance and Layout pages' (M5.12b6a, M5.17), and the
            // clipboard's its Shortcuts page's (M7.13), `SHOWN_ON`.
            if key.path.split('.').next() == Some("install") {
                continue; // an instruction to a stick, no page (docs/FLEET.md)
            }
            if key.path.split('.').next() == Some("task_manager") {
                continue; // chosen in the Task Manager's own View menu
            }
            if key.path.split('.').next() == Some("files") {
                continue; // chosen in the files app's own menus
            }
            if key.path.split('.').next() == Some("terminal") {
                continue; // chosen in the terminal's own settings
            }
            assert!(page_of(key.path).is_some(), "{} is on no page", key.path);
        }
        assert!(error("users.ci.admin", "yes").contains("expected true or false"));
        assert!(error("network.hostname", "not valid").contains("is not a computer name"));
        assert_eq!(
            error("network.hostname", "not valid"),
            "network.hostname: \"not valid\" is not a computer name; give letters, digits and hyphens, up to 63, such as lab-1"
        );
        assert_eq!(
            error("system.variant", "\"server\""),
            "system.variant: not supported yet; this release does not act on it, so it cannot be set"
        );
        assert_eq!(
            error("updates.version", "\"27.x\""),
            "updates.version: \"27.x\" is not a version; write one such as \"2027.10.1\", as edel status shows"
        );
        assert!(set(EDITED, "updates.version", "\"2027.10.1\"").is_ok());
        assert!(
            error("users.Ali.admin", "true").contains("\"Ali\" is not a username: use up to 32")
        );
    }

    #[test]
    fn unset_removes_the_key_and_empty_tables() {
        let unset_once = unset(EDITED, "network.hostname").unwrap();
        assert_eq!(
            unset_once,
            "format = 1\nfuture.key = 1 # kept\n\n# The person who runs CI\n[users.ci]\nadmin = true\n"
        );
        assert_eq!(
            unset(&unset_once, "network.hostname")
                .unwrap_err()
                .to_string(),
            "network.hostname is not in the file, so it already has its default; there is nothing to reset"
        );
        assert_eq!(
            unset(EDITED, "future.key").unwrap(),
            EDITED.replace("future.key = 1 # kept\n", "")
        );
    }

    #[test]
    fn unset_all_passes_over_keys_at_their_default() {
        let unset_once = unset_all(EDITED, &["future.key", "network.hostname"]).unwrap();
        assert_eq!(
            unset_all(EDITED, &["layout.preset", "network.hostname", "future.key"]).unwrap(),
            unset_once
        );
        assert_eq!(
            unset_all(&unset_once, &["network.hostname", "future.key"])
                .unwrap_err()
                .to_string(),
            "none of network.hostname, future.key is in the file, so they already have their defaults; there is nothing to reset"
        );
    }

    #[test]
    fn unset_keeps_a_user_whose_last_key_goes() {
        assert_eq!(
            unset("format = 1\n[users.bob]\nadmin = true\n", "users.bob.admin").unwrap(),
            "format = 1\n[users.bob]\n"
        );
        let kept = unset(EDITED, "users.ci.admin").unwrap();
        assert!(
            kept.ends_with("# The person who runs CI\n[users.ci]\n"),
            "{kept}"
        );
        assert!(read(&kept).unwrap().file.users.contains_key("ci"));
    }

    #[test]
    fn a_login_shell_is_a_full_path_passwd_can_hold() {
        let error = |value: &str| {
            set("format = 1\n", "users.ali.login_shell", value)
                .unwrap_err()
                .to_string()
        };
        assert!(set("format = 1\n", "users.ali.login_shell", "/bin/ash").is_ok());
        assert!(error("bash").contains("full path"));
        assert!(error("/bin/sh:x").contains("full path"));
        assert!(error("\"/bin/sh\\n\"").contains("full path"));
        let read = read("format = 1\n[users.ali]\nlogin_shell = \"/bin/a:b\"\n").unwrap();
        assert_eq!(read.file.users["ali"].login_shell, None);
        assert_eq!(read.problems.len(), 1);
    }

    #[test]
    fn a_channel_is_a_short_lowercase_name() {
        let ok = set("format = 1\n", "updates.channel", "preview").unwrap();
        assert_eq!(
            read(&ok).unwrap().file.updates.channel.as_deref(),
            Some("preview")
        );
        for good in ["stable", "preview", "ci", "long-2", "a"] {
            assert!(is_channel(good), "{good}");
        }
        for bad in ["", "-x", "x-", "Stable", "a b", "a/b", "../x", "x.y"] {
            assert!(!is_channel(bad), "{bad:?}");
        }
        assert!(!is_channel(&"x".repeat(MOST_CHANNEL + 1)));
        let error = set("format = 1\n", "updates.channel", "Beta").unwrap_err();
        assert_eq!(
            error.to_string(),
            "updates.channel: \"Beta\" is not a channel name; use lowercase letters, digits and \
             hyphens, such as \"stable\" or \"preview\" (to follow the channel this image was \
             built for, run edel settings reset on this key)"
        );
        let file = "format = 1\n[updates]\nchannel = \"a/b\"\n";
        assert_eq!(check(file).unwrap().len(), 1);
        assert_eq!(read(file).unwrap().file.updates.channel, None);
    }

    #[test]
    fn the_channel_is_the_machines_then_the_images() {
        let file = |channel: &str| format!("format = 1\n[updates]\nchannel = \"{channel}\"\n");
        assert_eq!(channel(None, None), "stable");
        assert_eq!(channel(None, Some("ci")), "ci");
        assert_eq!(channel(None, Some("")), "stable");
        let machine = file("preview");
        assert_eq!(channel(Some(&machine), Some("ci")), "preview");
        let bad = file("A/B");
        assert_eq!(
            channel(Some(&bad), Some("ci")),
            "ci",
            "a name the address cannot hold is skipped"
        );
        assert!(CHANNELS.iter().all(|c| is_channel(c)));
        assert!(CHANNELS.contains(&DEFAULT_CHANNEL));
    }

    #[test]
    fn time_servers_are_host_names() {
        let ok = set(
            "format = 1\n",
            "region.time_servers",
            r#"["pool.ntp.org", "169.254.169.123"]"#,
        )
        .unwrap();
        let parsed = read(&ok).unwrap();
        assert_eq!(
            parsed.file.region.time_servers,
            Some(vec!["pool.ntp.org".into(), "169.254.169.123".into()])
        );
        let bad = |value: &str| set("format = 1\n", "region.time_servers", value).unwrap_err();
        assert_eq!(
            bad(r#"["pool.ntp.org", "bad name"]"#).to_string(),
            "region.time_servers: \"bad name\" is not a host name; use a name such as \
             \"pool.ntp.org\" (letters, digits, hyphens and dots)"
        );
        assert!(bad(r#"["-oops"]"#).to_string().contains("not a host name"));
        assert!(bad(r#"["a..b"]"#).to_string().contains("not a host name"));
        assert!(bad("[1]").to_string().contains("not a host name"));
        assert!(bad("[]").to_string().contains("one to 4 host names"));
        assert!(
            bad(r#"["a","b","c","d","e"]"#)
                .to_string()
                .contains("one to 4")
        );
        assert!(
            bad("pool.ntp.org")
                .to_string()
                .contains("a list of host names")
        );
        let file = "format = 1\n[region]\ntime_servers = [\"bad name\"]\n";
        assert_eq!(
            check(file).unwrap(),
            [format!(
                "region.time_servers: {}",
                normalize(Kind::Hosts, &value_from_arg(r#"["bad name"]"#)).unwrap_err()
            )]
        );
        assert_eq!(read(file).unwrap().file.region.time_servers, None);
    }

    #[test]
    fn apps_installed_takes_flatpak_ids_and_names_the_bad_one() {
        // A good id is kept; a bad one is refused with its own text, and
        // the reader leaves the whole list out, as it does for hosts (M6.1).
        let ok = set(
            "format = 1
",
            "apps.installed",
            r#"["io.mpv.Mpv"]"#,
        )
        .unwrap();
        assert_eq!(
            read(&ok).unwrap().file.apps.installed,
            Some(vec!["io.mpv.Mpv".into()])
        );
        let bad = |value: &str| {
            set(
                "format = 1
",
                "apps.installed",
                value,
            )
            .unwrap_err()
        };
        let message = bad(r#"["io.mpv.Mpv", "mpv"]"#).to_string();
        assert!(
            message.contains("\"mpv\" is not a Flatpak app id"),
            "{message}"
        );
        assert!(message.contains("io.mpv.Mpv"), "{message}");
        assert!(bad("[1]").to_string().contains("not a Flatpak app id"));
        assert!(
            bad("io.mpv.Mpv")
                .to_string()
                .contains("a list of Flatpak app ids")
        );
        let file = "format = 1\n[apps]\ninstalled = [\"io.mpv.Mpv\", \"mpv\"]\n";
        let read = read(file).unwrap();
        assert_eq!(read.file.apps.installed, None);
        assert!(
            read.problems
                .iter()
                .any(|p| p.key == "apps.installed" && p.to_string().contains("\"mpv\"")),
            "{:?}",
            read.problems
        );
    }

    #[test]
    fn hostnames_and_user_names_are_checked() {
        let read = read(
            "format = 1\n[network]\nhostname = \"not valid\"\n[users.Ali]\nadmin = true\n[users.ali-2]\nadmin = true\n",
        )
        .unwrap();
        assert_eq!(read.file.network.hostname, None);
        assert_eq!(read.file.users.keys().collect::<Vec<_>>(), ["ali-2"]);
        let keys: Vec<&str> = read.problems.iter().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, ["network.hostname", "users.Ali"]);
        assert!(is_hostname("lab-1") && !is_hostname("-lab") && !is_hostname(""));
    }

    #[test]
    fn a_newer_file_is_read_through_its_versioned_sibling() {
        let dir = std::env::temp_dir().join(format!("edel-versioned-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = crate::places::settings_in(&dir);
        fs::write(&path, "format = 2\n[network]\nhostname = \"new\"\n").unwrap();
        let error = read_on_machine(&path).unwrap_err().to_string();
        assert!(error.contains("nothing is applied"), "{error}");
        fs::write(
            versioned(&path, 1),
            "format = 1\n[network]\nhostname = \"old\"\n",
        )
        .unwrap();
        let read = read_on_machine(&path).unwrap();
        assert_eq!(read.file.network.hostname.as_deref(), Some("old"));
        assert_eq!(read.problems[0].key, "format");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn every_key_round_trips_through_to_string() {
        let table = with_keys(KEYS.iter().map(|k| k.path));
        let first = read(&toml::to_string(&table).unwrap()).unwrap();
        assert_eq!(first.problems, []);
        assert_eq!(
            first.later.len(),
            KEYS.iter().filter(|k| !k.supported).count()
        );
        let again = read(&toml::to_string(&first.file).unwrap()).unwrap();
        assert_eq!(again.file, first.file);
    }

    /// Every place a key is written by hand but Settings' row (M6.11, the
    /// key table proposal's option E), checked for every key at once, so
    /// one run names all that a new key still lacks rather than one gap a
    /// run. Settings' own test names a key with no row or `NO_ROW` line.
    #[test]
    fn every_key_is_complete() {
        let listed = keys_txt();
        let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/");
        let settings_md = fs::read_to_string(format!("{docs}settings.md")).unwrap();
        let defaults_md = fs::read_to_string(format!("{docs}defaults.md")).unwrap();
        let mut paths: Vec<&str> = KEYS.iter().map(|key| key.path).collect();
        let extra: Vec<&str> = listed
            .iter()
            .copied()
            .filter(|line| !paths.contains(line))
            .collect();
        paths.extend(extra);
        let mut gaps = Vec::new();
        for path in paths {
            let mut lacks = Vec::new();
            if !KEYS.iter().any(|key| key.path == path) {
                lacks.push(
                    "its entry in KEYS, with its help (a key is never removed within a format)",
                );
            } else {
                let mut ignored = Vec::new();
                let _: SettingsFile =
                    serde_ignored::deserialize(Value::Table(with_keys([path])), |at| {
                        ignored.push(at.to_string())
                    })
                    .unwrap();
                if !ignored.is_empty() {
                    lacks.push("its field in the settings file's structs");
                }
            }
            if !listed.contains(&path) {
                lacks.push("its line in tests/keys.txt");
            }
            let row = format!("| `{path}` |");
            if !settings_md.contains(&row) || !defaults_md.contains(&row) {
                lacks.push(
                    "its lines in docs/settings.md and docs/defaults.md (run EDEL_WRITE_DOCS=1 cargo test -p edel key_help)",
                );
            }
            if !lacks.is_empty() {
                gaps.push(format!("{path} lacks {}", lacks.join("; ")));
            }
        }
        assert!(gaps.is_empty(), "{}", gaps.join("\n"));
    }

    #[test]
    fn the_reference_page_lists_every_key() {
        let page = include_str!("../../../docs/settings.md");
        for key in KEYS {
            assert!(
                page.contains(&format!("`{}`", key.path)),
                "document {} in docs/settings.md",
                key.path
            );
        }
    }

    #[test]
    fn every_page_names_a_group_that_exists() {
        for page in PAGES {
            assert!(
                GROUPS.iter().any(|g| g.name == page.group),
                "{} names the group {:?}, which GROUPS does not hold",
                page.section,
                page.group
            );
        }
    }

    #[test]
    fn a_groups_pages_stand_together_in_their_groups_order() {
        // The groups appear in GROUPS' order, each as one run of pages.
        let runs: Vec<&str> = PAGES
            .iter()
            .enumerate()
            .filter_map(|(at, page)| {
                (at == 0 || PAGES[at - 1].group != page.group).then_some(page.group)
            })
            .collect();
        let order: Vec<&str> = GROUPS.iter().map(|g| g.name).collect();
        assert_eq!(
            runs, order,
            "each group's pages in one run, in GROUPS' order"
        );
    }

    #[test]
    fn about_lines_fit_one_line_of_the_sidebar() {
        for page in PAGES {
            assert!(
                page.about.chars().count() <= 60,
                "the about line of {} is longer than 60 characters: {:?}",
                page.section,
                page.about
            );
        }
    }

    #[test]
    fn keeping_appends_once_and_taking_out_removes() {
        let now = vec!["nm-applet".to_string()];
        assert_eq!(
            tray_list_with(&now, "blueman", true),
            vec!["nm-applet".to_string(), "blueman".to_string()]
        );
        assert_eq!(
            tray_list_with(&now, "nm-applet", true),
            now,
            "no duplicates"
        );
        assert!(tray_list_with(&now, "nm-applet", false).is_empty());
        assert_eq!(tray_list_with(&now, "other", false), now);
    }

    #[test]
    fn the_list_is_written_as_toml_that_reads_back_as_it_was() {
        let list = vec!["plain".to_string(), "say \"hi\" \\ there".to_string()];
        let value = tray_value(&list, None).expect("a list the machine does not give is written");
        let text = format!("format = 1\n[panels]\ntray = {value}\n");
        assert_eq!(texts(TRAY_IN_PANEL, Some(text.as_str()), None), Some(list));
    }

    #[test]
    fn a_list_the_machine_already_gives_is_not_written() {
        let machine = "format = 1\n[panels]\ntray = [\"nm-applet\"]\n";
        let same = vec!["nm-applet".to_string()];
        assert_eq!(tray_value(&same, Some(machine)), None);
        // Taking the machine's app out is a choice, written as an empty list.
        assert_eq!(tray_value(&[], Some(machine)), Some("[]".to_string()));
        // With nothing from the machine, no list at all is what applies.
        assert_eq!(tray_value(&[], None), None);
    }

    #[test]
    fn the_tray_lists_are_read_from_the_person_over_the_machine() {
        let machine = "format = 1\n[panels]\ntray = [\"nm-applet\", \"edel-testclient\"]\n";
        let person = "format = 1\n[panels]\ntray = [\"blueman\"]\n";
        let none = "format = 1\n[panels]\ntray = []\n";
        let kept = |a: &str, b: &str| Some(vec![a.to_string(), b.to_string()]);
        // A machine list, and the person's over it.
        assert_eq!(
            texts(TRAY_IN_PANEL, Some(machine), None),
            kept("nm-applet", "edel-testclient")
        );
        assert_eq!(
            texts(TRAY_IN_PANEL, Some(machine), Some(person)),
            Some(vec!["blueman".to_string()])
        );
        // An empty list from the person keeps none, over the machine's.
        assert_eq!(
            texts(TRAY_IN_PANEL, Some(machine), Some(none)),
            Some(Vec::new())
        );
        // Neither sets it: none, so the release decides.
        assert_eq!(texts(TRAY_IN_PANEL, None, None), None);
        assert_eq!(texts(TRAY_IN_PANEL, Some("format = 1\n"), None), None);
        // Not a list of texts is no list.
        let text = "format = 1\n[panels]\ntray = \"nm-applet\"\n";
        assert_eq!(texts(TRAY_IN_PANEL, Some(text), None), None);
        let numbers = "format = 1\n[panels]\ntray = [1, 2]\n";
        assert_eq!(texts(TRAY_IN_PANEL, Some(numbers), None), None);
        // A bare name is refused with what to write.
        let refused = set("format = 1\n", TRAY_IN_PANEL, "nm-applet").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "panels.tray: expected a list of texts in quotes, not \"nm-applet\""
        );
    }

    #[test]
    fn the_location_keys_read_back_and_check() {
        let text =
            "format = 1\n[location]\nenabled = false\nplace = \"Asia/Tashkent\"\nonline = true\n";
        let parsed = read(text).unwrap();
        assert_eq!(parsed.file.location.enabled, Some(false));
        assert_eq!(parsed.file.location.place.as_deref(), Some("Asia/Tashkent"));
        assert_eq!(parsed.file.location.online, Some(true));
        assert!(!location_enabled(&parsed.file));
        assert!(location_enabled(&SettingsFile::default()));
        assert!(check(text).unwrap().is_empty());
        // A place is a time zone's name, and `check` names the key that is wrong.
        let refused = check("format = 1\n[location]\nplace = \"not a zone\"\n").unwrap();
        assert!(
            refused
                .iter()
                .any(|problem| problem.contains("location.place"))
        );
        // The switch is set and reset like any flag.
        let written = set("format = 1\n", LOCATION_ENABLED, "false").unwrap();
        assert!(written.contains("[location]\nenabled = false\n"));
        assert!(
            !unset(&written, LOCATION_ENABLED)
                .unwrap()
                .contains("location")
        );
    }

    #[test]
    fn an_apps_location_choice_reads_into_the_choices() {
        let text = "format = 1\n[apps.location]\n\"org.example.App\" = \"ask\"\n";
        let parsed = read(text).unwrap();
        assert_eq!(
            parsed.file.apps.choices()["apps.location"]["org.example.App"],
            "ask"
        );
        assert!(check(text).unwrap().is_empty());
    }

    #[test]
    fn do_not_disturb_is_a_flag_whose_mistakes_explain_themselves() {
        let file = |on: &str| format!("format = 1\n[notifications]\ndo_not_disturb = {on}\n");
        let (on, off) = (file("true"), file("false"));
        // Absent, it is off: the release decides, and no flag is read.
        assert_eq!(flag(DO_NOT_DISTURB, None, None), None);
        assert_eq!(flag(DO_NOT_DISTURB, Some("format = 1\n"), None), None);
        // The person's file over the machine's.
        assert_eq!(flag(DO_NOT_DISTURB, Some(&on), None), Some(true));
        assert_eq!(flag(DO_NOT_DISTURB, Some(&on), Some(&off)), Some(false));
        assert_eq!(flag(DO_NOT_DISTURB, None, Some(&on)), Some(true));
        // `set` writes the one line, and `check` accepts the file.
        let written = set("format = 1\n", DO_NOT_DISTURB, "true").unwrap();
        assert_eq!(
            written,
            "format = 1\n\n[notifications]\ndo_not_disturb = true\n"
        );
        assert!(check(&written).unwrap().is_empty());
        assert!(
            !unset(&written, DO_NOT_DISTURB)
                .unwrap()
                .contains("notifications")
        );
        // A word that is no flag is refused with what to write.
        let refused = set("format = 1\n", DO_NOT_DISTURB, "maybe").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "notifications.do_not_disturb: expected true or false, not \"maybe\""
        );
        // A near name is corrected, and `get notifications` knows the page.
        let near = set("format = 1\n", "notification.do_not_disturb", "true").unwrap_err();
        assert!(
            format!("{near:#}").contains("did you mean notifications.do_not_disturb?"),
            "{near:#}"
        );
        assert_eq!(page("notifications").unwrap().title, "Notifications");
        assert!(!no_keys("notifications"));
    }

    #[test]
    fn the_low_latency_key_is_one_line_on_the_sound_page() {
        let on = "format = 1\n[sound]\nlow_latency = true\n";
        let written = set("format = 1\n", LOW_LATENCY, "true").unwrap();
        assert_eq!(written, "format = 1\n\n[sound]\nlow_latency = true\n");
        assert!(check(&written).unwrap().is_empty());
        assert!(!unset(&written, LOW_LATENCY).unwrap().contains("sound"));
        let refused = set("format = 1\n", LOW_LATENCY, "fast").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "sound.low_latency: expected true or false, not \"fast\""
        );
        assert_eq!(page_of(LOW_LATENCY).map(|p| p.section), Some("sound"));
        assert!(!no_keys("sound"));
        let file = |text: &str| -> SettingsFile { toml::from_str(text).unwrap() };
        assert!(low_latency(None, Some(&file(on))));
        assert!(!low_latency(None, None));
        assert!(!low_latency(
            Some(&file(on)),
            Some(&file("format = 1\n[sound]\nlow_latency = false\n"))
        ));
    }

    #[test]
    fn the_clipboard_history_key_is_on_the_shortcuts_page() {
        // Its section has no page of its own: the Shortcuts page shows it (M7.13).
        assert_eq!(page("clipboard"), None);
        assert_eq!(page_of(CLIPBOARD_HISTORY).unwrap().section, "shortcuts");
        assert_eq!(page_of("themes.mine").unwrap().section, "appearance");
        assert_eq!(page_of("install.disk").map(|p| p.section), None);
        // On when the file does not say, and writing on is taken out by the
        // caller, so `set` itself writes what it is given.
        assert_eq!(flag(CLIPBOARD_HISTORY, None, None), None);
        let off = set("format = 1\n", CLIPBOARD_HISTORY, "false").unwrap();
        assert!(off.contains("[clipboard]\nhistory = false"), "{off}");
        assert_eq!(flag(CLIPBOARD_HISTORY, None, Some(&off)), Some(false));
        let refused = set("format = 1\n", CLIPBOARD_HISTORY, "maybe").unwrap_err();
        assert!(format!("{refused:#}").contains("expected true or false"));
    }

    #[test]
    fn the_workspace_keys_are_checked_and_written_one_way() {
        let text = |line: &str| format!("format = 1\n[workspaces]\n{line}\n");
        assert!(check(&text("count = 9")).unwrap().is_empty());
        assert_eq!(
            read(&text("count = 3")).unwrap().file.workspaces.count,
            Some(3)
        );
        assert_eq!(
            check(&text("count = 10")).unwrap(),
            ["workspaces.count: expected a whole number from 1 to 9, not 10"]
        );
        assert_eq!(
            check(&text("count = 0")).unwrap(),
            ["workspaces.count: expected a whole number from 1 to 9, not 0"]
        );
        let refused = set("format = 1\n", "workspaces.count", "10").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "workspaces.count: expected a whole number from 1 to 9, not 10"
        );
        assert_eq!(
            set("format = 1\n", "workspaces.count", "4").unwrap(),
            "format = 1\n\n[workspaces]\ncount = 4\n"
        );
        assert_eq!(
            set("format = 1\n", "workspaces.dynamic", "true").unwrap(),
            "format = 1\n\n[workspaces]\ndynamic = true\n"
        );
        assert_eq!(
            set("format = 1\n", "workspaces.per_screen", "true").unwrap(),
            "format = 1\n\n[workspaces]\nper_screen = true\n"
        );
        assert_eq!(
            set("format = 1\n", OVERVIEW_STRIP, "top").unwrap(),
            "format = 1\n\n[workspaces]\noverview_strip = \"top\"\n"
        );
        let refused = set("format = 1\n", OVERVIEW_STRIP, "diagonal").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "workspaces.overview_strip: unknown value \"diagonal\"; use left, right, top or bottom"
        );
        let names = set("format = 1\n", "workspaces.names", r#"["Mail", ""]"#).unwrap();
        assert_eq!(
            texts("workspaces.names", None, Some(&names)),
            Some(vec!["Mail".to_string(), String::new()])
        );
        assert!(check(&names).unwrap().is_empty());
    }

    #[test]
    fn each_workspace_wallpaper_is_checked_as_appearance_wallpaper_is() {
        let ok = set(
            "format = 1\n",
            "workspaces.wallpapers",
            r##"["", "#336699", "hills"]"##,
        )
        .unwrap();
        assert!(check(&ok).unwrap().is_empty());
        let refused = set("format = 1\n", "workspaces.wallpapers", r##"["", "Sea"]"##).unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "workspaces.wallpapers: entry 2: \"Sea\" is not a wallpaper; give a wallpaper's name such as \"hills\", a picture's path, a colour such as \"#1f2b48\", or \"none\" (to show the release's, run edel settings reset on this key)"
        );
        let refused = set("format = 1\n", "workspaces.wallpapers", r##"["#12"]"##).unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "workspaces.wallpapers: entry 1: \"#12\" is not a wallpaper; give a wallpaper's name such as \"hills\", a picture's path, a colour such as \"#1f2b48\", or \"none\" (to show the release's, run edel settings reset on this key)"
        );
        let refused = set("format = 1\n", "workspaces.wallpapers", "[1]").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "workspaces.wallpapers: expected a list of wallpapers in quotes, one per workspace, such as [\"\", \"#336699\"], not [1]"
        );
    }

    #[test]
    fn the_glass_keys_are_checked_and_written() {
        let base = "format = 1\n";
        assert_eq!(
            set(base, GLASS, "tinted").unwrap(),
            "format = 1\n\n[appearance]\nglass = \"tinted\"\n"
        );
        assert_eq!(
            set(base, GLASS_COLOUR, "accent").unwrap(),
            "format = 1\n\n[appearance]\nglass_colour = \"accent\"\n"
        );
        let refused = set(base, GLASS_COLOUR, "pink").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "appearance.glass_colour: unknown value \"pink\"; use neutral, accent or wallpaper"
        );
    }

    #[test]
    fn the_workspace_switcher_keys_are_checked_and_written() {
        let base = "format = 1\n";
        assert_eq!(
            set(base, SWITCHER_LOOK, "button").unwrap(),
            "format = 1\n\n[appearance]\nswitcher_look = \"button\"\n"
        );
        assert_eq!(
            set(base, SWITCHER_SHOWN, "5").unwrap(),
            "format = 1\n\n[appearance]\nswitcher_shown = 5\n"
        );
        assert_eq!(
            set(base, SWITCHER_ENDS, "counts").unwrap(),
            "format = 1\n\n[appearance]\nswitcher_ends = \"counts\"\n"
        );
        let refused = set(base, SWITCHER_ENDS, "dots").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "appearance.switcher_ends: unknown value \"dots\"; use fade, arrows or counts"
        );
        let refused = set(base, SWITCHER_LOOK, "dots").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "appearance.switcher_look: unknown value \"dots\"; use numbers or button"
        );
        let refused = set(base, SWITCHER_SHOWN, "10").unwrap_err();
        assert_eq!(
            format!("{refused:#}"),
            "appearance.switcher_shown: expected a whole number from 1 to 9, not 10"
        );
        let written = set(base, SWITCHER_SHOWN, "5").unwrap();
        assert_eq!(
            read(&written).unwrap().file.appearance.switcher_shown,
            Some(5)
        );
        assert!(check(&written).unwrap().is_empty());
    }

    #[test]
    fn an_app_opens_on_its_workspace_checked_and_written_one_way() {
        let line = |value: &str| format!("format = 1\n[workspaces]\napps = {value}\n");
        let written = set(
            "format = 1\n",
            "workspaces.apps",
            "{ \"org.mozilla.firefox\" = 2 }",
        )
        .unwrap();
        assert_eq!(
            written,
            "format = 1\n\n[workspaces]\napps = { \"org.mozilla.firefox\" = 2 }\n"
        );
        assert!(check(&written).unwrap().is_empty());
        let apps = read(&written).unwrap().file.workspaces.apps.unwrap();
        assert_eq!(apps.get("org.mozilla.firefox"), Some(&2));
        assert_eq!(
            format!(
                "{:#}",
                set(
                    "format = 1\n",
                    "workspaces.apps",
                    "{ \"org.mozilla.firefox\" = 10 }"
                )
                .unwrap_err()
            ),
            "workspaces.apps: \"org.mozilla.firefox\" has workspace 10; use a whole number from 1 to 9"
        );
        assert_eq!(
            check(&line("{ \"org.mozilla.firefox\" = \"x\" }")).unwrap(),
            [
                "workspaces.apps: \"org.mozilla.firefox\" has workspace \"x\"; use a whole number from 1 to 9"
            ]
        );
        assert_eq!(
            check(&line("{ \"org firefox\" = 2 }")).unwrap(),
            [
                "workspaces.apps: \"org firefox\" is not an app id; use the id an app's window gives, such as \"org.mozilla.firefox\""
            ]
        );
        assert_eq!(
            check(&line("\"org.mozilla.firefox\"")).unwrap(),
            [
                "workspaces.apps: expected apps and their workspace numbers, such as { \"org.mozilla.firefox\" = 2 }, not \"org.mozilla.firefox\""
            ]
        );
        assert!(is_app_id("org.gnome.Nautilus"));
        assert!(!is_app_id(""));
        assert!(!is_app_id("a\tb"));
        assert_eq!(
            sample(Kind::AppWorkspaces).to_string(),
            "{ \"org.mozilla.firefox\" = 2 }"
        );
    }

    #[test]
    fn an_accent_is_a_named_accent_wallpaper_or_an_opaque_colour() {
        let accent = |value: &str| set("format = 1\n", "appearance.accent", value);
        assert!(accent("red").unwrap().contains("accent = \"red\""));
        assert!(accent("wallpaper").is_ok());
        assert!(accent("#ff0000").is_ok());
        assert_eq!(
            accent("crimson").unwrap_err().to_string(),
            "appearance.accent: \"crimson\" is not an accent; choose blue, purple, pink, red, orange, yellow, green, teal, graphite, wallpaper or a colour such as \"#d0363f\""
        );
        assert!(accent("#ff000080").is_err());
        let read = read("format = 1\n[appearance]\naccent = \"crimson\"\n").unwrap();
        assert_eq!(read.problems.len(), 1, "{:?}", read.problems);
    }

    #[test]
    fn a_colour_is_read_set_and_reset_per_token_and_per_scheme() {
        let text = "format = 1\n";
        let dark = set(text, "appearance.colours.dark.panel", "#11111b").unwrap();
        let file = read(&dark).unwrap().file;
        let colours = file.appearance.colours.unwrap();
        assert!(colours.both.is_empty());
        assert_eq!(colours.dark.unwrap()["panel"], "#11111b");
        // A colour for both schemes must hold in each: the background is in no pair.
        let shared = set(text, "appearance.colours.background", "#202020").unwrap();
        let colours = read(&shared).unwrap().file.appearance.colours.unwrap();
        assert_eq!(colours.both["background"], "#202020");
        assert_eq!(colours.light, None);
        let reset = unset(&shared, "appearance.colours.background").unwrap();
        assert_eq!(read(&reset).unwrap().file.appearance.colours, None);
        let reset = unset(&dark, "appearance.colours.dark.panel").unwrap();
        assert_eq!(read(&reset).unwrap().file.appearance.colours, None);
        // A scheme's table is not one colour, and a colour is a colour.
        let table = set(text, "appearance.colours.light", "#ffffff").unwrap_err();
        assert!(
            table.to_string().contains(
                "appearance.colours.light is a table of colours; set one colour in it, such as appearance.colours.light.panel"
            ),
            "{table}"
        );
        let not = set(text, "appearance.colours.background", "fff").unwrap_err();
        assert!(not.to_string().contains("is not a colour"), "{not}");
    }

    #[test]
    fn a_colour_name_is_a_token_and_the_nearest_one_is_named() {
        assert_eq!(
            check("format = 1\n[appearance.colours]\npanl = \"#ffffff\"\n").unwrap(),
            ["appearance.colours.panl: \"panl\" is not a colour; did you mean panel?"]
        );
        assert_eq!(
            check("format = 1\n[appearance.colours.dark]\npanl = \"#ffffff\"\n").unwrap(),
            ["appearance.colours.dark.panl: \"panl\" is not a colour; did you mean panel?"]
        );
        let far = check("format = 1\n[appearance.colours]\nzzzzzzzz = \"#ffffff\"\n").unwrap();
        assert!(
            far[0].contains("try a colour such as background, title_bar, title_bar_focused"),
            "{far:?}"
        );
        assert_eq!(
            check("format = 1\n[appearance]\naccent = \"red\"\n[appearance.colours.dark]\npanel = \"#11111b\"\n").unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_colour_that_breaks_a_pair_is_refused_with_its_line() {
        let grey = set("format = 1\n", "appearance.colours.panel", "#777777")
            .unwrap_err()
            .to_string();
        assert!(
            grey.starts_with("appearance.colours: panel_text #1c1e22 on panel #777777 reads at 3.7:1; text needs 4.5:1, such as #"),
            "{grey}"
        );
        let pale = set("format = 1\n", "appearance.accent", "#c0d0ff")
            .unwrap_err()
            .to_string();
        assert!(
            pale.starts_with("appearance.accent: accent #c0d0ff on panel #f6f7f9 reads at 1.4:1; an icon or mark needs 3.0:1, such as #"),
            "{pale}"
        );
        assert!(set("format = 1\n", "appearance.accent", "red").is_ok());
        assert!(set("format = 1\n", "appearance.colours.dark.panel", "#11111b").is_ok());
    }

    #[test]
    fn the_persons_colours_lie_over_the_machines_name_by_name() {
        let machine = Colours {
            both: BTreeMap::from([("panel".to_string(), "#111111".to_string())]),
            light: Some(BTreeMap::from([(
                "window".to_string(),
                "#222222".to_string(),
            )])),
            dark: None,
        };
        let person = Colours {
            both: BTreeMap::from([("accent".to_string(), "#ff0000".to_string())]),
            light: None,
            dark: Some(BTreeMap::from([(
                "panel".to_string(),
                "#333333".to_string(),
            )])),
        };
        let merged = colours_over(Some(&machine), Some(&person)).unwrap();
        assert_eq!(merged.both["panel"], "#111111");
        assert_eq!(merged.both["accent"], "#ff0000");
        assert_eq!(merged.light.as_ref().unwrap()["window"], "#222222");
        assert_eq!(merged.dark.as_ref().unwrap()["panel"], "#333333");
        assert_eq!(colours_over(None, None), None);
        assert_eq!(colours_over(Some(&machine), None).unwrap(), machine);
    }

    #[test]
    fn the_shape_keys_take_their_range_and_refuse_outside_it() {
        let radius = |value: &str| set("format = 1\n", "appearance.radius", value);
        assert!(radius("0").unwrap().contains("radius = 0"));
        assert!(radius("24").is_ok());
        let wide = radius("40").unwrap_err().to_string();
        assert!(wide.contains("a whole number from 0 to 24"), "{wide}");
        assert!(set("format = 1\n", "appearance.title_bar_height", "23").is_err());
        assert!(set("format = 1\n", "appearance.title_bar_height", "48").is_ok());
        assert!(set("format = 1\n", "appearance.panel_opacity", "19").is_err());
        assert!(set("format = 1\n", "appearance.panel_opacity", "20").is_ok());
        assert!(set("format = 1\n", "appearance.gaps_outer", "65").is_err());
        assert!(set("format = 1\n", "appearance.border_width", "10").is_ok());
        assert_eq!(whole_range("appearance.gaps"), Some((0, 64)));
        assert_eq!(whole_range("appearance.mode"), None);
    }

    #[test]
    fn the_cursor_and_icon_sizes_take_their_ranges() {
        let cursor = |value: &str| set("format = 1\n", "appearance.cursor_size", value);
        assert!(cursor("48").unwrap().contains("cursor_size = 48"));
        assert!(cursor("16").is_ok() && cursor("96").is_ok());
        assert!(cursor("15").is_err() && cursor("97").is_err());
        let icon = |value: &str| set("format = 1\n", "appearance.icon_size", value);
        assert!(icon("150").unwrap().contains("icon_size = 150"));
        assert!(icon("75").is_ok());
        let wide = icon("151").unwrap_err().to_string();
        assert!(wide.contains("a whole number from 75 to 150"), "{wide}");
        assert_eq!(whole_range("appearance.cursor_size"), Some((16, 96)));
        assert_eq!(whole_range("appearance.icon_size"), Some((75, 150)));
    }

    #[test]
    fn a_cursor_theme_is_one_this_machine_has_and_default_always_is() {
        let themes = cursor_themes();
        assert_eq!(themes.first().map(String::as_str), Some("default"));
        assert!(cursor_theme_problem("default").is_none());
        let theme = |value: &str| set("format = 1\n", "appearance.cursor_theme", value);
        let refused = theme("no-such-cursor-theme").unwrap_err().to_string();
        assert!(
            refused.contains("is not a cursor theme this machine has"),
            "{refused}"
        );
        assert!(refused.contains("the ones it has are default"), "{refused}");
        assert!(
            theme("default")
                .unwrap()
                .contains("cursor_theme = \"default\"")
        );
    }

    #[test]
    fn an_icon_theme_is_one_this_machine_has_and_edel_always_is() {
        let themes = icon_themes();
        assert_eq!(themes.first().map(String::as_str), Some(ICON_THEME_DEFAULT));
        assert!(icon_theme_problem("Edel").is_none());
        let theme = |value: &str| set("format = 1\n", ICON_THEME, value);
        let refused = theme("NoSuchTheme").unwrap_err().to_string();
        assert!(
            refused.contains("is not an icon theme this machine has"),
            "{refused}"
        );
        assert!(refused.contains("NoSuchTheme"), "{refused}");
        assert!(refused.contains("Edel"), "{refused}");
        assert!(theme("Edel").unwrap().contains("icon_theme = \"Edel\""));
        assert_eq!(icon_theme_in(None, None), "Edel");
        assert_eq!(icon_theme_or_default(Some("")), "Edel");
        assert_eq!(icon_theme_or_default(Some("a/b")), "Edel");
        assert_eq!(icon_theme_or_default(Some(".x")), "Edel");
        assert_eq!(icon_theme_or_default(Some("Papirus")), "Papirus");
        let file = "format = 1\n[appearance]\nicon_theme = \"Papirus\"\n";
        let person = "format = 1\n[appearance]\nicon_theme = \"Breeze\"\n";
        assert_eq!(icon_theme_in(Some(file), None), "Papirus");
        assert_eq!(icon_theme_in(Some(file), Some(person)), "Breeze");
    }

    #[test]
    fn the_animation_speed_takes_its_range_and_the_curve_its_names() {
        let speed = |value: &str| set("format = 1\n", "appearance.animation_speed", value);
        assert!(speed("200").unwrap().contains("animation_speed = 200"));
        let fast = speed("500").unwrap_err().to_string();
        assert!(fast.contains("a whole number from 25 to 400"), "{fast}");
        assert!(set("format = 1\n", "appearance.animation_curve", "springy").is_ok());
        assert!(set("format = 1\n", "appearance.animation_curve", "bouncy").is_err());
        assert_eq!(whole_range("appearance.animation_speed"), Some((25, 400)));
    }

    #[test]
    fn a_changed_shape_is_seen_and_a_colour_change_is_not() {
        let shape = |text: &str| read(text).unwrap().file.appearance;
        let old = shape("format = 1\n[appearance]\nradius = 10\n");
        let new = shape("format = 1\n[appearance]\nradius = 12\n");
        assert!(shape_changed(&old, &new));
        assert!(!shape_changed(&old, &old));
        let coloured = shape("format = 1\n[appearance]\nradius = 10\naccent = \"red\"\n");
        assert!(!shape_changed(&old, &coloured));
        assert!(shape_changed(
            &Appearance::default(),
            &shape("format = 1\n[appearance]\npanel_opacity = 50\n")
        ));
    }

    #[test]
    fn the_text_keys_take_their_range_and_a_changed_text_is_seen() {
        let text_size = |value: &str| set("format = 1\n", "appearance.text_size", value);
        assert!(text_size("80").unwrap().contains("text_size = 80"));
        assert!(text_size("150").is_ok());
        let wide = text_size("151").unwrap_err().to_string();
        assert!(wide.contains("a whole number from 80 to 150"), "{wide}");
        assert!(text_size("79").is_err());
        assert!(set("format = 1\n", "appearance.font", "Noto Sans").is_ok());
        assert_eq!(whole_range("appearance.text_size"), Some((80, 150)));
        let appearance = |text: &str| read(text).unwrap().file.appearance;
        let old = appearance("format = 1\n[appearance]\nfont = \"Inter Variable\"\n");
        let new = appearance("format = 1\n[appearance]\nfont = \"Noto Sans\"\n");
        assert!(text_changed(&old, &new));
        assert!(!text_changed(&old, &old));
        let bigger = appearance("format = 1\n[appearance]\ntext_size = 120\n");
        assert!(text_changed(&old, &bigger));
        assert!(!shape_changed(&old, &bigger));
    }

    #[test]
    fn the_install_table_reads_and_checks() {
        let text =
            "format = 1\n[install]\ndisk = \"auto\"\nerase = \"empty-only\"\nthen = \"reboot\"\n";
        assert_eq!(check(text).unwrap(), Vec::<String>::new());
        let install = read(text).unwrap().file.install;
        assert_eq!(install.disk.as_deref(), Some("auto"));
        assert_eq!(install.erase.as_deref(), Some("empty-only"));
        assert_eq!(install.then.as_deref(), Some("reboot"));
    }

    #[test]
    fn install_disk_must_be_auto_or_by_id() {
        let lines = check("format = 1\n[install]\ndisk = \"/dev/sda\"\n").unwrap();
        assert!(
            lines.contains(
                &"install.disk: \"/dev/sda\" is neither auto nor a /dev/disk/by-id/ name"
                    .to_string()
            ),
            "{lines:?}"
        );
    }

    #[test]
    fn erase_yes_needs_a_by_id_disk() {
        let auto = check("format = 1\n[install]\ndisk = \"auto\"\nerase = \"yes\"\n").unwrap();
        assert!(
            auto.iter()
                .any(|line| line.starts_with("install.erase: erase = \"yes\" needs")),
            "{auto:?}"
        );
        let by_id = check(
            "format = 1\n[install]\ndisk = \"/dev/disk/by-id/virtio-abc\"\nerase = \"yes\"\n",
        )
        .unwrap();
        assert_eq!(by_id, Vec::<String>::new());
    }

    #[test]
    fn is_by_id_wants_one_name() {
        assert!(!is_by_id("/dev/disk/by-id/"));
        assert!(!is_by_id("/dev/disk/by-id/a/b"));
        assert!(is_by_id("/dev/disk/by-id/ata-X"));
    }

    /// A widget's colour is checked against what lies behind it (M5.33d):
    /// set refuses the clock in the accent over the classic look, a
    /// wallpaper set alone is not refused, and the same clock is accepted
    /// over black. A colour the wallpaper gives is accepted.
    #[test]
    fn a_widgets_colour_is_checked_against_what_lies_behind_it() {
        let clock = r#"[{ widget = "person", at = "centre" }, { widget = "clock", at = "top_left", colour = "accent" }]"#;
        let error = set("format = 1\n", "lock_screen.widgets", clock).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("lock_screen.widgets: the clock's colour \"accent\""),
            "{error}"
        );
        let black = set("format = 1\n", "lock_screen.wallpaper", "#000000").unwrap();
        assert!(set(&black, "lock_screen.widgets", clock).is_ok());
        let wallpaper = set("format = 1\n", "appearance.accent", "wallpaper").unwrap();
        assert!(set(&wallpaper, "lock_screen.widgets", clock).is_ok());
    }

    /// The desktop's widgets are checked on the desktop's wallpaper (M5.33d):
    /// a white desktop with a yellow date is refused under `appearance.widgets`,
    /// and `check` lists the same line for the file.
    #[test]
    fn a_desktop_widgets_colour_is_checked_on_the_desktop() {
        let date = r##"[{ widget = "date", at = "top_right", colour = "#ffff00" }]"##;
        let white = set("format = 1\n", "appearance.wallpaper", "#ffffff").unwrap();
        let error = set(&white, "appearance.widgets", date).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("appearance.widgets: the date's colour"),
            "{error}"
        );
        let file = format!("{white}widgets = {date}\n");
        let lines = check(&file).unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("appearance.widgets: the date's colour")),
            "{lines:?}"
        );
    }

    /// A look's own widgets are named by the look (M5.33d).
    #[test]
    fn a_looks_widgets_colour_names_its_look() {
        let file = "format = 1\n[lock_screen.looks.home]\nwallpaper = \"#ffffff\"\nwidgets = [{ widget = \"person\", at = \"centre\" }, { widget = \"clock\", at = \"top_left\", colour = \"#ffff00\" }]\n";
        let lines = check(file).unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l.starts_with("lock_screen.looks: the look \"home\": the clock's colour")),
            "{lines:?}"
        );
    }
}

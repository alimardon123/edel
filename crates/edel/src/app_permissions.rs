//! What each app may use (M6.14a, M6.14b, M6.14c): the `apps.camera`,
//! `apps.microphone`, `apps.screenshots`, `apps.notifications`,
//! `apps.files` and `apps.location` keys, each a table of Flatpak app ids
//! and a choice, such as `{ "org.gnome.Snapshot" = "never" }`, laid onto
//! Flatpak's own state, so there is no store of ours (ADR-008, level 1 of
//! ADR-007). The first five are entries of the portals' permission store,
//! which shell-ui sets over the session bus (the portals read three of
//! them, WirePlumber the microphone's); the files are a line of the app's
//! override file, which shell-ui writes. Both are per person, as
//! the keys are. A key that is absent leaves Flatpak's own behaviour: the
//! portal asks the first time and keeps the answer. Pure functions, tested
//! on text; shell-ui does the bus calls and the writing.

use std::collections::BTreeMap;

use crate::i18n::n_;

/// The choices: `allow`, `ask` (every time) and `never`.
pub const ALLOW: &str = "allow";
pub const ASK: &str = "ask";
pub const NEVER: &str = "never";

/// The camera portal asks every time when its entry is `ask`. The location
/// portal takes the same three (M6.14c): `ask` leaves no entry, so it asks.
pub const CAMERA_CHOICES: &[&str] = &[ALLOW, ASK, NEVER];
/// The screenshot and notification portals keep an answer once given, so
/// they have no `ask`.
pub const ALLOW_OR_NEVER: &[&str] = &[ALLOW, NEVER];
/// Files: `allow` keeps what the app asked for when it was installed, `ask`
/// takes away its own reach into the home folder, so it sees only the
/// files a person picks in the file chooser, every time.
pub const FILES_CHOICES: &[&str] = &[ALLOW, ASK];

/// One thing an app may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Permission {
    /// Its settings key, `apps.camera`.
    pub key: &'static str,
    /// Its name as Settings shows it.
    pub title: &'static str,
    /// The choices the key takes.
    pub choices: &'static [&'static str],
    /// Where it lives: the permission store's table and id, or the files.
    pub place: Place,
    /// Its icon, one of the shell's own (`edel::icons`), which Settings
    /// shows beside its name and the panel's sign will show.
    pub icon: &'static str,
    /// Whether an app with no entry is asked the first time it wants this
    /// (the camera's and the screenshot portal's way), rather than allowed.
    pub asks_first: bool,
}

/// Where a permission lives in Flatpak's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// An entry of the permission store: its table and its id.
    Store(&'static str, &'static str),
    /// The `filesystems` line of the app's override file.
    Files,
    /// The SSH and GPG agents' sockets in the app's override file (M8.89).
    Keys,
    /// The secret service's bus name in the app's override file (M8.89).
    Logins,
}

/// Every permission, in the order Settings shows them.
pub const PERMISSIONS: &[Permission] = &[
    Permission {
        key: "apps.camera",
        icon: "camera",
        title: n_("Camera"),
        choices: CAMERA_CHOICES,
        place: Place::Store("devices", "camera"),
        asks_first: true,
    },
    // The microphone (M6.14b): no portal asks for it, and Flatpak apps with
    // the sound socket reach PipeWire straight, so the choice is kept under
    // the Device portal's old id and WirePlumber hides the microphones from
    // an app that may not use them (`features/sound`'s
    // `edel/microphone-access.lua`).
    Permission {
        key: "apps.microphone",
        icon: "microphone",
        title: n_("Microphone"),
        choices: ALLOW_OR_NEVER,
        place: Place::Store("devices", "microphone"),
        asks_first: false,
    },
    Permission {
        key: "apps.screenshots",
        icon: "screenshot",
        title: n_("Screenshots"),
        choices: ALLOW_OR_NEVER,
        place: Place::Store("screenshot", "screenshot"),
        asks_first: true,
    },
    Permission {
        key: "apps.notifications",
        icon: "bell",
        title: n_("Notifications"),
        choices: ALLOW_OR_NEVER,
        place: Place::Store("notifications", "notification"),
        asks_first: false,
    },
    Permission {
        key: "apps.files",
        icon: "folder",
        title: n_("Files"),
        choices: FILES_CHOICES,
        place: Place::Files,
        asks_first: false,
    },
    // Keys and saved logins (M8.89): `never` takes the SSH and GPG
    // agents' sockets, or the secret service's bus name, away from the app
    // in its override file. An AI agent has neither unless it is allowed
    // (`AGENTS_ADDON`); its own secrets stay in the secret portal, which
    // keeps each app's apart.
    Permission {
        key: "apps.keys",
        icon: "lock",
        title: n_("SSH and GPG keys"),
        choices: ALLOW_OR_NEVER,
        place: Place::Keys,
        asks_first: false,
    },
    Permission {
        key: "apps.logins",
        icon: "lock",
        title: n_("Saved logins"),
        choices: ALLOW_OR_NEVER,
        place: Place::Logins,
        asks_first: false,
    },
    // Location (M6.14c): the location portal keeps an accuracy and a time,
    // EXACT or NONE here, and asks the person when an app has no entry, then
    // keeps the answer; shell-ui takes the entry out again for an app set to
    // ask, so it is asked every time.
    Permission {
        key: "apps.location",
        icon: "location",
        title: n_("Location"),
        choices: CAMERA_CHOICES,
        place: Place::Store("location", "location"),
        asks_first: true,
    },
];

/// The permission store's bus name, path and interface (xdg-desktop-portal's
/// `org.freedesktop.impl.portal.PermissionStore`, version 2, which has
/// `GetPermission` and `DeletePermission`).
pub const STORE_BUS: &str = "org.freedesktop.impl.portal.PermissionStore";
pub const STORE_PATH: &str = "/org/freedesktop/impl/portal/PermissionStore";
pub const STORE_INTERFACE: &str = "org.freedesktop.impl.portal.PermissionStore";

/// The permission a settings key names.
pub fn find(key: &str) -> Option<&'static Permission> {
    PERMISSIONS.iter().find(|p| p.key == key)
}

/// What the permission store holds for a choice of `key`: the words of its
/// entry, `yes`, `ask` or `no` for most keys. A location is an accuracy and
/// a time, `EXACT` or `NONE` with `0`, and `ask` leaves no entry at all, so
/// the portal asks (M6.14c). None when there is nothing to set.
pub fn store_values(key: &str, choice: &str) -> Option<&'static [&'static str]> {
    if key == "apps.location" {
        return match choice {
            ALLOW => Some(&["EXACT", "0"]),
            NEVER => Some(&["NONE", "0"]),
            _ => None,
        };
    }
    match choice {
        ALLOW => Some(&["yes"]),
        ASK => Some(&["ask"]),
        NEVER => Some(&["no"]),
        _ => None,
    }
}

/// The choice a permission store entry stands for, the inverse of
/// [`store_values`]: the words `yes`, `ask` and `no`, and a location's
/// accuracy (`EXACT`, `STREET`, `NEIGHBORHOOD`, `CITY` or `COUNTRY`, which
/// is allow) or `NONE` (never). None for anything else.
pub fn choice_of(entry: &[String]) -> Option<&'static str> {
    match entry.first().map(String::as_str) {
        Some("yes" | "EXACT" | "STREET" | "NEIGHBORHOOD" | "CITY" | "COUNTRY") => Some(ALLOW),
        Some("ask") => Some(ASK),
        Some("no" | "NONE") => Some(NEVER),
        _ => None,
    }
}

/// The choices that apply, from the machine's and the person's settings
/// files' texts, read leniently: each permission's table is the machine's
/// with the person's laid over it, app by app ([`crate::settings::Layers`]),
/// so a fleet's file sets them and a person can still change one.
pub fn choices_between(machine: Option<&str>, person: Option<&str>) -> Choices {
    crate::settings::Layers::read(machine, person)
        .merged()
        .apps
        .choices()
}

/// One entry the store should hold: table, id, app and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub table: &'static str,
    pub id: &'static str,
    pub app: String,
    pub values: &'static [&'static str],
}

/// The choices a settings file makes, each permission's key with its table
/// of apps; what [`crate::settings::Apps`] holds.
pub type Choices = BTreeMap<&'static str, BTreeMap<String, String>>;

/// The store entries `choices` ask for, in the order of [`PERMISSIONS`],
/// then by app. A choice a permission does not take is left out, as a
/// lenient reader leaves it.
pub fn entries(choices: &Choices) -> Vec<Entry> {
    let mut out = Vec::new();
    for permission in PERMISSIONS {
        let Place::Store(table, id) = permission.place else {
            continue;
        };
        for (app, choice) in choices.get(permission.key).into_iter().flatten() {
            if !permission.choices.contains(&choice.as_str()) {
                continue;
            }
            if let Some(values) = store_values(permission.key, choice) {
                out.push(Entry {
                    table,
                    id,
                    app: app.clone(),
                    values,
                });
            }
        }
    }
    out
}

/// The store entries to delete: those `before` asked for that `now` no
/// longer names, so a reset in a session brings the portal's own asking
/// back. Only entries we set are ever deleted; an answer a person gave the
/// portal stays.
pub fn dropped(before: &[Entry], now: &[Entry]) -> Vec<Entry> {
    before
        .iter()
        .filter(|b| {
            !now.iter()
                .any(|n| n.table == b.table && n.id == b.id && n.app == b.app)
        })
        .cloned()
        .collect()
}

/// The apps whose choice for `key` is `ask`, sorted. shell-ui uses it for
/// `apps.location`, whose `ask` leaves no entry for the portal to keep, so
/// it has to ask every time itself (M6.14c).
pub fn asked_every_time(choices: &Choices, key: &str) -> Vec<String> {
    let mut apps: Vec<String> = choices
        .get(key)
        .into_iter()
        .flatten()
        .filter(|(_, choice)| choice.as_str() == ASK)
        .map(|(app, _)| app.clone())
        .collect();
    apps.sort();
    apps
}

/// The places an app's own reach into a person's files is taken away
/// from, as `!NAME` in its override's `filesystems` line: the whole
/// system, the home folder and each of the home's own folders. What a
/// person picks in the file chooser still reaches it through the document
/// portal.
pub const NO_FILES: &[&str] = &[
    "!host",
    "!home",
    "!xdg-desktop",
    "!xdg-documents",
    "!xdg-download",
    "!xdg-music",
    "!xdg-pictures",
    "!xdg-public-share",
    "!xdg-templates",
    "!xdg-videos",
];

/// The sockets `apps.keys` set to `never` takes away (M8.89): the SSH
/// agent's and the GPG agent's, so the app cannot use a key they hold.
pub const NO_KEYS: &[&str] = &["!ssh-auth", "!gpg-agent"];

/// The sockets an AI agent never has (M8.89): the whole session and system
/// buses, so it reaches them only through Flatpak's filtering proxy, which
/// keeps the names below from it.
pub const NO_BUSES: &[&str] = &["!session-bus", "!system-bus"];

/// The bus name that runs commands on the host (`flatpak-spawn --host`),
/// which an AI agent never reaches (M8.89).
pub const HOST_COMMANDS: &str = "org.freedesktop.Flatpak";

/// The secret service's bus name, which holds the person's saved logins;
/// `apps.logins` set to `never` keeps it from the app (M8.89). The secret
/// portal, which keeps each app's own secrets apart, stays.
pub const LOGINS: &str = "org.freedesktop.secrets";

/// The add-on whose Flatpak apps are AI agents (M8.89): each starts closed,
/// with no home folder, no keys, no saved logins and no host commands
/// until the person allows a folder or a key ([`reach`]).
pub const AGENTS_ADDON: &str = "ai-agents";

/// The AI agents' app ids: the Flatpak apps of [`AGENTS_ADDON`]'s feature
/// file, built in or offered (`places::OFFERED_ADDONS_DIR`), its one owner.
pub fn agent_apps() -> Vec<String> {
    [crate::features::DIR, crate::places::OFFERED_ADDONS_DIR]
        .iter()
        .find_map(|dir| {
            let path = std::path::Path::new(dir).join(format!("{AGENTS_ADDON}.toml"));
            let text = std::fs::read_to_string(path).ok()?;
            let table: toml::Table = text.parse().ok()?;
            Some(
                table
                    .get("flatpak")?
                    .as_array()?
                    .iter()
                    .filter_map(|id| id.as_str().map(str::to_string))
                    .collect(),
            )
        })
        .unwrap_or_default()
}

/// Whether `id` is a command-line agent's own box (M8.89, part c2), which
/// `edel-agent-box` of the containers add-on makes: it has nothing of the
/// person's but the copy of its folder, so none of [`PERMISSIONS`] applies.
pub fn is_box(id: &str) -> bool {
    id.strip_prefix(crate::places::AGENT_BOX_PREFIX)
        .is_some_and(|name| !name.is_empty() && !name.contains('.'))
        && crate::apps::is_flatpak_id(id)
}

/// Whether `id` is an AI agent: one of `apps` ([`agent_apps`]) or a box.
pub fn is_agent(apps: &[String], id: &str) -> bool {
    is_box(id) || apps.iter().any(|app| app == id)
}

/// The key of the one folder an AI agent may reach (M8.89), not one of
/// [`PERMISSIONS`], as its value is a folder rather than a choice.
pub const FOLDER: &str = "apps.folder";

/// Whether `key` sets what an app may reach: [`FOLDER`] or one of
/// [`PERMISSIONS`]. An agent never proposes one (M8.89, part c): the person
/// gives an agent its reach on its Apps page, never the agent itself.
pub fn reach_key(key: &str) -> bool {
    key == FOLDER || PERMISSIONS.iter().any(|p| p.key == key)
}

/// Whether `folder` is a value `apps.folder` takes (M8.89): `~/` and a
/// folder inside the home folder, such as `~/Projects`, with no `..`, no
/// empty part and none of the characters Flatpak's lines give a meaning
/// (`;`, `:`, `!`, `=`) or a new line.
pub fn folder_ok(folder: &str) -> bool {
    folder.strip_prefix("~/").is_some_and(|rest| {
        let rest = rest.trim_end_matches('/');
        !rest.is_empty()
            && rest
                .split('/')
                .all(|part| !part.is_empty() && part != "." && part != "..")
            && !rest
                .chars()
                .any(|c| matches!(c, ';' | ':' | '!' | '=' | '\n' | '\r'))
    })
}

/// What an app's override file says of it, from the settings (M6.14a,
/// M8.89). The default reaches what the app asked for when installed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// `apps.files` is `ask`: no home folder, only what the person picks.
    pub no_files: bool,
    /// The app is an AI agent: its `filesystems` line is ours, with no
    /// home folder unless `apps.files` is `allow`, and it never reaches the
    /// host's commands or the whole buses.
    pub agent: bool,
    /// The one folder an agent works on, as its own copy, besides what the
    /// person picks (`apps.folder`, M8.89).
    pub folder: Option<String>,
    /// `apps.keys` is `never`, or the app is an agent not allowed them.
    pub no_keys: bool,
    /// `apps.logins` is `never`, or the app is an agent not allowed them.
    pub no_logins: bool,
}

/// The [`Reach`] the choices give `app`, an AI agent or not (M8.89): an
/// agent is closed unless a key says `allow`; any other app is as
/// installed unless a key says `ask` or `never`. A folder is an agent's
/// only, and one [`folder_ok`] refuses is left out, as a lenient reader
/// leaves it.
pub fn reach(choices: &Choices, app: &str, agent: bool) -> Reach {
    let choice = |key: &str| {
        choices
            .get(key)
            .and_then(|t| t.get(app))
            .map(String::as_str)
    };
    let closed = |key: &str, no: &str| match choice(key) {
        Some(c) => c == no,
        None => agent,
    };
    Reach {
        no_files: closed("apps.files", ASK),
        agent,
        folder: choice(FOLDER)
            .filter(|f| agent && folder_ok(f))
            .map(|f| f.trim_end_matches('/').to_string()),
        no_keys: closed("apps.keys", NEVER),
        no_logins: closed("apps.logins", NEVER),
    }
}

/// The apps whose override file the choices touch, each with its
/// [`Reach`], sorted: every agent, and every other app with a choice
/// that is not as installed.
pub fn reaches(choices: &Choices, agents: &[String]) -> Vec<(String, Reach)> {
    let mut apps: Vec<String> = ["apps.files", "apps.keys", "apps.logins"]
        .iter()
        .filter_map(|key| choices.get(key))
        .flat_map(|table| table.keys().cloned())
        .chain(agents.iter().cloned())
        .collect();
    apps.sort();
    apps.dedup();
    apps.into_iter()
        .map(|app| {
            let r = reach(choices, &app, agents.contains(&app));
            (app, r)
        })
        .filter(|(_, r)| r != &Reach::default())
        .collect()
}

/// The text of an app's override file with `reach` laid on it (M6.14a,
/// M8.89). An agent's `filesystems` and `persistent` lines are wholly
/// ours: empty when its files are allowed, else [`NO_FILES`], and its one
/// folder as its own copy (`persistent`). Another app's
/// line keeps its own entries, with [`NO_FILES`] added for `ask` and taken
/// out otherwise. [`NO_KEYS`] and [`NO_BUSES`] are added to `sockets` or
/// taken out, and [`HOST_COMMANDS`] and [`LOGINS`] are set to `none` under
/// `[Session Bus Policy]` or, when they say `none`, taken out. Every other
/// line, group and entry stays as it was. None when the text is already
/// right, so nothing is written.
pub fn override_text(text: &str, reach: &Reach) -> Option<String> {
    let files = |old: &[String]| -> Vec<String> {
        let mut new: Vec<String> = if reach.agent {
            Vec::new()
        } else {
            old.iter()
                .filter(|e| !NO_FILES.contains(&e.as_str()))
                .cloned()
                .collect()
        };
        if reach.no_files {
            new.extend(NO_FILES.iter().map(|e| e.to_string()));
        }
        new
    };
    // An agent's folder is its own copy (M8.89, part b): Flatpak's
    // `persistent` makes the sandbox's `~/REL` the app's own
    // `~/.var/app/ID/REL`, which `edel app copy` fills from the folder, so
    // the folder itself is never reached; the line is wholly ours.
    let persistent = |_: &[String]| -> Vec<String> {
        match (&reach.folder, reach.agent && reach.no_files) {
            (Some(folder), true) => vec![folder.trim_start_matches("~/").to_string()],
            _ => Vec::new(),
        }
    };
    let sockets = |old: &[String]| -> Vec<String> {
        let mut new: Vec<String> = old
            .iter()
            .filter(|e| !NO_KEYS.contains(&e.as_str()) && !NO_BUSES.contains(&e.as_str()))
            .cloned()
            .collect();
        if reach.no_keys {
            new.extend(NO_KEYS.iter().map(|e| e.to_string()));
        }
        if reach.agent {
            new.extend(NO_BUSES.iter().map(|e| e.to_string()));
        }
        new
    };
    let mut out = text.to_string();
    let mut changed = false;
    let steps: [&Step<'_>; 5] = [
        &|t| with_list(t, "[Context]", "filesystems", files),
        &|t| {
            if reach.agent {
                with_list(t, "[Context]", "persistent", persistent)
            } else {
                None
            }
        },
        &|t| with_list(t, "[Context]", "sockets", sockets),
        &|t| with_none(t, HOST_COMMANDS, reach.agent),
        &|t| with_none(t, LOGINS, reach.no_logins),
    ];
    for step in steps {
        if let Some(next) = step(&out) {
            out = next;
            changed = true;
        }
    }
    changed.then_some(out)
}

/// One change to an override file's text, None when it changes nothing.
type Step<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// `text` with `name` set to `none` under `[Session Bus Policy]` when
/// `none` is true, else with its line taken out when it says `none` (a
/// person's own `talk` or `own` stays). None when nothing changes.
fn with_none(text: &str, name: &str, none: bool) -> Option<String> {
    let group = "[Session Bus Policy]";
    let now = value_in(text, group, name);
    match (now.as_deref(), none) {
        (Some("none"), true) => None,
        (_, true) => Some(with_line(text, group, name, Some("none"))),
        (Some("none"), false) => Some(with_line(text, group, name, None)),
        _ => None,
    }
}

/// The Flatpak permission that lets an app read the person's GTK 4
/// stylesheet's folder (`places::person_gtk_css`), read-only (M6.18).
pub const GTK_CSS_FILESYSTEM: &str = "xdg-config/gtk-4.0:ro";

/// The name of the override file Flatpak lays over every app of the
/// person's, beside the per-app ones (`places::person_flatpak_overrides_dir`).
pub const GLOBAL_OVERRIDE: &str = "global";

/// The text of the person's global override file with
/// [`GTK_CSS_FILESYSTEM`] in `[Context]`'s `filesystems` line (M6.18),
/// unless that line already names the folder in any form (with or without
/// a final `/` or a `:` mode), such as the person's own
/// `!xdg-config/gtk-4.0`, which is left as it is. Every other
/// line stays. None when nothing changes, so nothing is written.
pub fn gtk_css_readable(text: &str) -> Option<String> {
    let folder = GTK_CSS_FILESYSTEM.split(':').next().unwrap_or_default();
    with_filesystems(text, |old| {
        let named = old.iter().any(|e| {
            e.trim_start_matches('!')
                .split(':')
                .next()
                .map(|p| p.trim_end_matches('/'))
                == Some(folder)
        });
        let mut new = old.to_vec();
        if !named {
            new.push(GTK_CSS_FILESYSTEM.to_string());
        }
        new
    })
}

/// `text`, an override file, with `change` laid on the entries of
/// `[Context]`'s `filesystems` line ([`with_list`]).
fn with_filesystems(text: &str, change: impl FnOnce(&[String]) -> Vec<String>) -> Option<String> {
    with_list(text, "[Context]", "filesystems", change)
}

/// `text`, an override file, with `change` laid on the entries of the
/// list line `key` in `group` (none when it has no such line): the line is
/// rewritten, or taken out when left empty ([`with_line`]). None when
/// `change` gives the entries it was handed.
fn with_list(
    text: &str,
    group: &str,
    key: &str,
    change: impl FnOnce(&[String]) -> Vec<String>,
) -> Option<String> {
    let old: Vec<String> = value_in(text, group, key)
        .map(|v| {
            v.split(';')
                .map(str::trim)
                .filter(|e| !e.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let new = change(&old);
    if new == old {
        return None;
    }
    let value = format!("{};", new.join(";"));
    Some(with_line(
        text,
        group,
        key,
        (!new.is_empty()).then_some(value.as_str()),
    ))
}

/// Where the line `key` of `group` is in `lines`.
fn line_of(lines: &[String], group: &str, key: &str) -> Option<usize> {
    let mut here = String::new();
    for (i, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            here = trimmed.to_string();
            continue;
        }
        if here == group
            && trimmed
                .split_once('=')
                .is_some_and(|(k, _)| k.trim() == key)
        {
            return Some(i);
        }
    }
    None
}

/// The value of the line `key` in `group`, if there is one.
fn value_in(text: &str, group: &str, key: &str) -> Option<String> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    line_of(&lines, group, key)
        .and_then(|i| lines[i].split_once('=').map(|(_, v)| v.trim().to_string()))
}

/// `text` with the line `key` of `group` set to `value`, added under the
/// group (made when absent), or taken out for None, and a group left empty
/// goes too. Every other line, group and entry stays as it was.
fn with_line(text: &str, group: &str, key: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let found = line_of(&lines, group, key);
    match (found, value) {
        (Some(i), None) => {
            lines.remove(i);
        }
        (Some(i), Some(v)) => lines[i] = format!("{key}={v}"),
        (None, None) => {}
        (None, Some(v)) => {
            let line = format!("{key}={v}");
            match lines.iter().position(|l| l.trim() == group) {
                Some(i) => lines.insert(i + 1, line),
                None => {
                    if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                        lines.push(String::new());
                    }
                    lines.push(group.to_string());
                    lines.push(line);
                }
            }
        }
    }
    if let Some(i) = lines.iter().position(|l| l.trim() == group) {
        let empty = lines[i + 1..]
            .iter()
            .take_while(|l| !l.trim().starts_with('['))
            .all(|l| l.trim().is_empty());
        if empty {
            let end = lines[i + 1..]
                .iter()
                .position(|l| l.trim().starts_with('['))
                .map_or(lines.len(), |n| i + 1 + n);
            lines.drain(i..end);
        }
    }
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    let mut out = lines.join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks() -> Reach {
        Reach {
            no_files: true,
            ..Reach::default()
        }
    }

    fn choices(key: &'static str, pairs: &[(&str, &str)]) -> Choices {
        let mut all = Choices::new();
        all.insert(
            key,
            pairs
                .iter()
                .map(|(a, c)| (a.to_string(), c.to_string()))
                .collect(),
        );
        all
    }

    #[test]
    fn each_permission_has_a_key_of_the_apps_page() {
        for p in PERMISSIONS {
            assert!(p.key.starts_with("apps."), "{}", p.key);
            assert_eq!(find(p.key), Some(p));
            #[cfg(feature = "icons")]
            assert!(
                crate::icons::BUILT_IN
                    .iter()
                    .any(|(name, _)| *name == p.icon),
                "{} names no built-in icon {}",
                p.key,
                p.icon
            );
            // Only a location's `ask` has no entry: the portal asks itself.
            for choice in p.choices {
                let no_entry = p.key == "apps.location" && *choice == ASK;
                assert_eq!(
                    store_values(p.key, choice).is_none(),
                    no_entry,
                    "{} {choice}",
                    p.key
                );
            }
        }
    }

    #[test]
    fn a_choice_becomes_the_stores_word_and_back() {
        for choice in [ALLOW, ASK, NEVER] {
            let values = store_values("apps.camera", choice).unwrap();
            assert_eq!(choice_of(&[values[0].to_string()]), Some(choice));
        }
        assert_eq!(choice_of(&[]), None);
        assert_eq!(choice_of(&["maybe".into()]), None);
    }

    #[test]
    fn a_location_is_its_accuracy_and_a_time_and_back() {
        // Allowed, the portal keeps an accuracy and a time; never, none.
        assert_eq!(
            store_values("apps.location", ALLOW),
            Some(&["EXACT", "0"][..])
        );
        assert_eq!(
            store_values("apps.location", NEVER),
            Some(&["NONE", "0"][..])
        );
        assert_eq!(store_values("apps.location", ASK), None);
        assert_eq!(choice_of(&["EXACT".into(), "0".into()]), Some(ALLOW));
        assert_eq!(choice_of(&["CITY".into(), "5".into()]), Some(ALLOW));
        assert_eq!(choice_of(&["NONE".into(), "0".into()]), Some(NEVER));
    }

    #[test]
    fn an_allowed_location_is_set_and_an_asked_one_is_not() {
        let allowed = choices("apps.location", &[("org.example.A", "allow")]);
        let entry = entries(&allowed);
        assert_eq!(entry.len(), 1);
        assert_eq!(entry[0].values, ["EXACT", "0"]);
        let asked = choices("apps.location", &[("org.example.A", "ask")]);
        assert_eq!(entries(&asked), []);
        let never = choices("apps.location", &[("org.example.A", "never")]);
        assert_eq!(entries(&never)[0].values, ["NONE", "0"]);
        assert_eq!(asked_every_time(&asked, "apps.location"), ["org.example.A"]);
    }

    #[test]
    fn asked_every_time_lists_only_the_asking_apps_sorted() {
        let all = choices(
            "apps.location",
            &[
                ("org.example.B", "ask"),
                ("org.example.A", "allow"),
                ("org.example.C", "ask"),
            ],
        );
        assert_eq!(
            asked_every_time(&all, "apps.location"),
            ["org.example.B", "org.example.C"]
        );
        assert_eq!(asked_every_time(&all, "apps.camera"), Vec::<String>::new());
    }

    #[test]
    fn the_camera_set_to_never_is_the_devices_tables_no() {
        let all = choices(
            "apps.camera",
            &[("org.gnome.Snapshot", "never"), ("com.zoom.Zoom", "ask")],
        );
        assert_eq!(
            entries(&all),
            [
                Entry {
                    table: "devices",
                    id: "camera",
                    app: "com.zoom.Zoom".into(),
                    values: &["ask"]
                },
                Entry {
                    table: "devices",
                    id: "camera",
                    app: "org.gnome.Snapshot".into(),
                    values: &["no"]
                },
            ]
        );
    }

    #[test]
    fn the_persons_choice_wins_over_the_machines_app_by_app() {
        let machine = "format = 1\n[apps]\ncamera = { \"org.example.A\" = \"never\", \"org.example.B\" = \"never\" }\n";
        let person = "format = 1\n[apps]\ncamera = { \"org.example.A\" = \"allow\" }\nfiles = { \"org.example.C\" = \"ask\" }\n";
        let all = choices_between(Some(machine), Some(person));
        let camera = &all["apps.camera"];
        assert_eq!(camera["org.example.A"], "allow");
        assert_eq!(camera["org.example.B"], "never");
        assert_eq!(
            reaches(&all, &[]),
            [(
                "org.example.C".to_string(),
                Reach {
                    no_files: true,
                    ..Reach::default()
                }
            )]
        );
        assert_eq!(choices_between(None, Some("not toml [")), Choices::new());
    }

    #[test]
    fn a_choice_a_permission_does_not_take_is_left_out() {
        let all = choices("apps.screenshots", &[("org.example.A", "ask")]);
        assert_eq!(entries(&all), []);
        // Files live in the override file, not the store.
        let files = choices("apps.files", &[("org.example.A", "ask")]);
        assert_eq!(entries(&files), []);
        assert_eq!(reaches(&files, &[])[0].0, "org.example.A");
    }

    #[test]
    fn only_entries_we_set_and_no_longer_want_are_dropped() {
        let before = entries(&choices(
            "apps.camera",
            &[("org.example.A", "never"), ("org.example.B", "allow")],
        ));
        let now = entries(&choices("apps.camera", &[("org.example.B", "never")]));
        let gone = dropped(&before, &now);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].app, "org.example.A");
        assert_eq!(dropped(&now, &now), []);
    }

    #[test]
    fn asking_for_files_takes_the_home_away_and_keeps_the_rest() {
        let text = "[Context]\nsockets=wayland;\nfilesystems=xdg-config/gtk-4.0:ro;\n\n[Environment]\nA=1\n";
        let asked = override_text(text, &asks()).unwrap();
        assert!(asked.contains("sockets=wayland;"));
        assert!(asked.contains("[Environment]\nA=1"));
        assert!(asked.contains("filesystems=xdg-config/gtk-4.0:ro;!host;!home;"));
        assert_eq!(override_text(&asked, &asks()), None);
        let allowed = override_text(&asked, &Reach::default()).unwrap();
        assert!(allowed.contains("filesystems=xdg-config/gtk-4.0:ro;\n"));
        assert!(!allowed.contains('!'));
    }

    #[test]
    fn a_new_override_file_holds_only_the_line() {
        let asked = override_text("", &asks()).unwrap();
        assert!(asked.starts_with("[Context]\nfilesystems=!host;!home;"));
        assert!(asked.ends_with(";\n"));
        // Allowing again leaves nothing, and nothing to write the first time.
        assert_eq!(override_text(&asked, &Reach::default()).unwrap(), "");
        assert_eq!(override_text("", &Reach::default()), None);
    }

    #[test]
    fn a_context_group_elsewhere_gets_the_line_under_it() {
        let text = "[Session Bus Policy]\norg.example=talk\n\n[Context]\nshared=network;\n";
        let asked = override_text(text, &asks()).unwrap();
        assert!(asked.contains("[Context]\nfilesystems=!host;"));
        assert!(asked.contains("shared=network;"));
        let allowed = override_text(&asked, &Reach::default()).unwrap();
        assert_eq!(allowed, text);
    }

    #[test]
    fn the_global_override_lets_apps_read_gtk_css_once() {
        let made = gtk_css_readable("").unwrap();
        assert_eq!(made, "[Context]\nfilesystems=xdg-config/gtk-4.0:ro;\n");
        assert_eq!(gtk_css_readable(&made), None);
        let theirs = "[Context]\nfilesystems=~/Games;\n\n[Environment]\nA=1\n";
        let added = gtk_css_readable(theirs).unwrap();
        assert!(added.contains("filesystems=~/Games;xdg-config/gtk-4.0:ro;\n"));
        assert!(added.contains("[Environment]\nA=1"));
    }

    #[test]
    fn a_person_who_took_gtk_css_away_keeps_it_away() {
        let theirs = "[Context]\nfilesystems=!xdg-config/gtk-4.0;\n";
        assert_eq!(gtk_css_readable(theirs), None);
        let slash = "[Context]\nfilesystems=xdg-config/gtk-4.0/:ro;\n";
        assert_eq!(gtk_css_readable(slash), None);
        // The files choice on a per-app file keeps the permission.
        let asked =
            override_text("[Context]\nfilesystems=xdg-config/gtk-4.0:ro;\n", &asks()).unwrap();
        assert_eq!(gtk_css_readable(&asked), None);
    }

    const AGENT: &str = "io.github.qwersyk.Newelle";

    #[test]
    fn the_agents_add_on_is_a_feature_with_apps() {
        let path = format!(
            "{}/../../features/{AGENTS_ADDON}.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let text = std::fs::read_to_string(path).unwrap();
        assert!(text.contains(AGENT));
    }

    #[test]
    fn a_folder_is_one_inside_the_home() {
        for good in ["~/Projects", "~/Projects/", "~/a/b c"] {
            assert!(folder_ok(good), "{good}");
        }
        for bad in [
            "", "~", "~/", "/home/ci", "Projects", "~/..", "~/a/../b", "~//a", "~/a;b", "~/a:ro",
            "~/!a", "~/a\nb", "~/a=b",
        ] {
            assert!(!folder_ok(bad), "{bad:?}");
        }
    }

    #[test]
    fn an_agent_starts_closed_and_opens_only_what_is_allowed() {
        let none = Choices::new();
        let closed = reach(&none, AGENT, true);
        assert_eq!(
            closed,
            Reach {
                no_files: true,
                agent: true,
                folder: None,
                no_keys: true,
                no_logins: true,
            }
        );
        // Another app with no choices is as it was installed.
        assert_eq!(reach(&none, "org.example.A", false), Reach::default());
        let mut some = choices("apps.folder", &[(AGENT, "~/Projects/")]);
        some.extend(choices("apps.keys", &[(AGENT, "allow")]));
        some.extend(choices("apps.files", &[("org.example.A", "ask")]));
        let opened = reach(&some, AGENT, true);
        assert_eq!(opened.folder.as_deref(), Some("~/Projects"));
        assert!(opened.no_files && !opened.no_keys && opened.no_logins);
        // A folder is an agent's only, and a bad one is left out.
        let other = choices("apps.folder", &[("org.example.A", "~/Projects")]);
        assert_eq!(reach(&other, "org.example.A", false).folder, None);
        let bad = choices("apps.folder", &[(AGENT, "/etc")]);
        assert_eq!(reach(&bad, AGENT, true).folder, None);
        let listed = reaches(&some, &[AGENT.to_string()]);
        assert_eq!(
            listed.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(),
            ["io.github.qwersyk.Newelle", "org.example.A"]
        );
    }

    #[test]
    fn an_agents_override_takes_away_home_keys_logins_and_host() {
        let mut some = choices("apps.folder", &[(AGENT, "~/Projects")]);
        some.extend(choices("apps.logins", &[(AGENT, "allow")]));
        let text = "[Context]\nfilesystems=home;xdg-run/x;\nsockets=wayland;ssh-auth;\n\n[Session Bus Policy]\norg.freedesktop.secrets=talk\n";
        let closed = override_text(text, &reach(&some, AGENT, true)).unwrap();
        assert_eq!(
            closed,
            "[Context]\npersistent=Projects;\nfilesystems=!host;!home;!xdg-desktop;!xdg-documents;!xdg-download;!xdg-music;!xdg-pictures;!xdg-public-share;!xdg-templates;!xdg-videos;\nsockets=wayland;ssh-auth;!ssh-auth;!gpg-agent;!session-bus;!system-bus;\n\n[Session Bus Policy]\norg.freedesktop.Flatpak=none\norg.freedesktop.secrets=talk\n"
        );
        assert_eq!(override_text(&closed, &reach(&some, AGENT, true)), None);
        // Logins taken away too, then everything given back.
        let none = reach(&Choices::new(), AGENT, true);
        let tighter = override_text(&closed, &none).unwrap();
        assert!(tighter.contains("org.freedesktop.secrets=none"));
        assert!(!tighter.contains("Projects"));
        let back = override_text(&tighter, &Reach::default()).unwrap();
        // The person's own `talk` was laid over by `none`, so it goes too.
        assert_eq!(back, "[Context]\nsockets=wayland;ssh-auth;\n");
    }

    #[test]
    fn an_agent_is_an_app_of_the_add_on_or_a_box_of_its_own() {
        let apps = [AGENT.to_string()];
        assert!(is_agent(&apps, AGENT) && !is_box(AGENT));
        assert!(is_agent(&apps, "edel.box.claude") && is_box("edel.box.claude"));
        for other in [
            "org.mozilla.firefox",
            "edel.box.",
            "edel.box.a.b",
            "edel.box.../x",
        ] {
            assert!(!is_agent(&apps, other), "{other}");
        }
    }

    #[test]
    fn an_agent_never_proposes_its_own_reach() {
        for key in [
            "apps.folder",
            "apps.files",
            "apps.keys",
            "apps.logins",
            "apps.camera",
        ] {
            assert!(reach_key(key), "{key}");
        }
        for key in ["apps.installed", "region.timezone", "apps"] {
            assert!(!reach_key(key), "{key}");
        }
    }
}

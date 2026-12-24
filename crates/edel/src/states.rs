//! The forms for scripts, fleets and agents (M8.91): what each command that
//! prints a state gives with `--toml`. A form is one struct here and one
//! table in `docs/guide/scripts.md`, which a test holds against it. Its words
//! are English and stable, never translated; a later release may add keys,
//! and only a change of what a key means raises [`FORMAT`].

use anyhow::Result;
use serde::Serialize;

use crate::grubenv::Slot;
use crate::network_update::{Note, State};

/// The format every form names on its first line.
pub const FORMAT: u32 = 1;

/// Prints `form` as TOML, its `format` line first.
pub fn print<T: Serialize>(form: &T) -> Result<()> {
    print!("{}", text(form)?);
    Ok(())
}

fn text<T: Serialize>(form: &T) -> Result<String> {
    Ok(format!("format = {FORMAT}\n{}", toml::to_string(form)?))
}

/// `edel status --toml`. What only an administrator may read, the slots
/// and what follows from them, is absent for anyone else.
#[derive(Debug, Default, Serialize)]
pub struct Status {
    pub version: String,
    pub channel: String,
    pub updates: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub available: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<String>,
    pub data: &'static str,
    pub firewall: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixes_until: Option<String>,
    #[serde(flatten)]
    pub admin: Option<Admin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub undone: Option<Undone>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slower: Option<Slower>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Files>,
    #[serde(rename = "slot", skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<SlotState>,
}

/// The part of [`Status`] only an administrator sees, but its slots.
#[derive(Debug, Default, Serialize)]
pub struct Admin {
    pub running: String,
    pub order: Vec<String>,
    pub no_healthy_slot: bool,
    pub fell_back: bool,
    pub developer_mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effects: Option<String>,
}

/// An update gone back from, as the machine had no network after it (M8.96).
#[derive(Debug, Default, Serialize)]
pub struct Undone {
    pub version: String,
    pub cause: &'static str,
}

impl Undone {
    /// What `note` says of an update gone back from; none of one that was not.
    pub fn of(note: &Note) -> Option<Undone> {
        let cause = match note.state {
            State::Undone => "update",
            State::Outage => "network-down",
            State::Trying | State::NoNetwork => return None,
        };
        Some(Undone {
            version: note.version.clone(),
            cause,
        })
    }
}

/// What got clearly slower since the version before (M8.87).
#[derive(Debug, Default, Serialize)]
pub struct Slower {
    pub since: String,
    pub item: Vec<SlowerItem>,
}

/// What the last whole damage check found, naming no file (M8.85).
#[derive(Debug, Default, Serialize)]
pub struct Files {
    pub checked: String,
    pub damaged: u64,
    pub damaged_places: u64,
}

impl Files {
    /// None before the first check has ended.
    pub fn of(state: &edel::damaged::State) -> Option<Files> {
        Some(Files {
            checked: state.day()?.to_string(),
            damaged: state.files,
            damaged_places: state.places,
        })
    }
}

/// One measure that got slower: the version before's median, then now's.
#[derive(Debug, Default, Serialize)]
pub struct SlowerItem {
    pub measure: &'static str,
    pub before: f64,
    pub now: f64,
}

impl From<&edel::slower::Slower> for Slower {
    fn from(slower: &edel::slower::Slower) -> Slower {
        use edel::slower::Measure;
        Slower {
            since: slower.before.clone(),
            item: slower
                .items
                .iter()
                .map(|item| SlowerItem {
                    measure: match item.measure {
                        Measure::Start => "start-seconds",
                        Measure::Memory => "memory-mib",
                        Measure::Frames => "frame-p99-ms",
                    },
                    before: item.before,
                    now: item.now,
                })
                .collect(),
        }
    }
}

/// One root slot; without a device it was not made on this disk, and
/// without a version it is empty.
#[derive(Debug, Default, Serialize)]
pub struct SlotState {
    pub name: String,
    pub ok: bool,
    pub tries: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl SlotState {
    /// A slot this disk has no room for.
    pub fn not_made(slot: Slot) -> SlotState {
        SlotState {
            name: slot.to_string(),
            ..SlotState::default()
        }
    }
}

/// `edel update --check --toml`.
#[derive(Debug, Default, Serialize)]
pub struct Check {
    pub running: String,
    pub available: String,
    pub newer: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub released: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// `edel addon list --toml`.
#[derive(Debug, Default, Serialize)]
pub struct Addons {
    pub addon: Vec<Addon>,
}

/// One add-on.
#[derive(Debug, Default, Serialize)]
pub struct Addon {
    pub name: String,
    pub state: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caution: Option<String>,
}

/// `edel platform status --toml`; without a level the system promises none.
#[derive(Debug, Default, Serialize)]
pub struct Platform {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    pub runtimes: Vec<String>,
    pub part: Vec<PlatformPart>,
}

/// The kernel or a package of the level; without a version it is not on
/// this system.
#[derive(Debug, Default, Serialize)]
pub struct PlatformPart {
    pub name: String,
    pub at_least: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// `edel power profile --toml`; what the computer does not have is absent.
#[derive(Debug, Default, Serialize)]
pub struct Power {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub processor: Option<Choice>,
}

/// A value in use and the ones it may be.
#[derive(Debug, Default, Serialize)]
pub struct Choice {
    /// The processor hint's file in the kernel's folder; none for the profile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    pub now: String,
    pub offered: Vec<String>,
}

/// `edel preset list --toml`.
#[derive(Debug, Default, Serialize)]
pub struct Presets {
    pub preset: Vec<Preset>,
}

/// One preset, and the built-in one it lays out from.
#[derive(Debug, Default, Serialize)]
pub struct Preset {
    pub name: String,
    pub title: String,
    pub built_in: bool,
    pub in_use: bool,
    pub base: String,
}

/// `edel theme list --toml`.
#[derive(Debug, Default, Serialize)]
pub struct Themes {
    pub theme: Vec<Theme>,
}

/// One theme.
#[derive(Debug, Default, Serialize)]
pub struct Theme {
    pub name: String,
    pub title: String,
    pub built_in: bool,
    pub in_use: bool,
}

/// `edel web-app list --toml`.
#[derive(Debug, Default, Serialize)]
pub struct WebApps {
    pub web_app: Vec<WebApp>,
}

/// One web app of the person's.
#[derive(Debug, Default, Serialize)]
pub struct WebApp {
    pub id: String,
    pub name: String,
    pub url: String,
}

/// `edel app find WORDS --toml`.
#[derive(Debug, Default, Serialize)]
pub struct FoundApps {
    pub app: Vec<FoundApp>,
}

/// One app the catalogues have.
#[derive(Debug, Default, Serialize)]
pub struct FoundApp {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// The file of its picture, where the catalogue came with one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub sources: Vec<String>,
    pub installed: bool,
}

/// `edel app info NAME --toml`.
#[derive(Debug, Default, Serialize)]
pub struct AppInfo {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub newest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    pub sources: Vec<String>,
    pub installed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_disk: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub may_reach: Option<Vec<String>>,
}

/// `edel app list --toml`.
#[derive(Debug, Default, Serialize)]
pub struct InstalledApps {
    pub app: Vec<InstalledApp>,
}

/// One installed app.
#[derive(Debug, Default, Serialize)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub default: bool,
    pub held: bool,
    pub in_settings: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    const PAGE: &str = include_str!("../../../docs/guide/scripts.md");

    /// Every key of `table`, a table's as `table.key`.
    fn keys(table: &toml::Table, at: &str, found: &mut BTreeSet<String>) {
        for (key, value) in table {
            let path = format!("{at}{key}");
            match value {
                toml::Value::Table(inner) => keys(inner, &format!("{path}."), found),
                toml::Value::Array(list) if list.iter().any(|v| v.is_table()) => {
                    for inner in list.iter().filter_map(|v| v.as_table()) {
                        keys(inner, &format!("{path}."), found);
                    }
                }
                _ => {
                    found.insert(path);
                }
            }
        }
    }

    /// The keys `docs/guide/scripts.md` lists under `command`'s heading.
    fn listed(command: &str) -> BTreeSet<String> {
        let heading = format!("## `edel {command} --toml`\n");
        let (_, rest) = PAGE
            .split_once(&heading)
            .unwrap_or_else(|| panic!("docs/guide/scripts.md has no {heading:?}"));
        rest.lines()
            .take_while(|line| !line.starts_with('#'))
            .filter_map(|line| line.strip_prefix("| `")?.split_once('`'))
            .map(|(key, _)| key.to_string())
            .collect()
    }

    /// `form`, with everything it can say, has the keys the document lists,
    /// no more and no fewer, after its `format` line.
    fn holds<T: Serialize>(command: &str, form: &T) {
        let text = text(form).unwrap();
        assert!(text.starts_with("format = 1\n"), "{text}");
        let mut table: toml::Table = text.parse().unwrap();
        table.remove("format");
        let mut found = BTreeSet::new();
        keys(&table, "", &mut found);
        assert_eq!(found, listed(command), "edel {command} --toml");
    }

    #[test]
    fn every_form_is_the_one_written_down() {
        let some = || Some(String::from("x"));
        holds(
            "status",
            &Status {
                available: some(),
                checked: some(),
                fixes_until: some(),
                admin: Some(Admin {
                    effects: some(),
                    ..Admin::default()
                }),
                undone: Some(Undone::default()),
                slower: Some(Slower {
                    item: vec![SlowerItem::default()],
                    ..Slower::default()
                }),
                files: Some(Files::default()),
                slots: vec![SlotState {
                    device: some(),
                    version: some(),
                    ..SlotState::default()
                }],
                ..Status::default()
            },
        );
        holds(
            "update --check",
            &Check {
                held: some(),
                released: some(),
                size: Some(1),
                ..Check::default()
            },
        );
        holds(
            "addon list",
            &Addons {
                addon: vec![Addon {
                    caution: some(),
                    ..Addon::default()
                }],
            },
        );
        holds(
            "platform status",
            &Platform {
                level: Some(1),
                part: vec![PlatformPart {
                    version: some(),
                    ..PlatformPart::default()
                }],
                ..Platform::default()
            },
        );
        holds(
            "power profile",
            &Power {
                profile: Some(Choice::default()),
                processor: Some(Choice {
                    hint: some(),
                    ..Choice::default()
                }),
            },
        );
        holds(
            "preset list",
            &Presets {
                preset: vec![Preset::default()],
            },
        );
        holds(
            "theme list",
            &Themes {
                theme: vec![Theme::default()],
            },
        );
        holds(
            "app find WORDS",
            &FoundApps {
                app: vec![FoundApp {
                    version: some(),
                    summary: some(),
                    icon: some(),
                    ..FoundApp::default()
                }],
            },
        );
        holds(
            "app info NAME",
            &AppInfo {
                version: some(),
                newest: some(),
                summary: some(),
                licence: some(),
                website: some(),
                download: some(),
                on_disk: some(),
                may_reach: Some(Vec::new()),
                ..AppInfo::default()
            },
        );
        holds(
            "app list",
            &InstalledApps {
                app: vec![InstalledApp {
                    version: some(),
                    source: some(),
                    ..InstalledApp::default()
                }],
            },
        );
        holds(
            "web-app list",
            &WebApps {
                web_app: vec![WebApp::default()],
            },
        );
    }

    /// A person without the administrator's rights gets a form that reads
    /// too, with the slots' keys absent rather than guessed.
    #[test]
    fn a_form_with_nothing_known_still_reads() {
        let table: toml::Table = text(&Status::default()).unwrap().parse().unwrap();
        assert!(!table.contains_key("running"), "{table}");
        assert!(!table.contains_key("slot"), "{table}");
        assert_eq!(text(&Power::default()).unwrap(), "format = 1\n");
        assert_eq!(
            text(&WebApps::default()).unwrap(),
            "format = 1\nweb_app = []\n"
        );
    }
}

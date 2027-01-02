//! Every row of Settings with its key (M5.6b): the one list a test holds
//! to `edel::settings`'s key table, and what each row says about where its
//! value comes from (ADR-008).

use edel::i18n::{n_, tr, trf};
use edel::settings::Source;
pub use edel::settings_rows::{ROWS, Row, label, on_page, title, values};

/// What the Panels group says under its heading (M5.31d).
pub const PANELS_WHAT: &str = n_("Which panels and docks show, where, and what they hold");

/// The key of the row `name` means, by its key or its title, whatever the
/// case (`panels.list` or `Panels`), if one does.
pub fn row_named(name: &str) -> Option<&'static str> {
    let name = name.trim().to_lowercase();
    ROWS.iter()
        .find(|r| r.key.to_lowercase() == name || title(r.key).to_lowercase() == name)
        .map(|r| r.key)
}

/// A key's row name in plain words, in lower case, for a sentence such as
/// the theme line's "Changed: accent": the row of the key, or of its family
/// (`appearance.colours.*` for `appearance.colours.panel`), else the key's
/// last part with spaces for underscores.
pub fn plain(key: &str) -> String {
    let family = |row: &&Row| {
        row.key
            .strip_suffix(".*")
            .is_some_and(|prefix| key.starts_with(&format!("{prefix}.")))
    };
    match ROWS
        .iter()
        .find(|r| r.key == key)
        .or_else(|| ROWS.iter().find(family))
    {
        Some(row) => tr(row.title).to_lowercase(),
        None => key.rsplit('.').next().unwrap_or(key).replace('_', " "),
    }
}

/// What a row says under its title about where its value comes from:
/// the person's own choice, the machine's, or `Automatic` and the value
/// the release gives it.
pub fn describe(source: &Source, current: &str) -> String {
    match source {
        Source::Person(_) => tr("Your choice").to_string(),
        Source::Machine(_) => tr("Set by this machine").to_string(),
        Source::Profile(_) => tr("From the profile").to_string(),
        Source::Preset(_) => tr("From the preset").to_string(),
        Source::Theme(_) => tr("From the theme").to_string(),
        Source::Release => trf("Automatic ({current})", &[("current", current)]),
    }
}

/// The label of the choice Edel OS's own default gives, for every page that
/// offers it, written once here (ADR-010).
pub fn release_choice() -> String {
    trf(
        "Automatic ({current})",
        &[("current", tr("Edel OS's choice"))],
    )
}

/// What a row's line adds about where its value comes from, as the
/// mockup's rows say it: nothing when the release decides, `From the
/// preset` or `From the profile` when one does, `Your choice` or `Set by
/// this machine`.
pub fn note(source: &Source, from_preset: bool) -> Option<&'static str> {
    match source {
        Source::Person(_) => Some(tr("Your choice")),
        Source::Machine(_) => Some(tr("Set by this machine")),
        Source::Profile(_) => Some(tr("From the profile")),
        Source::Preset(_) => Some(tr("From the preset")),
        Source::Theme(_) => Some(tr("From the theme")),
        Source::Release if from_preset => Some(tr("From the preset")),
        Source::Release => None,
    }
}

/// The command that sets each of `pairs` on any machine, as Copy as
/// command gives it (ADR-008: every setting is a row, a command and a
/// line of the file); `edel settings set` takes several `KEY=VALUE` at
/// once, for a row of several keys.
pub fn command(pairs: &[(&str, String)]) -> String {
    let assignments: Vec<String> = pairs
        .iter()
        .map(|(k, v)| format!("{k}={}", quoted(v)))
        .collect();
    format!("edel settings set {}", assignments.join(" "))
}

/// `value` as a shell takes it: as it is when it holds only letters,
/// digits and `. , : / @ % + -`, else in single quotes, so a pair such as
/// `[0, 0]` is one word and nothing in it is a glob.
fn quoted(value: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || ".,:/@%+-_".contains(c);
    if !value.is_empty() && value.chars().all(plain) {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

/// `Version 2026.10.5 · Stable`, or what is known of it: the version alone,
/// the channel alone, or nothing; one line for the Updates page's card and
/// About's.
pub fn version_line(version: Option<&str>, channel: Option<&str>) -> String {
    match (version, channel) {
        (Some(v), Some(c)) => trf(
            "Version {version} · {channel}",
            &[("version", v), ("channel", c)],
        ),
        (Some(v), None) => trf("Version {version}", &[("version", v)]),
        (None, Some(c)) => c.to_string(),
        (None, None) => String::new(),
    }
}

/// A size as people read it: `412 MB`, `1.4 GB`. Decimal units, as the
/// stores and the disk makers use, so a size here matches the one on the box.
pub fn bytes_text(bytes: u64) -> String {
    const MB: f64 = 1_000_000.0;
    let mb = bytes as f64 / MB;
    if mb < 1000.0 {
        trf("{n} MB", &[("n", &format!("{:.0}", mb.max(1.0)))])
    } else if mb < 10_000.0 {
        trf("{n} GB", &[("n", &format!("{:.1}", mb / 1000.0))])
    } else {
        trf("{n} GB", &[("n", &format!("{:.0}", mb / 1000.0))])
    }
}

/// Whether the row can be reset: only the person's own value can, as
/// Settings writes only the person's file.
pub fn resettable(source: &Source) -> bool {
    matches!(source, Source::Person(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use edel::settings::{self, KEYS, Source};
    use toml::Value;

    /// The keys Settings has no row of their own for, each with why (M6.11):
    /// another control writes them whole, or the command line and the file
    /// are the ways to change them. A key a later step brings (`supported:
    /// false`) needs neither, as no page shows a row that does not work yet,
    /// and a retired key needs neither either.
    const NO_ROW: &[(&str, &str)] = &[
        (
            "task_manager.category_order",
            "chosen in the Task Manager's own View menu, where the list it changes is seen",
        ),
        (
            "task_manager.category_totals",
            "chosen in the Task Manager's own View menu, where the list it changes is seen",
        ),
        (
            "task_manager.tiles_sort_the_list",
            "chosen in the Task Manager's own View menu, where the list it changes is seen",
        ),
        (
            "files.home_recent",
            "chosen on the home page of our files app, where what it changes is seen",
        ),
        (
            "files.home_folders",
            "chosen on the home page of our files app, where what it changes is seen",
        ),
        (
            "files.home_disks",
            "chosen on the home page of our files app, where what it changes is seen",
        ),
        (
            "terminal.text_size",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.colours",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.cursor",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.coloured_prompt",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.status_line",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.opacity",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "terminal.copy_on_select",
            "chosen in the terminal's own settings, where the text it changes is seen",
        ),
        (
            "backup.disk",
            "the Backup page chooses the disk, which erases it, so no plain row sets it (M8.84, part b)",
        ),
        (
            "users.*.ssh_keys",
            "a key is pasted on the command line or written in the file, as a server's administrator does",
        ),
        (
            "users.*.login_shell",
            "the shell a terminal starts, for people who use one; set in the file or with edel settings set",
        ),
        (
            "network.hostname",
            "the machine's key, and Settings writes only the person's file; About shows the name",
        ),
        (
            "displays.*.places.*",
            "the Position row writes it: while more than one screen is lit, a screen's place is kept for that set of screens (M8.57c)",
        ),
        (
            "displays.*.refresh_rate",
            "the compositor's state file lists modes without their rates, so the Displays page cannot offer them; a screen runs at its mode's best rate",
        ),
        (
            "lock_screen.dim",
            "changed in the lock screen's own editor, which the Lock screen page's Customize opens",
        ),
        (
            "lock_screen.looks",
            "a table the Lock screen page's gallery writes whole (New look, Rename, Delete), so a row's Undo would rewrite it",
        ),
        (
            "themes.*",
            "tables the Appearance page's theme card writes whole (Keep as new, Rename, Delete, Import), as edel theme does",
        ),
        (
            "presets.*",
            "tables the Layout page writes whole (Save as preset, Delete), as edel preset does",
        ),
        (
            "services.*",
            "the machine's switches for its features' services, which an administrator changes as root with edel settings set services.NAME=false",
        ),
        (
            "apps.installed",
            "the machine's list of apps installed for everyone, which an administrator changes as root with edel settings set apps.installed+=ID",
        ),
        (
            "install.disk",
            "an instruction to a stick that installs itself, read only by edel install --unattended (docs/FLEET.md)",
        ),
        (
            "install.erase",
            "an instruction to a stick that installs itself, read only by edel install --unattended (docs/FLEET.md)",
        ),
        (
            "install.then",
            "an instruction to a stick that installs itself, read only by edel install --unattended (docs/FLEET.md)",
        ),
        (
            "system.profiles_without",
            "written by taking out or adding back what a profile brings, on the Add-ons page or with -= and +=; the Profile row's line names it",
        ),
    ];

    #[test]
    fn every_row_is_a_key_this_release_supports() {
        for row in ROWS {
            // A family key such as `shortcuts.*` holds each of its rows.
            let same_shape = |pattern: &str| {
                let (p, k): (Vec<&str>, Vec<&str>) =
                    (pattern.split('.').collect(), row.key.split('.').collect());
                p.len() == k.len() && p.iter().zip(&k).all(|(p, k)| *p == "*" || p == k)
            };
            let key = KEYS
                .iter()
                .find(|k| k.path == row.key)
                .or_else(|| KEYS.iter().find(|k| same_shape(k.path)))
                .unwrap_or_else(|| panic!("{} is not a settings file key", row.key));
            assert!(key.supported, "{} is not supported yet", row.key);
        }
    }

    #[test]
    fn a_row_offers_the_values_the_key_table_lists() {
        assert_eq!(
            values("layout.title_bars"),
            ["always", "floating-only", "never"]
        );
        assert_eq!(values("layout.window_buttons"), ["left", "right"]);
        assert_eq!(label("floating-only"), "Floating only");
        assert_eq!(label("never"), "Never");
        let titles: Vec<&str> = on_page("layout").map(|r| r.title).collect();
        assert_eq!(titles.len(), 10);
        assert_eq!(on_page("panels").count(), 4);
        assert_eq!(on_page("workspaces").count(), 7);
        assert_eq!(
            values("workspaces.overview_strip"),
            ["left", "right", "top", "bottom"]
        );
        assert_eq!(label("top"), "Top");
        assert_eq!(on_page("appearance").count(), 39);
        assert_eq!(
            values("layout.tiling_style"),
            ["stack", "split", "scroll", "full"]
        );
        assert_eq!(on_page("about").count(), 0);
    }

    #[test]
    fn a_row_says_where_its_value_comes_from() {
        assert_eq!(describe(&Source::Release, "Classic"), "Automatic (Classic)");
        let set = Source::Machine(Value::String("hive".into()));
        assert_eq!(describe(&set, "Hive"), "Set by this machine");
        assert!(!resettable(&set));
        let own = Source::Person(Value::Boolean(true));
        assert_eq!(describe(&own, "on"), "Your choice");
        assert!(resettable(&own));
        assert_eq!(note(&Source::Release, true), Some("From the preset"));
        assert_eq!(note(&Source::Release, false), None);
        let given = Source::Profile(Value::String("always".into()));
        assert_eq!(note(&given, false), Some("From the profile"));
        assert_eq!(describe(&given, "Plugged in"), "From the profile");
        assert_eq!(note(&own, true), Some("Your choice"));
        assert_eq!(note(&set, false), Some("Set by this machine"));
    }

    #[test]
    fn the_version_line_says_what_is_known() {
        assert_eq!(
            version_line(Some("2026.10.5"), Some("Stable")),
            "Version 2026.10.5 · Stable"
        );
        assert_eq!(version_line(Some("2026.10.5"), None), "Version 2026.10.5");
        assert_eq!(version_line(None, Some("Stable")), "Stable");
        assert_eq!(version_line(None, None), "");
    }

    #[test]
    fn sizes_read_in_megabytes_then_gigabytes() {
        assert_eq!(bytes_text(412_000_000), "412 MB");
        assert_eq!(bytes_text(1_400_000_000), "1.4 GB");
        assert_eq!(bytes_text(128_000_000_000), "128 GB");
        assert_eq!(bytes_text(200), "1 MB");
    }

    #[test]
    fn a_value_with_spaces_is_one_word_for_the_shell() {
        let line = command(&[("displays.eDP-1.position", "[1280, 0]".into())]);
        assert_eq!(
            line,
            "edel settings set displays.eDP-1.position='[1280, 0]'"
        );
        assert_eq!(quoted("2.5"), "2.5");
        assert_eq!(quoted("1920x1080"), "1920x1080");
        assert_eq!(quoted("it's"), "'it'\\''s'");
        assert_eq!(quoted(""), "''");
    }

    #[test]
    fn the_displays_rows_are_found_by_search_and_belong_to_the_page() {
        let titles: Vec<&str> = on_page("displays").map(|r| r.title).collect();
        assert_eq!(
            titles,
            ["Resolution", "Scale", "Rotation", "Position", "On"]
        );
        assert_eq!(title("displays.*.scale"), "Scale");
    }

    #[test]
    fn the_sound_page_has_its_one_row() {
        let titles: Vec<&str> = on_page("sound").map(|r| r.title).collect();
        assert_eq!(titles, ["Low latency"]);
    }

    #[test]
    fn the_pinned_apps_row_is_titled_as_the_panels_group_says() {
        assert_eq!(title("panels.pinned"), "Pinned apps");
        assert_eq!(row_named("Pinned apps"), Some("panels.pinned"));
    }

    #[test]
    fn the_favourites_row_is_titled_as_the_menu_says() {
        assert_eq!(title("panels.favourites"), "Favourites in the app menu");
        assert_eq!(
            row_named("Favourites in the app menu"),
            Some("panels.favourites")
        );
    }

    #[test]
    fn the_panels_row_is_found_by_its_key_or_its_title() {
        assert_eq!(row_named("panels.list"), Some("panels.list"));
        assert_eq!(row_named("Panels"), Some("panels.list"));
        assert_eq!(row_named("PANELS"), Some("panels.list"));
        assert_eq!(row_named("panel"), None, "a start is not a row");
        assert_eq!(row_named("scale"), Some("displays.*.scale"));
        assert_eq!(title("panels.list"), "Panels");
    }

    #[test]
    fn copy_as_command_is_the_line_edel_settings_takes() {
        let line = command(&[("layout.preset", "mac-like".into())]);
        assert_eq!(line, "edel settings set layout.preset=mac-like");
        let (key, value) = line
            .strip_prefix("edel settings set ")
            .and_then(|a| a.split_once('='))
            .unwrap();
        assert!(settings::set("format = 1\n", key, value).is_ok());
        let both = command(&[
            ("layout.close_button", "true".into()),
            ("layout.minimize_button", "false".into()),
        ]);
        assert_eq!(
            both,
            "edel settings set layout.close_button=true layout.minimize_button=false"
        );
    }

    /// Whether `pattern` (a key, or a family such as `shortcuts.*`) holds
    /// `key`, a `*` in either matching any one part.
    fn holds(pattern: &str, key: &str) -> bool {
        let (p, k): (Vec<&str>, Vec<&str>) =
            (pattern.split('.').collect(), key.split('.').collect());
        p.len() == k.len()
            && p.iter()
                .zip(&k)
                .all(|(p, k)| *p == "*" || *k == "*" || p == k)
    }

    #[test]
    fn every_key_has_a_row_or_says_why_not() {
        let missing: Vec<&str> = KEYS
            .iter()
            .filter(|key| key.supported)
            .filter(|key| edel::key_help::find(key.path).is_none_or(|line| line.retired.is_none()))
            .filter(|key| !ROWS.iter().any(|row| holds(row.key, key.path)))
            .filter(|key| !NO_ROW.iter().any(|(k, _)| *k == key.path))
            .map(|key| key.path)
            .collect();
        assert!(
            missing.is_empty(),
            "these keys have no row in rows.rs and are not in NO_ROW with a reason: {missing:?}"
        );
    }

    #[test]
    fn no_row_names_only_keys_without_a_row_and_says_why() {
        for (key, why) in NO_ROW {
            let entry = KEYS
                .iter()
                .find(|k| k.path == *key)
                .unwrap_or_else(|| panic!("{key} in NO_ROW is not a settings file key"));
            assert!(
                entry.supported,
                "{key} in NO_ROW is not supported yet, so it needs no reason"
            );
            assert!(
                !ROWS.iter().any(|row| holds(row.key, key)),
                "{key} is in NO_ROW but has a row"
            );
            assert!(why.len() > 20, "{key}'s reason says too little: {why:?}");
            assert_eq!(
                NO_ROW.iter().filter(|(k, _)| k == key).count(),
                1,
                "{key} twice"
            );
        }
    }
}

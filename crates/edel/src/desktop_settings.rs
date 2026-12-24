//! The desktop's two settings (M8.51): whether the files show on the
//! desktop, `desktop.files`, and how big its icons are, `desktop.icon_size`.
//! The person's file says each over the machine's, and over the preset in
//! use: the preset decides `desktop.files` while neither file sets it, and
//! a preset without a `[desktop]` table shows no files. Both are read here
//! for every part that draws the desktop, so they agree on one answer
//! (ADR-008, ADR-010).

use toml::Value;

use crate::presets;
use crate::settings::{self, Layers, Source};

/// How big the desktop's icons are (`desktop.icon_size`); normal is the
/// release's, what a missing key gives.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IconSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl IconSize {
    /// Every size, in the order the key table lists them.
    pub const ALL: [IconSize; 3] = [IconSize::Small, IconSize::Normal, IconSize::Large];

    /// The value as the settings file writes it.
    pub fn name(self) -> &'static str {
        match self {
            IconSize::Small => "small",
            IconSize::Normal => "normal",
            IconSize::Large => "large",
        }
    }

    /// The size a name is, `small`, `normal` or `large`; anything else is
    /// none, which a reader takes as the default.
    pub fn named(name: &str) -> Option<IconSize> {
        IconSize::ALL.into_iter().find(|size| size.name() == name)
    }
}

/// What the desktop's two settings are, as the files and the preset give
/// them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Desktop {
    /// Whether the desktop shows the files on it.
    pub files: bool,
    /// How big its icons are.
    pub icon_size: IconSize,
    /// Whether the files start at the right edge, which only a preset says.
    pub right: bool,
}

/// The preset in use, as the files name it: an own preset is its base.
fn preset_of(layers: &Layers) -> presets::Preset {
    presets::named(layers.merged().layout.preset.as_deref()).0
}

/// The desktop's settings as the person's file (`person`) and the machine's
/// (`machine`) give them: the person's over the machine's over the preset in
/// use. A value this release does not know reads as the default (the icon
/// size) or as the preset's (the files), never as another file's value.
pub fn chosen(machine: Option<&str>, person: Option<&str>) -> Desktop {
    let layers = Layers::read(machine, person);
    let preset = preset_of(&layers).desktop;
    Desktop {
        files: flag_of(&layers).unwrap_or(preset.files),
        icon_size: size_of(&layers),
        right: preset.right,
    }
}

/// `desktop.files` as the layer that sets it gives it, unknown text
/// included: the reader drops a value it cannot read, so the raw line is
/// asked. None when no layer sets a true or false.
fn flag_of(layers: &Layers) -> Option<bool> {
    match layers.source(settings::DESKTOP_FILES) {
        Source::Person(Value::Boolean(on))
        | Source::Machine(Value::Boolean(on))
        | Source::Profile(Value::Boolean(on))
        | Source::Preset(Value::Boolean(on))
        | Source::Theme(Value::Boolean(on)) => Some(on),
        _ => None,
    }
}

/// `desktop.icon_size` as the layer that sets it gives it; a value this
/// release does not know is the default, even when another layer has one.
fn size_of(layers: &Layers) -> IconSize {
    match layers.source(settings::DESKTOP_ICON_SIZE) {
        Source::Person(value)
        | Source::Machine(value)
        | Source::Profile(value)
        | Source::Preset(value)
        | Source::Theme(value) => value.as_str().and_then(IconSize::named).unwrap_or_default(),
        Source::Release => IconSize::default(),
    }
}

/// Whether the files show when the person's file says nothing about them:
/// the machine's choice, else the preset in use. The Settings page offers
/// its switch against this value, so a switch that matches it takes the
/// line out rather than writing it.
pub fn files_without_the_person(machine: Option<&str>, person: Option<&str>) -> bool {
    let layers = Layers::read(machine, person);
    layers
        .machine()
        .desktop
        .files
        .unwrap_or_else(|| preset_of(&layers).desktop.files)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A settings file with the given lines under `[desktop]` or `[layout]`.
    fn file(lines: &str) -> String {
        format!("format = 1\n{lines}\n")
    }

    #[test]
    fn the_release_shows_the_classic_files_and_normal_icons() {
        assert_eq!(
            chosen(None, None),
            Desktop {
                files: true,
                icon_size: IconSize::Normal,
                right: false,
            }
        );
    }

    #[test]
    fn the_preset_in_use_decides_the_files_when_no_file_says() {
        for (preset, files) in [
            ("classic", true),
            ("mac-like", true),
            ("windows-like", true),
            ("hive", false),
            ("zen", false),
            ("tablet", false),
            ("phone", false),
        ] {
            let text = file(&format!("[layout]\npreset = \"{preset}\""));
            assert_eq!(chosen(None, Some(&text)).files, files, "{preset}");
        }
    }

    #[test]
    fn a_preset_with_no_desktop_table_shows_no_files() {
        // Hive leaves its [desktop] table out, so the files are off.
        let hive = file("[layout]\npreset = \"hive\"");
        assert!(!chosen(None, Some(&hive)).files);
        assert!(!files_without_the_person(None, Some(&hive)));
    }

    #[test]
    fn the_person_over_the_machine_over_the_preset() {
        let machine_off = file("[desktop]\nfiles = false");
        let person_on = file("[desktop]\nfiles = true");
        // Classic shows the files, the machine's line turns them off.
        assert!(!chosen(Some(&machine_off), None).files);
        // The person's line turns them back on over the machine's.
        assert!(chosen(Some(&machine_off), Some(&person_on)).files);
        // And the person's off wins over a machine that shows them.
        let machine_on = file("[desktop]\nfiles = true");
        let person_off = file("[desktop]\nfiles = false");
        assert!(!chosen(Some(&machine_on), Some(&person_off)).files);
    }

    #[test]
    fn the_person_over_the_machine_for_the_icon_size() {
        let machine = file("[desktop]\nicon_size = \"large\"");
        let person = file("[desktop]\nicon_size = \"small\"");
        assert_eq!(chosen(Some(&machine), None).icon_size, IconSize::Large);
        assert_eq!(
            chosen(Some(&machine), Some(&person)).icon_size,
            IconSize::Small
        );
    }

    #[test]
    fn an_own_preset_decides_the_files_by_its_base() {
        let own = file("[layout]\npreset = \"mine\"\n\n[presets.mine]\npreset = \"hive\"");
        assert!(!chosen(None, Some(&own)).files);
        let own_classic =
            file("[layout]\npreset = \"mine\"\n\n[presets.mine]\npreset = \"classic\"");
        assert!(chosen(None, Some(&own_classic)).files);
    }

    #[test]
    fn the_switch_compares_with_what_applies_without_the_persons_line() {
        // Hive shows no files, so a person's on is not the default.
        let hive = file("[layout]\npreset = \"hive\"");
        assert!(!files_without_the_person(None, Some(&hive)));
        // The machine's line is what applies without the person's.
        let machine = file("[desktop]\nfiles = true");
        assert!(files_without_the_person(Some(&machine), Some(&hive)));
    }

    #[test]
    fn an_unknown_icon_size_reads_as_the_default() {
        let huge = file("[desktop]\nicon_size = \"huge\"");
        assert_eq!(chosen(None, Some(&huge)).icon_size, IconSize::Normal);
        // The person's unknown value does not fall through to the machine's.
        let machine = file("[desktop]\nicon_size = \"large\"");
        assert_eq!(
            chosen(Some(&machine), Some(&huge)).icon_size,
            IconSize::Normal
        );
        assert_eq!(IconSize::named("huge"), None);
        assert_eq!(IconSize::named("large"), Some(IconSize::Large));
    }

    #[test]
    fn an_unknown_files_value_reads_as_the_presets() {
        let maybe = file("[desktop]\nfiles = \"maybe\"");
        assert!(chosen(None, Some(&maybe)).files);
        let hive = file("[layout]\npreset = \"hive\"\n[desktop]\nfiles = \"maybe\"");
        assert!(!chosen(None, Some(&hive)).files);
    }

    #[test]
    fn every_size_has_a_name_that_reads_back() {
        for size in IconSize::ALL {
            assert_eq!(IconSize::named(size.name()), Some(size));
        }
        assert_eq!(IconSize::default(), IconSize::Normal);
    }
}

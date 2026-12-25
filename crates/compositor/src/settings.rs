//! What the compositor takes from the settings file (roadmap M4.5): the
//! machine's and the person's, the same schema, found through
//! `edel::places` and read with `edel::settings`
//! so the defaults and the leniency are `edel`'s (ADR-008). A key the
//! person's file sets wins; a key neither sets is the preset's (M5.1c),
//! then the default. Reading is
//! lenient: a missing file is the defaults, and a broken one is reported
//! and read as missing, never fatal.

use std::collections::BTreeMap;
use std::path::Path;

pub use edel::presets::TitleBars;
use edel::presets::{self, Side};
use edel::settings::{self, SettingsFile};
use edel::shortcuts::Written;
pub use edel::tokens::Scheme;

use crate::animation::{Curve, Motion};
use crate::frame::Shown;
use crate::game::When;
use crate::tiling::Style;

/// The settings the compositor follows, all live.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Settings {
    /// `layout.tiling`: workspaces tile; absent means the preset's policy.
    pub tiling: Option<bool>,
    /// `layout.preset`: absent means Classic.
    pub preset: Option<String>,
    /// `layout.title_bars` as the files and the preset give it (M5.18b):
    /// the person's over the machine's, else the preset's, else always.
    /// Resolved by [`Settings::from_files`], so a window's frame reads it
    /// without parsing a preset.
    pub title_bars: TitleBars,
    /// `layout.window_buttons` (M5.4b) as the files and the preset give it
    /// (M6.16, `presets::buttons_applying`), set by `from_files`; the
    /// default is Classic's right side.
    pub window_buttons: Side,
    /// `layout.close_button`, `minimize_button` and `maximize_button`
    /// (M5.18a): absent shows each.
    pub buttons: Shown,
    /// `panels.list` (M5.4e): absent means the preset's; shell-ui reads
    /// them, and the compositor only restarts it when they change.
    pub panels: Option<Vec<edel::presets::Panel>>,
    /// `[displays.NAME]`, by output name.
    pub outputs: BTreeMap<String, OutputSettings>,
    /// `appearance.animations` (M5.11b): absent means full.
    pub motion: Motion,
    /// `appearance.animation_speed` (M5.12b4), a percent of the release's
    /// speed; absent means `edel::settings::ANIMATION_SPEED_DEFAULT`.
    pub animation_speed: Option<u32>,
    /// `appearance.animation_curve` (M5.12b4): absent means smooth.
    pub animation_curve: Curve,
    /// `appearance.mode` (M5.5c): absent, or `auto`, means light (M5.12a),
    /// unless `location.place` names a place, where auto follows its sun
    /// (M7.14, `edel::sun`).
    pub color_scheme: Scheme,
    /// When the sun changes `color_scheme` next, under auto with a place
    /// (M7.14); the compositor's one timer waits for it (`sun.rs`).
    pub next_scheme: Option<edel::sun::Change>,
    /// `[default_apps]` (M6.10): the desktop file id each role opens, by
    /// role (`files`, `browser`), the person's over the machine's; a role
    /// no file sets is absent.
    pub default_apps: BTreeMap<String, String>,
    /// `startup.apps` (M6.10): the desktop file ids started once the desktop
    /// is on screen, in the order listed. The person's list replaces the
    /// machine's whole; empty is none.
    pub startup: Vec<String>,
    /// `[shortcuts]`, action to keys as written, and the apps their own keys
    /// open (M8.114), the person's over the machine's; `edel::shortcuts::resolve`
    /// lays them over the defaults (M5.13a).
    pub shortcuts: Written,
    /// `region.keyboard` (M5.21), as `edel::keyboard` writes it: absent
    /// means xkb's default, the US layout.
    pub keyboard: Option<String>,
    /// `region.repeat_delay` (M8.64), in milliseconds; absent is
    /// `edel::keyboard::REPEAT_DELAY_MS`.
    pub repeat_delay: Option<u32>,
    /// `region.repeat_rate` (M8.64), repeats a second; absent is
    /// `edel::keyboard::REPEAT_RATE`, and 0 stops repeating.
    pub repeat_rate: Option<u32>,
    /// `region.num_lock` (M8.64); absent is on, except on a laptop's own
    /// screen (`keyboard::num_lock_default`).
    pub num_lock: Option<bool>,
    /// `region.input_method` (M6.8): `fcitx5` starts it with the session;
    /// absent or `none` runs none (`session.rs`).
    pub input_method: Option<String>,
    /// `sound.low_latency` (M7.6b), the person's over the machine's with
    /// their profiles (`edel::settings::low_latency`): the low-latency
    /// PipeWire file is linked in while it is true (`session.rs`).
    pub low_latency: bool,
    /// `power.game_mode` (M7.7): when game mode is on by itself; absent
    /// means while plugged in.
    pub game_mode: When,
    /// `layout.tiling_style` as the files and the preset give it (M5.16a,
    /// M5.18b): the person's over the machine's, else the preset's, else
    /// stack. Resolved by [`Settings::from_files`].
    pub tiling_style: Style,
    /// `workspaces.count` (M5.2i): absent means the preset's count.
    pub workspace_count: Option<usize>,
    /// `workspaces.dynamic` (M5.2i): absent means off.
    pub dynamic_workspaces: bool,
    /// `workspaces.per_screen` (M5.2k): absent means off, every
    /// screen switching together.
    pub workspaces_per_screen: bool,
    /// `workspaces.names` (M5.2i), the first workspace's first; an
    /// empty text is no name.
    pub workspace_names: Vec<String>,
    /// `workspaces.wallpapers` (M5.12b5), the first workspace's first, each
    /// as `appearance.wallpaper` takes it and `""` for Appearance's; the
    /// person's list replaces the machine's whole. Empty is Appearance's
    /// for every workspace.
    pub workspace_wallpapers: Vec<String>,
    /// `workspaces.apps` (M5.2l): each app id and the workspace it
    /// opens on, from 0, in the file's order; absent opens every app on
    /// the workspace in use.
    pub app_workspaces: Vec<(String, usize)>,
    /// `workspaces.overview_strip` (M5.2j-b), as the file writes it; see
    /// [`Settings::overview_strip`] for what applies.
    pub overview_strip: Option<String>,
    /// `appearance.wallpaper` (M5.10c4b): what lies behind the windows, as
    /// `edel::wallpapers` reads it.
    pub wallpaper: Option<String>,
    /// `appearance.wallpaper_dark` (M5.10c4d): what lies behind the windows
    /// in dark mode, when it differs; `edel::wallpapers::value_for` picks.
    pub wallpaper_dark: Option<String>,
    /// `appearance.accent` (M5.12b1), the person's over the machine's; the
    /// tokens follow it, read by `edel::tokens::on_this_machine`.
    pub accent: Option<String>,
    /// `appearance.colours` (M5.12b1), the person's over the machine's name
    /// by name; the tokens follow it, read by `edel::tokens::on_this_machine`.
    pub colours: Option<edel::settings::Colours>,
    /// The shape keys (M5.12b2a, `appearance.gaps`, `border_width` and the
    /// rest), the person's over the machine's, read by the tokens too;
    /// the desktop follows them live (M5.12b2b).
    pub shape: edel::tokens::Shape,
    /// The text keys (M5.12b5, `appearance.font`, `monospace_font` and
    /// `text_size`), the person's over the machine's; the tokens follow them
    /// too, and the title bars' font is loaded again when they change.
    pub text: edel::tokens::Text,
    /// `appearance.cursor_size` (M5.12b5 part A), logical pixels; absent is
    /// the release's 24. The pointer follows it live.
    pub cursor_size: Option<u32>,
    /// `appearance.cursor_theme` (M5.12b5 part A), the person's over the
    /// machine's; absent is the release's `default`.
    pub cursor_theme: Option<String>,
    /// `appearance.icon_theme` (M8.21 part g), the person's over the
    /// machine's, as the file writes it; `edel::settings::icon_theme_or_default`
    /// says which theme applies (the release's `Edel` when absent).
    pub icon_theme: Option<String>,
    /// The icon scale (M5.12b5 part A); the tokens read it, and shell-ui
    /// follows a change itself (M6.17).
    pub icons: edel::tokens::IconSize,
    /// `appearance.contrast` (M6.9): high contrast on, the person's over the
    /// machine's. The tokens read it too, so a change reads them again.
    pub contrast: bool,
}

/// Whether `value` is in the key table's range for `key` (M5.12b5 part A); a
/// value outside it is read as absent.
fn in_range(key: &str, value: u32) -> bool {
    edel::settings::whole_range(key)
        .is_some_and(|(least, most)| (least..=most).contains(&i64::from(value)))
}

/// Whether `speed` is in the key table's range for `appearance.animation_speed`
/// (M5.12b4); a value outside it is read as absent.
fn speed_in_range(speed: u32) -> bool {
    edel::settings::whole_range(edel::settings::ANIMATION_SPEED)
        .is_some_and(|(least, most)| (least..=most).contains(&i64::from(speed)))
}

/// One screen's keys; each absent one means the screen decides.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OutputSettings {
    /// Else [`crate::layout::auto_scale`].
    pub scale: Option<f64>,
    /// Its top left in the layout, logical; else to the right of the
    /// screens before it.
    pub position: Option<(i32, i32)>,
    /// `WIDTHxHEIGHT` or `WIDTHxHEIGHT@HZ`; else its preferred mode.
    pub mode: Option<String>,
    /// Off leaves the screen dark; absent or on uses it.
    pub enabled: Option<bool>,
    /// How far it is turned, 0, 90, 180 or 270 degrees (M9.8); else 0.
    pub rotation: Option<u32>,
    /// Its top left when a given set of screens is connected (M8.57c),
    /// by `edel::settings::display_set`'s name; over `position`.
    pub places: BTreeMap<String, (i32, i32)>,
}

impl OutputSettings {
    /// Its top left among the connected screens named `set`.
    pub fn place_in(&self, set: &str) -> Option<(i32, i32)> {
        self.places.get(set).copied().or(self.position)
    }
}

impl Settings {
    /// A screen's keys (M8.57c): those of `[displays.KEY]`, the name its
    /// EDID gives it, over those of its connector's name, so a file written
    /// before monitors had names, or on a machine whose screen has no EDID,
    /// still applies.
    /// Key by key, as `edel::settings::display_for`.
    pub fn output(&self, key: Option<&str>, connector: &str) -> Option<OutputSettings> {
        let named = key.and_then(|k| self.outputs.get(k));
        let port = self.outputs.get(connector);
        let (top, under) = match (named, port) {
            (None, None) => return None,
            (Some(one), None) | (None, Some(one)) => return Some(one.clone()),
            (Some(top), Some(under)) => (top, under),
        };
        let mut places = under.places.clone();
        places.extend(top.places.clone());
        Some(OutputSettings {
            scale: top.scale.or(under.scale),
            position: top.position.or(under.position),
            mode: top.mode.clone().or_else(|| under.mode.clone()),
            enabled: top.enabled.or(under.enabled),
            rotation: top.rotation.or(under.rotation),
            places,
        })
    }
}

impl Settings {
    /// The machine's file, then the person's over it.
    pub fn from_files(machine: Option<&SettingsFile>, person: Option<&SettingsFile>) -> Settings {
        // The title bars' buttons, one rule for the compositor and shell-ui's
        // apps (M6.16): the files' values over the preset's.
        let buttons = presets::buttons_applying(machine, person);
        // The two files as the desktop applies them, laid into one (ADR-010):
        // each key below is read once from it, the person's value over the
        // machine's, with the preset and theme in use applied.
        let layers = settings::Layers::of(machine, person);
        let file = layers.merged();
        let mut settings = Settings {
            low_latency: edel::settings::low_latency(None, Some(file)),
            shape: edel::tokens::Shape::between(None, Some(file)),
            text: edel::tokens::Text::between(None, Some(file)),
            icons: edel::tokens::IconSize::between(None, Some(file)),
            contrast: edel::tokens::high_contrast_between(None, Some(file)),
            window_buttons: buttons.side,
            buttons: Shown {
                close: buttons.close,
                minimize: buttons.minimize,
                maximize: buttons.maximize,
            },
            tiling: file.layout.tiling,
            preset: file.layout.preset.clone(),
            panels: file.panels.list.clone(),
            ..Settings::default()
        };
        // A value a filter refuses is read as absent, the release's or the
        // preset's (planned change a): a refused value of the person's no
        // longer lets the machine's valid one through.
        let title_bars = file.layout.title_bars.as_deref().and_then(TitleBars::parse);
        let tiling_style = file.layout.tiling_style.as_deref().and_then(Style::parse);
        let scheme_mode = file
            .appearance
            .mode
            .clone()
            .filter(|mode| Scheme::parse(mode).is_some());
        settings.workspace_count = file
            .workspaces
            .count
            .and_then(|count| usize::try_from(count).ok());
        settings.dynamic_workspaces = file.workspaces.dynamic.unwrap_or(false);
        settings.workspaces_per_screen = file.workspaces.per_screen.unwrap_or(false);
        settings.workspace_names = file.workspaces.names.clone().unwrap_or_default();
        settings.workspace_wallpapers = file.workspaces.wallpapers.clone().unwrap_or_default();
        settings.overview_strip = file.workspaces.overview_strip.clone();
        // The person's table replaces the machine's whole (merged); a number
        // out of range is left out.
        if let Some(apps) = &file.workspaces.apps {
            settings.app_workspaces = apps
                .iter()
                .filter(|(_, n)| (1..=edel::presets::MOST_WORKSPACES as i64).contains(n))
                .filter_map(|(app, n)| Some((app.clone(), usize::try_from(n - 1).ok()?)))
                .collect();
        }
        settings.motion = file
            .appearance
            .animations
            .as_deref()
            .and_then(Motion::parse)
            .unwrap_or_default();
        settings.cursor_size = file
            .appearance
            .cursor_size
            .filter(|s| in_range(edel::settings::CURSOR_SIZE, *s));
        settings.cursor_theme = file
            .appearance
            .cursor_theme
            .as_deref()
            .filter(|t| !t.is_empty() && !t.contains('/'))
            .map(str::to_string);
        settings.icon_theme.clone_from(&file.appearance.icon_theme);
        settings.animation_speed = file
            .appearance
            .animation_speed
            .filter(|s| speed_in_range(*s));
        settings.animation_curve = file
            .appearance
            .animation_curve
            .as_deref()
            .and_then(Curve::parse)
            .unwrap_or_default();
        settings.wallpaper.clone_from(&file.appearance.wallpaper);
        settings
            .wallpaper_dark
            .clone_from(&file.appearance.wallpaper_dark);
        settings.accent.clone_from(&file.appearance.accent);
        settings.colours.clone_from(&file.appearance.colours);
        settings.shortcuts.clone_from(&file.shortcuts);
        settings.default_apps = edel::settings::default_app_roles(&file.default_apps)
            .into_iter()
            .map(|(role, id)| (role.to_string(), id.to_string()))
            .collect();
        settings.startup = file.startup.apps.clone().unwrap_or_default();
        settings.keyboard.clone_from(&file.region.keyboard);
        settings.repeat_delay = file.region.repeat_delay;
        settings.repeat_rate = file.region.repeat_rate;
        settings.num_lock = file.region.num_lock;
        if let Some(when) = &file.power.game_mode {
            settings.game_mode = When::parse(Some(when));
        }
        settings.input_method.clone_from(&file.region.input_method);
        for (name, output) in &file.displays {
            let into = settings.outputs.entry(name.clone()).or_default();
            if let Some(scale) = output.scale.filter(|s| s.is_finite() && *s > 0.0) {
                into.scale = Some(scale);
            }
            if let Some([x, y]) = output.position {
                if let (Ok(x), Ok(y)) = (i32::try_from(x), i32::try_from(y)) {
                    into.position = Some((x, y));
                }
            }
            if let Some(mode) = output.mode() {
                into.mode = Some(mode);
            }
            if output.enabled.is_some() {
                into.enabled = output.enabled;
            }
            if let Some(degrees) = output.rotation {
                into.rotation = Some(degrees);
            }
            for (set, [x, y]) in &output.places {
                if let (Ok(x), Ok(y)) = (i32::try_from(*x), i32::try_from(*y)) {
                    into.places.insert(set.clone(), (x, y));
                }
            }
        }
        // Light or dark, by the one rule every part follows (M7.14).
        let coordinates = edel::sun::place_coordinates(file.location.place.as_deref());
        (settings.color_scheme, settings.next_scheme) =
            edel::sun::scheme_for(scheme_mode.as_deref(), coordinates, edel::sun::now());
        // One rule for both: the files, then the preset the files name, then
        // the release (M5.18b).
        let preset = presets::named(settings.preset.as_deref()).0;
        settings.title_bars = title_bars.or(preset.windows.title_bars).unwrap_or_default();
        settings.tiling_style = tiling_style
            .or_else(|| {
                preset
                    .windows
                    .tiling_style
                    .as_deref()
                    .and_then(Style::parse)
            })
            .unwrap_or_default();
        settings
    }

    /// The policy workspaces start in, or switch to when `layout.tiling`
    /// or the preset changes: `layout.tiling` if set, else the preset's.
    pub fn policy(&self) -> &'static str {
        match self.tiling {
            Some(true) => "tiling",
            Some(false) => "floating",
            None => presets::named(self.preset.as_deref())
                .0
                .windows
                .policy
                .name(),
        }
    }

    /// The side of the title bars their buttons sit on (M5.4b): the files'
    /// `layout.window_buttons`, else the preset's, resolved by `from_files`.
    pub fn button_side(&self) -> Side {
        self.window_buttons
    }

    /// The commands the session starts (M5.7b): the preset's
    /// `[session] start`, else the release's list.
    pub fn session_start(&self) -> Vec<String> {
        presets::named(self.preset.as_deref()).0.session.start
    }

    /// How many workspaces there are (M5.2a): `workspaces.count` if set,
    /// else the preset's count. Dynamic workspaces ignore it (M5.2i).
    pub fn workspaces(&self) -> usize {
        self.workspace_count
            .unwrap_or_else(|| presets::named(self.preset.as_deref()).0.workspaces.count)
    }

    /// Whether empty workspaces come and go as the windows do (M5.2i).
    pub fn dynamic(&self) -> bool {
        self.dynamic_workspaces
    }

    /// Whether each screen shows its own workspace (M5.2k), so Super+N
    /// switches only the screen the pointer is on.
    pub fn per_screen(&self) -> bool {
        self.workspaces_per_screen
    }

    /// The workspaces' names, the first workspace's first (M5.2i).
    pub fn names(&self) -> &[String] {
        &self.workspace_names
    }

    /// The side the overview's strip of workspaces lies on
    /// (`workspaces.overview_strip`, M5.2j-b): `left`, `right`, `top` or
    /// `bottom`, else [`edel::settings::OVERVIEW_STRIP_DEFAULT`] when the
    /// file says none of them.
    pub fn overview_strip(&self) -> &str {
        let allowed = edel::settings::choices(edel::settings::OVERVIEW_STRIP);
        self.overview_strip
            .as_deref()
            .and_then(|side| allowed.iter().copied().find(|a| *a == side))
            .unwrap_or(edel::settings::OVERVIEW_STRIP_DEFAULT)
    }

    /// The workspace, from 0, that `app_id`'s windows open on
    /// (`workspaces.apps`, M5.2l); `None` when the app has none.
    pub fn app_workspace(&self, app_id: &str) -> Option<usize> {
        self.app_workspaces
            .iter()
            .find(|(id, _)| id == app_id)
            .map(|(_, workspace)| *workspace)
    }

    /// Whether a dock hides while a window covers it (M5.4f): from
    /// `panels.list` if set, else the preset's panels.
    pub fn dock_hides(&self) -> bool {
        match &self.panels {
            Some(panels) => presets::dock_hides(panels),
            None => presets::dock_hides(&presets::named(self.preset.as_deref()).0.panels),
        }
    }

    /// Whether windows under `policy` get the compositor's title bars
    /// (M5.18b): always, in both policies; floating only, in floating
    /// alone; never, in neither. This is the one place that decides it:
    /// a window's frame and its border's top follow it, and a window that
    /// asks for our decorations gets none without it.
    pub fn bars_in(&self, policy: &str) -> bool {
        match self.title_bars {
            TitleBars::Always => true,
            TitleBars::FloatingOnly => policy == "floating",
            TitleBars::Never => false,
        }
    }
}

/// The person's settings file, by its name or a former one.
pub fn person_file() -> Option<std::path::PathBuf> {
    edel::places::person_settings().map(|p| edel::places::found(&p))
}

/// The machine's settings file, by its name or a former one.
pub fn machine_file() -> std::path::PathBuf {
    edel::places::found(&edel::places::machine_settings())
}

/// Reads one file the way an unattended reader must: missing is nothing,
/// what cannot be used is left out and noted, a file it cannot read at all
/// is noted and read as missing.
pub fn read(path: &Path, notes: &mut Vec<String>) -> Option<SettingsFile> {
    if !path.exists() {
        return None;
    }
    match settings::read_on_machine(path) {
        Ok(read) => {
            notes.extend(
                read.problems
                    .iter()
                    .map(|p| format!("{}: {p}", path.display())),
            );
            Some(read.file)
        }
        Err(e) => {
            // The message says what the release's settings do in its place.
            notes.push(format!("{e:#}"));
            None
        }
    }
}

/// Both files, read now; the notes say what was left out.
pub fn load(machine: &Path, person: Option<&Path>) -> (Settings, Vec<String>) {
    let mut notes = Vec::new();
    let machine = read(machine, &mut notes);
    let person = person.and_then(|p| read(p, &mut notes));
    let settings = Settings::from_files(machine.as_ref(), person.as_ref());
    notes.extend(presets::named(settings.preset.as_deref()).1);
    (settings, notes)
}

impl Settings {
    /// Whether the tokens the desktop draws with may change from `old` to
    /// `self` (M5.12b1, M6.9): the accent, colours, wallpapers' accent, shape,
    /// text, icons and contrast. The compositor reads the tokens again when
    /// this says so; a change that leaves them as they were does nothing.
    pub fn colours_changed(&self, old: &Settings) -> bool {
        self.accent != old.accent
            || self.colours != old.colours
            || self.wallpaper != old.wallpaper
            || self.wallpaper_dark != old.wallpaper_dark
            || self.shape != old.shape
            || self.text != old.text
            || self.icons != old.icons
            || self.contrast != old.contrast
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(text: &str) -> SettingsFile {
        settings::read(text).unwrap().file
    }

    #[test]
    fn the_defaults_are_floating_with_title_bars_always() {
        let settings = Settings::from_files(None, None);
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.policy(), "floating");
        assert!(settings.bars_in("tiling"));
        let empty = file("format = 1\n");
        assert_eq!(
            Settings::from_files(Some(&empty), Some(&empty)),
            Settings::default()
        );
    }

    #[test]
    fn the_persons_file_wins_key_by_key() {
        let machine = file("format = 1\n[layout]\ntiling = true\ntitle_bars = \"floating-only\"\n");
        let person = file("format = 1\n[layout]\ntiling = false\n");
        let settings = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(settings.tiling, Some(false), "the person's tiling wins");
        assert_eq!(
            settings.title_bars,
            TitleBars::FloatingOnly,
            "the machine's stays"
        );
        assert!(!settings.bars_in("tiling"));
        assert!(settings.bars_in("floating"));
        let only_machine = Settings::from_files(Some(&machine), None);
        assert_eq!(only_machine.policy(), "tiling");
    }

    #[test]
    fn without_shell_tiling_the_presets_policy_holds() {
        // Classic floats, named or not; a preset this release lacks is
        // Classic too.
        for text in [
            "format = 1\n",
            "format = 1\n[layout]\npreset = \"classic\"\n",
            "format = 1\n[layout]\npreset = \"mac-like\"\n",
        ] {
            let settings = Settings::from_files(Some(&file(text)), None);
            assert_eq!(settings.tiling, None);
            assert_eq!(settings.policy(), "floating", "{text}");
        }
        let preset = file("format = 1\n[layout]\npreset = \"classic\"\n");
        let person = file("format = 1\n[layout]\ntiling = true\n");
        let settings = Settings::from_files(Some(&preset), Some(&person));
        assert_eq!(settings.preset.as_deref(), Some("classic"));
        assert_eq!(
            settings.policy(),
            "tiling",
            "layout.tiling wins over the preset"
        );
    }

    #[test]
    fn the_session_starts_the_sound_system_whatever_the_preset() {
        // M5.7b: no preset names its own list, so every preset, and a name
        // this release lacks, starts the release's.
        for name in [None, Some("classic"), Some("hive"), Some("cinnamon")] {
            let settings = Settings {
                preset: name.map(str::to_string),
                ..Settings::default()
            };
            assert_eq!(
                settings.session_start(),
                edel::presets::SESSION_START,
                "{name:?}"
            );
        }
    }

    #[test]
    fn the_buttons_side_is_the_files_else_the_presets() {
        assert_eq!(Settings::default().button_side(), Side::Right);
        let left = file("format = 1\n[layout]\nwindow_buttons = \"left\"\n");
        let settings = Settings::from_files(None, Some(&left));
        assert_eq!(settings.button_side(), Side::Left);
        let odd = file("format = 1\n[layout]\nwindow_buttons = \"top\"\n");
        assert_eq!(
            Settings::from_files(Some(&left), Some(&odd)).button_side(),
            Side::Left
        );
    }

    #[test]
    fn each_button_shows_unless_a_file_hides_it() {
        assert_eq!(Settings::default().buttons, Shown::default());
        let machine = file("format = 1\n[layout]\nminimize_button = false\nclose_button = false\n");
        let person = file("format = 1\n[layout]\nclose_button = true\n");
        let settings = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(
            settings.buttons,
            Shown {
                close: true,
                minimize: false,
                maximize: true,
            }
        );
    }

    #[test]
    fn the_persons_panels_win() {
        let machine =
            file("format = 1\n[panels]\nlist = [{ edge = \"top\", end = [\"clock\"] }]\n");
        let person = file("format = 1\n[[panels.list]]\nedge = \"bottom\"\nstart = [\"menu\"]\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        let panels = both.panels.clone().unwrap();
        assert_eq!(panels[0].edge, edel::presets::Edge::Bottom);
    }

    #[test]
    fn the_animation_speed_and_curve_fall_back_on_bad_values() {
        let plain = Settings::from_files(None, None);
        assert_eq!(
            (plain.animation_speed, plain.animation_curve),
            (None, Curve::Smooth)
        );
        let machine = file(
            "format = 1\n[appearance]\nanimation_speed = 200\nanimation_curve = \"springy\"\n",
        );
        let person =
            file("format = 1\n[appearance]\nanimation_speed = 500\nanimation_curve = \"bouncy\"\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(both.animation_speed, Some(200), "500 is out of range");
        assert_eq!(both.animation_curve, Curve::Springy, "bouncy is unknown");
        let person = file("format = 1\n[appearance]\nanimation_speed = 50\n");
        let fast = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(fast.animation_speed, Some(50), "the person's wins");
    }

    #[test]
    fn motion_is_full_unless_a_file_says_otherwise() {
        assert_eq!(Settings::from_files(None, None).motion, Motion::Full);
        let machine = file("format = 1\n[appearance]\nanimations = \"off\"\n");
        let person = file("format = 1\n[appearance]\nanimations = \"reduced\"\n");
        assert_eq!(
            Settings::from_files(Some(&machine), None).motion,
            Motion::Off
        );
        assert_eq!(
            Settings::from_files(Some(&machine), Some(&person)).motion,
            Motion::Reduced,
            "the person's wins"
        );
    }

    #[test]
    fn a_dark_wallpaper_is_the_persons_over_the_machines() {
        assert_eq!(Settings::from_files(None, None).wallpaper_dark, None);
        let machine = file("format = 1\n[appearance]\nwallpaper_dark = \"/m/dark.jpg\"\n");
        let person = file("format = 1\n[appearance]\nwallpaper_dark = \"/p/dark.jpg\"\n");
        assert_eq!(
            Settings::from_files(Some(&machine), None).wallpaper_dark,
            Some("/m/dark.jpg".to_string())
        );
        assert_eq!(
            Settings::from_files(Some(&machine), Some(&person)).wallpaper_dark,
            Some("/p/dark.jpg".to_string())
        );
    }

    #[test]
    fn the_colour_scheme_is_light_unless_a_file_says_dark() {
        assert_eq!(Settings::from_files(None, None).color_scheme, Scheme::Light);
        let machine = file("format = 1\n[appearance]\nmode = \"dark\"\n");
        let person = file("format = 1\n[appearance]\nmode = \"auto\"\n");
        assert_eq!(
            Settings::from_files(Some(&machine), None).color_scheme,
            Scheme::Dark
        );
        assert_eq!(
            Settings::from_files(Some(&machine), Some(&person)).color_scheme,
            Scheme::Light,
            "the person's wins, and auto is light in this release"
        );
    }

    #[test]
    fn the_default_apps_are_the_persons_over_the_machines() {
        let machine = file(
            "format = 1\n[default_apps]\nbrowser = \"org.mozilla.firefox\"\nfiles = \"org.gnome.Nautilus\"\n",
        );
        let person = file("format = 1\n[default_apps]\nbrowser = \"org.gnome.Epiphany\"\n");
        let apps = Settings::from_files(Some(&machine), Some(&person)).default_apps;
        assert_eq!(apps["browser"], "org.gnome.Epiphany", "the person's wins");
        assert_eq!(apps["files"], "org.gnome.Nautilus", "the machine's stays");
        assert!(!apps.contains_key("mail"), "an unset role stays unset");
    }

    #[test]
    fn the_startup_apps_are_the_persons_list_over_the_machines() {
        let machine = file("format = 1\n[startup]\napps = [\"org.mozilla.firefox\", \"foot\"]\n");
        let person = file("format = 1\n[startup]\napps = [\"org.gnome.Epiphany\"]\n");
        let apps = Settings::from_files(Some(&machine), Some(&person)).startup;
        assert_eq!(
            apps,
            ["org.gnome.Epiphany"],
            "the person's list replaces the machine's whole"
        );
        let apps = Settings::from_files(Some(&machine), None).startup;
        assert_eq!(
            apps,
            ["org.mozilla.firefox", "foot"],
            "the machine's list stands alone"
        );
        assert!(Settings::from_files(None, None).startup.is_empty());
    }

    #[test]
    fn shortcuts_merge_action_by_action() {
        let machine =
            file("format = 1\n[shortcuts]\nclose = \"Super+X\"\nterminal = \"Super+Return\"\n");
        let person = file("format = 1\n[shortcuts]\nclose = \"Super+X\"\n");
        let shortcuts = Settings::from_files(Some(&machine), Some(&person)).shortcuts;
        assert_eq!(shortcuts.actions["close"], "Super+X", "the person's wins");
        assert_eq!(
            shortcuts.actions["terminal"], "Super+Return",
            "the machine's stays"
        );
    }

    #[test]
    fn output_scales_come_by_name_and_the_persons_win() {
        let machine =
            file("format = 1\n[displays.eDP-1]\nscale = 1.5\n[displays.HDMI-A-1]\nscale = 1\n");
        let person = file("format = 1\n[displays.eDP-1]\nscale = 2\n[displays.DP-1]\nscale = -1\n");
        let outputs = Settings::from_files(Some(&machine), Some(&person)).outputs;
        assert_eq!(outputs["eDP-1"].scale, Some(2.0));
        assert_eq!(outputs["HDMI-A-1"].scale, Some(1.0));
        assert_eq!(outputs["DP-1"].scale, None, "a scale below 0 is left out");
    }

    #[test]
    fn a_screens_keys_merge_one_by_one() {
        let machine = file(
            "format = 1\n[displays.HDMI-A-1]\nposition = [1920, 0]\nresolution = \"2560x1440\"\nrefresh_rate = 60\n",
        );
        let person = file("format = 1\n[displays.HDMI-A-1]\nenabled = false\nrotation = 90\n");
        let hdmi = &Settings::from_files(Some(&machine), Some(&person)).outputs["HDMI-A-1"];
        assert_eq!(hdmi.position, Some((1920, 0)));
        assert_eq!(hdmi.mode.as_deref(), Some("2560x1440@60"));
        assert_eq!(
            hdmi.enabled,
            Some(false),
            "the person's key added to the machine's"
        );
        assert_eq!(hdmi.scale, None);
        assert_eq!(hdmi.rotation, Some(90));
    }

    #[test]
    fn the_tiling_style_is_the_persons_over_the_machines_and_scroll_waits() {
        let machine = file("format = 1\n[layout]\ntiling_style = \"split\"\n");
        assert_eq!(
            Settings::from_files(Some(&machine), None).tiling_style,
            Style::Split
        );
        let person = file("format = 1\n[layout]\ntiling_style = \"stack\"\n");
        let settings = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(settings.tiling_style, Style::Stack);
        assert_eq!(Settings::default().tiling_style, Style::Stack);
        // The styles the compositor knows are the key's values, its owner.
        let key = edel::settings::KEYS
            .iter()
            .find(|k| k.path == "layout.tiling_style")
            .unwrap();
        let edel::settings::Kind::OneOf(values) = key.kind else {
            panic!("layout.tiling_style is not a choice");
        };
        let names: Vec<&str> = Style::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names, values);
    }

    #[test]
    fn the_workspace_keys_are_the_persons_over_the_machines_and_the_preset_counts() {
        assert_eq!(Settings::default().workspaces(), 4, "Classic has four");
        assert!(!Settings::default().dynamic());
        let machine = file(
            "format = 1\n[workspaces]\ncount = 2\ndynamic = true\nper_screen = true\nnames = [\"Mail\"]\n",
        );
        let person = file("format = 1\n[workspaces]\ncount = 6\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(both.workspaces(), 6, "the person's count wins");
        assert!(both.dynamic());
        assert!(
            both.per_screen(),
            "the machine's key stays when the person's file is silent"
        );
        assert!(
            !Settings::default().per_screen(),
            "absent is every screen together"
        );
        assert_eq!(both.names(), ["Mail"]);
        // The overview's strip lies on the left until a file says otherwise,
        // the person's side wins over the machine's, and a side the key
        // table lacks is the default.
        assert_eq!(Settings::default().overview_strip(), "left");
        let strip_machine = file("format = 1\n[workspaces]\noverview_strip = \"right\"\n");
        let strip_person = file("format = 1\n[workspaces]\noverview_strip = \"top\"\n");
        assert_eq!(
            Settings::from_files(Some(&strip_machine), Some(&strip_person)).overview_strip(),
            "top"
        );
        assert_eq!(
            Settings::from_files(Some(&strip_machine), None).overview_strip(),
            "right"
        );
        let strip_other = file("format = 1\n[workspaces]\noverview_strip = \"diagonal\"\n");
        assert_eq!(
            Settings::from_files(None, Some(&strip_other)).overview_strip(),
            "left"
        );
        assert_eq!(Settings::from_files(Some(&machine), None).workspaces(), 2);
        // Apps with a workspace of their own (M5.2l).
        let machine = file(
            "format = 1\n[workspaces]\napps = { \"org.mozilla.firefox\" = 2, \"org.gnome.Nautilus\" = 4 }\n",
        );
        let settings = Settings::from_files(Some(&machine), None);
        assert_eq!(settings.app_workspace("org.mozilla.firefox"), Some(1));
        assert_eq!(settings.app_workspace("org.gnome.Nautilus"), Some(3));
        assert_eq!(settings.app_workspace("foot"), None);
        assert_eq!(
            Settings::default().app_workspace("org.mozilla.firefox"),
            None
        );
        // The person's table replaces the machine's whole, so Nautilus
        // no longer has a rule.
        let person = file("format = 1\n[workspaces]\napps = { \"foot\" = 9 }\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(both.app_workspace("org.gnome.Nautilus"), None);
        assert_eq!(both.app_workspace("foot"), Some(8));
        assert_eq!(both.app_workspaces, [("foot".to_string(), 8)]);
    }

    #[test]
    fn the_title_bars_are_the_persons_then_the_machines_then_the_presets_then_always() {
        // M5.18b: one rule, set in from_files. A key a file sets wins, the
        // preset the files name comes next, and always is the release's.
        let bars = |machine: Option<&str>, person: Option<&str>| {
            let machine = machine.map(file);
            let person = person.map(file);
            Settings::from_files(machine.as_ref(), person.as_ref()).title_bars
        };
        assert_eq!(bars(None, None), TitleBars::Always);
        assert_eq!(
            bars(Some("format = 1\n[layout]\npreset = \"zen\"\n"), None),
            TitleBars::Never,
            "Zen has none"
        );
        let zen = "format = 1\n[layout]\npreset = \"zen\"\n";
        let floating = "format = 1\n[layout]\ntitle_bars = \"floating-only\"\n";
        assert_eq!(
            bars(
                Some(&format!("{zen}title_bars = \"floating-only\"\n")),
                None
            ),
            TitleBars::FloatingOnly,
            "the file's key wins over Zen's"
        );
        assert_eq!(bars(Some(zen), Some(floating)), TitleBars::FloatingOnly);
        assert_eq!(
            bars(Some(floating), Some(zen)),
            TitleBars::FloatingOnly,
            "the machine's key is set, so the person's Zen does not take it"
        );
        assert_eq!(
            bars(
                Some(zen),
                Some("format = 1\n[layout]\npreset = \"classic\"\ntitle_bars = \"always\"\n")
            ),
            TitleBars::Always,
            "the person's always wins over the machine's Zen"
        );
        assert_eq!(
            bars(
                Some(zen),
                Some("format = 1\n[layout]\npreset = \"classic\"\n")
            ),
            TitleBars::Always,
            "the person's preset is Classic, which has bars"
        );
        // Which windows get bars, per value and per policy.
        for (value, floating_bars, tiling_bars) in [
            (TitleBars::Always, true, true),
            (TitleBars::FloatingOnly, true, false),
            (TitleBars::Never, false, false),
        ] {
            let settings = Settings {
                title_bars: value,
                ..Settings::default()
            };
            assert_eq!(settings.bars_in("floating"), floating_bars, "{value:?}");
            assert_eq!(settings.bars_in("tiling"), tiling_bars, "{value:?}");
        }
    }

    #[test]
    fn zen_tiles_in_the_split_style_unless_the_files_say_otherwise() {
        let zen = file("format = 1\n[layout]\npreset = \"zen\"\n");
        let settings = Settings::from_files(None, Some(&zen));
        assert_eq!(settings.policy(), "tiling");
        assert_eq!(settings.tiling_style, Style::Split);
        assert_eq!(settings.session_start(), edel::presets::SESSION_START);
        let stack = file("format = 1\n[layout]\npreset = \"zen\"\ntiling_style = \"stack\"\n");
        assert_eq!(
            Settings::from_files(None, Some(&stack)).tiling_style,
            Style::Stack,
            "the person's style wins over Zen's"
        );
        let hive = file("format = 1\n[layout]\npreset = \"hive\"\n");
        assert_eq!(
            Settings::from_files(None, Some(&hive)).tiling_style,
            Style::Stack,
            "Hive names no style"
        );
    }

    #[test]
    fn a_missing_or_broken_file_is_the_defaults_with_a_note() {
        let dir = std::env::temp_dir().join(format!("edel-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let broken = dir.join("broken.toml");
        std::fs::write(&broken, "format = 1\n[shell\n").unwrap();
        let odd = dir.join("odd.toml");
        std::fs::write(
            &odd,
            "format = 1\n[layout]\ntiling = \"yes\"\ntitle_bars = \"sometimes\"\n",
        )
        .unwrap();
        let (settings, notes) = load(&dir.join("missing.toml"), Some(&broken));
        assert_eq!(settings, Settings::default());
        assert_eq!(notes.len(), 1, "{notes:?}");
        let (settings, notes) = load(&odd, None);
        assert_eq!(settings, Settings::default());
        assert_eq!(notes.len(), 2, "{notes:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// High contrast is the person's over the machine's, and turning it on or
    /// off is a change of the tokens, while a change of the tiling is not
    /// (M6.9: the compositor reads the tokens again only for the first).
    #[test]
    fn high_contrast_is_the_persons_over_the_machines_and_changes_the_tokens() {
        let high = file("format = 1\n[appearance]\ncontrast = \"high\"\n");
        let normal = file("format = 1\n[appearance]\ncontrast = \"normal\"\n");
        let plain = Settings::from_files(None, None);
        let on = Settings::from_files(Some(&high), None);
        assert!(on.contrast);
        assert!(!Settings::from_files(Some(&high), Some(&normal)).contrast);
        assert!(Settings::from_files(Some(&normal), Some(&high)).contrast);
        assert!(on.colours_changed(&plain));
        assert!(plain.colours_changed(&on));
        assert!(!on.colours_changed(&on.clone()));
        let tiled = file("format = 1\n[layout]\ntiling = true\n");
        assert!(!Settings::from_files(Some(&tiled), None).colours_changed(&plain));
    }

    #[test]
    fn low_latency_is_the_persons_over_the_machines_and_its_profiles() {
        assert!(!Settings::from_files(None, None).low_latency);
        let creative = file("format = 1\n[system]\nprofiles = [\"creative\"]\n");
        assert!(Settings::from_files(Some(&creative), None).low_latency);
        let off = file("format = 1\n[sound]\nlow_latency = false\n");
        assert!(!Settings::from_files(Some(&creative), Some(&off)).low_latency);
        let on = file("format = 1\n[sound]\nlow_latency = true\n");
        assert!(Settings::from_files(None, Some(&on)).low_latency);
    }

    #[test]
    fn a_refused_persons_value_is_the_releases_not_the_machines() {
        // Planned change a: a value a compositor filter refuses is read as
        // absent, so the machine's valid value behind it does not show through.
        // The reader keeps a scale of 0 (a finite number) and the filter does
        // not, so this is the case where the change shows; a cursor theme with
        // a '/' the reader itself leaves out.
        let machine = file("format = 1\n[displays.eDP-1]\nscale = 1.5\nposition = [0, 0]\n");
        let person = file("format = 1\n[displays.eDP-1]\nscale = 0\nposition = [5000000000, 0]\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(both.outputs["eDP-1"].scale, None, "a scale of 0 is refused");
        assert_eq!(
            both.outputs["eDP-1"].position, None,
            "a position past the screens' range is refused"
        );
        // The machine's values stand where the person sets nothing.
        let alone = Settings::from_files(Some(&machine), None);
        assert_eq!(alone.outputs["eDP-1"].scale, Some(1.5));
        assert_eq!(alone.outputs["eDP-1"].position, Some((0, 0)));
    }

    #[test]
    fn the_persons_workspace_apps_replace_the_machines_whole() {
        let machine = file("format = 1\n[workspaces.apps]\n\"org.mozilla.firefox\" = 1\n");
        let person = file("format = 1\n[workspaces.apps]\n\"org.gimp.GIMP\" = 2\n");
        let both = Settings::from_files(Some(&machine), Some(&person));
        assert_eq!(both.app_workspaces, [("org.gimp.GIMP".to_string(), 1)]);
        assert_eq!(both.app_workspace("org.mozilla.firefox"), None);
    }
}

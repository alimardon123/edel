//! The library half of `edel`: the settings file parser, which the compositor,
//! shell-ui and Settings link so every part reads the settings file with the
//! same code (ADR-008), the feature file reader, which tells them what a
//! machine has, the install plan Settings' installer page shows, the
//! keyboard shortcuts every part agrees on (M5.13), the keyboard layouts
//! (M5.21), the design tokens the
//! compositor and shell-ui draw with (M5.1b) and the layout presets
//! (M5.1c), and the apps people have with their icons, which shell-ui
//! lists and the compositor shows in title bars (M5.4c, M5.6a), and the
//! session's log, which the compositor writes and `edel` reads (M5.28a). It needs no
//! network or signing; those sit behind the binary's `cli` feature.
//!
//! Two of its three parts, the settings format and the desktop's models,
//! are always built; the third, the system's own work (the install plan,
//! the feature file reader, the base's tools, firmware, what an image
//! keeps, scripts, services and speaker profiles), sits behind the `os` feature, which
//! the `edel` command and Settings take and the compositor and shell-ui
//! never do (M6.17, ADR-010; `ci/seams.sh` checks it).

// One write per line, so the session's processes never mix their lines
// in its log (session_log::write_line). Without the `os` feature no module
// writes a line.
#[allow(unused_macros)]
macro_rules! eprintln {
    ($($arg:tt)*) => {
        crate::session_log::write_line(format_args!($($arg)*))
    };
}

#[cfg(feature = "os")]
pub mod addon_state;
pub mod app_folders;
#[cfg(feature = "icons")]
pub mod app_icons;
pub mod app_permissions;
#[cfg(feature = "os")]
pub mod app_undo;
pub mod app_use;
pub mod apps;
pub mod apps_fetch;
pub mod backlight;
#[cfg(feature = "os")]
pub mod base;
pub mod battery_care;
pub mod bluetooth;
pub mod damaged;
pub mod desktop_settings;
#[cfg(feature = "pictures")]
pub mod draw;
pub mod exit;
pub mod features;
pub mod files;
#[cfg(feature = "os")]
pub mod firmware;
pub mod first_start;
#[cfg(feature = "os")]
pub mod fleet;
pub mod graphics;
pub mod hardware;
#[cfg(feature = "os")]
pub mod history;
pub mod i18n;
pub mod icon_theme;
#[cfg(feature = "icons")]
pub mod icons;
#[cfg(feature = "os")]
pub mod install;
#[cfg(feature = "os")]
pub mod keep;
pub mod key_help;
pub mod keyboard;
pub mod languages;
pub mod location;
pub mod lock_screen;
#[cfg(feature = "os")]
pub mod needed;
pub mod network;
pub mod new_apps;
pub mod nvidia;
pub mod panel_edit;
pub mod password;
pub mod person_files;
#[cfg(feature = "pictures")]
pub mod pictures;
pub mod places;
pub mod platform;
pub mod power;
pub mod presets;
pub mod profile;
pub mod profiles;
pub mod question;
pub mod saving;
#[cfg(feature = "os")]
pub mod scripts;
#[cfg(feature = "os")]
pub mod security;
#[cfg(feature = "os")]
pub mod services;
pub mod session_log;
pub mod settings;
pub mod settings_rows;
pub mod shortcuts;
pub mod skel;
pub mod slower;
pub mod smoothness;
pub mod sound;
#[cfg(feature = "os")]
pub mod speakers;
#[cfg(feature = "os")]
pub mod stick_rights;
pub mod sun;
#[cfg(feature = "text")]
pub mod text;
pub mod theme_file;
pub mod themes;
pub mod timezones;
pub mod tokens;
pub mod tool;
pub mod touch;
pub mod users;
pub mod version;
pub mod wallpapers;
pub mod web_apps;
pub mod widgets;

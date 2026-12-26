//! The rows of the Settings app, each with the key it shows and changes
//! (M5.6b), and the search through them and the pages. The Settings app
//! builds its pages from them, and the shell's search finds them
//! (M8.110b), so both name a setting the same way.

use crate::apps;
use crate::i18n::{n_, tr};
use crate::settings::{self, Page};

/// One row: the settings file key it shows and changes.
pub struct Row {
    pub key: &'static str,
    pub title: &'static str,
}

/// The rows of every page, page by page.
pub const ROWS: &[Row] = &[
    Row {
        key: "layout.preset",
        title: n_("Preset"),
    },
    Row {
        key: "layout.tiling",
        title: n_("Tile windows"),
    },
    Row {
        key: "layout.tiling_style",
        title: n_("Tiling style"),
    },
    // The app menu's shape (M8.110e).
    Row {
        key: "layout.app_menu",
        title: n_("App menu"),
    },
    // The files changed last, in that menu (M8.110d).
    Row {
        key: "layout.recent_files",
        title: n_("Recent files in the app menu"),
    },
    // The panels that apply, and the editor that changes them (M5.31d).
    Row {
        key: "panels.list",
        title: n_("Panels"),
    },
    // The apps the dock's apps widget pins, listed under Panels; the drag
    // on the panel changes them (M5.31d).
    Row {
        key: "panels.pinned",
        title: n_("Pinned apps"),
    },
    // The app menu's favourites, listed under Panels beside the pins; a
    // right click on an app in the menu changes them (M8.110).
    Row {
        key: "panels.favourites",
        title: n_("Favourites in the app menu"),
    },
    Row {
        key: "layout.title_bars",
        title: n_("Title bars"),
    },
    Row {
        key: "layout.window_buttons",
        title: n_("Window buttons"),
    },
    // The title bar's buttons (M5.18a).
    Row {
        key: "layout.minimize_button",
        title: n_("Minimize button"),
    },
    Row {
        key: "layout.maximize_button",
        title: n_("Maximize button"),
    },
    Row {
        key: "layout.close_button",
        title: n_("Close button"),
    },
    // The tray's apps in the panel (M5.9h): the card lists each app.
    Row {
        key: "panels.tray",
        title: n_("Tray"),
    },
    // The Workspaces page (M5.2n, its own page since M5.2q): the count,
    // dynamic and per-screen ones, the names and the apps that open on
    // their own workspace.
    Row {
        key: "workspaces.count",
        title: n_("Number of workspaces"),
    },
    Row {
        key: "workspaces.dynamic",
        title: n_("Dynamic workspaces"),
    },
    Row {
        key: "workspaces.per_screen",
        title: n_("Workspaces on each screen"),
    },
    Row {
        key: "workspaces.names",
        title: n_("Workspace names"),
    },
    // One wallpaper per workspace (M5.12b5): its group sits under the names.
    Row {
        key: "workspaces.wallpapers",
        title: n_("Wallpaper for each workspace"),
    },
    Row {
        key: "workspaces.apps",
        title: n_("Apps on their workspace"),
    },
    Row {
        key: "workspaces.overview_strip",
        title: n_("Side of the strip in the workspace overview"),
    },
    // The Appearance page (M5.2q): the wallpaper first (M5.10c4c), then
    // light or dark, then the workspace switcher's look, shown count and
    // ends.
    // The theme card (M5.12b6b): the theme in use, its pictures on top of
    // the theme's own, and a dark style's picture of a pair (M5.10c4d).
    Row {
        key: "appearance.theme",
        title: n_("Theme"),
    },
    Row {
        key: "appearance.pictures",
        title: n_("Pictures"),
    },
    Row {
        key: "appearance.wallpaper",
        title: n_("Wallpaper"),
    },
    Row {
        key: "appearance.wallpaper_dark",
        title: n_("Dark style wallpaper"),
    },
    Row {
        key: "appearance.mode",
        title: n_("Style"),
    },
    // The accent and the colours (M5.12b1c): the swatches, then each colour
    // a person sets; `*` is a colour token's name.
    Row {
        key: "appearance.accent",
        title: n_("Accent"),
    },
    Row {
        key: "appearance.colours.*",
        title: n_("Colours"),
    },
    // A colour for one style only, Light or Dark in the Add a colour row.
    Row {
        key: "appearance.colours.light.*",
        title: n_("Light style colours"),
    },
    Row {
        key: "appearance.colours.dark.*",
        title: n_("Dark style colours"),
    },
    // The high-contrast look (M6.9): a switch under the accent, for strong
    // edges and the plainest colours.
    Row {
        key: "appearance.contrast",
        title: n_("High contrast"),
    },
    // The Shape group (M5.12b2c): the corners, the gaps, the border, the
    // title bar's height and the panels' opacity, each a slider.
    Row {
        key: "appearance.radius",
        title: n_("Corners"),
    },
    Row {
        key: "appearance.gaps",
        title: n_("Gaps"),
    },
    Row {
        key: "appearance.gaps_outer",
        title: n_("Gaps at the edge"),
    },
    Row {
        key: "appearance.border_width",
        title: n_("Border"),
    },
    Row {
        key: "appearance.title_bar_height",
        title: n_("Title bar height"),
    },
    Row {
        key: "appearance.panel_opacity",
        title: n_("Panels' opacity"),
    },
    // The Depth group (M5.12b3): how see-through the windows are, the
    // shadow under them and the glass behind panels, shown after the shape.
    Row {
        key: "appearance.window_opacity",
        title: n_("Window opacity"),
    },
    Row {
        key: "appearance.window_opacity_unfocused",
        title: n_("Unfocused windows"),
    },
    Row {
        key: "appearance.shadow_size",
        title: n_("Shadow size"),
    },
    Row {
        key: "appearance.shadow_darkness",
        title: n_("Shadow darkness"),
    },
    Row {
        key: "appearance.blur",
        title: n_("Glass blur"),
    },
    // The glass (M8.21 part 21m): how the shell's surfaces are drawn, and
    // their colour.
    Row {
        key: "appearance.glass",
        title: n_("Glass"),
    },
    Row {
        key: "appearance.glass_colour",
        title: n_("Glass colour"),
    },
    // The text (M5.12b5): the fonts and the size, shown above the shape.
    Row {
        key: "appearance.font",
        title: n_("Interface font"),
    },
    Row {
        key: "appearance.monospace_font",
        title: n_("Monospace font"),
    },
    Row {
        key: "appearance.text_size",
        title: n_("Text size"),
    },
    // The pointer and the icons (M5.12b5 part A), after the text.
    Row {
        key: "appearance.cursor_size",
        title: n_("Cursor size"),
    },
    Row {
        key: "appearance.cursor_theme",
        title: n_("Cursor"),
    },
    Row {
        key: "appearance.icon_theme",
        title: n_("Icons"),
    },
    Row {
        key: "appearance.icon_size",
        title: n_("Icon size"),
    },
    // The Motion group (M5.12b4): how much things move, how fast, and the
    // feel, whose values (Springy and the rest) search finds too.
    Row {
        key: "appearance.animations",
        title: n_("Motion"),
    },
    Row {
        key: "appearance.animation_speed",
        title: n_("Animation speed"),
    },
    Row {
        key: "appearance.animation_curve",
        title: n_("Feel"),
    },
    Row {
        key: "appearance.switcher_look",
        title: n_("Switcher look"),
    },
    Row {
        key: "appearance.switcher_shown",
        title: n_("Numbers shown"),
    },
    Row {
        key: "appearance.switcher_ends",
        title: n_("Switcher ends"),
    },
    // The Desktop group (M8.21 part 21j1): the clock and the date over the
    // wallpaper, under the windows.
    Row {
        key: "appearance.widgets",
        title: n_("Desktop widgets"),
    },
    // The files on the desktop and their icons (M8.51), under the widgets.
    Row {
        key: settings::DESKTOP_FILES,
        title: n_("Show files on the desktop"),
    },
    Row {
        key: settings::DESKTOP_ICON_SIZE,
        title: n_("Desktop icon size"),
    },
    // The Lock screen page (M5.10c5c): the look, what lies behind it, the
    // clock and the date, and the count of unread notifications.
    Row {
        key: "lock_screen.look",
        title: n_("Look"),
    },
    Row {
        key: "lock_screen.wallpaper",
        title: n_("Wallpaper"),
    },
    Row {
        key: "lock_screen.widgets",
        title: n_("Clock and date"),
    },
    Row {
        key: "lock_screen.notifications",
        title: n_("Unread count"),
    },
    // The Users page (M5.8b): whether the person at the machine is an
    // administrator, shown, and changed by an administrator.
    Row {
        key: "users.*.admin",
        title: n_("Administrator"),
    },
    // The Displays page (M5.7a); the `*` is a screen's name.
    Row {
        key: "displays.*.resolution",
        title: n_("Resolution"),
    },
    Row {
        key: "displays.*.scale",
        title: n_("Scale"),
    },
    Row {
        key: "displays.*.rotation",
        title: n_("Rotation"),
    },
    Row {
        key: "displays.*.position",
        title: n_("Position"),
    },
    Row {
        key: "displays.*.enabled",
        title: n_("On"),
    },
    // The Sound page's one key (M7.6b); the volume and the devices are the
    // sound system's own state.
    Row {
        key: settings::LOW_LATENCY,
        title: n_("Low latency"),
    },
    // The Power page (M7.8): the lid, the power button, the screen lock and
    // the battery's profile, in the page's order.
    Row {
        key: settings::LID_CLOSE,
        title: n_("When the lid closes"),
    },
    Row {
        key: settings::POWER_BUTTON,
        title: n_("Power button"),
    },
    Row {
        key: settings::LOCK_AFTER_MINUTES,
        title: n_("Lock the screen after"),
    },
    Row {
        key: settings::SCREEN_OFF_MINUTES,
        title: n_("Screen off after"),
    },
    Row {
        key: settings::SLEEP_AFTER_MINUTES,
        title: n_("Sleep on battery after"),
    },
    Row {
        key: settings::ON_BATTERY,
        title: n_("On battery"),
    },
    Row {
        key: settings::SAVER,
        title: n_("Battery saver"),
    },
    Row {
        key: settings::GAME_MODE,
        title: n_("Game mode"),
    },
    // Battery care, its own group under the battery's card (M7.16e).
    Row {
        key: settings::BATTERY_CARE,
        title: n_("Battery care"),
    },
    // The Notifications page (M5.9b).
    Row {
        key: settings::DO_NOT_DISTURB,
        title: n_("Do not disturb"),
    },
    // Where banners appear (M5.9j).
    Row {
        key: settings::NOTIFICATION_POSITION,
        title: n_("Where notifications appear"),
    },
    // What the notifications button shows while some are unread (M5.9k).
    Row {
        key: settings::NOTIFICATION_BADGE,
        title: n_("Unread badge"),
    },
    // Where the notification list opens (M5.9l).
    Row {
        key: settings::NOTIFICATION_LIST,
        title: n_("Notification list"),
    },
    // The Region page (M6.11): the `[region]` keys, in the page's order.
    // The language, the layouts, the input method and the key repeat and
    // Num Lock (M8.64) are the person's; the time zone and the servers are
    // the machine's, set as root.
    Row {
        key: "region.language",
        title: n_("Language"),
    },
    Row {
        key: "region.keyboard",
        title: n_("Keyboard layouts"),
    },
    Row {
        key: "region.input_method",
        title: n_("Input method"),
    },
    Row {
        key: "region.timezone",
        title: n_("Time zone"),
    },
    Row {
        key: "region.time_servers",
        title: n_("Time servers"),
    },
    Row {
        key: "region.repeat_delay",
        title: n_("Key repeat delay"),
    },
    Row {
        key: "region.repeat_rate",
        title: n_("Key repeat rate"),
    },
    Row {
        key: "region.num_lock",
        title: n_("Num Lock at login"),
    },
    // The Location page (M6.14c): the person's switch, then the machine's
    // city and its online lookup.
    Row {
        key: "location.enabled",
        title: n_("Location"),
    },
    Row {
        key: "location.place",
        title: n_("Place"),
    },
    Row {
        key: "location.online",
        title: n_("Look online"),
    },
    // The System page's profile (M7.6), the machine's.
    Row {
        key: "system.profiles",
        title: n_("Profile"),
    },
    // The Default apps page (M6.10): the app each role opens, one row each,
    // in the order `edel::apps::DEFAULT_APP_KEYS` gives them.
    Row {
        key: "default_apps.browser",
        title: n_("Web browser"),
    },
    Row {
        key: "default_apps.files",
        title: n_("Files"),
    },
    Row {
        key: "default_apps.editor",
        title: n_("Text editor"),
    },
    Row {
        key: "default_apps.terminal",
        title: n_("Terminal"),
    },
    Row {
        key: "default_apps.mail",
        title: n_("Mail"),
    },
    // The Startup page (M6.10): the apps that start with the desktop.
    Row {
        key: "startup.apps",
        title: n_("Startup apps"),
    },
    // The Apps page (M6.14a): what each Flatpak app may use, one row for each
    // permission of `edel::app_permissions`.
    Row {
        key: "apps.camera",
        title: n_("Camera"),
    },
    Row {
        key: "apps.microphone",
        title: n_("Microphone"),
    },
    Row {
        key: "apps.location",
        title: n_("Location"),
    },
    Row {
        key: "apps.screenshots",
        title: n_("Screenshots"),
    },
    Row {
        key: "apps.notifications",
        title: n_("Notifications"),
    },
    Row {
        key: "apps.files",
        title: n_("Files"),
    },
    Row {
        key: "apps.keys",
        title: n_("SSH and GPG keys"),
    },
    Row {
        key: "apps.logins",
        title: n_("Saved logins"),
    },
    Row {
        key: "apps.folder",
        title: n_("Folder"),
    },
    // The Add-ons page (M7.2b): one switch for each add-on the image was
    // built with, under the add-on's own name.
    Row {
        key: "addons.installed",
        title: n_("Add-ons"),
    },
    // The Updates page (M5.8c).
    Row {
        key: "updates.channel",
        title: n_("Channel"),
    },
    // The one hold (M8.41), under Channel: a switch that sets the running
    // version, the machine's key, as root.
    Row {
        key: "updates.version",
        title: n_("Stay on this version"),
    },
    // Updates by themselves (M7.5b), the machine's keys, as root.
    Row {
        key: "updates.automatic",
        title: n_("Automatic updates"),
    },
    Row {
        key: "updates.restart_window",
        title: n_("Restart between"),
    },
    // The System page's developer mode (M7.1): a switch that changes the
    // machine's key as root, as the Region page's machine keys do.
    Row {
        key: "system.developer_mode",
        title: n_("Developer mode"),
    },
    // The apps their own shortcuts open (M8.115), so search finds them too.
    Row {
        key: "shortcuts.apps",
        title: n_("Shortcuts that open apps"),
    },
    // The Shortcuts page (M5.13b): one row per action of `edel::shortcuts`,
    // so search finds each by its name; the keys are the page's own.
    Row {
        key: "shortcuts.close_window",
        title: n_("Close window"),
    },
    Row {
        key: "shortcuts.minimize_window",
        title: n_("Minimize window"),
    },
    Row {
        key: "shortcuts.toggle_maximize",
        title: n_("Maximize window"),
    },
    Row {
        key: "shortcuts.toggle_fullscreen",
        title: n_("Fullscreen"),
    },
    Row {
        key: "shortcuts.switch_windows",
        title: n_("Switch windows"),
    },
    Row {
        key: "shortcuts.toggle_tiling",
        title: n_("Floating or tiling"),
    },
    Row {
        key: "shortcuts.choose_tiling_style",
        title: n_("Tiling styles menu"),
    },
    Row {
        key: "shortcuts.focus_window_left",
        title: n_("Focus window to the left"),
    },
    Row {
        key: "shortcuts.focus_window_right",
        title: n_("Focus window to the right"),
    },
    Row {
        key: "shortcuts.focus_window_up",
        title: n_("Focus window up"),
    },
    Row {
        key: "shortcuts.focus_window_down",
        title: n_("Focus window down"),
    },
    Row {
        key: "shortcuts.move_window_left",
        title: n_("Move window left"),
    },
    Row {
        key: "shortcuts.move_window_right",
        title: n_("Move window right"),
    },
    Row {
        key: "shortcuts.move_window_up",
        title: n_("Move window up"),
    },
    Row {
        key: "shortcuts.move_window_down",
        title: n_("Move window down"),
    },
    Row {
        key: "shortcuts.arrange_windows_left",
        title: n_("Arrange windows left"),
    },
    Row {
        key: "shortcuts.arrange_windows_right",
        title: n_("Arrange windows right"),
    },
    Row {
        key: "shortcuts.arrange_windows_up",
        title: n_("Arrange windows top"),
    },
    Row {
        key: "shortcuts.arrange_windows_down",
        title: n_("Arrange windows bottom"),
    },
    Row {
        key: "shortcuts.cycle_column_width",
        title: n_("Column width"),
    },
    Row {
        key: "shortcuts.open_launcher",
        title: n_("Open launcher"),
    },
    Row {
        key: "shortcuts.open_search",
        title: n_("Open search"),
    },
    Row {
        key: "shortcuts.open_terminal",
        title: n_("Open terminal"),
    },
    Row {
        key: "shortcuts.open_files",
        title: n_("Open files"),
    },
    Row {
        key: "shortcuts.open_browser",
        title: n_("Open browser"),
    },
    Row {
        key: "shortcuts.open_task_manager",
        title: n_("Open Task Manager"),
    },
    Row {
        key: "shortcuts.take_screenshot",
        title: n_("Take screenshot"),
    },
    Row {
        key: "shortcuts.show_workspaces",
        title: n_("Workspace overview"),
    },
    Row {
        key: "shortcuts.next_workspace",
        title: n_("Next workspace"),
    },
    Row {
        key: "shortcuts.previous_workspace",
        title: n_("Previous workspace"),
    },
    Row {
        key: "shortcuts.move_to_next_workspace",
        title: n_("Move window to next workspace"),
    },
    Row {
        key: "shortcuts.move_to_previous_workspace",
        title: n_("Move window to previous workspace"),
    },
    Row {
        key: "shortcuts.go_to_workspace_1",
        title: n_("Workspace 1"),
    },
    Row {
        key: "shortcuts.go_to_workspace_2",
        title: n_("Workspace 2"),
    },
    Row {
        key: "shortcuts.go_to_workspace_3",
        title: n_("Workspace 3"),
    },
    Row {
        key: "shortcuts.go_to_workspace_4",
        title: n_("Workspace 4"),
    },
    Row {
        key: "shortcuts.go_to_workspace_5",
        title: n_("Workspace 5"),
    },
    Row {
        key: "shortcuts.go_to_workspace_6",
        title: n_("Workspace 6"),
    },
    Row {
        key: "shortcuts.go_to_workspace_7",
        title: n_("Workspace 7"),
    },
    Row {
        key: "shortcuts.go_to_workspace_8",
        title: n_("Workspace 8"),
    },
    Row {
        key: "shortcuts.go_to_workspace_9",
        title: n_("Workspace 9"),
    },
    Row {
        key: "shortcuts.move_to_workspace_1",
        title: n_("Move window to workspace 1"),
    },
    Row {
        key: "shortcuts.move_to_workspace_2",
        title: n_("Move window to workspace 2"),
    },
    Row {
        key: "shortcuts.move_to_workspace_3",
        title: n_("Move window to workspace 3"),
    },
    Row {
        key: "shortcuts.move_to_workspace_4",
        title: n_("Move window to workspace 4"),
    },
    Row {
        key: "shortcuts.move_to_workspace_5",
        title: n_("Move window to workspace 5"),
    },
    Row {
        key: "shortcuts.move_to_workspace_6",
        title: n_("Move window to workspace 6"),
    },
    Row {
        key: "shortcuts.move_to_workspace_7",
        title: n_("Move window to workspace 7"),
    },
    Row {
        key: "shortcuts.move_to_workspace_8",
        title: n_("Move window to workspace 8"),
    },
    Row {
        key: "shortcuts.move_to_workspace_9",
        title: n_("Move window to workspace 9"),
    },
    Row {
        key: "shortcuts.lock_screen",
        title: n_("Lock screen"),
    },
    Row {
        key: "shortcuts.next_keyboard_layout",
        title: n_("Next keyboard layout"),
    },
    Row {
        key: "shortcuts.toggle_game_mode",
        title: n_("Game mode on or off"),
    },
    Row {
        key: "shortcuts.toggle_frame_rate",
        title: n_("Frame rate over games"),
    },
    Row {
        key: "shortcuts.restart_shell",
        title: n_("Start the panel again"),
    },
    Row {
        key: "shortcuts.show_tray",
        title: n_("Show tray"),
    },
    Row {
        key: "shortcuts.clipboard_history",
        title: n_("Clipboard history"),
    },
    Row {
        key: "shortcuts.undo_desktop_edit",
        title: n_("Undo desktop edit"),
    },
    // Whether the clipboard keeps what is copied (M7.13), beside its shortcut.
    Row {
        key: settings::CLIPBOARD_HISTORY,
        title: n_("Keep clipboard history"),
    },
];

/// The title of `key`'s row, in the person's language.
pub fn title(key: &str) -> &'static str {
    ROWS.iter()
        .find(|r| r.key == key)
        .map_or("", |r| tr(r.title))
}

/// The rows on the page for `section`, such as `layout`, which search
/// looks through as well as the pages' titles.
pub fn on_page(section: &str) -> impl Iterator<Item = &'static Row> {
    ROWS.iter()
        .filter(move |r| settings::page_of(r.key).is_some_and(|page| page.section == section))
}

/// The values `key` may take, as the key table lists them, so a row's
/// choices are always the ones `edel settings set` takes.
pub fn values(key: &str) -> &'static [&'static str] {
    settings::choices(key)
}

/// A value as a row shows it: `floating-only` is Floating only, in the
/// person's language for the values the key table lists.
pub fn label(value: &str) -> String {
    let word = match value {
        "always" => n_("Always"),
        "floating-only" => n_("Floating only"),
        "never" => n_("Never"),
        "left" => n_("Left"),
        "right" => n_("Right"),
        "top" => n_("Top"),
        "bottom" => n_("Bottom"),
        "numbers" => n_("Numbers"),
        "button" => n_("Button"),
        "fade" => n_("Fade"),
        "arrows" => n_("Arrows"),
        "counts" => n_("Counts"),
        "glass" => n_("Glass"),
        "tinted" => n_("Tinted"),
        "solid" => n_("Solid"),
        "neutral" => n_("Neutral"),
        "accent" => n_("Accent"),
        "wallpaper" => n_("Wallpaper"),
        "light" => n_("Light"),
        "dark" => n_("Dark"),
        "auto" => n_("Automatic"),
        "stack" => n_("Stack"),
        "split" => n_("Split"),
        "scroll" => n_("Scroll"),
        "full" => n_("Full"),
        // The app menu's shapes; Classic is the preset's name too.
        "classic" => n_("Classic"),
        "centred" => n_("Centred"),
        "large" => n_("Large"),
        "dot" => n_("Dot"),
        "count" => n_("Count"),
        "none" => n_("None"),
        "poweroff" => n_("Shut down"),
        "nothing" => n_("Do nothing"),
        "ask" => n_("Ask"),
        "lock" => n_("Lock the screen"),
        "power-saver" => n_("Power saver"),
        "plugged-in" => n_("When plugged in"),
        "check" => n_("Check only"),
        "on" => n_("On"),
        "off" => n_("Off"),
        _ => return capital(&value.replace('-', " ")),
    };
    tr(word).to_string()
}

/// A value's name as people read it, with a capital: `floating only` is
/// Floating only. A preset's is `crate::presets::title`, which translates.
pub fn capital(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The pages the Settings app shows on a machine whose feature files are in
/// `features`: those it has a page for and whose feature is there.
pub fn pages_in(features: &std::path::Path) -> Vec<&'static Page> {
    let there = |f: &str| features.join(format!("{f}.toml")).exists();
    settings::PAGES
        .iter()
        .filter(|page| page.icon.is_some() && page.needs.is_none_or(there))
        .collect()
}

/// A setting that was searched for: a page, or a row on one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub page: &'static Page,
    /// The row, None for the page itself.
    pub key: Option<&'static str>,
}

impl Setting {
    /// Its name, in the person's language.
    pub fn title(&self) -> &'static str {
        self.key.map_or(tr(self.page.title), title)
    }

    /// What `edel-settings --page` opens it by.
    pub fn name(&self) -> &'static str {
        self.key.unwrap_or(self.page.section)
    }
}

/// The settings on `pages` that `query` finds, the best first, each with how
/// well it matches ([`apps::rank`]): by their names, a page also by what it
/// holds and a row by the values it offers (`dark` finds the colour
/// scheme's). `wifi` finds Wi-Fi.
pub fn search(pages: &[&'static Page], query: &str) -> Vec<(u8, Setting)> {
    let plain = |text: &str| text.to_lowercase().replace('-', "");
    let query = plain(query.trim());
    if query.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for page in pages.iter().copied() {
        let about = plain(tr(page.about));
        let named = plain(tr(page.title));
        let about = about.split(|c: char| !c.is_alphanumeric());
        if let Some(rank) = apps::rank(&named, about, &query) {
            found.push((rank, Setting { page, key: None }));
        }
        for row in on_page(page.section) {
            let name = plain(tr(row.title));
            // A page's own row, such as Panels', is found as the page.
            if name == named {
                continue;
            }
            let values: Vec<String> = values(row.key).iter().map(|v| plain(&label(v))).collect();
            let values = values.iter().map(String::as_str);
            if let Some(rank) = apps::rank(&name, values, &query) {
                let key = Some(row.key);
                found.push((rank, Setting { page, key }));
            }
        }
    }
    // Stable: within a rank they stay in the app's order.
    found.sort_by_key(|(rank, _)| *rank);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(query: &str) -> Vec<&'static str> {
        let pages: Vec<&Page> = settings::PAGES
            .iter()
            .filter(|p| p.icon.is_some())
            .collect();
        let found = search(&pages, query);
        found.iter().map(|(_, s)| s.name()).collect()
    }

    #[test]
    fn a_search_finds_pages_and_rows_by_name_and_by_value() {
        assert_eq!(found("displays")[0], "displays");
        assert_eq!(found("wifi")[0], "network");
        assert_eq!(found("title bars")[0], "layout.title_bars");
        assert!(found("dark").contains(&"appearance.mode"));
        assert_eq!(found("panels")[0], "panels");
        assert!(!found("panels").contains(&"panels.list"));
        assert!(found("").is_empty() && found("-").is_empty());
        assert!(found("qqqq").is_empty());
    }

    #[test]
    fn a_page_shows_when_the_app_has_it_and_the_machine_its_feature() {
        let dir = std::env::temp_dir().join(format!("edel-rows-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let has = |section: &str| pages_in(&dir).iter().any(|p| p.section == section);
        assert!(has("system") && !has("layout") && !has("services"));
        std::fs::write(dir.join("shell.toml"), "").unwrap();
        assert!(has("layout"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

//! `edel-settings` (roadmap M5.6): Settings, the app for every setting
//! (ADR-008). Its pages are `edel::settings`'s page table, the same names
//! `edel settings` prints; each change is one line of the person's
//! settings file, written by the function `edel settings set` uses, which
//! the desktop follows at once. A sidebar with a search field lists the
//! pages; on a narrow window it folds away and the pages open one at a
//! time (ADR-004's size classes, proven on our own app first). The window
//! has no header bar of its own: the compositor draws its title bar, as
//! for every window, with the buttons where the person put them.
//! Everything people see is drawn from the design tokens and our own
//! icons (`style.rs`, `icon.rs`), in our own look, not GNOME's.

// One write per line, so the session's processes never mix their lines
// in its log (edel::session_log::write_line).
macro_rules! eprintln {
    ($($arg:tt)*) => {
        edel::session_log::write_line(format_args!($($arg)*))
    };
}

mod about;
mod actions;
mod addons;
mod app_picker;
mod apps;
mod ask;
mod automatic;
mod backup;
mod battery_care;
mod bluetooth;
mod card;
mod choice_row;
mod cmd;
mod colours;
mod computer;
mod cursor;
mod default_apps;
mod depth;
mod desktop;
mod display;
mod files;
mod icon;
mod install;
mod layout;
mod location;
mod lock;
mod look_pictures;
mod motion;
mod network;
mod notifications;
mod pairing;
mod panels;
mod power;
mod preview;
mod profiles;
mod qr;
mod region;
mod rights;
mod rows;
mod saved;
mod screens;
mod shape;
mod sheet;
mod shortcuts;
mod small_pictures;
mod sound;
mod startup;
mod status;
mod style;
mod system;
mod text;
mod themes;
mod touch;
mod tray;
mod unknown;
mod updates;
mod users;
mod wallpaper;
mod welcome;
mod widgets;
mod wifi;
mod workspaces;

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;

use edel::i18n::{tr, trf};

use crate::style::Theme;

/// The app's id, which its desktop file is named after
/// (`features/settings/usr/share/applications/APP_ID.desktop`; a test
/// holds them together).
pub const APP_ID: &str = edel::places::SETTINGS_APP;

/// Below this width, in sp, the sidebar folds away, and a group that lays
/// itself out narrow folds too (`widgets::folding`).
pub(crate) const NARROW_SP: f64 = edel::touch::COMPACT_BELOW as f64;

/// The sidebar's width, in logical pixels, as the mockups draw it.
const SIDEBAR: f64 = 204.0;

/// The renderer GTK draws Settings with unless `GSK_RENDERER` says
/// otherwise: Cairo, on the processor. Measured on 2026-10-07 in CI's
/// VM, Settings held 18.6 MiB of its own with it and 107.4 MiB with GL
/// under llvmpipe, and a page of rows that changes on a click needs no GPU to keep
/// up (Efficient over a speed nobody sees; the default row in the roadmap).
const RENDERER: &str = "cairo";

fn main() -> gtk::glib::ExitCode {
    if std::env::var_os("GSK_RENDERER").is_none() {
        // SAFETY: the first thing the program does, before GTK or any
        // other thread starts, so nothing reads the environment meanwhile.
        unsafe { std::env::set_var("GSK_RENDERER", RENDERER) };
    }
    saved::start();
    // Without a session bus GTK names the window after the program, so
    // the program takes the app's id: the compositor and the panel find
    // its icon and name either way.
    gtk::glib::set_prgname(Some(APP_ID));
    if let Some((language, words)) = edel::i18n::init("settings") {
        eprintln!("edel-settings: words in {language}, {words} translated");
    }
    // `--page NAME` opens that page at the start, as a link to one page
    // would: the Displays page from a screen's own menu, CI's screendumps.
    // `--welcome` opens the Welcome pages instead (M6.12). Read here first,
    // so the program that was asked says what is wrong with its options.
    if let Err(message) = start_page(std::env::args().skip(1), &pages()) {
        eprintln!("edel-settings: {message}");
        return gtk::glib::ExitCode::from(2);
    }
    // One program serves every window of Settings: a second start hands its
    // options to the first and ends, so each window opens on the page its
    // own start named (M8.107).
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();
    // Tab stops at the text people may copy, but does not select it all.
    app.connect_startup(|_| {
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_label_select_on_focus(false);
        }
    });
    app.connect_command_line(|app, line| {
        let args: Vec<String> = line
            .arguments()
            .iter()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        open(app, &args);
        gtk::glib::ExitCode::SUCCESS
    });
    app.connect_activate(|app| open(app, &[]));
    let ended = app.run();
    edel::saving::finish();
    ended
}

/// Opens what one start's `args` ask for in a window of its own.
fn open(app: &adw::Application, args: &[String]) {
    // Any argument is --page or --welcome (others were refused above), and a
    // page opened by name gives the keyboard to its main control; a row
    // named (`--page panels.list`) gives it to that row's control (M5.31d).
    let asked = !args.is_empty();
    let row = args
        .iter()
        .find_map(|arg| rows::row_named(arg.rsplit_once('=').map_or(arg, |(_, v)| v)));
    widgets::set_asked_row(row);
    match start_page(args.iter().cloned(), &pages()) {
        Ok(Start::Page(at)) => window(app, at, asked),
        Ok(Start::App(at, id)) => {
            apps::open_app(&id);
            window(app, at, asked);
        }
        Ok(Start::Welcome) => welcome::window(app),
        // The machine lost the page since the start was read.
        Err(message) => {
            eprintln!("edel-settings: {message}");
            window(app, 0, false);
        }
    }
}

/// What the app opens on: a page of Settings, the first without an option,
/// or the Welcome pages (M6.12).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Start {
    /// The page at this place in `pages`.
    Page(usize),
    /// The Apps page at this place in `pages` with the app `--app ID` names
    /// open (M6.14a).
    App(usize, String),
    /// The Welcome, `--welcome`.
    Welcome,
}

/// What the app opens on: `--page NAME` names a page, `--app ID` one app on
/// the Apps page (M6.14a), `--welcome` the Welcome pages; the options cannot
/// be combined, and with none the first page opens. An argument it does not
/// know, or a page this machine lacks, is refused with what to do.
fn start_page(args: impl IntoIterator<Item = String>, pages: &[Page]) -> Result<Start, String> {
    let mut args = args.into_iter();
    let mut name: Option<String> = None;
    let mut app: Option<String> = None;
    let mut welcome = false;
    while let Some(arg) = args.next() {
        if arg == "--welcome" {
            welcome = true;
            continue;
        }
        if arg == "--app" {
            app = Some(app_id(args.next())?);
            continue;
        }
        if let Some(id) = arg.strip_prefix("--app=") {
            app = Some(app_id(Some(id.to_string()))?);
            continue;
        }
        match arg.strip_prefix("--page") {
            Some("") => {
                name = Some(args.next().ok_or_else(|| {
                    tr("--page needs the name of a page, such as --page displays").to_string()
                })?);
            }
            Some(rest) if rest.starts_with('=') => name = Some(rest[1..].to_string()),
            _ => {
                return Err(trf(
                    "unknown option \"{option}\"; the only ones are --page NAME, --app ID and --welcome",
                    &[("option", &arg)],
                ));
            }
        }
    }
    if let Some(id) = app {
        if welcome {
            return Err(tr(
                "--welcome and --app cannot be used together: --welcome opens the Welcome pages, --app ID one app on the Apps page; use one of them",
            )
            .to_string());
        }
        if name.is_some() {
            return Err(tr(
                "--app and --page cannot be used together: --app ID opens one app on the Apps page, --page NAME one page of Settings; use one of them",
            )
            .to_string());
        }
        let at = page_named(pages, "apps")
            .ok_or_else(|| tr("there is no Apps page on this machine").to_string())?;
        return Ok(Start::App(at, id));
    }
    if welcome {
        if name.is_some() {
            return Err(tr(
                "--welcome and --page cannot be used together: --welcome opens the Welcome pages, --page NAME one page of Settings; use one of them",
            )
            .to_string());
        }
        return Ok(Start::Welcome);
    }
    match name {
        None => Ok(Start::Page(0)),
        Some(name) => page_named(pages, &name).map(Start::Page).ok_or_else(|| {
            let titles: Vec<String> = pages.iter().map(|p| p.title.to_lowercase()).collect();
            trf(
                "there is no page \"{name}\" on this machine; the pages are {pages}",
                &[("name", &name), ("pages", &titles.join(", "))],
            )
        }),
    }
}

/// The app id `--app` names: the argument after it, which must be an id and
/// not another option (M6.14a).
fn app_id(value: Option<String>) -> Result<String, String> {
    value
        .filter(|id| !id.is_empty() && !id.starts_with("--"))
        .ok_or_else(|| {
            tr("--app needs the id of an app, such as --app org.example.App").to_string()
        })
}

/// The window's title while it shows `page`.
fn window_title(page: &str) -> String {
    trf("Settings: {page}", &[("page", page)])
}

/// The page `name` means: its section or its title, whatever the case, or
/// the start of exactly one of them (`display` is Displays).
fn page_named(pages: &[Page], name: &str) -> Option<usize> {
    let name = name.trim().to_lowercase();
    if name.is_empty() {
        return None;
    }
    let names = |page: &Page| -> [String; 2] {
        [
            page.section.unwrap_or_default().to_lowercase(),
            page.title.to_lowercase(),
        ]
    };
    // A row's key or title names the page it is on (M5.31d).
    let exact = pages
        .iter()
        .position(|p| names(p).contains(&name))
        .or_else(|| {
            let (section, _) = rows::row_named(&name)?.split_once('.')?;
            pages.iter().position(|p| p.section == Some(section))
        });
    let mut starts = pages.iter().enumerate().filter(|(_, p)| {
        names(p)
            .iter()
            .any(|n| !name.is_empty() && n.starts_with(&name))
    });
    exact.or_else(|| {
        let first = starts.next()?;
        starts.next().is_none().then_some(first.0)
    })
}

/// One page of the app: its name and icon in the sidebar, its section
/// of the settings file, what it shows, and the feature it talks to,
/// without which it is hidden (M5.6b).
struct Page {
    title: &'static str,
    icon: &'static str,
    section: Option<&'static str>,
    build: fn(&Rc<Theme>) -> gtk::Widget,
    needs: Option<&'static str>,
    /// The group whose heading the page stands under (a `GROUPS` name);
    /// About has none (M5.32b).
    group: Option<&'static str>,
}

/// One row of the sidebar's list (M5.32b): a group's heading, or a page by
/// its index in `all_pages`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    Heading(&'static str),
    Page(usize),
}

/// The sidebar's rows for the pages shown, given each shown page's group
/// (None for About): a group's heading above its first page, none for a
/// group with no page shown, since only shown pages are given.
fn sidebar_rows(groups: &[Option<&'static str>]) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut last = None;
    for (at, group) in groups.iter().enumerate() {
        if let Some(group) = *group {
            if last != Some(group) {
                rows.push(Row::Heading(group));
                last = Some(group);
            }
        }
        rows.push(Row::Page(at));
    }
    rows
}

/// The list row that shows page `at`, which the selection and the
/// row-activation use.
fn row_of(rows: &[Row], at: usize) -> Option<i32> {
    rows.iter()
        .position(|row| *row == Row::Page(at))
        .map(|row| row as i32)
}

/// The pages this release has, in `edel::settings::PAGES`' order, then
/// About; a page is added here as its step lands (M5.7 to M5.10; Displays, M5.7a).
fn all_pages() -> Vec<Page> {
    let mut pages: Vec<Page> = edel::settings::PAGES
        .iter()
        .filter_map(|page| match page.section {
            // The layout is the desktop's: no desktop, no Layout page.
            "layout" => Some(Page {
                title: tr(page.title),
                icon: "page-layout",
                section: Some(page.section),
                build: layout::page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            // The panels, the workspaces and the look are the desktop's
            // as well (M5.2q): pages of their own beside Layout.
            "panels" => Some(Page {
                title: tr(page.title),
                icon: "page-panels",
                section: Some(page.section),
                build: layout::panels_page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            "workspaces" => Some(Page {
                title: tr(page.title),
                icon: "page-workspaces",
                section: Some(page.section),
                build: layout::workspaces_page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            "appearance" => Some(Page {
                title: tr(page.title),
                icon: "page-appearance",
                section: Some(page.section),
                build: layout::appearance_page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            // The lock screen is shell-ui's look, so the desktop's (M5.10c5c).
            "lock_screen" => Some(Page {
                title: tr(page.title),
                icon: "page-lock-screen",
                section: Some(page.section),
                build: lock::page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            // The screens are the compositor's too.
            "displays" => Some(Page {
                title: tr(page.title),
                icon: "page-displays",
                section: Some(page.section),
                build: display::page,
                needs: Some("shell"),
                group: Some(page.group),
            }),
            // Sound talks to PipeWire through wpctl; no sound feature, no page.
            "sound" => Some(Page {
                title: tr(page.title),
                icon: "page-sound",
                section: Some(page.section),
                build: |_| sound::page(),
                needs: Some("sound"),
                group: Some(page.group),
            }),
            // Users reads the accounts every machine has (M5.8b).
            "users" => Some(Page {
                title: tr(page.title),
                icon: "page-users",
                section: Some(page.section),
                build: |_| users::page(),
                needs: None,
                group: Some(page.group),
            }),
            // Network talks to NetworkManager through nmcli, Bluetooth to
            // BlueZ through bluetoothctl; no such feature, no page (M5.8a).
            "network" => Some(Page {
                title: tr(page.title),
                icon: "page-network",
                section: Some(page.section),
                build: |_| network::page(),
                needs: Some("network"),
                group: Some(page.group),
            }),
            "bluetooth" => Some(Page {
                title: tr(page.title),
                icon: "page-bluetooth",
                section: Some(page.section),
                build: |_| bluetooth::page(),
                needs: Some("bluetooth"),
                group: Some(page.group),
            }),
            // Power talks to UPower through upower (M5.8b).
            "power" => Some(Page {
                title: tr(page.title),
                icon: "page-power",
                section: Some(page.section),
                build: |_| power::page(),
                needs: Some("power"),
                group: Some(page.group),
            }),
            // Notifications are shell-ui's, so the desktop's (M5.9b).
            "notifications" => Some(Page {
                title: tr(page.title),
                icon: "page-notifications",
                section: Some(page.section),
                build: |theme| notifications::page(theme),
                needs: Some("shell"),
                group: Some(page.group),
            }),
            // The keys of each action, which `edel::shortcuts` holds; no
            // feature, as every image has them (M5.13b).
            "shortcuts" => Some(Page {
                title: tr(page.title),
                icon: "page-shortcuts",
                section: Some(page.section),
                build: |_| shortcuts::page(),
                needs: None,
                group: Some(page.group),
            }),
            // The language, keyboard, input method, time zone and servers
            // (M6.11): the settings file's own keys, so no feature.
            "region" => Some(Page {
                title: tr(page.title),
                icon: "page-region",
                section: Some(page.section),
                build: |_| region::page(),
                needs: None,
                group: Some(page.group),
            }),
            // The apps the desktop opens and starts (M6.10): read from the
            // apps' desktop files, which every image has, so no feature.
            "default_apps" => Some(Page {
                title: tr(page.title),
                icon: "page-default-apps",
                section: Some(page.section),
                build: |_| default_apps::page(),
                needs: None,
                group: Some(page.group),
            }),
            "startup" => Some(Page {
                title: tr(page.title),
                icon: "page-startup",
                section: Some(page.section),
                build: |_| startup::page(),
                needs: None,
                group: Some(page.group),
            }),
            // What each app may use (M6.14a): the apps' desktop files, as the
            // Startup page reads them, and the Flatpak apps' permissions.
            "apps" => Some(Page {
                title: tr(page.title),
                icon: "page-apps",
                section: Some(page.section),
                build: |_| apps::page(),
                needs: None,
                group: Some(page.group),
            }),
            // Where apps may find this computer (M6.14c): the person's switch
            // and the machine's city and online lookup, shown where the
            // location feature is.
            "location" => Some(Page {
                title: tr(page.title),
                icon: "page-location",
                section: Some(page.section),
                build: |_| location::page(),
                needs: Some("location"),
                group: Some(page.group),
            }),
            // The add-ons the image was built with (M7.2b): a switch each.
            // Each add-on is its own feature, so the page needs none.
            "addons" => Some(Page {
                title: tr(page.title),
                icon: "page-addons",
                section: Some(page.section),
                build: |_| addons::page(),
                needs: None,
                group: Some(page.group),
            }),
            // Backup reads `edel backup`, which a protected install and every
            // other image have, the ext4 one with its sentence (M8.83).
            "backup" => Some(Page {
                title: tr(page.title),
                icon: "page-backup",
                section: Some(page.section),
                build: |_| backup::page(),
                needs: None,
                group: Some(page.group),
            }),
            // Updates and System run `edel`, which every image has.
            "updates" => Some(Page {
                title: tr(page.title),
                icon: "page-updates",
                section: Some(page.section),
                build: |_| updates::page(),
                needs: None,
                group: Some(page.group),
            }),
            "system" => Some(Page {
                title: tr(page.title),
                icon: "page-system",
                section: Some(page.section),
                build: |_| system::page(),
                needs: None,
                group: Some(page.group),
            }),
            _ => None,
        })
        .collect();
    pages.push(Page {
        title: tr("About"),
        icon: "page-about",
        section: None,
        build: |_| about::page(),
        needs: None,
        group: None,
    });
    pages
}

/// The pages this machine shows: those whose feature it has, as the
/// feature files in `features` say (`edel::features::DIR` on a machine).
fn pages_in(features: &std::path::Path) -> Vec<Page> {
    all_pages()
        .into_iter()
        .filter(|page| {
            page.needs
                .is_none_or(|f| features.join(format!("{f}.toml")).exists())
        })
        .collect()
}

/// The pages this machine shows; on a stick, the installer page first and
/// opened when no page is asked for (M6.6a). On somebody's own USB disk it is
/// last and out of the list, which the System page's row and the search open
/// (M8.99).
fn pages() -> Vec<Page> {
    let mut pages = pages_in(&edel::places::found_shared(edel::features::DIR));
    if install::shown() {
        pages.insert(0, install_page());
    } else if install::behind_system() {
        pages.push(install_page());
    }
    pages
}

/// The installer page's icon, which also marks its sidebar row (M6.6a).
const INSTALL_ICON: &str = "page-install";

/// The installer page (M6.6a), under no group's heading, as About.
fn install_page() -> Page {
    Page {
        title: tr("Install Edel OS"),
        icon: INSTALL_ICON,
        section: None,
        build: |_| install::page(),
        needs: None,
        group: None,
    }
}

/// Whether search text `query` finds `page`: its title or one of its rows'
/// titles holds it, whatever the case.
fn finds(page: &Page, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let holds = |text: &str| text.to_lowercase().contains(&query);
    query.is_empty()
        || holds(page.title)
        || page.section.is_some_and(|s| {
            rows::on_page(s).any(|row| {
                holds(tr(row.title))
                    || rows::values(row.key)
                        .iter()
                        .any(|value| holds(&rows::label(value)))
            })
        })
        // The Apps page finds an app by its name too (M6.14a).
        || (page.section == Some("apps") && apps::names().iter().any(|name| holds(name)))
}

/// Opens Settings' window on page `start`, the keys given to its main
/// control when the page was `asked` for; the Welcome's Install opens it on
/// the installer page (M6.12).
pub(crate) fn window(app: &adw::Application, start: usize, asked: bool) {
    let theme = Theme::new();
    let pages = Rc::new(pages());
    // The installer page's row, when only the search shows it (M8.99).
    let hidden = pages
        .iter()
        .position(|page| page.icon == INSTALL_ICON)
        .filter(|_| !install::shown());
    // Each page is built when first shown and kept.
    let built: Rc<RefCell<Vec<Option<gtk::Widget>>>> =
        Rc::new(RefCell::new(vec![None; pages.len()]));

    let split = adw::NavigationSplitView::builder()
        .min_sidebar_width(SIDEBAR)
        .max_sidebar_width(SIDEBAR)
        .build();
    let content = adw::NavigationPage::builder()
        .title(pages[start.min(pages.len() - 1)].title)
        .build();
    let back = gtk::Button::builder()
        .halign(gtk::Align::Start)
        .css_classes(["edel-back"])
        .visible(false)
        .build();
    let back_label = gtk::Box::builder().spacing(4).build();
    back_label.append(&icon::image("back", 14));
    back_label.append(&gtk::Label::new(Some(tr("Settings"))));
    back.set_child(Some(&back_label));
    back.update_property(&[gtk::accessible::Property::Label(tr("Back to the pages"))]);
    split
        .bind_property("collapsed", &back, "visible")
        .sync_create()
        .build();
    {
        let split = split.clone();
        back.connect_clicked(move |_| split.set_show_content(false));
    }
    let shown = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let holder = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .vexpand(true)
        .build();
    shown.append(&back);
    shown.append(&holder);
    content.set_child(Some(&shown));
    let show: Rc<dyn Fn(usize)> = {
        let (pages, built, theme, content, holder) = (
            pages.clone(),
            built.clone(),
            theme.clone(),
            content.clone(),
            holder.clone(),
        );
        Rc::new(move |at: usize| {
            let Some(page) = pages.get(at) else { return };
            let widget = built.borrow_mut()[at]
                .get_or_insert_with(|| (page.build)(&theme))
                .clone();
            // A click on a row selects it and then activates it, so the page
            // is asked for twice: shown once is enough (it would be taken out
            // and laid out again).
            if holder.first_child().as_ref() == Some(&widget) {
                return;
            }
            while let Some(child) = holder.first_child() {
                holder.remove(&child);
            }
            holder.append(&widget);
            content.set_title(page.title);
        })
    };
    show(start);
    if asked {
        if let Some(page) = built.borrow()[start].as_ref() {
            page.add_css_class(widgets::ASKED);
        }
    }

    // The list: each group's heading above its pages, About last (M5.32b).
    let rows = Rc::new(sidebar_rows(
        &pages.iter().map(|page| page.group).collect::<Vec<_>>(),
    ));
    let list = gtk::ListBox::builder()
        .css_classes(["edel-pages"])
        .vexpand(true)
        .build();
    let mut headings = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        // The gap above a heading (not the first row) and above About.
        let apart = at > 0 && !matches!(row, Row::Page(i) if pages[*i].group.is_some());
        match *row {
            Row::Heading(group) => {
                let title = edel::settings::GROUPS
                    .iter()
                    .find(|g| g.name == group)
                    .map_or(group, |g| tr(g.title));
                let heading = gtk::ListBoxRow::builder()
                    .selectable(false)
                    .activatable(false)
                    .focusable(false)
                    .build();
                heading.set_child(Some(
                    &gtk::Label::builder().label(title).xalign(0.0).build(),
                ));
                heading.add_css_class("edel-heading");
                if apart {
                    heading.add_css_class("edel-apart");
                }
                headings.push((group, heading.clone()));
                list.append(&heading);
            }
            Row::Page(i) => {
                let page = &pages[i];
                let item = gtk::ListBoxRow::new();
                let inner = gtk::Box::builder().spacing(10).build();
                inner.append(&icon::image(page.icon, 16));
                inner.append(&gtk::Label::builder().label(page.title).xalign(0.0).build());
                item.set_child(Some(&inner));
                if apart {
                    item.add_css_class("edel-apart");
                }
                // The installer's row stands out from the other pages (M6.6a).
                if page.icon == INSTALL_ICON && hidden.is_none() {
                    item.add_css_class("edel-install-row");
                }
                list.append(&item);
            }
        }
    }
    {
        // For CI (M5.32b): where each heading lies, logged once the list is
        // laid out and two frames agree.
        let last = RefCell::new(String::new());
        list.add_tick_callback(move |list, _| {
            let Some(window) = list.root().and_downcast::<gtk::Window>() else {
                return gtk::glib::ControlFlow::Continue;
            };
            let places: Option<Vec<String>> = headings
                .iter()
                .map(|(group, heading)| {
                    heading
                        .compute_bounds(&window)
                        .map(|bounds| format!("group {group} {}", widgets::place(Some(bounds))))
                })
                .collect();
            let Some(lines) = places else {
                return gtk::glib::ControlFlow::Continue;
            };
            let text = lines.join("\n");
            if last.replace(text.clone()) != text {
                return gtk::glib::ControlFlow::Continue;
            }
            for line in lines {
                eprintln!("edel-settings: sidebar {line}");
            }
            gtk::glib::ControlFlow::Break
        });
    }
    {
        // The page shown always follows the row chosen, however it was
        // chosen: a click, Return, or the arrow keys and Tab moving the
        // choice down the list, which before showed About chosen beside
        // the System page.
        let (show, rows) = (show.clone(), rows.clone());
        list.connect_row_selected(move |_, row| {
            if let Some(Row::Page(at)) = row.and_then(|row| rows.get(row.index().max(0) as usize)) {
                show(*at);
            }
        });
    }
    {
        // Tab goes from the list to the page beside it, as in every app
        // with a sidebar; GTK's own list would move it to the next row,
        // and so to the next page, so Tab never reached a page's buttons.
        // Shift+Tab comes back to the chosen row; the arrow keys walk the
        // list.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let holder = holder.clone();
        keys.connect_key_pressed(move |_, key, _, state| {
            if key == gtk::gdk::Key::Tab
                && !state.intersects(
                    gtk::gdk::ModifierType::SHIFT_MASK | gtk::gdk::ModifierType::CONTROL_MASK,
                )
                && holder.child_focus(gtk::DirectionType::TabForward)
            {
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
        list.add_controller(keys);
    }
    {
        let (split, show, rows) = (split.clone(), show.clone(), rows.clone());
        list.connect_row_activated(move |_, row| {
            if let Some(Row::Page(at)) = rows.get(row.index().max(0) as usize) {
                show(*at);
                split.set_show_content(true);
            }
        });
    }
    list.select_row(
        row_of(&rows, start)
            .and_then(|row| list.row_at_index(row))
            .as_ref(),
    );

    let search = gtk::Entry::builder()
        .placeholder_text(tr("Search"))
        .primary_icon_paintable(&icon::Icon::new("search", 14))
        .css_classes(["edel-search"])
        .build();
    search.update_property(&[gtk::accessible::Property::Label(tr("Search the settings"))]);
    {
        let (pages, search2, rows) = (pages.clone(), search.clone(), rows.clone());
        list.set_filter_func(move |row| {
            let query = search2.text();
            match rows.get(row.index().max(0) as usize) {
                // The headings hide while the search has text: its results
                // are one flat list.
                Some(Row::Heading(_)) => query.trim().is_empty(),
                Some(Row::Page(at)) if hidden == Some(*at) && query.trim().is_empty() => false,
                Some(Row::Page(at)) => pages.get(*at).is_some_and(|page| finds(page, &query)),
                None => false,
            }
        });
    }
    {
        let list = list.clone();
        search.connect_changed(move |_| list.invalidate_filter());
    }
    {
        // Return opens the first page search found.
        let list = list.clone();
        search.connect_activate(move |_| {
            let mut at = 0;
            while let Some(row) = list.row_at_index(at) {
                if row.is_child_visible() && row.is_activatable() {
                    list.select_row(Some(&row));
                    row.activate();
                    break;
                }
                at += 1;
            }
        });
    }

    let sidebar_box = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .css_classes(["edel-sidebar"])
        .build();
    sidebar_box.append(&search);
    // The list scrolls under the search, so a window shorter than every
    // group (640 px at first) still fits, and the page beside it scrolls
    // to its own end instead of being cut off below the window.
    let list_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&list)
        .build();
    sidebar_box.append(&list_scroll);
    let sidebar = adw::NavigationPage::builder()
        .title(tr("Settings"))
        .child(&sidebar_box)
        .build();
    split.set_sidebar(Some(&sidebar));
    split.set_content(Some(&content));
    // Asked for a page, a narrow window opens on it, not on the list.
    split.set_show_content(start > 0);

    let bin = adw::BreakpointBin::builder()
        .width_request(360)
        .height_request(300)
        .child(&split)
        .build();
    if let Ok(condition) = adw::BreakpointCondition::parse(&format!("max-width: {NARROW_SP}sp")) {
        let narrow = adw::Breakpoint::new(condition);
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        bin.add_breakpoint(narrow);
    }
    // A plain GTK window, without libadwaita's own bar, so the compositor
    // draws ours (KDE's server decoration protocol, M5.6a).
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title(window_title(&content.title()))
        .default_width(960)
        .default_height(640)
        .css_classes(["edel"])
        .child(&sheet::host(&bin))
        .build();
    // The window is named after its page, so two of them, side by side over
    // the panel, are told apart (M8.107).
    {
        let window = window.downgrade();
        content.connect_title_notify(move |content| {
            if let Some(window) = window.upgrade() {
                window.set_title(Some(&window_title(&content.title())));
            }
        });
    }
    // `win.show-page` opens a page by name, as About's Check for updates
    // button does: the sidebar follows, and a narrow window shows the page.
    let go = gio::SimpleAction::new("show-page", Some(gtk::glib::VariantTy::STRING));
    {
        let (pages, list, split, rows) = (pages.clone(), list.clone(), split.clone(), rows.clone());
        go.connect_activate(move |_, name| {
            let Some(at) = name
                .and_then(|n| n.str())
                .and_then(|n| page_named(&pages, n))
            else {
                return;
            };
            show(at);
            let row = row_of(&rows, at).and_then(|row| list.row_at_index(row));
            list.select_row(row.as_ref());
            // Its focus scrolls the sidebar to it, as at the start.
            if let Some(row) = row {
                row.grab_focus();
            }
            split.set_show_content(true);
        });
    }
    window.add_action(&go);
    // Ctrl+F goes to the search field, as in every app with one.
    let keys = gtk::ShortcutController::new();
    let find = search.clone();
    keys.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control>f"),
        Some(gtk::CallbackAction::new(move |window, _| {
            // A question over the page comes first (M8.110).
            if window
                .downcast_ref::<gtk::Window>()
                .is_some_and(sheet::shown_in)
            {
                return gtk::glib::Propagation::Proceed;
            }
            find.grab_focus();
            gtk::glib::Propagation::Stop
        })),
    ));
    window.add_controller(keys);
    touch::follow(&window);
    sheet::watch_keys(window.upcast_ref());
    window.present();
    // The pages' list takes the keyboard first, so the search field opens
    // quiet; it is a click away, or Ctrl+F.
    if let Some(row) = row_of(&rows, start).and_then(|row| list.row_at_index(row)) {
        row.grab_focus();
        // A page low in the list (System, Users) is below the sidebar's
        // fold at first, and the focus above came before the list had its
        // size, so nothing scrolled: once the row is laid out, its focus
        // again scrolls the sidebar to it. A control the page was asked
        // for (`--page sound.volume`) has taken the keyboard by then, and
        // keeps it: the focus goes back to it once the sidebar scrolled.
        list.add_tick_callback(move |list, _| {
            if row.height() == 0 {
                return gtk::glib::ControlFlow::Continue;
            }
            let before = list.root().and_then(|root| root.focus());
            row.grab_focus();
            if let Some(before) = before.filter(|w| w != row.upcast_ref::<gtk::Widget>()) {
                before.grab_focus();
            }
            gtk::glib::ControlFlow::Break
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_file_is_named_after_the_app_id() {
        let path = format!(
            "{}/../../features/settings/usr/share/applications/{APP_ID}.desktop",
            env!("CARGO_MANIFEST_DIR")
        );
        let text =
            std::fs::read_to_string(&path).expect("the settings feature ships the desktop file");
        assert!(text.contains("Exec=edel-settings"), "{text}");
    }

    #[test]
    fn the_pages_follow_the_page_table_then_about() {
        let titles: Vec<&str> = all_pages().iter().map(|p| p.title).collect();
        assert_eq!(
            titles,
            [
                "Appearance",
                "Layout",
                "Panels",
                "Workspaces",
                "Lock screen",
                "Network",
                "Bluetooth",
                "Displays",
                "Sound",
                "Power",
                "Notifications",
                "Shortcuts",
                "Region",
                "Default apps",
                "Startup",
                "Apps",
                "Location",
                "Add-ons",
                "Users",
                "Backup",
                "Updates",
                "System",
                "About"
            ]
        );
    }

    #[test]
    fn the_sidebar_has_a_heading_above_each_groups_first_shown_page() {
        use Row::{Heading, Page};
        let rows = sidebar_rows(&[Some("desktop"), Some("desktop"), Some("connections"), None]);
        assert_eq!(
            rows,
            [
                Heading("desktop"),
                Page(0),
                Page(1),
                Heading("connections"),
                Page(2),
                Page(3),
            ]
        );
    }

    #[test]
    fn a_group_with_no_shown_page_draws_no_heading() {
        use Row::{Heading, Page};
        // Bluetooth and Network hidden, as a machine without their features
        // shows them: Connections has no page, so no heading.
        let rows = sidebar_rows(&[Some("desktop"), Some("devices"), Some("system"), None]);
        assert_eq!(
            rows,
            [
                Heading("desktop"),
                Page(0),
                Heading("devices"),
                Page(1),
                Heading("system"),
                Page(2),
                Page(3),
            ]
        );
        assert!(!rows.contains(&Heading("connections")));
        assert_eq!(sidebar_rows(&[]), []);
        assert_eq!(sidebar_rows(&[None]), [Page(0)], "About alone");
    }

    #[test]
    fn the_sidebar_selects_a_page_by_its_row() {
        use Row::{Heading, Page};
        let rows = sidebar_rows(&[Some("desktop"), Some("desktop"), Some("system")]);
        assert_eq!(row_of(&rows, 0), Some(1), "after the first heading");
        assert_eq!(row_of(&rows, 1), Some(2));
        assert_eq!(row_of(&rows, 2), Some(4));
        assert_eq!(row_of(&rows, 9), None);
        assert!(matches!(rows[0], Heading(_)), "a heading is not a page");
        assert!(matches!(rows[1], Page(0)));
    }

    #[test]
    fn every_page_names_a_group_that_exists_but_about() {
        for page in all_pages() {
            match page.group {
                Some(group) => assert!(
                    edel::settings::GROUPS.iter().any(|g| g.name == group),
                    "the {} page names the group {group:?}, which GROUPS does not hold",
                    page.title
                ),
                None => assert_eq!(page.title, "About", "only About has no group"),
            }
        }
    }

    #[test]
    fn every_page_has_one_of_our_icons() {
        for page in all_pages() {
            assert!(
                edel::icons::mask(page.icon, 16).is_some(),
                "the {} page's icon {} is not in design/icons",
                page.title,
                page.icon
            );
        }
    }

    #[test]
    fn search_finds_a_page_by_its_title_or_its_rows() {
        let pages = all_pages();
        let titles = |query: &str| -> Vec<&str> {
            pages
                .iter()
                .filter(|p| finds(p, query))
                .map(|p| p.title)
                .collect()
        };
        assert_eq!(
            titles(""),
            [
                "Appearance",
                "Layout",
                "Panels",
                "Workspaces",
                "Lock screen",
                "Network",
                "Bluetooth",
                "Displays",
                "Sound",
                "Power",
                "Notifications",
                "Shortcuts",
                "Region",
                "Default apps",
                "Startup",
                "Apps",
                "Location",
                "Add-ons",
                "Users",
                "Backup",
                "Updates",
                "System",
                "About"
            ]
        );
        assert_eq!(titles("abo"), ["About"]);
        assert_eq!(titles("sou"), ["Sound"]);
        assert_eq!(titles("blue"), ["Bluetooth"]);
        assert_eq!(titles("net"), ["Network"]);
        assert_eq!(titles("pow"), ["Power"]);
        assert_eq!(
            titles("disturb"),
            ["Notifications"],
            "the Do not disturb row"
        );
        assert_eq!(
            titles("notif"),
            ["Notifications", "Apps"],
            "the Notifications row of Apps too"
        );
        assert_eq!(titles("user"), ["Users"]);
        assert_eq!(titles("chan"), ["Updates"], "the Channel row");
        assert_eq!(titles("TITLE BARS"), ["Layout"]);
        assert_eq!(titles("pinned"), ["Panels"]);
        assert_eq!(titles("dynamic"), ["Workspaces"]);
        assert_eq!(titles("switcher"), ["Appearance"]);
        assert_eq!(
            titles("lock"),
            ["Lock screen", "Power", "Shortcuts", "Region"],
            "its title, the Lock the screen after row of Power, the lock key in Shortcuts, and Num Lock at login in Region"
        );
        assert_eq!(titles("resolution"), ["Displays"]);
        assert_eq!(titles("scale"), ["Displays"]);
        assert!(titles("nothing like this").is_empty());
    }

    #[test]
    fn a_page_is_asked_for_by_name() {
        let pages = all_pages();
        let at = |name: &str| page_named(&pages, name);
        assert_eq!(at("layout"), Some(1));
        assert_eq!(at("panels"), Some(2));
        assert_eq!(at("workspaces"), Some(3));
        assert_eq!(at("appearance"), Some(0));
        assert_eq!(at("lock_screen"), Some(4));
        assert_eq!(at("Lock screen"), Some(4));
        assert_eq!(at("displays"), Some(7));
        assert_eq!(at("Displays"), Some(7));
        assert_eq!(at("display"), Some(7), "the start of one name");
        assert_eq!(at("sound"), Some(8));
        assert_eq!(at("Sound"), Some(8));
        assert_eq!(at("region"), Some(12));
        assert_eq!(at("Region"), Some(12));
        assert_eq!(at("default"), Some(13), "a start of Default apps");
        assert_eq!(at("startup"), Some(14));
        assert_eq!(at("apps"), Some(15));
        assert_eq!(at("location"), Some(16));
        assert_eq!(at("Location"), Some(16));
        assert_eq!(at("users"), Some(18));
        assert_eq!(at("backup"), Some(19));
        assert_eq!(at("network"), Some(5));
        assert_eq!(at("bluetooth"), Some(6));
        assert_eq!(at("blue"), Some(6));
        assert_eq!(at("power"), Some(9));
        assert_eq!(at("notifications"), Some(10));
        assert_eq!(at("notif"), Some(10));
        assert_eq!(at("updates"), Some(20));
        assert_eq!(at("system"), Some(21));
        assert_eq!(at("sy"), Some(21));
        assert_eq!(at("about"), Some(22));
        assert_eq!(at("abo"), Some(22));
        assert_eq!(at(""), None);
        assert_eq!(at("la"), Some(1), "one start only");
        assert_eq!(at("l"), None, "Layout and Lock screen both start with l");
    }

    #[test]
    fn a_row_names_its_page_and_asks_for_its_control() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let pages = all_pages();
        assert_eq!(page_named(&pages, "panels.list"), Some(2));
        assert_eq!(page_named(&pages, "Panels"), Some(2));
        assert_eq!(page_named(&pages, "scale"), Some(7), "a row of Displays");
        assert_eq!(page_named(&pages, "workspaces.count"), Some(3));
        assert_eq!(page_named(&pages, "Number of workspaces"), Some(3));
        assert_eq!(page_named(&pages, "appearance.switcher_look"), Some(0));
        assert_eq!(page_named(&pages, "appearance.glass"), Some(0));
        assert_eq!(
            start_page(args(&["--page", "panels"]), &pages),
            Ok(Start::Page(2))
        );
        assert_eq!(
            start_page(args(&["--page=panels.list"]), &pages),
            Ok(Start::Page(2))
        );
        assert_eq!(rows::row_named("panels.list"), Some("panels.list"));
        assert_eq!(rows::row_named("--page"), None);
    }

    #[test]
    fn the_page_option_is_read_or_refused_with_what_to_do() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let pages = all_pages();
        let start = |list: &[&str]| start_page(args(list), &pages);
        assert_eq!(start(&[]), Ok(Start::Page(0)));
        assert_eq!(start(&["--page", "about"]), Ok(Start::Page(22)));
        assert_eq!(start(&["--page=about"]), Ok(Start::Page(22)));
        assert_eq!(start(&["--page", "updates"]), Ok(Start::Page(20)));
        assert_eq!(start(&["--page", "sound"]), Ok(Start::Page(8)));
        assert_eq!(start(&["--page", "users"]), Ok(Start::Page(18)));
        assert_eq!(start(&["--page", "region"]), Ok(Start::Page(12)));
        assert_eq!(start(&["--page", "notifications"]), Ok(Start::Page(10)));
        assert_eq!(start(&["--page", "network"]), Ok(Start::Page(5)));
        assert_eq!(start(&["--page", "bluetooth"]), Ok(Start::Page(6)));
        assert_eq!(start(&["--page", "power"]), Ok(Start::Page(9)));
        assert_eq!(start(&["--page", "lock_screen"]), Ok(Start::Page(4)));
        let refused = start(&["--page"]).unwrap_err();
        assert!(
            refused.contains("--page needs the name of a page"),
            "{refused}"
        );
        let refused = start(&["--pge", "x"]).unwrap_err();
        assert_eq!(
            refused,
            "unknown option \"--pge\"; the only ones are --page NAME, --app ID and --welcome"
        );
        assert_eq!(start(&["--welcome"]), Ok(Start::Welcome));
        assert_eq!(start(&["--welcome", "--welcome"]), Ok(Start::Welcome));
        let refused = start(&["--welcome", "--page", "about"]).unwrap_err();
        assert!(
            refused.starts_with("--welcome and --page cannot be used together"),
            "{refused}"
        );
        let refused = start(&["--page", "about", "--welcome"]).unwrap_err();
        assert!(
            refused.starts_with("--welcome and --page cannot be used together"),
            "{refused}"
        );
        let refused = start(&["--page", "zzz"]).unwrap_err();
        assert!(
            refused.starts_with("there is no page \"zzz\" on this machine; the pages are "),
            "{refused}"
        );
    }

    #[test]
    fn the_app_option_opens_the_apps_page_with_that_app() {
        let args = |list: &[&str]| list.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let pages = all_pages();
        let apps_at = page_named(&pages, "apps").expect("the Apps page");
        let id = "org.example.App".to_string();
        assert_eq!(
            start_page(args(&["--app", "org.example.App"]), &pages),
            Ok(Start::App(apps_at, id.clone()))
        );
        assert_eq!(
            start_page(args(&["--app=org.example.App"]), &pages),
            Ok(Start::App(apps_at, id))
        );
        let refused = start_page(args(&["--app"]), &pages).unwrap_err();
        assert!(
            refused.starts_with("--app needs the id of an app"),
            "{refused}"
        );
        let refused = start_page(args(&["--app", "--welcome"]), &pages).unwrap_err();
        assert!(
            refused.starts_with("--app needs the id of an app"),
            "{refused}"
        );
        let refused = start_page(
            args(&["--app", "org.example.App", "--page", "displays"]),
            &pages,
        )
        .unwrap_err();
        assert!(
            refused.starts_with("--app and --page cannot be used together"),
            "{refused}"
        );
        let refused =
            start_page(args(&["--welcome", "--app", "org.example.App"]), &pages).unwrap_err();
        assert!(
            refused.starts_with("--welcome and --app cannot be used together"),
            "{refused}"
        );
    }

    #[test]
    fn a_page_whose_feature_is_missing_is_hidden() {
        let dir = std::env::temp_dir().join(format!("edel-settings-pages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let titles = |dir: &std::path::Path| -> Vec<&str> {
            pages_in(dir).iter().map(|p| p.title).collect()
        };
        // Users, Updates and System need no feature: every machine has
        // accounts and `edel`.
        assert_eq!(
            titles(&dir),
            [
                "Shortcuts",
                "Region",
                "Default apps",
                "Startup",
                "Apps",
                "Add-ons",
                "Users",
                "Backup",
                "Updates",
                "System",
                "About"
            ]
        );
        std::fs::write(dir.join("shell.toml"), "format = 1\n").unwrap();
        assert_eq!(
            titles(&dir),
            [
                "Appearance",
                "Layout",
                "Panels",
                "Workspaces",
                "Lock screen",
                "Displays",
                "Notifications",
                "Shortcuts",
                "Region",
                "Default apps",
                "Startup",
                "Apps",
                "Add-ons",
                "Users",
                "Backup",
                "Updates",
                "System",
                "About"
            ]
        );
        std::fs::write(dir.join("sound.toml"), "format = 1\n").unwrap();
        assert_eq!(
            titles(&dir),
            [
                "Appearance",
                "Layout",
                "Panels",
                "Workspaces",
                "Lock screen",
                "Displays",
                "Sound",
                "Notifications",
                "Shortcuts",
                "Region",
                "Default apps",
                "Startup",
                "Apps",
                "Add-ons",
                "Users",
                "Backup",
                "Updates",
                "System",
                "About"
            ]
        );
        // Network, Bluetooth and Power each need a feature of their own.
        std::fs::write(dir.join("network.toml"), "format = 1\n").unwrap();
        assert!(titles(&dir).contains(&"Network"));
        std::fs::write(dir.join("bluetooth.toml"), "format = 1\n").unwrap();
        assert!(titles(&dir).contains(&"Bluetooth"));
        assert!(!titles(&dir).contains(&"Power"));
        std::fs::write(dir.join("power.toml"), "format = 1\n").unwrap();
        assert!(titles(&dir).contains(&"Power"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_feature_a_page_needs_has_a_file_under_features() {
        let features = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../features");
        for page in all_pages() {
            if let Some(feature) = page.needs {
                assert!(
                    features.join(format!("{feature}.toml")).exists(),
                    "the {} page needs a feature {feature} that has no file",
                    page.title
                );
            }
        }
    }
}

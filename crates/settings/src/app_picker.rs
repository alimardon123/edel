//! The app picker (M8.107, a sheet since M8.112): one sheet that chooses an
//! installed app, shared by every page that asks for one, so each page looks
//! and behaves alike. It has a search field with the keyboard at once,
//! filtered by the launcher's own matching (`edel::apps::search`), and under
//! it the apps as rows with their icons. Also here: the icons the Apps page and the picker
//! draw, which every app row reads the same way.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use edel::app_icons::Icons;
use edel::apps::{self, App};
use edel::i18n::{tr, trf};
use edel::settings;

use crate::files::Files;
use crate::sheet::{self, Sheet};
use crate::{icon, widgets};

/// The side of an app's icon in the Apps page's list, in logical pixels.
pub const LIST_ICON: i32 = 32;

/// The side of an app's icon in a listed row (Startup's list, Shortcuts'
/// apps), in logical pixels.
pub const LISTED_ICON: i32 = 40;

/// The space between a listed row's icon, words and controls.
pub const LISTED_SPACING: i32 = 16;

/// The side of an app's icon in the picker's rows, in logical pixels.
const PICKER_ICON: i32 = 38;

/// A picker row's height in logical pixels, its minimum.
const ROW: i32 = 58;

/// The most rows shown before the list scrolls, as six rows at 58 px and
/// the list's 2 px room above and below; with fewer, the list is as tall as
/// its rows.
const SHOWN_ROWS: usize = 6;
const SCROLL_HEIGHT: i32 = 352;

/// How far the rows reach past the title and the search on each side.
const PAST: i32 = 10;

/// The app icons the chosen icon theme draws (M8.21 part g): the machine's
/// `appearance.icon_theme` with the person's over it, read from the files as
/// they stand. Built once per list or page, not per icon.
pub fn icons_now() -> Icons {
    let (machine, person) = Files::here().texts();
    let theme = settings::icon_theme_in(machine.as_deref(), Some(&person));
    Icons::new(apps::data_dirs(), &theme)
}

/// The icon of `app` at `size` pixels: its own, found in the icon theme
/// `icons` draws (the chosen one, then what it inherits, then hicolor), else
/// our generic one.
pub fn app_icon(icons: &Icons, app: &App, size: i32) -> gtk::Image {
    let found = app
        .icon
        .as_deref()
        .and_then(|name| icons.find(name, size as u32));
    match found {
        Some(path) => {
            let image = gtk::Image::from_file(path);
            image.set_pixel_size(size);
            image
        }
        None => icon::image("app-generic", size),
    }
}

/// The installed apps that `list` (app ids) does not hold yet, by name. The
/// installer is left out: it runs once on a stick, and never starts or
/// takes a shortcut by itself. Startup's Add app and Shortcuts' Add shortcut
/// offer these.
pub fn offered<'a>(apps: &'a [App], list: &[String]) -> Vec<&'a App> {
    let installers: Vec<&str> = apps::apps_of_role(apps, "install")
        .iter()
        .map(|app| app.id.as_str())
        .collect();
    let mut out: Vec<&App> = apps
        .iter()
        .filter(|app| !list.contains(&app.id) && !installers.contains(&app.id.as_str()))
        .collect();
    out.sort_by_key(|app| app.name.to_lowercase());
    out
}

/// One listed app's row parts (M6.10, M8.114), shared by Startup's list and
/// Shortcuts' app rows: its icon, its name with what it is under it (its id
/// with a note and a generic icon when no installed app has it), and the
/// round close that removes it. The caller adds what else the row holds and
/// connects the close.
pub struct Listed {
    pub row: gtk::Box,
    pub words: gtk::Box,
    pub remove: gtk::Button,
}

/// The row of the listed app `id`, with the installed `apps`.
pub fn listed_app(icons: &Icons, apps: &[App], id: &str) -> Listed {
    let row = gtk::Box::builder()
        .spacing(LISTED_SPACING)
        .css_classes(["edel-row", "edel-app-row"])
        .build();
    let (picture, name, about) = match apps.iter().find(|app| app.id == id) {
        Some(app) => (
            app_icon(icons, app, LISTED_ICON),
            app.name.clone(),
            app.about.clone(),
        ),
        None => (
            icon::image("app-generic", LISTED_ICON),
            trf("{id} (not installed)", &[("id", id)]),
            None,
        ),
    };
    picture.set_valign(gtk::Align::Center);
    let words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    words.append(
        &gtk::Label::builder()
            .label(&name)
            .xalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .css_classes(["edel-app-name"])
            .build(),
    );
    if let Some(about) = about {
        words.append(
            &gtk::Label::builder()
                .label(&about)
                .xalign(0.0)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(["edel-row-subtitle"])
                .build(),
        );
    }
    let remove = sheet::round("close", &trf("Remove {app}", &[("app", &name)]));
    row.append(&picture);
    row.append(&words);
    row.append(&remove);
    Listed { row, words, remove }
}

/// Opens the picker as a sheet over `near`'s window, titled `title`, with
/// `apps` as its rows; `hint` is the words a selected row shows at its end,
/// such as "Enter to add". `done` gets the app a person picks, by a click, or
/// Return on the selected row; the sheet then closes first. Escape closes it
/// without a pick.
pub fn pick(
    near: &gtk::Widget,
    title: &str,
    hint: &str,
    apps: Vec<App>,
    done: impl Fn(&App) + 'static,
) {
    eprintln!("edel-settings: app picker shown, {} apps", apps.len());
    let sheet = Sheet::new(near, title, 500, gtk::AccessibleRole::Dialog);
    let icons = Rc::new(icons_now());
    let done: Rc<dyn Fn(&App)> = Rc::new(done);
    let shown: Rc<RefCell<Vec<App>>> = Rc::new(RefCell::new(Vec::new()));
    let hint: Rc<str> = Rc::from(hint);

    let heading = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["edel-sheet-title"])
        .build();
    let close = sheet::round("close", tr("Close"));
    {
        let sheet = sheet.clone();
        close.connect_clicked(move |_| sheet.close());
    }
    let top = gtk::Box::builder().spacing(10).build();
    top.append(&heading);
    top.append(&close);

    // A plain entry, not a search entry: its own Escape would swallow the
    // sheet's.
    let entry = gtk::Entry::builder()
        .placeholder_text(tr("Search apps"))
        .primary_icon_paintable(&icon::Icon::new("search", 16))
        .css_classes(["edel-sheet-entry", "edel-picker-search"])
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(tr("Search apps"))]);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["edel-picker"])
        .build();
    // Room for the focus ring, which the scroller would cut.
    list.set_margin_top(2);
    list.set_margin_bottom(2);
    list.set_margin_start(2);
    list.set_margin_end(2);
    let none = gtk::Label::builder()
        .label(tr("No app matches"))
        .css_classes(["edel-source"])
        .build();
    list.set_placeholder(Some(&none));
    let scroll = widgets::scrolled(&list);
    scroll.set_propagate_natural_height(false);
    // The height is set once, from the apps at the start, and never changes
    // while the search narrows them.
    let height = if apps.len() >= SHOWN_ROWS {
        SCROLL_HEIGHT
    } else {
        apps.len() as i32 * ROW + 4
    };
    scroll.set_size_request(-1, height);

    // Rebuilds the rows for what `query` finds, best first, and selects the
    // first of them.
    let fill: Rc<dyn Fn(&str)> = {
        let (list, shown, icons) = (list.clone(), shown.clone(), icons.clone());
        let (apps, hint) = (apps.clone(), hint.clone());
        Rc::new(move |query: &str| {
            // Row by row, as the list's first child may be its placeholder.
            while let Some(row) = list.row_at_index(0) {
                list.remove(&row);
            }
            let found: Vec<App> = apps::search(&apps, query).into_iter().cloned().collect();
            for app in &found {
                list.append(&app_row(&icons, app, &hint));
            }
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
            *shown.borrow_mut() = found;
        })
    };
    // Only the selected row shows its hint; the list is passed in, not
    // captured, so the handler holds no reference to the list.
    list.connect_row_selected(set_hints);
    fill("");

    // Takes the app at row `at`, closes the sheet, then gives the pick.
    let choose = {
        let (shown, done, sheet) = (shown.clone(), done.clone(), sheet.clone());
        Rc::new(move |at: i32| {
            let Ok(at) = usize::try_from(at) else { return };
            let Some(app) = shown.borrow().get(at).cloned() else {
                return;
            };
            sheet.close();
            done(&app);
        })
    };

    // At once, not after GTK's own short wait for a search, so Return never
    // takes a row the last letters have ruled out.
    entry.connect_changed({
        let fill = fill.clone();
        move |entry| fill(&entry.text())
    });
    entry.connect_activate({
        let (list, choose) = (list.clone(), choose.clone());
        move |_| choose(list.selected_row().map_or(0, |row| row.index()))
    });
    // Down from the search field goes into the list, on its first row.
    let down = gtk::EventControllerKey::new();
    down.set_propagation_phase(gtk::PropagationPhase::Capture);
    down.connect_key_pressed({
        let list = list.clone();
        move |_, keyval, _, _| {
            if keyval != gtk::gdk::Key::Down {
                return glib::Propagation::Proceed;
            }
            if let Some(row) = list.selected_row().or_else(|| list.row_at_index(0)) {
                row.grab_focus();
            }
            glib::Propagation::Stop
        }
    });
    entry.add_controller(down);
    list.connect_row_activated({
        let choose = choose.clone();
        move |_, row| choose(row.index())
    });

    // The rows reach a little past the title and the search, so their icons
    // line up with them; below, the list's end needs less room than words.
    let body = sheet::body(14);
    body.set_margin_start(body.margin_start() - PAST);
    body.set_margin_end(body.margin_end() - PAST);
    body.set_margin_bottom(body.margin_bottom() - PAST);
    for part in [top.upcast_ref::<gtk::Widget>(), entry.upcast_ref()] {
        part.set_margin_start(PAST);
        part.set_margin_end(PAST);
    }
    body.append(&top);
    body.append(&entry);
    body.append(&scroll);
    sheet.set_child(&body);
    sheet.present();
    entry.grab_focus();
}

/// One app's row in the picker: its icon, its name, and at its end the
/// `hint`, which only the selected row shows.
fn app_row(icons: &Icons, app: &App, hint: &str) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.update_property(&[gtk::accessible::Property::Label(&app.name)]);
    let line = gtk::Box::builder().spacing(15).build();
    let picture = app_icon(icons, app, PICKER_ICON);
    picture.set_valign(gtk::Align::Center);
    line.append(&picture);
    line.append(
        &gtk::Label::builder()
            .label(&app.name)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["edel-picker-name"])
            .build(),
    );
    line.append(
        &gtk::Label::builder()
            .label(hint)
            .valign(gtk::Align::Center)
            .visible(false)
            .css_classes(["edel-picker-hint"])
            .build(),
    );
    row.set_child(Some(&line));
    row
}

/// Shows the hint of the selected row alone, on the rows of `list`.
fn set_hints(list: &gtk::ListBox, selected: Option<&gtk::ListBoxRow>) {
    let mut at = 0;
    while let Some(row) = list.row_at_index(at) {
        let hint = row
            .child()
            .and_downcast::<gtk::Box>()
            .and_then(|line| line.last_child());
        if let Some(hint) = hint {
            hint.set_visible(selected == Some(&row));
        }
        at += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_add_picker_offers_the_installed_apps_not_listed_by_name_and_not_the_installer() {
        let dir = std::env::temp_dir().join(format!("edel-offered-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for id in ["org.example.Zed", "org.example.Ant", "org.example.Mid"] {
            std::fs::write(
                dir.join(format!("{id}.desktop")),
                format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id}\n"),
            )
            .unwrap();
        }
        // The stick's installer is an app of its own category: never offered.
        std::fs::write(
            dir.join("org.example.Installer.desktop"),
            "[Desktop Entry]\nType=Application\nName=Installer\nExec=install\nCategories=X-Edel-Install;\n",
        )
        .unwrap();
        let apps = apps::read_all(std::slice::from_ref(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        let list = ["org.example.Mid".to_string()];
        let ids: Vec<&str> = offered(&apps, &list)
            .iter()
            .map(|a| a.id.as_str())
            .collect();
        assert_eq!(
            ids,
            ["org.example.Ant", "org.example.Zed"],
            "by name, the listed one left out"
        );
        assert_eq!(offered(&apps, &[]).len(), 3, "the installer is left out");
    }
}

//! The app picker (M8.107): one small window that chooses an installed app,
//! shared by every page that asks for one, so each page looks and behaves
//! alike. It has a search field with the keyboard at once, filtered by the
//! launcher's own matching (`edel::apps::search`), and under it the apps as
//! rows with their icons. Also here: the icons the Apps page and the picker
//! draw, which every app row reads the same way.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;

use edel::app_icons::Icons;
use edel::apps::{self, App};
use edel::i18n::tr;
use edel::settings;

use crate::files::Files;
use crate::{icon, widgets};

/// The side of an app's icon in a list, in logical pixels: the Apps page's
/// list and the picker's rows draw it alike.
pub const LIST_ICON: i32 = 32;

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

/// Opens the picker over `near`'s window, titled `title`, with `apps` as
/// its rows. `done` gets the app a person picks, by a click, or Return on
/// the first or selected row; the window then closes. Escape closes it
/// without a pick.
pub fn pick(near: &gtk::Widget, title: &str, apps: Vec<App>, done: impl Fn(&App) + 'static) {
    eprintln!("edel-settings: app picker shown, {} apps", apps.len());
    let window = widgets::modal(near, title, 420, |b| b.css_classes(["edel"]));
    window.set_default_height(420);
    let icons = Rc::new(icons_now());
    let apps = Rc::new(apps);
    let done: Rc<dyn Fn(&App)> = Rc::new(done);
    let shown: Rc<RefCell<Vec<App>>> = Rc::new(RefCell::new(Vec::new()));

    let entry = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search apps"))
        .css_classes(["edel-entry"])
        .build();
    entry.update_property(&[gtk::accessible::Property::Label(tr("Search apps"))]);
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::Single)
        .css_classes(["edel-choices"])
        .build();
    let scroll = widgets::scrolled(&list);
    scroll.set_propagate_natural_height(false);
    scroll.set_vexpand(true);
    let none = gtk::Label::builder()
        .label(tr("No app matches"))
        .xalign(0.0)
        .visible(false)
        .css_classes(["edel-source"])
        .build();

    // Rebuilds the rows for what `query` finds, best first, and selects the
    // first of them.
    let fill: Rc<dyn Fn(&str)> = {
        let (list, shown, icons, none) = (list.clone(), shown.clone(), icons.clone(), none.clone());
        let apps = apps.clone();
        Rc::new(move |query: &str| {
            while let Some(child) = list.first_child() {
                list.remove(&child);
            }
            let found: Vec<App> = apps::search(&apps, query).into_iter().cloned().collect();
            for app in &found {
                list.append(&app_row(&icons, app));
            }
            none.set_visible(found.is_empty());
            if let Some(first) = list.row_at_index(0) {
                list.select_row(Some(&first));
            }
            *shown.borrow_mut() = found;
        })
    };
    fill("");

    // Takes the app at row `at`, then closes the window.
    let weak = window.downgrade();
    let choose = {
        let (shown, done) = (shown.clone(), done.clone());
        Rc::new(move |at: i32| {
            let Ok(at) = usize::try_from(at) else { return };
            let Some(app) = shown.borrow().get(at).cloned() else {
                return;
            };
            done(&app);
            if let Some(window) = weak.upgrade() {
                window.close();
            }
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
    // Escape closes from anywhere in the window, the search field included.
    let escape = gtk::EventControllerKey::new();
    escape.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = window.downgrade();
    escape.connect_key_pressed(move |_, keyval, _, _| {
        if keyval != gtk::gdk::Key::Escape {
            return glib::Propagation::Proceed;
        }
        if let Some(window) = weak.upgrade() {
            window.close();
        }
        glib::Propagation::Stop
    });
    window.add_controller(escape);

    let body = widgets::dialog_body(10);
    body.append(&entry);
    body.append(&scroll);
    body.append(&none);
    window.set_child(Some(&body));
    window.present();
    entry.grab_focus();
}

/// One app's row in the picker: its icon and its name, at least 44 px high.
fn app_row(icons: &Icons, app: &App) -> gtk::ListBoxRow {
    let row = gtk::ListBoxRow::new();
    row.set_size_request(-1, 44);
    row.update_property(&[gtk::accessible::Property::Label(&app.name)]);
    let line = gtk::Box::builder()
        .spacing(12)
        .margin_start(8)
        .margin_end(8)
        .build();
    let picture = app_icon(icons, app, LIST_ICON);
    picture.set_valign(gtk::Align::Center);
    line.append(&picture);
    line.append(
        &gtk::Label::builder()
            .label(&app.name)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(gtk::pango::EllipsizeMode::End)
            .css_classes(["edel-row-title"])
            .build(),
    );
    row.set_child(Some(&line));
    row
}

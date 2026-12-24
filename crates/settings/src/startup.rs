//! The Startup page (roadmap M6.10): the apps that start with the desktop,
//! `startup.apps`, each a desktop file id the desktop starts once it is on
//! screen, in the order listed. Each listed app has its icon, its name and
//! what it is, and a round close that removes it; Add app, in the title's
//! line, opens the app picker over the installed apps not in the list yet
//! (the installer is never offered). The whole list
//! is written each time, through `Files::choose_startup`, so the file equals
//! what `edel settings set` writes. The page follows the files while it is
//! open, as the Default apps page does.

use std::rc::Rc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::apps::{self, App};
use edel::i18n::{tr, trf};
use edel::settings::{PAGES, Source};

use crate::app_picker::{self, app_icon, icons_now};
use crate::files::{self, Files};
use crate::{actions, cmd, icon, rows, sheet, widgets};

/// The key this page changes.
const KEY: &str = "startup.apps";

/// The side of an app's icon in a listed row, in logical pixels.
const ROW_ICON: i32 = 40;

struct Ui {
    /// The installed apps, read once when the page opens.
    apps: Vec<App>,
    source: widgets::Source,
    /// The box the app rows are rebuilt in.
    group: gtk::Box,
    /// Add an app: opens the picker, insensitive when nothing is left.
    add: gtk::Button,
    problem: gtk::Label,
    /// Kept so the page follows the files while it is open.
    monitors: Vec<gio::FileMonitor>,
}

/// The installed apps that the list does not start yet, by name. The
/// installer is left out: it runs once on a stick, and never starts by itself.
fn offered<'a>(apps: &'a [App], list: &[String]) -> Vec<&'a App> {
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

/// Shows the list that applies: a row for each app, or the empty card when
/// the list is empty, and where the list comes from, with Add app's state.
/// Rebuilt from the files each time.
fn refresh(ui: &Rc<Ui>) {
    let files = Files::here();
    let list = files.startup();
    let source = files.source(KEY);
    ui.source
        .label
        .set_label(rows::note(&source, false).unwrap_or(""));
    ui.source.reset.set_visible(rows::resettable(&source));
    while let Some(child) = ui.group.first_child() {
        ui.group.remove(&child);
    }
    if list.is_empty() {
        ui.group.append(&empty_card());
    }
    let icons = icons_now();
    for id in &list {
        let row = app_row(ui, &icons, &list, id);
        ui.group.append(&row);
    }
    ui.add.set_sensitive(!offered(&ui.apps, &list).is_empty());
}

/// What shows when no app opens by itself: our Startup icon, a headline and
/// a line under it, centred in the card.
fn empty_card() -> gtk::Box {
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(6)
        .halign(gtk::Align::Center)
        .margin_top(36)
        .margin_bottom(36)
        .margin_start(16)
        .margin_end(16)
        .build();
    let picture = icon::image("page-startup", 32);
    picture.add_css_class("edel-empty-icon");
    picture.set_halign(gtk::Align::Center);
    let headline = gtk::Label::builder()
        .label(tr("Nothing opens by itself yet"))
        .justify(gtk::Justification::Center)
        .wrap(true)
        .css_classes(["edel-app-name"])
        .build();
    let line = gtk::Label::builder()
        .label(tr("Add an app and it is ready when you log in."))
        .justify(gtk::Justification::Center)
        .wrap(true)
        .css_classes(["edel-row-subtitle"])
        .build();
    card.append(&picture);
    card.append(&headline);
    card.append(&line);
    card
}

/// The row of one listed app: its icon, its name and, when it says what it
/// is, one line of that; or its id with a note and a generic icon when no
/// installed app has it. A round close removes it: the list is written
/// without it.
fn app_row(ui: &Rc<Ui>, icons: &edel::app_icons::Icons, list: &[String], id: &str) -> gtk::Box {
    let row = gtk::Box::builder()
        .spacing(16)
        .css_classes(["edel-row", "edel-startup-row"])
        .build();
    let (picture, name, about) = match ui.apps.iter().find(|app| app.id == id) {
        Some(app) => (
            app_icon(icons, app, ROW_ICON),
            app.name.clone(),
            app.about.clone(),
        ),
        None => (
            icon::image("app-generic", ROW_ICON),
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
    let title = gtk::Label::builder()
        .label(&name)
        .xalign(0.0)
        .wrap(true)
        .css_classes(["edel-app-name"])
        .build();
    words.append(&title);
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
    let rest: Vec<String> = list.iter().filter(|x| x.as_str() != id).cloned().collect();
    let weak = Rc::downgrade(ui);
    remove.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            write(&ui, rest.clone());
        }
    });
    row.append(&picture);
    row.append(&words);
    row.append(&remove);
    row
}

/// Opens the app picker over the installed apps the list does not start
/// yet; the app picked is written at the end of the list. The list is read
/// again when the pick is made, as the files may have changed meanwhile.
fn add_app(ui: &Rc<Ui>, near: &gtk::Button) {
    let list = Files::here().startup();
    let apps: Vec<App> = offered(&ui.apps, &list).into_iter().cloned().collect();
    let weak = Rc::downgrade(ui);
    app_picker::pick(
        near.upcast_ref(),
        tr("Add an app"),
        tr("Enter to add"),
        apps,
        move |app| {
            let Some(ui) = weak.upgrade() else { return };
            let mut next = Files::here().startup();
            next.push(app.id.clone());
            write(&ui, next);
        },
    );
}

/// Writes the whole list (M6.10), and says so for CI: `edel-settings:
/// startup apps WRITTEN`, or `taken out` when the file no longer holds the
/// key, as the list it would give is the machine's or none.
fn write(ui: &Rc<Ui>, list: Vec<String>) {
    let result = Files::here().choose_startup(&list);
    if result.is_ok() {
        let written = matches!(Files::here().source(KEY), Source::Person(_));
        if written {
            eprintln!("edel-settings: startup apps WRITTEN");
        } else {
            eprintln!("edel-settings: startup apps taken out");
        }
    }
    report(ui, result);
    later(ui);
}

/// Takes the key out of the person's file (Reset).
fn reset(ui: &Rc<Ui>) {
    let result = Files::here().set(KEY, None);
    if result.is_ok() {
        eprintln!("edel-settings: startup apps taken out");
    }
    report(ui, result);
    later(ui);
}

/// Shows why the list was not written, or takes an old message away.
fn report(ui: &Ui, result: Result<(), String>) {
    match result {
        Ok(()) => ui.problem.set_visible(false),
        Err(e) => {
            ui.problem.set_label(&e);
            ui.problem.set_visible(true);
        }
    }
}

/// Shows the list again once the callback that asked for it has returned:
/// the rows it replaces are the ones answering the click.
fn later(ui: &Rc<Ui>) {
    let weak = Rc::downgrade(ui);
    glib::idle_add_local_once(move || {
        if let Some(ui) = weak.upgrade() {
            refresh(&ui);
        }
    });
}

/// The settings files this page follows: the machine's and the person's.
fn monitors() -> Vec<gio::FileMonitor> {
    let files = Files::here();
    std::iter::once(&files.machine)
        .chain(files.person.as_ref())
        .filter_map(crate::saved::monitor)
        .collect()
}

pub fn page() -> gtk::Widget {
    let title = PAGES
        .iter()
        .find(|p| p.section == "startup")
        .map_or("", |p| p.title);
    // A sentence of its own, as every page has: the page table's `about`
    // is a lower-case phrase for `edel settings` lists.
    // Add app sits in the title's line, with the plus icon before its words.
    let add = sheet::button(tr("Add app"), true);
    let plus = gtk::Box::builder().spacing(8).build();
    plus.append(&icon::image("plus", 12));
    plus.append(&gtk::Label::new(Some(tr("Add app"))));
    add.set_child(Some(&plus));
    add.update_property(&[gtk::accessible::Property::Label(tr("Add app"))]);
    let (page, content, problem) = widgets::page_with(
        tr(title),
        tr("Apps that open by themselves after you log in."),
        Some(&add),
    );
    let group = widgets::group(&content);
    group.set_margin_top(22);
    let source = widgets::source();
    source.label.set_xalign(0.0);
    let source_line = gtk::Box::builder()
        .spacing(6)
        .halign(gtk::Align::Start)
        .margin_top(10)
        .margin_start(4)
        .build();
    source_line.append(&source.label);
    source_line.append(&source.reset);
    source_line.append(&source.copy);
    content.append(&source_line);
    let ui = Rc::new(Ui {
        apps: apps::read_all(&apps::dirs()),
        source,
        group,
        problem,
        add: add.clone(),
        monitors: monitors(),
    });
    refresh(&ui);
    for monitor in &ui.monitors {
        let weak = Rc::downgrade(&ui);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(ui) = weak.upgrade() {
                refresh(&ui);
            }
        });
    }
    let weak = Rc::downgrade(&ui);
    add.connect_clicked(move |button| {
        if let Some(ui) = weak.upgrade() {
            add_app(&ui, button);
        }
    });
    let weak = Rc::downgrade(&ui);
    ui.source.reset.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            reset(&ui);
        }
    });
    ui.source.copy.connect_clicked(move |button| {
        // The line that gives the list as it applies now, or the reset when
        // none is set.
        let list = Files::here().startup();
        let line = if list.is_empty() {
            format!("{} {KEY}", cmd::line(actions::RESET.args))
        } else {
            rows::command(&[(KEY, files::list_text(&list))])
        };
        button.clipboard().set_text(&line);
        widgets::copied(button);
    });
    // The page's state lives as long as the page does: its callbacks hold
    // only weak references.
    let keep = ui.clone();
    page.connect_destroy(move |_| {
        let _ = &keep;
    });
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_add_picker_offers_the_installed_apps_not_listed_by_name_and_not_the_installer() {
        let dir = std::env::temp_dir().join(format!("edel-startup-offers-{}", std::process::id()));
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

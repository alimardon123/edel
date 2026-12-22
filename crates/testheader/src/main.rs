//! edel-testheader (CI only, roadmap M6.16): one GTK 4 window titled
//! headerbar with a header bar of its own, as GTK and libadwaita apps draw
//! theirs. It prints one line each time its header bar is laid out anew,
//! for desktop-test's own-bars case: `headerbar layout LAYOUT close X+Y+WxH
//! icon PATH`, the decoration layout GTK took from the settings portal, the
//! close button's place in logical pixels from the window's corner, and the
//! file GTK draws the close glyph from. Only CI's images ship it.
//!
//! With `--adw` (M6.18) it is a second mode: one libadwaita window titled
//! adwaita, with an adw::HeaderBar in an adw::ToolbarView, as libadwaita
//! apps draw theirs. It prints `adwaita contrast high` or `adwaita contrast
//! normal` at its start and whenever libadwaita's high contrast changes, for
//! own-bars' check that high contrast reaches an open libadwaita app.
//!
//! With `--menu` (2026-12-11) it is a third mode: one GTK 4 window titled
//! menu, with a menu button in its header bar, as apps open their menus.
//! It prints `menu button X+Y+WxH` once laid out (the button's place from
//! the window's corner), `menu shown` when its menu is on the screen
//! and `menu closed` when it goes, for own-bars' check that a click opens
//! an app's menu and a click elsewhere closes it.
//!
//! With `--dialog` (M8.74) it is a fourth mode: one window titled parent,
//! and a modal dialog titled dialog transient for it, as an app's Save As
//! is. It prints `dialog shown` when the dialog maps, for the case that
//! checks the shell's window list leaves a dialog out and that activating
//! its parent brings it forward.
//!
//! With `--fixed` (M8.54) it is a fifth mode: one window titled fixed, 320
//! by 200 and not resizable, so its minimum size is its maximum, for the
//! case that checks tiling never stretches such a window.
//!
//! With `--drag` (M8.59) it is a sixth mode: one window titled drag whose
//! whole area is a drag source of the text `edel drag`, its icon a 64 by
//! 64 square of #cc3366, printing `drag begun` when a drag starts, for the
//! case that checks the compositor draws what is dragged.

use std::cell::RefCell;

use adw::prelude::*;

fn main() -> gtk::glib::ExitCode {
    if std::env::args().any(|a| a == "--adw") {
        return adw_main();
    }
    if std::env::args().any(|a| a == "--menu") {
        return menu_main();
    }
    if std::env::args().any(|a| a == "--dialog") {
        return dialog_main();
    }
    if std::env::args().any(|a| a == "--fixed") {
        return fixed_main();
    }
    if std::env::args().any(|a| a == "--drag") {
        return drag_main();
    }
    let app = gtk::Application::builder()
        .application_id("org.edel.TestHeader")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(window);
    app.run_with_args::<&str>(&[])
}

/// The `--adw` mode (M6.18): the libadwaita window, run as its own
/// application.
fn adw_main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder()
        .application_id("org.edel.TestHeaderAdw")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(adw_window);
    app.run_with_args::<&str>(&[])
}

/// The `--menu` mode: the window with a menu button, run as its own
/// application.
fn menu_main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.edel.TestHeaderMenu")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(menu_window);
    app.run_with_args::<&str>(&[])
}

/// The `--dialog` mode (M8.74): the window and its dialog, run as their own
/// application.
fn dialog_main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.edel.TestHeaderDialog")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(dialog_window);
    app.run_with_args::<&str>(&[])
}

/// The `--fixed` mode (M8.54): one window that cannot be resized, run as
/// its own application.
fn fixed_main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.edel.TestHeaderFixed")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(|app| {
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("fixed")
            .default_width(320)
            .default_height(200)
            .resizable(false)
            .build();
        window.set_child(Some(&gtk::Label::new(Some("fixed"))));
        window.present();
    });
    app.run_with_args::<&str>(&[])
}

/// The `--drag` mode (M8.59): a window to drag text from, with an icon
/// the screen shows plainly.
fn drag_main() -> gtk::glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id("org.edel.TestHeaderDrag")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.connect_activate(|app| {
        let label = gtk::Label::new(Some("drag me"));
        label.set_hexpand(true);
        label.set_vexpand(true);
        let source = gtk::DragSource::new();
        source.set_content(Some(&gtk::gdk::ContentProvider::for_value(
            &"edel drag".to_value(),
        )));
        source.connect_drag_begin(|source, _| {
            let icon = gtk::gdk::RGBA::new(0.8, 0.2, 0.4, 1.0);
            let square = gtk::Snapshot::new();
            square.append_color(&icon, &gtk::graphene::Rect::new(0.0, 0.0, 64.0, 64.0));
            if let Some(paintable) =
                square.to_paintable(Some(&gtk::graphene::Size::new(64.0, 64.0)))
            {
                source.set_icon(Some(&paintable), 8, 8);
            }
            say("drag begun");
        });
        label.add_controller(source);
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("drag")
            .default_width(300)
            .default_height(200)
            .build();
        window.set_child(Some(&label));
        window.present();
    });
    app.run_with_args::<&str>(&[])
}

/// The window titled parent, and a modal dialog titled dialog, transient
/// for it, 240 by 120; the dialog reports `dialog shown` when it maps.
fn dialog_window(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("parent")
        .default_width(480)
        .default_height(300)
        .build();
    window.set_child(Some(&gtk::Label::new(Some("parent"))));
    window.present();
    let dialog = gtk::Window::builder()
        .application(app)
        .title("dialog")
        .default_width(240)
        .default_height(120)
        .transient_for(&window)
        .modal(true)
        .build();
    dialog.set_child(Some(&gtk::Label::new(Some("dialog"))));
    dialog.connect_map(|_| say("dialog shown"));
    dialog.present();
}

/// The window titled menu: a header bar with a menu button whose popover
/// holds one label, reporting the button's place once and the popover each
/// time it shows or goes.
fn menu_window(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("menu")
        .default_width(480)
        .default_height(300)
        .build();
    let popover = gtk::Popover::builder()
        .child(&gtk::Label::new(Some("a menu")))
        .build();
    popover.connect_map(|_| say("menu shown"));
    popover.connect_closed(|_| say("menu closed"));
    let button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .popover(&popover)
        .build();
    let bar = gtk::HeaderBar::new();
    bar.pack_start(&button);
    window.set_titlebar(Some(&bar));
    window.set_child(Some(&gtk::Label::new(Some("menu"))));
    window.present();
    let last = RefCell::new(String::new());
    window.add_tick_callback(move |window, _| {
        let Some(r) = button.compute_bounds(window).filter(|_| window.is_mapped()) else {
            return gtk::glib::ControlFlow::Continue;
        };
        let text = format!(
            "menu button {}+{}+{}x{}",
            r.x().round() as i32,
            r.y().round() as i32,
            r.width().round() as i32,
            r.height().round() as i32
        );
        if last.replace(text.clone()) != text {
            return gtk::glib::ControlFlow::Continue;
        }
        say(&text);
        gtk::glib::ControlFlow::Break
    });
}

/// Prints `line` and flushes, so CI reads it at once.
fn say(line: &str) {
    println!("{line}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

/// The libadwaita window: a header bar in a toolbar view, drawn raised so
/// the bar has a background of its own (a flat bar shows the window's), and
/// one label; it reports the high contrast it has each time that changes.
fn adw_window(app: &adw::Application) {
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("adwaita")
        .default_width(480)
        .default_height(200)
        .build();
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_top_bar_style(adw::ToolbarStyle::Raised);
    toolbar.set_content(Some(&gtk::Label::new(Some("libadwaita"))));
    window.set_content(Some(&toolbar));
    window.present();
    print_contrast();
    adw::StyleManager::default().connect_high_contrast_notify(|_| print_contrast());
}

/// Prints the high contrast libadwaita has, as `adwaita contrast high` or
/// `adwaita contrast normal`, and flushes, so CI reads it at once.
fn print_contrast() {
    let high = adw::StyleManager::default().is_high_contrast();
    println!("adwaita contrast {}", if high { "high" } else { "normal" });
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

/// The window: a header bar of its own, one label, and a report of the
/// header bar's layout each time GTK takes a new decoration layout from the
/// settings portal.
fn window(app: &gtk::Application) {
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("headerbar")
        .default_width(480)
        .default_height(200)
        .build();
    window.set_titlebar(Some(&gtk::HeaderBar::new()));
    window.set_child(Some(&gtk::Label::new(Some("header bar"))));
    window.present();
    report(&window);
    let weak = window.downgrade();
    if let Some(settings) = gtk::Settings::default() {
        settings.connect_gtk_decoration_layout_notify(move |_| {
            if let Some(window) = weak.upgrade() {
                report(&window);
            }
        });
    }
}

/// Prints the header bar's line once two frames in a row compute the same
/// text, so GTK's laying out has finished. Waits while the window is not
/// mapped.
fn report(window: &gtk::ApplicationWindow) {
    let last = RefCell::new(String::new());
    window.add_tick_callback(move |window, _| {
        if !window.is_mapped() {
            return gtk::glib::ControlFlow::Continue;
        }
        let text = line(window);
        if last.replace(text.clone()) != text {
            return gtk::glib::ControlFlow::Continue;
        }
        println!("{text}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
        gtk::glib::ControlFlow::Break
    });
}

/// The line CI reads: the decoration layout, the close button's place and
/// the file of the close glyph, each `none` when there is none.
fn line(window: &gtk::ApplicationWindow) -> String {
    let layout = gtk::Settings::default()
        .and_then(|settings| settings.gtk_decoration_layout())
        .map_or_else(|| "none".to_string(), |layout| layout.to_string());
    let close = find_close(window.upcast_ref())
        .and_then(|button| button.compute_bounds(window))
        .map_or_else(
            || "none".to_string(),
            |r| {
                format!(
                    "{}+{}+{}x{}",
                    r.x().round() as i32,
                    r.y().round() as i32,
                    r.width().round() as i32,
                    r.height().round() as i32
                )
            },
        );
    let display = gtk::prelude::WidgetExt::display(window);
    let icon = gtk::IconTheme::for_display(&display)
        .lookup_icon(
            "window-close-symbolic",
            &[],
            16,
            1,
            gtk::TextDirection::Ltr,
            gtk::IconLookupFlags::empty(),
        )
        .file()
        .and_then(|file| file.path())
        .map_or_else(|| "none".to_string(), |path| path.display().to_string());
    format!("headerbar layout {layout} close {close} icon {icon}")
}

/// The first widget under `widget`, depth first, that has the CSS class
/// `close`: the header bar's close button.
fn find_close(widget: &gtk::Widget) -> Option<gtk::Widget> {
    if widget.has_css_class("close") {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(found) = find_close(&current) {
            return Some(found);
        }
        child = current.next_sibling();
    }
    None
}

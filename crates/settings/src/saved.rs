//! What Settings saves goes to the disk away from its window
//! (`edel::saving`, 2026-12-24): a switch or a slider moves at once, however
//! long a busy USB stick takes. When a change could not be saved after all,
//! every page reads the settings files again, so what was changed goes back
//! to what is saved, and the page on screen says why.

use std::cell::RefCell;
use std::path::Path;

use gtk::prelude::*;
use gtk::{gio, glib};

thread_local! {
    /// The settings files' monitors the pages hold, and the pages' lines for
    /// problems.
    static MONITORS: RefCell<Vec<glib::WeakRef<gio::FileMonitor>>> = const { RefCell::new(Vec::new()) };
    static PROBLEMS: RefCell<Vec<glib::WeakRef<gtk::Label>>> = const { RefCell::new(Vec::new()) };
}

/// Saves away from the window from now on.
pub fn start() {
    edel::files::flush_behind();
    edel::saving::start(|path, why| {
        let why = crate::files::not_saved(path, &why);
        eprintln!("edel-settings: not saved: {why}");
        glib::MainContext::default().invoke(move || go_back(&why));
    });
}

/// A monitor of the settings file at `path`, told too when a change to it
/// was not saved; none when it cannot be watched.
pub fn monitor(path: impl AsRef<Path>) -> Option<gio::FileMonitor> {
    let monitor = gio::File::for_path(path)
        .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        .ok()?;
    MONITORS.with_borrow_mut(|all| {
        all.retain(|old| old.upgrade().is_some());
        all.push(monitor.downgrade());
    });
    Some(monitor)
}

/// Has `problem`, a page's line for problems, say what was not saved.
pub fn say_in(problem: &gtk::Label) {
    PROBLEMS.with_borrow_mut(|all| {
        all.retain(|old| old.upgrade().is_some());
        all.push(problem.downgrade());
    });
}

fn go_back(why: &str) {
    let monitors = MONITORS.with_borrow(Clone::clone);
    let nothing = gio::File::for_path("");
    for monitor in monitors.iter().filter_map(glib::WeakRef::upgrade) {
        monitor.emit_event(&nothing, None::<&gio::File>, gio::FileMonitorEvent::Changed);
    }
    let problems = PROBLEMS.with_borrow(Clone::clone);
    for problem in problems.iter().filter_map(glib::WeakRef::upgrade) {
        if problem.parent().is_some_and(|page| page.is_mapped()) {
            problem.set_label(why);
            problem.set_visible(true);
        }
    }
}

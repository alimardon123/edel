//! The sheet: every small window of Settings (M8.112), drawn inside the
//! Settings window over its dimmed page, so a question looks like a part of
//! the page that asked it and not like a second window with a title bar of
//! its own. The Startup page's Add app, the Shortcuts page's Change, the
//! password questions (`ask.rs`), the yes or no questions, the names and
//! Add theme (`widgets.rs`, `themes.rs`) are all this one sheet, so one
//! change here changes them all.
//!
//! libadwaita has a dialog of this kind, but only in its own window, which
//! draws its own title bar instead of the compositor's (ADR-004's own look
//! decision), so this is a small one of our own: a layer in the
//! `gtk::Overlay` the window holds ([`host`]). While a sheet shows, the page
//! under it takes neither the keyboard nor the mouse and is hidden from
//! screen readers; Escape closes the sheet on top, and the keyboard goes
//! back where it was. CI reads `edel-settings: sheet open TITLE at X+Y+WxH`
//! (in the window) and `edel-settings: sheet closed TITLE`.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::{Rc, Weak};

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use crate::widgets;

/// The room a sheet leaves to the window's edges at least, and inside its
/// own, in logical pixels.
const MARGIN: i32 = 16;
const INSIDE: i32 = 24;

thread_local! {
    /// The sheets that show, the one opened last at the end.
    static SHOWN: RefCell<Vec<Weak<Inner>>> = const { RefCell::new(Vec::new()) };
    /// The keys now down, by their code: a key held while a sheet opens
    /// repeats into it, which would press its button or pick its first row.
    static DOWN: RefCell<HashSet<u32>> = RefCell::default();
}

/// Follows which keys are down in `window`, for the sheets it will show.
pub fn watch_keys(window: &gtk::Window) {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    keys.connect_key_pressed(|_, _, code, _| {
        DOWN.with_borrow_mut(|down| down.insert(code));
        glib::Propagation::Proceed
    });
    keys.connect_key_released(|_, _, code, _| {
        DOWN.with_borrow_mut(|down| down.remove(&code));
    });
    window.add_controller(keys);
    window.connect_is_active_notify(|window| {
        if !window.is_active() {
            DOWN.with_borrow_mut(HashSet::clear);
        }
    });
}

/// The window's one child: `page` with room for sheets over it.
pub fn host(page: &impl IsA<gtk::Widget>) -> gtk::Overlay {
    gtk::Overlay::builder().child(page).build()
}

/// Whether a sheet shows in `window`, for a shortcut that acts on the page.
pub fn shown_in(window: &gtk::Window) -> bool {
    top(window).is_some()
}

fn host_of(window: &gtk::Window) -> Option<gtk::Overlay> {
    window.child().and_downcast::<gtk::Overlay>()
}

/// The sheet on top in `window`, none when no sheet shows.
fn top(window: &gtk::Window) -> Option<Sheet> {
    SHOWN.with_borrow(|shown| {
        shown
            .iter()
            .rev()
            .filter_map(Weak::upgrade)
            .find(|sheet| sheet.window.upgrade().as_ref() == Some(window))
            .map(Sheet)
    })
}

/// Gives the keyboard, the mouse, Return's button and the screen reader to
/// the sheet on top alone, or back to the page when none shows.
fn follow(window: &gtk::Window) {
    let Some(host) = host_of(window) else { return };
    let top = top(window);
    let live = match &top {
        Some(top) => Some(top.0.layer.clone().upcast()),
        None => host.child(),
    };
    let mut next = host.first_child();
    while let Some(child) = next {
        next = child.next_sibling();
        let live = live.as_ref() == Some(&child);
        child.set_can_focus(live);
        child.set_can_target(live);
        child.update_state(&[gtk::accessible::State::Hidden(!live)]);
    }
    let default = top.and_then(|top| top.0.default.borrow().clone());
    window.set_default_widget(default.as_ref());
}

type Closed = Box<dyn FnOnce()>;
type Pressed = Box<dyn Fn(&str, u32, gdk::ModifierType) -> glib::Propagation>;
type Released = Box<dyn Fn(&str, u32, gdk::ModifierType)>;

struct Inner {
    title: String,
    window: glib::WeakRef<gtk::Window>,
    layer: gtk::Box,
    /// Holds the content; it scrolls where the window is lower than it.
    scroll: gtk::ScrolledWindow,
    /// What had the keyboard before the sheet took it.
    before: glib::WeakRef<gtk::Widget>,
    /// The keys, listened to on the window, so they are heard whichever of
    /// the sheet's controls has the keyboard, or none; and the window's own
    /// closing, which closes the sheet.
    keys: RefCell<Vec<gtk::EventControllerKey>>,
    closing: RefCell<Option<glib::SignalHandlerId>>,
    /// What a sheet that reads keys itself does with them ([`Sheet::hear`]).
    heard: RefCell<Option<Rc<(Pressed, Released)>>>,
    /// The keys that were down when the sheet opened, until each is let go.
    stale: RefCell<HashSet<u32>>,
    default: RefCell<Option<gtk::Widget>>,
    closed: RefCell<Vec<Closed>>,
    gone: Cell<bool>,
}

/// One sheet; clones are the same sheet.
#[derive(Clone)]
pub struct Sheet(Rc<Inner>);

impl Sheet {
    /// A sheet over `near`'s window, `width` wide or as wide as the window
    /// leaves it, not shown yet. `title` names it for a screen reader and in
    /// the log; what people see is the content's ([`head`]).
    pub fn new(near: &gtk::Widget, title: &str, width: i32, role: gtk::AccessibleRole) -> Sheet {
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .build();
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .accessible_role(role)
            .overflow(gtk::Overflow::Hidden)
            .focusable(true)
            .css_classes(["edel-sheet"])
            .build();
        card.update_property(&[
            gtk::accessible::Property::Label(title),
            gtk::accessible::Property::Modal(true),
        ]);
        card.append(&scroll);
        let clamp = adw::Clamp::builder()
            .maximum_size(width)
            .tightening_threshold(width)
            .child(&card)
            .hexpand(true)
            .vexpand(true)
            .valign(gtk::Align::Center)
            .margin_top(MARGIN)
            .margin_bottom(MARGIN)
            .margin_start(MARGIN)
            .margin_end(MARGIN)
            .build();
        let layer = gtk::Box::builder().css_classes(["edel-veil"]).build();
        layer.append(&clamp);
        // A question that comes after its page was left, such as a phone's
        // pairing code, shows in the window the person is in.
        let window = near.root().and_downcast::<gtk::Window>().or_else(|| {
            gio::Application::default()
                .and_downcast::<gtk::Application>()
                .and_then(|app| app.active_window())
        });
        let before = window.as_ref().and_then(gtk::prelude::GtkWindowExt::focus);
        Sheet(Rc::new(Inner {
            title: title.to_string(),
            window: window.map(|w| w.downgrade()).unwrap_or_default(),
            layer,
            scroll,
            before: before.map(|w| w.downgrade()).unwrap_or_default(),
            keys: RefCell::default(),
            closing: RefCell::default(),
            heard: RefCell::default(),
            stale: RefCell::default(),
            default: RefCell::default(),
            closed: RefCell::default(),
            gone: Cell::new(false),
        }))
    }

    /// The Settings window the sheet lies in.
    pub fn window(&self) -> Option<gtk::Window> {
        self.0.window.upgrade()
    }

    pub fn set_child(&self, content: &impl IsA<gtk::Widget>) {
        self.0.scroll.set_child(Some(content));
    }

    /// What Return presses from an entry or no button.
    pub fn set_default(&self, button: &impl IsA<gtk::Widget>) {
        *self.0.default.borrow_mut() = Some(button.clone().upcast());
    }

    /// Gives every key to `pressed` and `released` before the sheet's
    /// controls, by its name, its code and what is held, while the sheet is
    /// on top; `Proceed` lets the key go on to the controls and Escape.
    pub fn hear(
        &self,
        pressed: impl Fn(&str, u32, gdk::ModifierType) -> glib::Propagation + 'static,
        released: impl Fn(&str, u32, gdk::ModifierType) + 'static,
    ) {
        *self.0.heard.borrow_mut() = Some(Rc::new((Box::new(pressed), Box::new(released))));
    }

    /// Says `words` with the sheet's name in a screen reader.
    pub fn describe(&self, words: &str) {
        if let Some(card) = self.0.scroll.parent() {
            card.update_property(&[gtk::accessible::Property::Description(words)]);
        }
    }

    /// Runs `done` once when the sheet closes, however it does.
    pub fn on_closed(&self, done: impl FnOnce() + 'static) {
        self.0.closed.borrow_mut().push(Box::new(done));
    }

    /// Shows the sheet on top, with the keyboard, again after
    /// [`Sheet::aside`] too. With no window left to show it in, it closes.
    pub fn present(&self) {
        let inner = &self.0;
        if inner.gone.get() {
            return;
        }
        let Some((window, host)) = self.window().and_then(|w| host_of(&w).map(|h| (w, h))) else {
            eprintln!("edel-settings: no window to show {} in", inner.title);
            self.close();
            return;
        };
        if inner.keys.borrow().is_empty() {
            self.listen(&window);
        }
        if inner.layer.parent().is_some() {
            host.remove_overlay(&inner.layer);
        }
        self.unlist();
        SHOWN.with_borrow_mut(|shown| shown.push(Rc::downgrade(inner)));
        *inner.stale.borrow_mut() = DOWN.with_borrow(HashSet::clone);
        host.add_overlay(&inner.layer);
        inner.layer.set_visible(true);
        follow(&window);
        gtk::prelude::GtkWindowExt::set_focus(&window, gtk::Widget::NONE);
        if let Some(card) = inner.scroll.parent() {
            card.grab_focus();
        }
        self.log_place(&window);
    }

    /// Listens to the window: its keys, and its own closing.
    fn listen(&self, window: &gtk::Window) {
        // Escape after the sheet's controls, as an entry's own menu comes
        // first; the rest before them.
        let escape = gtk::EventControllerKey::new();
        let weak = Rc::downgrade(&self.0);
        escape.connect_key_pressed(move |_, key, _, _| {
            match weak.upgrade().map(Sheet).filter(Sheet::on_top) {
                Some(sheet) if key == gdk::Key::Escape => {
                    sheet.close();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        let first = gtk::EventControllerKey::new();
        first.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = Rc::downgrade(&self.0);
        first.connect_key_pressed(move |_, key, code, held| {
            DOWN.with_borrow_mut(|down| down.insert(code));
            let Some(sheet) = weak.upgrade().map(Sheet).filter(Sheet::on_top) else {
                return glib::Propagation::Proceed;
            };
            if sheet.0.stale.borrow().contains(&code) {
                return glib::Propagation::Stop;
            }
            let heard = sheet.0.heard.borrow().clone();
            match heard {
                Some(heard) => (heard.0)(key.name().as_deref().unwrap_or(""), code, held),
                None => glib::Propagation::Proceed,
            }
        });
        let weak = Rc::downgrade(&self.0);
        first.connect_key_released(move |_, key, code, held| {
            // What hears the key may close the sheet, and then the window's
            // own controller (`watch_keys`) never hears it was let go.
            DOWN.with_borrow_mut(|down| down.remove(&code));
            let Some(sheet) = weak.upgrade().map(Sheet) else {
                return;
            };
            if sheet.0.stale.borrow_mut().remove(&code) || !sheet.on_top() {
                return;
            }
            let heard = sheet.0.heard.borrow().clone();
            if let Some(heard) = heard {
                (heard.1)(key.name().as_deref().unwrap_or(""), code, held);
            }
        });
        for keys in [escape, first] {
            window.add_controller(keys.clone());
            self.0.keys.borrow_mut().push(keys);
        }
        let weak = Rc::downgrade(&self.0);
        let closing = window.connect_close_request(move |_| {
            if let Some(sheet) = weak.upgrade().map(Sheet) {
                sheet.close();
            }
            glib::Propagation::Proceed
        });
        *self.0.closing.borrow_mut() = Some(closing);
    }

    fn on_top(&self) -> bool {
        self.window()
            .and_then(|window| top(&window))
            .is_some_and(|top| Rc::ptr_eq(&top.0, &self.0))
    }

    /// Takes the sheet out of those that show; whether it was one.
    fn unlist(&self) -> bool {
        SHOWN.with_borrow_mut(|shown| {
            let before = shown.len();
            shown.retain(|other| other.upgrade().is_some_and(|o| !Rc::ptr_eq(&o, &self.0)));
            shown.len() < before
        })
    }

    /// Steps out of the way without closing, while a long command runs.
    pub fn aside(&self) {
        if self.unlist() {
            self.0.layer.set_visible(false);
            self.leave();
        }
    }

    /// Closes the sheet, once.
    pub fn close(&self) {
        let inner = &self.0;
        if inner.gone.replace(true) {
            return;
        }
        let shown = self.unlist();
        if let Some(window) = self.window() {
            for keys in inner.keys.borrow_mut().drain(..) {
                window.remove_controller(&keys);
            }
            if let Some(closing) = inner.closing.borrow_mut().take() {
                window.disconnect(closing);
            }
            if let Some(host) = host_of(&window).filter(|_| inner.layer.parent().is_some()) {
                host.remove_overlay(&inner.layer);
            }
        }
        // The content's callbacks hold the sheet; without it they go too.
        inner.default.borrow_mut().take();
        inner.heard.borrow_mut().take();
        inner.scroll.set_child(gtk::Widget::NONE);
        if shown {
            self.leave();
        }
        let closed = std::mem::take(&mut *inner.closed.borrow_mut());
        for done in closed {
            done();
        }
    }

    /// Gives the window back to what is under the sheet.
    fn leave(&self) {
        eprintln!("edel-settings: sheet closed {}", self.0.title);
        let Some(window) = self.window() else { return };
        follow(&window);
        // Back to the page's control, or to the sheet now on top.
        let back = match top(&window) {
            Some(top) => top.0.scroll.parent(),
            None => self.0.before.upgrade().filter(|w| w.is_mapped()),
        };
        if let Some(back) = back {
            back.grab_focus();
        }
    }

    /// Logs where the sheet lies once two frames agree, for CI.
    fn log_place(&self, window: &gtk::Window) {
        let (window, title) = (window.downgrade(), self.0.title.clone());
        let last = RefCell::new(String::new());
        let Some(card) = self.0.scroll.parent() else {
            return;
        };
        card.add_tick_callback(move |card, _| {
            let Some(window) = window.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let place = widgets::place(card.compute_bounds(&window));
            if card.height() > 0 && *last.borrow() == place {
                eprintln!("edel-settings: sheet open {title} at {place}");
                return glib::ControlFlow::Break;
            }
            *last.borrow_mut() = place;
            glib::ControlFlow::Continue
        });
    }
}

/// A sheet's content: a column of its parts, `spacing` apart.
pub fn body(spacing: i32) -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(spacing)
        .margin_top(INSIDE)
        .margin_bottom(INSIDE)
        .margin_start(INSIDE)
        .margin_end(INSIDE)
        .build()
}

/// The middle of a sheet's head: what it asks, large, and a line under it.
/// Gives the box and the line, which a sheet may change.
pub fn head(title: &str, under: &str) -> (gtk::Box, gtk::Label) {
    let head = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .build();
    let line = |words: &str, class: &str| {
        gtk::Label::builder()
            .label(words)
            .wrap(true)
            .justify(gtk::Justification::Center)
            .css_classes([class])
            .build()
    };
    head.append(&line(title, "edel-sheet-title"));
    let under_line = line(under, "edel-sheet-under");
    under_line.set_visible(!under.is_empty());
    head.append(&under_line);
    (head, under_line)
}

/// A sheet's button: a pill, in the accent for the one that acts.
pub fn button(label: &str, main: bool) -> gtk::Button {
    let button = gtk::Button::builder()
        .label(label)
        .can_shrink(true)
        .css_classes(["edel-pill"])
        .build();
    if main {
        button.add_css_class("edel-pill-main");
    }
    button
}

/// The page's Add pill in a title's line, with the plus icon before its
/// words: Startup's Add app and Shortcuts' Add shortcut.
pub fn add_button(words: &str) -> gtk::Button {
    let add = button(words, true);
    let plus = gtk::Box::builder().spacing(8).build();
    plus.append(&crate::icon::image("plus", 12));
    plus.append(&gtk::Label::new(Some(words)));
    add.set_child(Some(&plus));
    add.update_property(&[gtk::accessible::Property::Label(words)]);
    add
}

/// A sheet's buttons, side by side, each as wide as the others.
pub fn buttons(buttons: &[&gtk::Button]) -> gtk::Box {
    let row = gtk::Box::builder()
        .spacing(10)
        .homogeneous(true)
        .margin_top(6)
        .build();
    for button in buttons {
        button.set_hexpand(true);
        row.append(*button);
    }
    row
}

/// A small round button with one of our icons, such as a sheet's or a row's
/// close; `words` is its tip and what a screen reader says.
pub fn round(icon: &str, words: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&crate::icon::image(icon, 12))
        .tooltip_text(words)
        .valign(gtk::Align::Center)
        .css_classes(["edel-round"])
        .build();
    button.update_property(&[gtk::accessible::Property::Label(words)]);
    button
}

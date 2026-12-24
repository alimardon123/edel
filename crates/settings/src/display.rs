//! The Displays page (M5.7a): the screens side by side in a picture drawn
//! from the tokens, and for each screen its resolution, scale, position
//! and whether it is on. Each choice is one line of the person's settings
//! file, `displays.NAME.KEY`, which the compositor follows at once, and
//! each row says where its value comes from, with Reset for the person's
//! own choice and Copy as command (ADR-008).
//!
//! The screens are what the compositor reports in the state file and what
//! the files' `[displays]` add (`screens::list`), read again whenever
//! either changes; nothing here assumes how many screens there are or
//! that they are all plugged into this machine (ADR-011, M7.10d). A
//! screen's own default (the size it prefers, the scale the compositor
//! worked out from its size) is taken out of the file rather than written,
//! and the last screen that is on cannot be turned off: its switch is faded
//! and says why.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::i18n::{n_, tr, trf};

use crate::files::Files;
use crate::screens::{self, Screen, Step};
use crate::style::Theme;
use crate::{preview, rows, widgets};

const INTRO: &str = n_("Each screen's size, scale and place.");

/// The page's own state, so every change shows everywhere on it.
struct Ui {
    /// What the picture draws and the rows show.
    shown: Rc<RefCell<Vec<Screen>>>,
    picture: gtk::DrawingArea,
    /// Where each screen's rows go, below the picture.
    holder: gtk::Box,
    problem: gtk::Label,
    /// The rows now in `holder`, one set per screen.
    rows: RefCell<Vec<ScreenRows>>,
    /// What the rows were built from: they are built again only when it
    /// changes, as a screen appears, goes or gains a size.
    shape: RefCell<Vec<Shape>>,
    /// Set while the page itself moves a control, so that is not a choice.
    quiet: Cell<bool>,
    /// Kept so the page follows the files and the state while it is open.
    monitors: RefCell<Vec<gio::FileMonitor>>,
    /// The change not kept yet, if any: it comes back when its countdown
    /// ends (M8.57).
    undo: RefCell<Option<Undo>>,
    /// The bar that keeps or undoes that change, above the picture (M8.57).
    bar: gtk::Box,
    bar_text: gtk::Label,
}

/// A change not kept yet (M8.57): the person's file text before the first
/// change not kept, the seconds left to keep it, and its countdown's timer.
struct Undo {
    before: String,
    left: Cell<u32>,
    source: Option<glib::SourceId>,
}

/// Seconds a change waits to be kept before it undoes itself (M8.57).
const KEEP_SECS: u32 = 15;

/// What decides which rows a screen has.
#[derive(Clone, Debug, PartialEq)]
struct Shape {
    name: String,
    sizes: Vec<String>,
    scales: Vec<f64>,
    can_place: bool,
}

/// One screen's rows.
struct ScreenRows {
    name: String,
    detail: gtk::Label,
    resolution: Rc<widgets::Choice>,
    sizes: Vec<String>,
    scale: Rc<widgets::Segments>,
    scales: Vec<f64>,
    rotation: Rc<widgets::Segments>,
    x: gtk::SpinButton,
    y: gtk::SpinButton,
    on: gtk::Switch,
    resolution_row: widgets::Row,
    scale_row: widgets::Row,
    rotation_row: widgets::Row,
    position_row: widgets::Row,
    on_row: widgets::Row,
}

/// The turns a screen takes, in degrees, as `displays.*.rotation` lists them.
const TURNS: [u32; 4] = [0, 90, 180, 270];

fn shape_of(screen: &Screen) -> Shape {
    Shape {
        name: screen.name.clone(),
        sizes: screens::mode_choices(screen),
        scales: screens::scale_choices(screen.scale),
        can_place: screen.place.is_some(),
    }
}

pub fn page(theme: &Rc<Theme>) -> gtk::Widget {
    let (page, content, problem) = widgets::page(tr("Displays"), tr(INTRO));
    // The bar above the picture: its words, then Keep first, so it takes
    // the keyboard before Undo now (M8.57).
    let bar = widgets::group(&content);
    bar.set_visible(false);
    let bar_row = gtk::Box::builder().spacing(10).build();
    let bar_text = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .css_classes(["edel-row", "edel-row-subtitle"])
        .build();
    let keep = widgets::action(tr("Keep"), true);
    let undo_now = widgets::action(tr("Undo now"), false);
    bar_row.append(&bar_text);
    bar_row.append(&keep);
    bar_row.append(&undo_now);
    bar.append(&bar_row);
    let shown = Rc::new(RefCell::new(Vec::new()));
    let picture = preview::arrangement(theme, shown.clone());
    content.append(&picture);
    let holder = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    content.append(&holder);
    let ui = Rc::new(Ui {
        shown,
        picture,
        holder,
        problem,
        rows: RefCell::new(Vec::new()),
        shape: RefCell::new(Vec::new()),
        quiet: Cell::new(false),
        monitors: RefCell::new(Vec::new()),
        undo: RefCell::new(None),
        bar,
        bar_text,
    });
    let weak = Rc::downgrade(&ui);
    keep.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.keep();
        }
    });
    let weak = Rc::downgrade(&ui);
    undo_now.connect_clicked(move |_| {
        if let Some(ui) = weak.upgrade() {
            ui.revert(true);
        }
    });
    ui.update();
    let files = Files::here();
    let mut monitors = Vec::new();
    for path in std::iter::once(&files.machine)
        .chain(files.person.as_ref())
        .map(|p| p.as_path())
        .chain(std::iter::once(std::path::Path::new(
            edel::places::STATE_FILE,
        )))
    {
        let file = gio::File::for_path(path);
        if let Ok(monitor) =
            file.monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE)
        {
            let weak = Rc::downgrade(&ui);
            monitor.connect_changed(move |_, _, _, _| {
                if let Some(ui) = weak.upgrade() {
                    ui.update();
                }
            });
            monitors.push(monitor);
        }
    }
    *ui.monitors.borrow_mut() = monitors;
    // The page's state lives as long as the page does.
    let keep = ui.clone();
    page.connect_destroy(move |_| {
        let _ = &keep;
    });
    page
}

impl Ui {
    /// Reads the files and the state and shows them: the picture, and the
    /// rows, built again only when the screens or their choices changed.
    fn update(self: &Rc<Self>) {
        let files = Files::here();
        let state = std::fs::read_to_string(edel::places::STATE_FILE).ok();
        let list = screens::list(state.as_deref(), &files.displays());
        let shape: Vec<Shape> = list.iter().map(shape_of).collect();
        // The first reading builds the rows even with no screen, so the
        // page says why it is empty instead of showing a blank box.
        let rebuild = *self.shape.borrow() != shape || self.holder.first_child().is_none();
        if rebuild || *self.shown.borrow() != list {
            *self.shown.borrow_mut() = list.clone();
            self.picture.queue_draw();
        }
        self.picture.set_visible(!list.is_empty());
        if rebuild {
            *self.shape.borrow_mut() = shape;
            self.build(&list);
        }
        self.quiet.set(true);
        // A lone screen is the whole layout: there is nothing to place it
        // beside, so it has no Position (Alimardon's report, 2026-12-23).
        let several = screens::on_count(&list) > 1;
        for (rows, screen) in self.rows.borrow().iter().zip(&list) {
            let last = (screen.on && !several).then(|| {
                tr(if list.len() > 1 {
                    n_("The other screens are off, so this one stays on")
                } else {
                    n_("This is your only screen, so it stays on")
                })
            });
            show(rows, screen, &files, last);
            rows.position_row.set_visible(several);
        }
        self.quiet.set(false);
    }

    /// Starts the countdown of a change not kept yet, with `before` the
    /// person's file text it replaces (M8.57).
    fn start_undo(self: &Rc<Self>, before: String) {
        let weak = Rc::downgrade(self);
        let source = glib::timeout_add_seconds_local(1, move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let left = {
                let undo = ui.undo.borrow();
                let Some(undo) = undo.as_ref() else {
                    return glib::ControlFlow::Break;
                };
                let left = undo.left.get().saturating_sub(1);
                undo.left.set(left);
                left
            };
            if left > 0 {
                ui.count(left);
                glib::ControlFlow::Continue
            } else {
                ui.revert(false);
                glib::ControlFlow::Break
            }
        });
        *self.undo.borrow_mut() = Some(Undo {
            before,
            left: Cell::new(KEEP_SECS),
            source: Some(source),
        });
        self.count(KEEP_SECS);
        self.bar.set_visible(true);
    }

    /// Another change while one is pending: the count starts again, and
    /// the text the first change replaced is still the one that comes back
    /// (M8.57).
    fn restart_undo(&self) {
        if let Some(undo) = self.undo.borrow().as_ref() {
            undo.left.set(KEEP_SECS);
        }
        self.count(KEEP_SECS);
    }

    /// Shows the seconds left in the bar's words (M8.57).
    fn count(&self, left: u32) {
        self.bar_text.set_label(&trf(
            "Keep these display settings? They go back in {seconds} s.",
            &[("seconds", &left.to_string())],
        ));
    }

    /// Keeps the change: the countdown stops and the bar goes (M8.57).
    fn keep(&self) {
        if self.drop_undo() {
            eprintln!("edel-settings: display change kept");
        }
    }

    /// Stops the countdown and hides the bar without undoing anything;
    /// true when a change was pending (M8.57).
    fn drop_undo(&self) -> bool {
        let taken = self.undo.borrow_mut().take();
        self.bar.set_visible(false);
        let Some(mut undo) = taken else {
            return false;
        };
        if let Some(id) = undo.source.take() {
            id.remove();
        }
        true
    }

    /// Puts the file back as it was before the change not kept: when the
    /// countdown ends (`now` false, the timer itself has stopped) or on
    /// Undo now (`now` true, which stops the timer) (M8.57).
    fn revert(self: &Rc<Self>, now: bool) {
        let taken = self.undo.borrow_mut().take();
        let Some(mut undo) = taken else {
            return;
        };
        if now {
            if let Some(id) = undo.source.take() {
                id.remove();
            }
        }
        self.bar.set_visible(false);
        self.report(Files::here().write_person(&undo.before));
        if now {
            eprintln!("edel-settings: display change undone");
        } else {
            eprintln!("edel-settings: display change undone, not kept within 15 s");
        }
        self.update();
    }

    /// Shows why a change was not written, or takes an old message away.
    fn report(&self, result: Result<(), String>) {
        match result {
            Ok(()) => self.problem.set_visible(false),
            Err(e) => {
                self.problem.set_label(&e);
                self.problem.set_visible(true);
            }
        }
    }

    /// The rows of every screen in `list`, in place of those before.
    fn build(self: &Rc<Self>, list: &[Screen]) {
        while let Some(child) = self.holder.first_child() {
            self.holder.remove(&child);
        }
        let mut all = Vec::new();
        if list.is_empty() {
            widgets::text_row(&widgets::group(&self.holder), tr(NONE));
        }
        for screen in list {
            all.push(self.screen_rows(screen));
        }
        *self.rows.borrow_mut() = all;
    }

    fn screen_rows(self: &Rc<Self>, screen: &Screen) -> ScreenRows {
        let name = screen.name.clone();
        let heading = widgets::heading(&self.holder, &name);
        let detail = gtk::Label::builder()
            .xalign(1.0)
            .css_classes(["edel-source"])
            .build();
        heading.append(&detail);
        let group = widgets::group(&self.holder);

        // Scale first: it is what most people come here to change.
        let scales = screens::scale_choices(screen.scale);
        let scale = widgets::Segments::new(
            &scales
                .iter()
                .map(|s| screens::percent(*s))
                .collect::<Vec<_>>(),
        );
        let scale_row = widgets::row(&group, rows::title("displays.*.scale"), &scale.widget());

        // Turned, for a screen on its side or a 2-in-1 (M9.8).
        let rotation =
            widgets::Segments::new(&TURNS.iter().map(|d| format!("{d}°")).collect::<Vec<_>>());
        let rotation_row = widgets::row(
            &group,
            rows::title("displays.*.rotation"),
            &rotation.widget(),
        );

        let sizes = screens::mode_choices(screen);
        let labels: Vec<String> = if sizes.is_empty() {
            vec![tr("Automatic").to_string()]
        } else {
            // The screen's own size is the sharp one, so it says so, as
            // people know it from other systems.
            sizes
                .iter()
                .map(|size| match &screen.preferred {
                    Some(own) if own == size => trf("{size} (Recommended)", &[("size", size)]),
                    _ => size.clone(),
                })
                .collect()
        };
        let resolution = widgets::Choice::new(labels);
        let resolution_row = widgets::row(
            &group,
            rows::title("displays.*.resolution"),
            &resolution.widget(),
        );

        let spin = |label: &str| {
            let spin = gtk::SpinButton::with_range(-16384.0, 16384.0, 10.0);
            spin.set_css_classes(&["edel-spin"]);
            spin.set_width_chars(6);
            spin.update_property(&[gtk::accessible::Property::Label(label)]);
            spin
        };
        let (x, y) = (spin(tr("Across")), spin(tr("Down")));
        let place = gtk::Box::builder().spacing(6).build();
        for (text, spin) in [("X", &x), ("Y", &y)] {
            place.append(
                &gtk::Label::builder()
                    .label(text)
                    .css_classes(["edel-source"])
                    .build(),
            );
            place.append(spin);
        }
        let position_row = widgets::row(
            &group,
            rows::title("displays.*.position"),
            &place.upcast::<gtk::Widget>(),
        );

        let on = gtk::Switch::new();
        let on_row = widgets::row(
            &group,
            rows::title("displays.*.enabled"),
            &on.clone().upcast::<gtk::Widget>(),
        );

        let rows = ScreenRows {
            name: name.clone(),
            detail,
            resolution,
            sizes,
            scale,
            scales,
            rotation,
            x,
            y,
            on,
            resolution_row,
            scale_row,
            rotation_row,
            position_row,
            on_row,
        };
        self.wire(&rows);
        rows
    }

    /// What to call when a control of `name`'s changes: `f` writes the
    /// choice, any refusal is shown, and the page shows the files again.
    fn on_change(
        self: &Rc<Self>,
        name: &str,
        f: impl Fn(&str, &Screen, &Files) -> Result<(), String> + 'static,
    ) -> impl Fn() + 'static {
        let (ui, name) = (Rc::downgrade(self), name.to_string());
        move || {
            let Some(ui) = ui.upgrade() else { return };
            if ui.quiet.get() {
                return;
            }
            let screen = ui.shown.borrow().iter().find(|s| s.name == name).cloned();
            if let Some(screen) = screen {
                // The text before the first change not kept (M8.57).
                let (pending, before) = match ui.undo.borrow().as_ref() {
                    Some(undo) => (true, undo.before.clone()),
                    None => (false, Files::here().person_text()),
                };
                let result = f(&name, &screen, &Files::here());
                let done = result.is_ok();
                ui.report(result);
                if done {
                    match screens::next(pending, &before, &Files::here().person_text()) {
                        Step::Start => ui.start_undo(before),
                        Step::Restart => ui.restart_undo(),
                        Step::Drop => {
                            ui.drop_undo();
                        }
                    }
                }
            }
            ui.update();
        }
    }

    /// A change in `rs`' controls is one line of the person's file; its
    /// Reset takes the line out and its Copy gives the command.
    fn wire(self: &Rc<Self>, rs: &ScreenRows) {
        let (sizes, resolution) = (rs.sizes.clone(), rs.resolution.clone());
        rs.resolution
            .connect_changed(self.on_change(&rs.name, move |_, screen, files| {
                let Some(size) = sizes.get(resolution.selected()) else {
                    return Ok(());
                };
                files.choose_over(
                    &screen.key_of("resolution"),
                    size,
                    screen.preferred.as_deref(),
                )
            }));

        let (scales, scale) = (rs.scales.clone(), rs.scale.clone());
        rs.scale
            .connect_changed(self.on_change(&rs.name, move |_, screen, files| {
                let Some(picked) = scales.get(scale.selected()) else {
                    return Ok(());
                };
                files.choose_over(
                    &screen.key_of("scale"),
                    &screens::scale_value(*picked),
                    screen.auto_scale.map(screens::scale_value).as_deref(),
                )
            }));

        let rotation = rs.rotation.clone();
        rs.rotation
            .connect_changed(self.on_change(&rs.name, move |_, screen, files| {
                let Some(degrees) = TURNS.get(rotation.selected()) else {
                    return Ok(());
                };
                files.choose_over(&screen.key_of("rotation"), &degrees.to_string(), Some("0"))
            }));

        for spin in [&rs.x, &rs.y] {
            let (x, y) = (rs.x.clone(), rs.y.clone());
            let changed = self.on_change(&rs.name, move |_, screen, files| {
                let pair = format!("[{}, {}]", x.value() as i64, y.value() as i64);
                files.set(&screen.key_of("position"), Some(&pair))
            });
            spin.connect_value_changed(move |_| changed());
        }

        let on = rs.on.clone();
        let changed = self.on_change(&rs.name, move |name, screen, files| {
            let wanted = on.is_active();
            let state = std::fs::read_to_string(edel::places::STATE_FILE).ok();
            let list = screens::list(state.as_deref(), &files.displays());
            if !wanted && screen.on && screens::on_count(&list) <= 1 {
                return Err(trf(
                    "{name} cannot be turned off: it is the only screen that is on. \
                         Turn another screen on first.",
                    &[("name", name)],
                ));
            }
            files.choose_over(&screen.key_of("enabled"), &wanted.to_string(), Some("true"))
        });
        rs.on.connect_active_notify(move |_| changed());

        // Reset and Copy as command, one pair for each row.
        let fields = [
            ("resolution", &rs.resolution_row),
            ("scale", &rs.scale_row),
            ("rotation", &rs.rotation_row),
            ("position", &rs.position_row),
            ("enabled", &rs.on_row),
        ];
        for (field, row) in fields {
            let (ui, name) = (Rc::downgrade(self), rs.name.clone());
            row.reset.connect_clicked(move |_| {
                if let Some(ui) = ui.upgrade() {
                    let screen = ui.shown.borrow().iter().find(|s| s.name == name).cloned();
                    if let Some(screen) = screen {
                        ui.report(Files::here().set(&screen.key_of(field), None));
                    }
                    ui.update();
                }
            });
            let (ui, name) = (Rc::downgrade(self), rs.name.clone());
            row.copy.connect_clicked(move |button| {
                let Some(ui) = ui.upgrade() else { return };
                let screens = ui.shown.borrow();
                let Some(screen) = screens.iter().find(|s| s.name == name) else {
                    return;
                };
                let value = current(screen, field);
                button
                    .clipboard()
                    .set_text(&rows::command(&[(&screen.key_of(field), value)]));
                widgets::copied(button);
            });
        }
    }
}

const NONE: &str = n_(
    "No screen is reported yet. Screens show here once the desktop is running, \
     or once your settings file names them under [displays].",
);

/// What `field` of `screen` is now, as `edel settings set` takes it.
fn current(screen: &Screen, field: &str) -> String {
    match field {
        "resolution" => screen.mode.clone().unwrap_or_default(),
        "scale" => screens::scale_value(screen.scale),
        "rotation" => screen.rotation.to_string(),
        "position" => {
            let place = screen.place.unwrap_or(screens::Place {
                x: 0,
                y: 0,
                w: 0,
                h: 0,
            });
            format!("[{}, {}]", place.x, place.y)
        }
        _ => screen.on.to_string(),
    }
}

/// Shows `screen` in `rows`: each control's value, where each comes from,
/// and what can be changed. `last` says why the last screen that is on
/// cannot be turned off, for that screen alone.
fn show(rows: &ScreenRows, screen: &Screen, files: &Files, last: Option<&str>) {
    let place = screen.place;
    rows.detail.set_label(&if !screen.on {
        tr("Off").to_string()
    } else if screen.lit {
        place.map_or_else(String::new, |p| {
            trf(
                "{width} x {height} in the layout",
                &[("width", &p.w.to_string()), ("height", &p.h.to_string())],
            )
        })
    } else {
        tr("Not connected or not reported").to_string()
    });

    let at = screen
        .mode
        .as_ref()
        .and_then(|m| rows.sizes.iter().position(|s| s == m))
        .unwrap_or(0);
    rows.resolution.set_selected(at);
    rows.resolution
        .widget()
        .set_sensitive(!rows.sizes.is_empty());
    let at = rows
        .scales
        .iter()
        .position(|s| screens::same(*s, screen.scale))
        .unwrap_or(0);
    rows.scale.set_selected(at);
    rows.rotation.set_selected(
        TURNS
            .iter()
            .position(|d| *d == screen.rotation)
            .unwrap_or(0),
    );
    let (px, py) = place.map_or((0, 0), |p| (p.x, p.y));
    rows.x.set_value(px as f64);
    rows.y.set_value(py as f64);
    for spin in [&rows.x, &rows.y] {
        spin.set_sensitive(place.is_some());
    }
    rows.on.set_active(screen.on);
    rows.on.set_sensitive(last.is_none());

    let line = |what: String, field: &str| {
        let source = files.source(&screen.key_of(field));
        match (what.as_str(), rows::note(&source, false)) {
            (what, Some(note)) if !what.is_empty() => format!("{what} · {note}"),
            ("", Some(note)) => note.to_string(),
            (what, _) => what.to_string(),
        }
    };
    let set = |row: &widgets::Row, field: &str, what: String| {
        let text = line(what, field);
        row.subtitle.set_label(&text);
        row.subtitle.set_visible(!text.is_empty());
        let source = files.source(&screen.key_of(field));
        row.reset.set_visible(rows::resettable(&source));
    };
    set(
        &rows.resolution_row,
        "resolution",
        match &screen.preferred {
            Some(own) => trf("The screen's own is {size}", &[("size", own)]),
            None => String::new(),
        },
    );
    set(
        &rows.scale_row,
        "scale",
        screen
            .mode
            .as_deref()
            .and_then(|m| screens::logical(m, screen.scale, screen.rotation))
            .map_or_else(String::new, |(w, h)| {
                trf(
                    "Looks like {width} x {height}",
                    &[("width", &w.to_string()), ("height", &h.to_string())],
                )
            }),
    );
    set(
        &rows.rotation_row,
        "rotation",
        tr("Turn the picture for a screen on its side").to_string(),
    );
    set(
        &rows.position_row,
        "position",
        tr("Where this screen's top left corner lies in the layout").to_string(),
    );
    set(
        &rows.on_row,
        "enabled",
        last.unwrap_or(tr("A screen that is off stays dark"))
            .to_string(),
    );
}

//! The Add-ons page (roadmap M7.2b, ADR-007 level 2): one switch for each
//! add-on the image was built with, the extras in one group and the
//! hardware packs in Hardware support, the desktop on the System page
//! (M8.21, T2). Each row's title is the add-on's name and its line the
//! add-on's summary, then where it stands (`edel::addon_state`, the reading
//! `edel addon list` shows too). A switch is `addons.installed+=NAME` or
//! `-=NAME` as root through doas (`cmd::set_and_apply_as_root`, then
//! `apply`), so the machine's list is changed in one place, the way
//! Region's and Location's machine keys are. A refusal is shown in that
//! row's line until the next change. An add-on with a `caution` (M8.92)
//! shows it under its line, and its switch asks with it before it turns on.
//!
//! The desktop's switch is the one exception (the System page's own row):
//! turning it on runs `edel desktop on` as root, and turning it off asks
//! first in the "Take the desktop away" dialog, which runs `edel desktop
//! off` (privilege.rs asks the password of the person at the machine). A
//! stick always starts with its desktop, so its switch waits. On a stick, and
//! for a person who is no administrator, every other switch waits too and the
//! page's first line says why (`rights`).
//!
//! The page has no Reset: the list is the machine's, and each row's Copy as
//! command gives the line that reproduces the state shown. It follows the
//! settings files and the add-ons' folders while it is open, and the page is
//! read again each time it is shown, as a pending add-on changes without a
//! file change. A hardware pack's row says whether this computer has the
//! hardware it serves (M7.11), read once when the page is made. It runs
//! nothing on a timer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::addon_state::{self, Facts, State};
use edel::hardware;
use edel::i18n::{n_, tr, trf};
use edel::places;
use edel::settings::PAGES;

use crate::ask::{self, Ask};
use crate::files::Files;
use crate::rights::{self, Held};
use crate::widgets::{exit_text, monitors};
use crate::{actions, cmd, widgets};

/// The list the switches change, as the settings file names it.
const KEY: &str = edel::stick_rights::ADDONS;

/// The page's line under its title, a sentence of its own.
const INTRO: &str = n_(
    "Signed extras to the system, each added or taken away with one switch. A new one downloads once this computer is online and starts at the next restart.",
);

/// The words a hardware pack's row adds when this computer has hardware it
/// serves (M7.11), and when it has none (M8.21, T2).
const FOUND: &str = n_("Found in this computer");
const NOT_FOUND: &str = n_("Not found in this computer");

/// The add-on every desktop is made of, shown on the System page alone.
const DESKTOP: &str = "desktop";

/// The Add-ons page's two groups (M8.21, T2).
const EXTRAS: &str = n_("Extras");
const HARDWARE: &str = n_("Hardware support");

/// What the desktop's switch asks before it takes the desktop away, which
/// runs `edel desktop off`.
const TAKE: Ask = Ask {
    title: n_("Take the desktop away"),
    prompt: n_(
        "From the next restart this computer starts with a text screen only. Your files, apps and settings stay.",
    ),
    button: n_("Take away"),
    args: actions::DESKTOP_OFF.args,
    detail: &[n_(
        "To bring the desktop back, log in on the text screen and type: edel desktop on",
    )],
    note: None,
    name: false,
    danger: true,
    long: false,
};

/// Why a stick's desktop switch waits: a stick always starts with it.
const STICK_DESKTOP: &str =
    n_("This computer runs from a stick, which always starts with the desktop.");

/// The page's first line where the switches wait (`rights`): for a person
/// who is no administrator. (On a stick each add-on's own line says why it
/// waits, as `rights::held_for_addon` decides it.)
const PERSON: &str = n_("Only an administrator can turn add-ons on or off.");

/// Why a switch waits always.
#[derive(Clone, Copy)]
enum Waits {
    /// The page's first line says why, for all of them.
    Page,
    /// The row's own line says why, instead of the summary.
    Row(&'static str),
}

/// What the page says when the image has no add-on to offer.
const NONE: &str = n_("This version of Edel OS has no add-ons to choose.");

/// The words of an `edel settings set` line that adds (`+=`) or takes away
/// (`-=`) `name` from the list, as the Settings app's action names them.
pub fn words(name: &str, on: bool) -> Vec<String> {
    let op = if on { "+" } else { "-" };
    actions::SET
        .args
        .iter()
        .map(|word| word.to_string())
        .chain(std::iter::once(format!("{KEY}{op}={name}")))
        .collect()
}

/// The line Copy as command gives for `name`: the doas line that sets it as
/// the state shown says, `+=` when chosen and `-=` when not.
pub fn copy_line(name: &str, on: bool) -> String {
    let args = words(name, on);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    format!("{} {}", edel::places::AS_ROOT, cmd::line(&args))
}

/// The line Copy as command gives for the desktop row: `edel desktop on` or
/// `edel desktop off` for the state shown. No doas: the command asks for
/// what it needs by itself (privilege.rs).
pub fn desktop_copy_line(on: bool) -> String {
    let action = if on {
        &actions::DESKTOP_ON
    } else {
        &actions::DESKTOP_OFF
    };
    cmd::line(action.args)
}

/// One add-on's row: its switch, its line, and a refusal shown in it.
struct Add {
    name: String,
    summary: String,
    /// What to know before it is turned on, or empty (M8.92).
    caution: String,
    switch: gtk::Switch,
    row: widgets::Row,
    /// The state the files gave at the last read, for the line.
    state: Cell<State>,
    /// For a hardware pack, whether this computer has hardware it serves.
    found: Option<bool>,
    /// Whether turning the switch off asks first (the desktop).
    ask_off: bool,
    /// Why the switch waits, if it does.
    held: Option<Waits>,
    /// A refused change's message, which replaces the line until the next change.
    problem: RefCell<String>,
}

impl Add {
    /// Shows the row's line: the problem in the error colour while there is
    /// one, else the summary, then where the add-on stands.
    fn show(&self) {
        let problem = self.problem.borrow();
        if problem.is_empty() {
            self.row.subtitle.remove_css_class("edel-error");
            let state = tr(self.state.get().line());
            let summary = match self.held {
                Some(Waits::Row(why)) => why,
                _ => self.summary.as_str(),
            };
            let line = match self.found {
                Some(true) => format!("{summary} · {} · {state}", tr(FOUND)),
                Some(false) => format!("{summary} · {} · {state}", tr(NOT_FOUND)),
                None => format!("{summary} · {state}"),
            };
            let line = if self.caution.is_empty() {
                line
            } else {
                format!("{line}\n{}", self.caution)
            };
            self.row.subtitle.set_label(&line);
        } else {
            self.row.subtitle.add_css_class("edel-error");
            self.row.subtitle.set_label(problem.as_str());
        }
    }
}

struct Ui {
    rows: Vec<Add>,
    /// Set while the page itself moves a switch, which is no pick.
    quiet: Cell<bool>,
    /// Set while a change runs, so the switches wait.
    busy: Cell<bool>,
    /// Kept so the page follows the files while it is open.
    monitors: Vec<gio::FileMonitor>,
}

/// Shows the files' state now: each switch, each row's line and whether the
/// switches are free.
fn update(ui: &Rc<Ui>) {
    let facts = Facts::read();
    ui.quiet.set(true);
    for add in &ui.rows {
        let state = addon_state::state(&add.name, &facts);
        add.state.set(state);
        add.switch.set_active(state.chosen());
        add.switch
            .set_sensitive(!ui.busy.get() && add.held.is_none());
        add.show();
    }
    ui.quiet.set(false);
}

/// Marks a change as running (`busy`) or done: the switches wait meanwhile,
/// except those that wait always.
fn set_busy(ui: &Ui, busy: bool) {
    ui.busy.set(busy);
    for add in &ui.rows {
        add.switch.set_sensitive(!busy && add.held.is_none());
    }
}

/// Calls `update` once the callback that asked for it has returned.
fn later(ui: &Rc<Ui>) {
    let weak = Rc::downgrade(ui);
    glib::idle_add_local_once(move || {
        if let Some(ui) = weak.upgrade() {
            update(&ui);
        }
    });
}

/// Moves the switch of the add-on at `at` without it counting as a pick.
fn turn(ui: &Ui, at: usize, on: bool) {
    ui.quiet.set(true);
    ui.rows[at].switch.set_active(on);
    ui.quiet.set(false);
}

/// Asks before the add-on at `at` is turned on, as its caution says (M8.92):
/// the switch goes back to off, and turns on, with the change, only on a yes.
fn confirm_on(ui: &Rc<Ui>, at: usize) {
    let add = &ui.rows[at];
    let message = trf("Turn on {name}?", &[("name", &add.name)]);
    turn(ui, at, false);
    let weak = Rc::downgrade(ui);
    let near = add.switch.upcast_ref();
    widgets::confirm(
        near,
        &message,
        add.caution.as_str(),
        tr("Turn on"),
        false,
        move || {
            if let Some(ui) = weak.upgrade() {
                turn(&ui, at, true);
                change(&ui, at, true);
            }
        },
    );
}

/// Asks before the desktop at `at` is taken away (`edel desktop off`, the
/// "Take the desktop away" dialog). The switch stays on while the dialog is
/// open, and turns off only when the command has run; a wrong password or a
/// cancel leaves it on.
fn take_away(ui: &Rc<Ui>, at: usize) {
    turn(ui, at, true);
    let add = &ui.rows[at];
    let weak_running = Rc::downgrade(ui);
    let weak_done = Rc::downgrade(ui);
    ask::ask(
        add.switch.upcast_ref(),
        &TAKE,
        move |running| {
            if let Some(ui) = weak_running.upgrade() {
                set_busy(&ui, running);
            }
        },
        move |outcome| {
            let Some(ui) = weak_done.upgrade() else {
                return;
            };
            set_busy(&ui, false);
            *ui.rows[at].problem.borrow_mut() = if outcome.ok {
                String::new()
            } else {
                outcome.shown()
            };
            later(&ui);
        },
    );
}

/// Adds or takes away the add-on at `at` as root, then applies the list,
/// on a thread of its own. The desktop's switch runs `edel desktop on`
/// instead (it is only turned on here; turning it off asks first, see
/// [`take_away`]). The switches wait meanwhile; a refusal is shown in the
/// row's line, as `edel` said it.
fn change(ui: &Rc<Ui>, at: usize, on: bool) {
    let add = &ui.rows[at];
    let name = add.name.clone();
    let desktop = add.ask_off;
    let words = words(&name, on);
    set_busy(ui, true);
    add.problem.borrow_mut().clear();
    add.show();
    let weak = Rc::downgrade(ui);
    glib::spawn_future_local(async move {
        let done = gio::spawn_blocking(move || {
            if desktop {
                (cmd::edel_as_root(actions::DESKTOP_ON.args, None), None)
            } else {
                cmd::set_and_apply_as_root(words)
            }
        })
        .await;
        let Some(ui) = weak.upgrade() else { return };
        let Ok((set, apply)) = done else {
            set_busy(&ui, false);
            later(&ui);
            return;
        };
        let state = if on { "on" } else { "off" };
        eprintln!(
            "edel-settings: addons {name} {state} asked, exit {}",
            exit_text(set.code)
        );
        let refused = if set.ok {
            apply.and_then(|run| {
                eprintln!(
                    "edel-settings: addons apply asked, exit {}",
                    exit_text(run.code)
                );
                (!run.ok).then(|| run.shown())
            })
        } else {
            Some(set.shown())
        };
        if let Some(add) = ui.rows.iter().find(|add| add.name == name) {
            *add.problem.borrow_mut() = refused.unwrap_or_default();
        }
        set_busy(&ui, false);
        later(&ui);
    });
}

/// Logs where each add-on's switch lies in the window, for CI to click
/// (logical pixels), as `edel-settings: addons group places NAME X+Y+WxH,
/// ...`. The view settles over a few frames, so it logs once two frames
/// agree.
fn log_places(page: &gtk::Widget, switches: Vec<(String, gtk::Switch)>, what: &'static str) {
    let last = RefCell::new(String::new());
    page.add_tick_callback(move |page, _| {
        let Some(window) = page.root().and_downcast::<gtk::Window>() else {
            return glib::ControlFlow::Continue;
        };
        if !page.is_mapped() || page.width() == 0 {
            return glib::ControlFlow::Continue;
        }
        let places: Vec<String> = switches
            .iter()
            .map(|(name, switch)| {
                format!("{name} {}", widgets::place(switch.compute_bounds(&window)))
            })
            .collect();
        let line = if places.is_empty() {
            format!("edel-settings: {what} group places none")
        } else {
            format!("edel-settings: {what} group places {}", places.join(", "))
        };
        if last.replace(line.clone()) != line {
            return glib::ControlFlow::Continue;
        }
        eprintln!("{line}");
        glib::ControlFlow::Break
    });
}

/// The Add-ons page (M7.2b): one row for each add-on the image was built
/// with, in the order of the feature files' names, the extras in one group
/// and the hardware packs in Hardware support (M8.21, T2). The desktop is
/// left to the System page's own row ([`desktop`]).
pub fn page() -> gtk::Widget {
    let title = PAGES
        .iter()
        .find(|p| p.section == "addons")
        .map_or("", |p| p.title);
    let (page, content, _problem) = widgets::page(tr(title), tr(INTRO));
    let (packs, extras): (Vec<Offer>, Vec<Offer>) = offers()
        .into_iter()
        .filter(|offer| offer.name != DESKTOP)
        .partition(|offer| offer.pack);
    if packs.is_empty() && extras.is_empty() {
        widgets::text_row(&widgets::group(&content), tr(NONE));
    }
    let devices = if packs.is_empty() {
        Vec::new()
    } else {
        hardware::devices()
    };
    // Whole-page holds: an installed computer's person who is no
    // administrator, and the ISO (which takes no add-on at all).
    let page_held = rights::held_for(KEY);
    if let Some(held) = page_held.filter(|_| !(packs.is_empty() && extras.is_empty())) {
        widgets::note_row(
            &widgets::group(&content),
            match held {
                Held::Person => tr(PERSON),
                held => held.line(),
            },
        );
    }
    let offered: Vec<String> = offers_names();
    let default = addon_state::running_default();
    let mut rows = Vec::new();
    for (heading, offers) in [(EXTRAS, extras), (HARDWARE, packs)] {
        if offers.is_empty() {
            continue;
        }
        widgets::heading(&content, tr(heading));
        let group = widgets::group(&content);
        for offer in offers {
            let found = offer
                .pack
                .then(|| hardware::serves(&offer.hardware, &devices));
            // On a stick each add-on says why it waits, if it does: the
            // carried ones and the ones the stick's rule refuses.
            let waits = match page_held {
                Some(_) => Some(Waits::Page),
                None => rights::held_for_addon(&offer.name, &offered, &default)
                    .map(|held| Waits::Row(held.line())),
            };
            rows.push(add(&group, offer, found, false, waits));
        }
    }
    follow(&page, rows, "addons");
    page
}

/// The System page's Desktop group (M8.21, T2): the desktop add-on's
/// switch on its own, as taking it away leaves a console at the next
/// restart, which the switch asks about first. Nothing when the image
/// does not offer the desktop.
pub fn desktop(page: &gtk::Widget, content: &gtk::Box) {
    let Some(offer) = offers().into_iter().find(|offer| offer.name == DESKTOP) else {
        return;
    };
    widgets::heading(content, tr("Desktop"));
    let group = widgets::group(content);
    let waits = if edel::install::from_a_stick() {
        Some(Waits::Row(tr(STICK_DESKTOP)))
    } else {
        rights::held().map(|held| Waits::Row(held.line()))
    };
    let row = add(&group, offer, None, true, waits);
    follow(page, vec![row], "system desktop");
}

/// The names of the add-ons the image offers.
fn offers_names() -> Vec<String> {
    offers().into_iter().map(|offer| offer.name).collect()
}

/// The add-ons the image offers, with whether each is a hardware pack.
fn offers() -> Vec<Offer> {
    addon_state::offered_features_in(std::path::Path::new(places::OFFERED_ADDONS_DIR))
        .into_iter()
        .map(|(name, feature)| Offer {
            name,
            summary: feature.summary,
            caution: feature.caution,
            pack: !feature.hardware.is_empty(),
            hardware: feature.hardware,
        })
        .collect()
}

/// One add-on as the page offers it.
struct Offer {
    name: String,
    summary: String,
    caution: String,
    /// Whether it is a hardware pack, matched by `hardware`.
    pack: bool,
    hardware: Vec<String>,
}

/// Puts `offer`'s row in `group`; `held` is why its switch waits, if it does.
fn add(
    group: &gtk::Box,
    offer: Offer,
    found: Option<bool>,
    ask_off: bool,
    held: Option<Waits>,
) -> Add {
    let switch = gtk::Switch::new();
    let control = switch.clone().upcast::<gtk::Widget>();
    let title = if ask_off {
        tr("Use the desktop")
    } else {
        offer.name.as_str()
    };
    let row = widgets::row(group, title, &control);
    Add {
        name: offer.name,
        summary: offer.summary,
        caution: offer.caution,
        switch,
        row,
        found,
        ask_off,
        held,
        state: Cell::new(State::Off),
        problem: RefCell::new(String::new()),
    }
}

/// Makes `rows` follow the files while `page` is open and act on their
/// switches; `what` names the rows in the places line CI reads.
fn follow(page: &gtk::Widget, rows: Vec<Add>, what: &'static str) {
    let switches: Vec<(String, gtk::Switch)> = rows
        .iter()
        .map(|add| (add.name.clone(), add.switch.clone()))
        .collect();
    let ui = Rc::new(Ui {
        rows,
        quiet: Cell::new(false),
        busy: Cell::new(false),
        monitors: monitors(&Files::here()),
    });
    update(&ui);
    for monitor in &ui.monitors {
        let weak = Rc::downgrade(&ui);
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(ui) = weak.upgrade() {
                update(&ui);
            }
        });
    }

    for (at, add) in ui.rows.iter().enumerate() {
        let weak = Rc::downgrade(&ui);
        add.switch.connect_active_notify(move |switch| {
            let Some(ui) = weak.upgrade() else { return };
            if ui.quiet.get() {
                return;
            }
            let on = switch.is_active();
            let add = &ui.rows[at];
            if on && !add.caution.is_empty() {
                // Once GTK is done with this turn of the switch: turned
                // back inside it, the switch turns again by itself, which
                // reads as a pick nobody made.
                let weak = Rc::downgrade(&ui);
                glib::idle_add_local_once(move || {
                    if let Some(ui) = weak.upgrade() {
                        confirm_on(&ui, at);
                    }
                });
            } else if !on && add.ask_off {
                let weak = Rc::downgrade(&ui);
                glib::idle_add_local_once(move || {
                    if let Some(ui) = weak.upgrade() {
                        take_away(&ui, at);
                    }
                });
            } else {
                change(&ui, at, on);
            }
        });
        add.row.reset.set_visible(false);
        let name = add.name.clone();
        let desktop = add.ask_off;
        let switch = add.switch.clone();
        add.row.copy.connect_clicked(move |button| {
            let line = if desktop {
                desktop_copy_line(switch.is_active())
            } else {
                copy_line(&name, switch.is_active())
            };
            button.clipboard().set_text(&line);
            widgets::copied(button);
        });
    }

    // Read again each time the page is shown, as a pending add-on changes
    // without a settings file changing; the places are logged once, after
    // the page is laid out.
    let weak = Rc::downgrade(&ui);
    let placed = Rc::new(Cell::new(false));
    page.connect_map(move |page| {
        if let Some(ui) = weak.upgrade() {
            update(&ui);
        }
        if !placed.replace(true) {
            let page = page.clone();
            let switches = switches.clone();
            glib::idle_add_local_once(move || log_places(&page, switches, what));
        }
    });

    // The rows' state lives as long as the page does: its callbacks hold
    // only weak references.
    page.connect_destroy(move |_| {
        let _ = &ui;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adding_an_add_on_writes_the_plus_word() {
        assert_eq!(
            words("orca", true),
            ["settings", "set", "addons.installed+=orca"]
        );
    }

    #[test]
    fn taking_an_add_on_away_writes_the_minus_word() {
        assert_eq!(
            words("orca", false),
            ["settings", "set", "addons.installed-=orca"]
        );
    }

    #[test]
    fn the_desktop_row_copies_the_edel_desktop_line_for_the_state_shown() {
        assert_eq!(desktop_copy_line(true), "edel desktop on");
        assert_eq!(desktop_copy_line(false), "edel desktop off");
    }

    #[test]
    fn the_take_away_dialog_runs_edel_desktop_off() {
        assert_eq!(TAKE.args, ["desktop", "off"]);
        assert_eq!(actions::DESKTOP_ON.args, ["desktop", "on"]);
    }

    #[test]
    fn copy_as_command_gives_the_doas_line_for_the_state_shown() {
        assert_eq!(
            copy_line("orca", true),
            format!(
                "{} edel settings set addons.installed+=orca",
                edel::places::AS_ROOT
            )
        );
        assert_eq!(
            copy_line("orca", false),
            format!(
                "{} edel settings set addons.installed-=orca",
                edel::places::AS_ROOT
            )
        );
    }
}

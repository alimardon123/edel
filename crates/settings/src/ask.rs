//! The password dialog of the Updates page (roadmap M6.5): before
//! `edel update` or `edel rollback` runs as the administrator through doas,
//! the person at the machine types their own password. It is built like
//! the Shortcuts page's Change dialog, from our widgets and tokens. The
//! password goes to `edel --password-stdin` and nowhere else, and `edel`
//! checks it before it changes anything. A wrong one keeps the dialog open
//! and says so; any other result is given to the page once, and the
//! dialog closes. CI reads the line `edel-settings: update asked, exit N`
//! (and `rollback asked` for going back). The System page's Erase
//! everything (M8.38) uses it too, with what goes and what stays listed
//! (on encrypted data also that the passphrase stays, as the command says),
//! the machine's name to type and its button in the problem colour, which
//! waits until both are typed (`edel-settings: factory-reset ready
//! true`). The Apps page's Undo update and Update (M7.20) use `ask_with`,
//! which adds the app's id to the command's arguments. A Wi-Fi network's
//! page (M8.106) uses `own`, which runs no command: it only checks that
//! the person at the screen knows their own password.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::gdk;
use gtk::gio;
use gtk::glib;
use gtk::prelude::*;

use edel::i18n::{tr, trf};
use edel::password::{self, Checked, Password};
use edel::users;

use crate::{cmd, widgets};

/// One dialog and the `edel` command it runs as the administrator.
pub struct Ask {
    /// The window's title, such as "Install the update" (`n_` marked).
    pub title: &'static str,
    /// The sentence above the password entry (`n_` marked).
    pub prompt: &'static str,
    /// The button that runs the command (`n_` marked).
    pub button: &'static str,
    /// `edel`'s arguments, such as `["update"]`.
    pub args: &'static [&'static str],
    /// Lines under the prompt, such as what goes and what stays (`n_`
    /// marked); none for most.
    pub detail: &'static [&'static str],
    /// A line of this machine's own after the detail, such as what stays
    /// of encrypted data; none for most.
    pub note: Option<fn() -> Option<&'static str>>,
    /// Whether the person types the machine's name too, as for a step
    /// nobody can undo; the button waits for it and a password.
    pub name: bool,
    /// Whether the button is drawn in the problem colour, as a Delete is.
    pub danger: bool,
    /// Whether the command takes minutes and the page says how it goes, so
    /// the dialog steps aside once the password was taken ([`ASIDE`]).
    pub long: bool,
}

/// How long a `long` command runs before its dialog steps aside: by then a
/// wrong password was refused, and one refused later brings it back.
const ASIDE: std::time::Duration = std::time::Duration::from_secs(3);

/// What the dialog calls when the command starts running (`true`) and when
/// a wrong password sends the person back to the entry (`false`).
type Running = Box<dyn Fn(bool)>;

/// What the dialog calls with the command's outcome, once.
type Done = Box<dyn FnOnce(cmd::Outcome)>;

/// Shows the dialog beside `near`. When the password is typed and the
/// command starts, `running(true)`; when the command has run, `done` is
/// called with what it gave, once. A wrong password is said in the dialog,
/// which stays open for another try, with `running(false)`.
pub fn ask(
    near: &gtk::Widget,
    what: &'static Ask,
    running: impl Fn(bool) + 'static,
    done: impl FnOnce(cmd::Outcome) + 'static,
) {
    ask_with(near, what, Vec::new(), running, done);
}

/// The work a dialog does with the typed password, run on a thread of its
/// own; made anew for each try.
type Work = Box<dyn FnOnce() -> cmd::Outcome + Send>;

/// Asks for the person's own password, and calls `done` once it was right,
/// or with why it could not be checked: for what only they may see on
/// their open screen. No command runs, and
/// `what.args` only names the question on standard error.
pub fn own(
    near: &gtk::Widget,
    what: &'static Ask,
    done: impl FnOnce(Result<(), String>) + 'static,
) {
    let work = |user: &str, typed: String| -> Work {
        let user = user.to_string();
        Box::new(move || check_own(&user, typed))
    };
    dialog(
        near,
        what,
        work,
        |_| {},
        move |outcome| done(if outcome.ok { Ok(()) } else { Err(outcome.err) }),
    );
}

/// Whether `typed` is the password of `user`, as `edel` would answer it.
fn check_own(user: &str, typed: String) -> cmd::Outcome {
    let mut bytes = typed.into_bytes();
    let password = Password::from_bytes(&bytes);
    bytes.fill(0);
    let (code, err) = match password::checker() {
        None => (
            1,
            tr("Your password could not be checked: no password helper is installed.").to_string(),
        ),
        Some(helper) => match password::check(&helper, user, password) {
            Checked::Right => (0, String::new()),
            Checked::Wrong => (i32::from(edel::exit::WRONG_PASSWORD), String::new()),
            Checked::NoChecker(why) => (
                1,
                trf(
                    "Your password could not be checked: {why}",
                    &[("why", &why)],
                ),
            ),
        },
    };
    cmd::Outcome {
        ok: code == 0,
        code: Some(code),
        out: String::new(),
        err,
    }
}

/// As [`ask`], but the command also gets `extra` after `what.args`, such as
/// the id of the app an Apps page changes (M7.20).
pub fn ask_with(
    near: &gtk::Widget,
    what: &'static Ask,
    extra: Vec<String>,
    running: impl Fn(bool) + 'static,
    done: impl FnOnce(cmd::Outcome) + 'static,
) {
    ask_full(near, what, extra, None, running, done);
}

/// As [`ask_with`], and `line` is what the command reads on standard input
/// after the password: the passphrase of a backup disk the Backup page erases
/// (M8.84, review fix 1). It is held by this dialog only, and is given to the
/// command on each try, never shown or logged.
pub fn ask_full(
    near: &gtk::Widget,
    what: &'static Ask,
    extra: Vec<String>,
    line: Option<String>,
    running: impl Fn(bool) + 'static,
    done: impl FnOnce(cmd::Outcome) + 'static,
) {
    let work = move |_: &str, password: String| -> Work {
        let args: Vec<String> = what
            .args
            .iter()
            .map(|word| word.to_string())
            .chain(extra.iter().cloned())
            .collect();
        let secret = line.clone();
        Box::new(move || {
            let words: Vec<&str> = args.iter().map(String::as_str).collect();
            cmd::edel_as_admin(&words, password, secret)
        })
    };
    dialog(near, what, work, running, done);
}

/// The dialog itself: `work` is given the person's login name and what they
/// typed, on each try.
fn dialog(
    near: &gtk::Widget,
    what: &'static Ask,
    work: impl Fn(&str, String) -> Work + 'static,
    running: impl Fn(bool) + 'static,
    done: impl FnOnce(cmd::Outcome) + 'static,
) {
    let user = users::read(users::current())
        .first()
        .map(|p| p.name.clone())
        .unwrap_or_default();
    let window = widgets::modal(near, tr(what.title), 380, |b| b.css_classes(["edel"]));
    let prompt = gtk::Label::builder()
        .label(tr(what.prompt))
        .xalign(0.0)
        .wrap(true)
        .build();
    let detail: Vec<gtk::Label> = what
        .detail
        .iter()
        .map(|line| {
            gtk::Label::builder()
                .label(tr(line))
                .xalign(0.0)
                .wrap(true)
                .css_classes(["edel-source"])
                .build()
        })
        .collect();
    // Already in the person's language, as the command says it.
    let note = what.note.and_then(|note| note()).map(|line| {
        gtk::Label::builder()
            .label(line)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["edel-source"])
            .build()
    });
    // The machine's name, typed as `edel factory-reset` asks for it.
    let machine = edel::install::machine_name();
    let name = what.name.then(|| {
        let label = gtk::Label::builder()
            .label(trf(
                "Type this computer's name, {name}",
                &[("name", &machine)],
            ))
            .xalign(0.0)
            .css_classes(["edel-source"])
            .build();
        (label, gtk::Entry::new())
    });
    let who = gtk::Label::builder()
        .label(trf("Password for {user}", &[("user", &user)]))
        .xalign(0.0)
        .css_classes(["edel-source"])
        .build();
    let entry = gtk::PasswordEntry::new();
    entry.set_show_peek_icon(false);
    let status = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .visible(false)
        .css_classes(["edel-error"])
        .build();
    let cancel = widgets::action(tr("Cancel"), false);
    let run = widgets::action(tr(what.button), !what.danger);
    if what.danger {
        run.add_css_class("edel-danger");
    }
    let buttons = widgets::dialog_buttons(&[&cancel, &run]);
    let body = widgets::dialog_body(12);
    body.append(&prompt);
    for line in detail.iter().chain(&note) {
        body.append(line);
    }
    if let Some((label, typed)) = &name {
        body.append(label);
        body.append(typed);
    }
    body.append(&who);
    body.append(&entry);
    body.append(&status);
    body.append(&buttons);
    window.set_child(Some(&body));
    // With a name to type, the button waits for it and a password.
    let ready: Rc<dyn Fn() -> bool> = match &name {
        Some((_, typed)) => {
            let (typed, entry, machine) = (typed.clone(), entry.clone(), machine.clone());
            Rc::new(move || {
                edel::install::is_machine_name(&typed.text(), &machine) && !entry.text().is_empty()
            })
        }
        None => Rc::new(|| true),
    };
    if let Some((_, typed)) = &name {
        let follow = {
            let (run, ready, command) = (
                run.clone(),
                ready.clone(),
                what.args.first().copied().unwrap_or_default(),
            );
            let last = Rc::new(std::cell::Cell::new(None));
            move || {
                let now = ready();
                run.set_sensitive(now);
                if last.replace(Some(now)) != Some(now) {
                    eprintln!("edel-settings: {command} ready {now}");
                }
            }
        };
        follow();
        let again = follow.clone();
        typed.connect_changed(move |_| again());
        entry.connect_changed(move |_| follow());
    }

    let done: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(Box::new(done))));
    let running: Rc<Running> = Rc::new(Box::new(running));
    let submit = {
        let (window, entry, status, run, cancel, done, running) = (
            window.clone(),
            entry.clone(),
            status.clone(),
            run.clone(),
            cancel.clone(),
            done.clone(),
            running.clone(),
        );
        Rc::new(move || {
            if !ready() {
                return;
            }
            // The entry's text is copied once, for the command, and the
            // entry is cleared at once.
            let password = entry.text().to_string();
            entry.set_text("");
            if password.is_empty() {
                status.set_label(tr("Type your password first."));
                status.set_visible(true);
                return;
            }
            entry.set_sensitive(false);
            run.set_sensitive(false);
            cancel.set_sensitive(false);
            status.set_visible(false);
            let busy = widgets::busy(&run);
            running(true);
            let over = Rc::new(std::cell::Cell::new(false));
            if what.long {
                let (window, over) = (window.clone(), over.clone());
                glib::timeout_add_local_once(ASIDE, move || {
                    if !over.get() {
                        window.set_visible(false);
                    }
                });
            }
            let (window, entry, status, run, cancel, done, running) = (
                window.clone(),
                entry.clone(),
                status.clone(),
                run.clone(),
                cancel.clone(),
                done.clone(),
                running.clone(),
            );
            let work = work(&user, password);
            let first = what.args.first().copied().unwrap_or_default();
            let ready = ready.clone();
            glib::spawn_future_local(async move {
                let Ok(outcome) = gio::spawn_blocking(work).await else {
                    over.set(true);
                    window.destroy();
                    return;
                };
                over.set(true);
                drop(busy);
                // CI clicks through the dialog and reads this line.
                eprintln!(
                    "edel-settings: {} asked, exit {}",
                    first,
                    outcome.code.map_or("none".into(), |c| c.to_string())
                );
                entry.set_sensitive(true);
                run.set_sensitive(ready());
                cancel.set_sensitive(true);
                if !outcome.ok && outcome.code == Some(i32::from(edel::exit::WRONG_PASSWORD)) {
                    running(false);
                    status.set_label(tr("Wrong password. Type it again."));
                    status.set_visible(true);
                    window.present();
                    entry.grab_focus();
                    return;
                }
                // Not `close`, which does nothing to a window stepped aside.
                window.destroy();
                if let Some(done) = done.borrow_mut().take() {
                    done(outcome);
                }
            });
        })
    };
    {
        let submit = submit.clone();
        run.connect_clicked(move |_| submit());
    }
    {
        let submit = submit.clone();
        entry.connect_activate(move |_| submit());
    }
    {
        let window = window.clone();
        cancel.connect_clicked(move |_| window.close());
    }
    let keys = gtk::EventControllerKey::new();
    {
        let window = window.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                window.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
    }
    window.add_controller(keys);
    window.present();
    match &name {
        Some((_, typed)) => typed.grab_focus(),
        None => entry.grab_focus(),
    };
}

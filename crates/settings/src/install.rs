//! The installer page (roadmap M6.6a): Edel OS from a stick onto this
//! computer's disk, shown only while the system runs from a stick
//! (`edel::install::from_a_stick`), or from somebody's own Edel OS on a USB
//! disk (`from_own_usb_disk`, M8.99), where the System page's row opens it,
//! an administrator's password allows the install (`ALLOW`) and the
//! person's own keyboard setting is left alone. It asks `edel::install::QUESTIONS` in
//! their order, the questions `edel install` asks on a terminal, each
//! checked by the same function (`language_answer`, `user_answer`,
//! `hostname_answer`), so the two never ask or refuse differently.
//!
//! The keyboard is applied as soon as it is a layout this machine knows, to
//! the person's own file on the stick, so the password is typed on the
//! keyboard it will be typed on later. The disks are offered by model and
//! size (`disk_choices`, read without root), and what `edel install --list`
//! says of them, their partitions included, is shown as it says it. Show
//! the plan writes a settings file of only the answers
//! (`Answers::settings_text`) and shows `edel install DISK --plan` word for
//! word; Erase and install stands for typing the disk's name and runs
//! `doas edel install DISK --settings FILE --yes --new-password-stdin`,
//! which on a stick asks the person on a screen of its own before it
//! erases anything (M8.114); a no there brings the plan back. The password
//! goes on standard input, never on a
//! command line or in the file (ADR-006, ADR-008). Encrypt your files
//! starts as `edel::install::encrypts_by_default` says for this computer,
//! and adds `--encrypt` or `--no-encrypt` only when turned the other way
//! (M8.2b). Protect your files starts as
//! `edel::install::PROTECTS_FILES_BY_DEFAULT` says and adds
//! `--protect-files` when on: the data partition on btrfs, with checksums
//! and a history of the homes (M8.81b, ADR-013).
//!
//! Return moves to the next question, and on the last one shows the plan
//! and gives the keyboard to Erase and install, so the whole page works
//! from the keyboard. Seam (ADR-008): the Welcome (M6.12) asks the same
//! list on a new machine, and Use a settings file (M6.6b) skips what a file
//! answers.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gio, glib};

use edel::exit;
use edel::i18n::{n_, tr, trf};
use edel::install::{self, Answers, DiskChoice};

use crate::ask::{self, Ask};
use crate::files::Files;
use crate::shortcuts::keys_of;
use crate::widgets::CONTROL_WIDTH;
use crate::{actions, cmd, icon, widgets};

/// The language suggested when the stick has none set.
pub(crate) const LANGUAGE: &str = "en_US.UTF-8";

/// The line under the buttons, which says what the install asks.
fn what_it_asks(own: bool) -> &'static str {
    if own {
        tr("Erase and install asks for your own password first.")
    } else {
        tr("Erase and install asks you once more, on a screen of its own.")
    }
}

/// Whether Settings lists the page: only while it runs from a stick.
pub fn shown() -> bool {
    install::from_a_stick()
}

/// Whether the page is there, but only behind the System page's row and
/// the search: on somebody's own USB disk (M8.99).
pub fn behind_system() -> bool {
    install::from_own_usb_disk()
}

/// What an install from somebody's own USB disk asks (M8.99): there an
/// administrator allows it, where a stick's own account has no password.
const ALLOW: Ask = Ask {
    title: n_("Erase and install"),
    prompt: n_("Everything on the disk you chose is erased. Nobody can undo it."),
    button: n_("Erase and install"),
    args: actions::INSTALL.args,
    detail: &[],
    note: None,
    name: false,
    danger: true,
    long: true,
};

/// One question of the form, so a problem lands under its own row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Language,
    Keyboard,
    TimeZone,
    User,
    Password,
    Again,
    Disk,
    Hostname,
}

/// What the person typed and chose, as text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Form {
    pub language: String,
    pub keyboard: String,
    pub user: String,
    pub password: String,
    pub again: String,
    /// The chosen disk's name, none when there is no disk to offer
    pub disk: Option<String>,
    /// The time zone, as `edel::timezones::answer` takes it
    pub timezone: String,
    pub hostname: String,
    pub preset: String,
    /// The profile (M7.6), a name of `edel::profiles::NAMES` or
    /// `install::NO_PROFILE`
    pub profile: String,
    /// The question keys a settings file answers already, which are not
    /// asked (M6.6b)
    pub skip: Vec<&'static str>,
    /// Whether a password is asked: not when the file names several people
    pub password_needed: bool,
    /// Whether the data is encrypted with the password (M8.2)
    pub encrypt: bool,
}

/// The questions an install that restores from a backup disk does not ask
/// (M8.84): the disk has the accounts and the settings.
const RESTORED: [&str; 4] = [
    "user",
    "network.hostname",
    "layout.preset",
    "system.profiles",
];

/// The question key each field asks, as `edel::install::QUESTIONS` names it.
fn key_of(field: Field) -> &'static str {
    match field {
        Field::Language => "region.language",
        Field::Keyboard => "region.keyboard",
        Field::TimeZone => "region.timezone",
        Field::User => "user",
        Field::Password | Field::Again => "password",
        Field::Disk => "disk",
        Field::Hostname => "network.hostname",
    }
}

/// The answers and the disk when every question is answered, else each
/// field's problem in the words the terminal uses. `rules` is the keyboard
/// list (`edel::keyboard::RULES`) when the machine has it.
pub fn check(form: &Form, rules: Option<&str>) -> Result<(Answers, String), Vec<(Field, String)>> {
    let password = if !form.password_needed {
        Ok(String::new())
    } else if form.password.is_empty() {
        Err(tr("a password cannot be empty").to_string())
    } else if form.password != form.again {
        Err(tr("the two passwords differ; type them again").to_string())
    } else if form.encrypt && !install::typable(&form.password) {
        Err(tr("the password opens the encrypted files at each start, where only a-z, A-Z, digits, spaces and signs can be typed for sure; choose such a password, or turn Encrypt your files off").to_string())
    } else {
        Ok(String::new())
    };
    let disk = form.disk.clone().ok_or_else(|| {
        tr("choose a disk to install on; plug one in if none is listed").to_string()
    });
    let answers = [
        (
            Field::Language,
            install::language_answer(form.language.trim()),
        ),
        (
            Field::Keyboard,
            edel::keyboard::normalize(form.keyboard.trim(), rules),
        ),
        (Field::User, install::user_answer(form.user.trim())),
        (
            if form.password.is_empty() {
                Field::Password
            } else {
                Field::Again
            },
            password,
        ),
        (
            Field::TimeZone,
            edel::timezones::answer(form.timezone.trim()),
        ),
        (
            Field::Hostname,
            install::hostname_answer(form.hostname.trim()),
        ),
        (Field::Disk, disk),
    ]
    // A question the file answers is not asked, so it has no answer.
    .map(|(field, answer)| {
        if form.skip.contains(&key_of(field)) {
            (field, Ok(None))
        } else {
            (field, answer.map(Some))
        }
    });
    let problems: Vec<(Field, String)> = answers
        .iter()
        .filter_map(|(field, answer)| answer.clone().err().map(|why| (*field, why)))
        .collect();
    let [language, keyboard, user, _, timezone, hostname, disk] =
        answers.map(|(_, a)| a.ok().flatten());
    if !problems.is_empty() {
        return Err(problems);
    }
    let answers = Answers {
        language,
        keyboard,
        user,
        ssh_key: None,
        timezone,
        hostname,
        preset: (!form.skip.contains(&"layout.preset")).then(|| form.preset.clone()),
        profile: (!form.skip.contains(&"system.profiles")).then(|| form.profile.clone()),
    };
    Ok((answers, disk.unwrap_or_default()))
}

/// `edel install`'s arguments for the plan of `disk` with `file`, or for
/// the install itself, given the password on standard input when
/// `password` says one was asked, and `--encrypt` or `--no-encrypt` when
/// `encrypt` asks other than this computer's default (M8.2b), and
/// `--protect-files` when `protect` asks for it (M8.81b), and `--online`
/// when `online` does (M8.17b).
pub fn install_args(
    disk: &str,
    file: &Path,
    plan: bool,
    password: bool,
    encrypt: Option<bool>,
    protect: bool,
    online: bool,
) -> Vec<String> {
    let mut args: Vec<String> = actions::INSTALL
        .args
        .iter()
        .map(|word| word.to_string())
        .collect();
    args.extend([
        format!("/dev/{disk}"),
        "--settings".to_string(),
        file.display().to_string(),
    ]);
    args.push(if plan { "--plan" } else { "--yes" }.into());
    match encrypt {
        Some(true) => args.push("--encrypt".into()),
        Some(false) => args.push("--no-encrypt".into()),
        None => {}
    }
    if protect {
        args.push("--protect-files".into());
    }
    if online {
        args.push("--online".into());
    }
    // The plan reads no password; it says the data is encrypted with it.
    if password {
        args.push("--new-password-stdin".into());
    }
    args
}

/// What `edel install` said, for the page: its plan as it prints it, or a
/// failure's last line as a sentence, without the command's name, under
/// what it printed before it (`docs/MESSAGES.md`).
pub fn said(run: &cmd::Outcome) -> String {
    let text = run.shown();
    if run.ok {
        // The command's own last line, on leaving out `--plan`, is for a
        // terminal; here the buttons say what comes next.
        return match text.trim_end().rsplit_once('\n') {
            Some((plan, last)) if last.starts_with("edel install: ") => plan.to_string(),
            _ => text,
        };
    }
    let text = text.trim_end();
    let (before, last) = text.rsplit_once('\n').unwrap_or(("", text));
    let last = crate::status::sentence(crate::status::unprefixed(last));
    if before.trim().is_empty() {
        last
    } else {
        format!("{last}\n\n{}", before.trim_end())
    }
}

/// The part of `edel install --list`'s text about the disk `name`: its line
/// and its partitions' lines under it.
pub fn disk_block<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    let head = format!("/dev/{name}: ");
    list.split("\n\n")
        .map(str::trim)
        .find(|block| block.starts_with(&head))
}

/// Where the answers are written: the person's runtime folder, which only
/// they and root read.
fn answers_file() -> PathBuf {
    glib::user_runtime_dir().join("edel-install.toml")
}

/// Writes `text` where only its owner reads it.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(text.as_bytes())
}

/// A settings file `edel install --find-settings` found on another disk
/// (M6.6b).
struct Found {
    text: String,
    /// Where it was, as `edel install` says it
    place: String,
    /// How many people it names
    people: usize,
    /// The question keys it answers
    answered: Vec<&'static str>,
}

/// The disk a found file is on, from `edel install`'s "found FILE on
/// /dev/sdb1"; the whole line when it reads otherwise (another language).
fn device_of(place: &str) -> &str {
    place
        .rsplit_once(" on ")
        .map_or(place, |(_, device)| device)
}

/// The words for what a file answers, by the rows' own titles.
fn answered_words(answered: &[&str]) -> String {
    answered
        .iter()
        .filter_map(|key| match *key {
            "region.language" => Some(tr("Language")),
            "region.keyboard" => Some(tr("Keyboard")),
            "user" => Some(tr("Who logs in")),
            "network.hostname" => Some(tr("Computer name")),
            "layout.preset" => Some(tr("Layout")),
            "system.profiles" => Some(tr("Profile")),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A profile's name in the Profile row: None, or the profile's title.
fn profile_title(name: &str) -> String {
    if name == install::NO_PROFILE {
        tr("None").to_string()
    } else {
        edel::profiles::title(name)
    }
}

/// The Profile row's line: what the chosen profile brings, or what a
/// profile is while none is chosen.
fn profile_line(name: &str) -> String {
    if name == install::NO_PROFILE {
        tr("Apps and add-ons for one kind of work, if you like. Change it any time in Settings.")
            .to_string()
    } else {
        edel::profiles::about(name)
    }
}

/// What the hero above the form says: the welcome, an install under way,
/// one that finished, or one that did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Welcome,
    Installing,
    Installed,
    Failed,
}

/// The page's controls and its state.
struct Ui {
    /// Whether this is somebody's own Edel OS on a USB disk (M8.99)
    own: bool,
    hero: widgets::Hero,
    stage: Cell<Stage>,
    problem: gtk::Label,
    /// Under the buttons: what the install asks, or why it was stopped
    asks: gtk::Label,
    /// The card that offers a settings file found on another disk
    file_card: gtk::Box,
    file_line: gtk::Label,
    use_file: gtk::Button,
    stop_file: gtk::Button,
    found: RefCell<Option<Found>>,
    /// Whether the found file is used, so only the rest is asked
    using: Cell<bool>,
    /// The Layout row's choice, hidden when the file sets the preset
    preset_widget: gtk::Widget,
    /// The Profile row's choice, hidden when the file names profiles
    profile_widget: gtk::Widget,
    language: Rc<widgets::Choice>,
    /// The language codes, by the language choice's index
    languages: Vec<String>,
    keyboard: Rc<widgets::Choice>,
    /// The keyboard layouts, by the keyboard choice's index
    keyboards: RefCell<Vec<String>>,
    /// The time zone choice, by the index of `zones`
    zone: Rc<widgets::Choice>,
    /// The zones the choice lists, in its order
    zones: Vec<String>,
    /// The Restore from a backup disk switch (M8.84)
    restore: gtk::Switch,
    /// More options, whose every row the backup disk answers
    more: gtk::Expander,
    user: gtk::Entry,
    password: gtk::PasswordEntry,
    again: gtk::PasswordEntry,
    hostname: gtk::Entry,
    presets: Vec<&'static str>,
    preset: Rc<widgets::Choice>,
    /// None first, then the release's profiles
    profiles: Vec<&'static str>,
    profile: Rc<widgets::Choice>,
    /// The Profile row's line: what the chosen profile brings
    profile_line: gtk::Label,
    disks: Vec<DiskChoice>,
    disk: Option<Rc<widgets::Choice>>,
    /// The Encrypt your files switch, on when this computer's default is
    encrypt: gtk::Switch,
    encrypt_default: bool,
    encrypt_line: gtk::Label,
    /// The Protect your files switch (M8.81b)
    protect: gtk::Switch,
    /// The Download the newest version switch, off: the stick's own copy
    /// installs with no network (M8.17b)
    online: gtk::Switch,
    /// The line under each row: its problem, else its own words
    lines: Vec<(Field, gtk::Label)>,
    /// The problems the last check found, by field
    problems: RefCell<Vec<(Field, String)>>,
    /// The review's values: the disk, the username, the language and the
    /// keyboard, as the answers stand
    review_disk: gtk::Label,
    review_user: gtk::Label,
    review_language: gtk::Label,
    review_keyboard: gtk::Label,
    review_zone: gtk::Label,
    review_encrypt: gtk::Label,
    /// What `edel install --list` says of the chosen disk
    list: gtk::Label,
    /// The run of `edel install --list`, once it is read
    listed: RefCell<Option<cmd::Outcome>>,
    plan: gtk::Label,
    show_plan: gtk::Button,
    erase: gtk::Button,
    restart: gtk::Button,
    /// The disk the plan shown is for, as the page named it; None while
    /// no plan is shown
    planned: RefCell<Option<DiskChoice>>,
    /// The keyboard suggested last, so a keyboard the person typed is kept
    suggested: RefCell<String>,
    /// The computer name suggested last
    suggested_name: RefCell<String>,
    /// The time zone suggested last, so a zone the person picked is kept
    suggested_zone: RefCell<String>,
    rules: Option<String>,
}

/// The welcome the hero shows until the person does something.
fn welcome(hero: &widgets::Hero, own: bool) {
    let (title, line) = if own {
        (
            tr("Install Edel on another computer"),
            tr(
                "It gets a clean Edel OS and a new account. Your own files stay on this USB disk. Nothing changes until you press Erase and install.",
            ),
        )
    } else {
        (
            tr("Welcome to Edel OS"),
            tr(
                "A few questions, then a plan to check. Nothing changes until you press Erase and install.",
            ),
        )
    };
    hero.show("page-install", false, false, title, line);
}

/// One row of the review: its title, then its value, which `summarize`
/// writes. Returns the value's label.
fn review_row(grid: &gtk::Grid, at: i32, title: &str) -> gtk::Label {
    let name = gtk::Label::builder()
        .label(title)
        .xalign(0.0)
        .valign(gtk::Align::Start)
        .css_classes(["edel-row-subtitle"])
        .build();
    let value = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .hexpand(true)
        .build();
    grid.attach(&name, 0, at, 1, 1);
    grid.attach(&value, 1, at, 1, 1);
    value
}

/// The keyboard layouts the choice offers, as their values and as their
/// names (the rules file's description, or the value without it): the
/// rules' layouts, the layout each language suggests where the list lacks it
/// (a variant such as `uz(latin)`), so the keyboard can follow every
/// language offered, and `suggested`, sorted by name. The Welcome (M6.12)
/// offers the same list.
pub(crate) fn keyboard_offer(rules: Option<&str>, suggested: &str) -> (Vec<String>, Vec<String>) {
    let mut layouts: Vec<(String, String)> = rules.map(edel::keyboard::layouts).unwrap_or_default();
    let wanted = std::iter::once(suggested.to_string()).chain(
        edel::languages::LANGUAGES
            .iter()
            .map(|l| first_layout(&install::suggested_keyboard(l.code)).to_string()),
    );
    for name in wanted {
        if !layouts.iter().any(|(listed, _)| *listed == name) {
            // Only a layout the list knows; without the list, the suggestion.
            let text = match rules {
                Some(r) => edel::keyboard::description(r, &name),
                None => Some(name.clone()),
            };
            if let Some(text) = text {
                layouts.push((name, text));
            }
        }
    }
    layouts.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let names: Vec<String> = layouts
        .iter()
        .map(|(name, text)| {
            if text.is_empty() {
                name.clone()
            } else {
                text.clone()
            }
        })
        .collect();
    let values: Vec<String> = layouts.into_iter().map(|(name, _)| name).collect();
    (values, names)
}

/// The first layout of a keyboard value, `ru` of `ru,us`.
pub(crate) fn first_layout(keyboard: &str) -> &str {
    keyboard.split(',').next().unwrap_or(keyboard)
}

/// The zones the time zone choice lists: tzdata's, the one `now` names and
/// each language's suggestion added when the list lacks them (so a machine
/// with no zone files still offers every language's zone), sorted by their
/// labels as the list is.
pub(crate) fn zone_list(now: &str) -> Vec<String> {
    let mut zones = edel::timezones::list_in(Path::new(edel::places::ZONEINFO_DIR));
    if zones.is_empty() {
        zones.push(edel::timezones::DEFAULT.to_string());
    }
    let suggested = edel::languages::LANGUAGES
        .iter()
        .map(|l| l.zone.to_string());
    for zone in std::iter::once(now.to_string()).chain(suggested) {
        if !zones.contains(&zone) {
            zones.push(zone);
        }
    }
    zones.sort_by_key(|zone| edel::timezones::label(zone));
    zones
}

/// An entry of the form, its text filled in.
fn entry(text: &str) -> gtk::Entry {
    gtk::Entry::builder()
        .text(text)
        .width_request(CONTROL_WIDTH)
        .css_classes(["edel-entry"])
        .build()
}

pub fn page() -> gtk::Widget {
    let (page, content, problem) = widgets::page(tr("Install Edel OS"), "");
    let files = Files::here();
    let language_now = files
        .person_file()
        .region
        .language
        .unwrap_or_else(|| LANGUAGE.to_string());
    let keyboard_now = install::suggested_keyboard(&language_now);
    let mut lines = Vec::new();

    // The welcome sits on the page itself; the install changes it as it goes.
    let hero = widgets::Hero::new(&content);
    hero.set_bare();
    let own = behind_system();
    welcome(&hero, own);

    // A settings file on another disk (M6.6b), shown once one is found, 20 px
    // below the welcome.
    let file_card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .visible(false)
        .margin_top(20)
        .build();
    let file_group = widgets::group(&file_card);
    // One row, as a notice reads: what was found on the left, the choice
    // on the right.
    let file_row = gtk::Box::builder()
        .spacing(12)
        .css_classes(["edel-row"])
        .build();
    let file_icon = icon::image("copy", 20);
    file_icon.set_valign(gtk::Align::Center);
    file_row.append(&file_icon);
    let file_words = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .hexpand(true)
        .valign(gtk::Align::Center)
        .build();
    file_words.append(
        &gtk::Label::builder()
            .label(tr("Found a settings file"))
            .xalign(0.0)
            .wrap(true)
            .build(),
    );
    let file_line = gtk::Label::builder()
        .xalign(0.0)
        .wrap(true)
        .css_classes(["edel-row-subtitle"])
        .build();
    file_words.append(&file_line);
    file_row.append(&file_words);
    let stop_file = widgets::action(tr("Answer every question"), false);
    let use_file = widgets::action(tr("Use it"), true);
    for button in [&stop_file, &use_file] {
        button.set_valign(gtk::Align::Center);
        file_row.append(button);
    }
    file_group.append(&file_row);
    content.append(&file_card);

    // The languages and keyboard layouts are the library's lists, so every
    // part shows the same names.
    widgets::step_heading(&content, 1, tr("Language and keyboard"));
    let choices = widgets::group(&content);
    let mut codes: Vec<String> = edel::languages::LANGUAGES
        .iter()
        .map(|language| language.code.to_string())
        .collect();
    let mut names: Vec<String> = edel::languages::LANGUAGES
        .iter()
        .map(edel::languages::label)
        .collect();
    // A language the person's file names that the list lacks is added last.
    if !codes.contains(&language_now) {
        codes.push(language_now.clone());
        names.push(language_now.clone());
    }
    let language_at = codes.iter().position(|c| *c == language_now).unwrap_or(0);
    let language = widgets::Choice::searchable(names);
    language.set_selected(language_at);
    language.set_width(CONTROL_WIDTH);
    let row = widgets::row(&choices, tr("Language"), &language.widget());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    lines.push((Field::Language, row.subtitle));

    let rules = std::fs::read_to_string(edel::keyboard::RULES).ok();
    let suggested = first_layout(&keyboard_now).to_string();
    let (keyboard_values, keyboard_names) = keyboard_offer(rules.as_deref(), &suggested);
    let keyboard_at = keyboard_values
        .iter()
        .position(|name| *name == suggested)
        .unwrap_or(0);
    let keyboard = widgets::Choice::searchable(keyboard_names);
    keyboard.set_selected(keyboard_at);
    keyboard.set_width(CONTROL_WIDTH);
    let row = widgets::row(&choices, tr("Keyboard"), &keyboard.widget());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    lines.push((Field::Keyboard, row.subtitle));

    // The time zone follows the language until the person picks one, as the
    // keyboard does. The zones are tzdata's; the file's own zone and each
    // language's suggestion are listed too, so the choice follows any of them.
    let zone_suggested = edel::timezones::suggested(&language_now).to_string();
    let zone_now = files
        .person_file()
        .region
        .timezone
        .unwrap_or_else(|| zone_suggested.clone());
    let zones = zone_list(&zone_now);
    let zone_at = zones.iter().position(|z| *z == zone_now).unwrap_or(0);
    let zone_names: Vec<String> = zones.iter().map(|z| edel::timezones::label(z)).collect();
    let zone = widgets::Choice::searchable(zone_names);
    zone.set_selected(zone_at);
    zone.set_width(CONTROL_WIDTH);
    let row = widgets::row(&choices, tr("Time zone"), &zone.widget());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    lines.push((Field::TimeZone, row.subtitle));

    widgets::step_heading(&content, 2, tr("Your account"));
    let you = widgets::group(&content);
    let restore = gtk::Switch::builder().valign(gtk::Align::Center).build();
    let row = widgets::row(
        &you,
        tr("Restore from a backup disk"),
        &restore.clone().upcast(),
    );
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(tr(
        "Makes no account now: the first start asks for the disk and brings back everyone's accounts, files and settings.",
    ));
    let user = entry("");
    let password = widgets::password_entry("", CONTROL_WIDTH);
    let again = widgets::password_entry("", CONTROL_WIDTH);
    for (field, title, control) in [
        (
            Field::User,
            tr("Your username"),
            user.clone().upcast::<gtk::Widget>(),
        ),
        (
            Field::Password,
            tr("Your password"),
            password.clone().upcast(),
        ),
        (
            Field::Again,
            tr("The same password again"),
            again.clone().upcast(),
        ),
    ] {
        let row = widgets::row(&you, title, &control);
        row.reset.set_visible(false);
        row.copy.set_visible(false);
        lines.push((field, row.subtitle));
    }

    widgets::step_heading(&content, 3, tr("Where to install"));
    let disk_group = widgets::group(&content);
    let disks = install::disk_choices(Path::new("/sys"), running().as_deref());
    let disk = if disks.is_empty() {
        widgets::note_row(
            &disk_group,
            tr("No other disk was found. Plug one in, then open this page again."),
        );
        None
    } else {
        let choice = widgets::Choice::new(disks.iter().map(|d| d.title.clone()).collect());
        choice.set_width(CONTROL_WIDTH);
        let row = widgets::row(&disk_group, tr("Disk"), &choice.widget());
        row.reset.set_visible(false);
        row.copy.set_visible(false);
        lines.push((Field::Disk, row.subtitle));
        Some(choice)
    };
    let list = widgets::output_row(&disk_group);
    // The data is encrypted with the password, the default on laptops and
    // computers with a screen (M8.2), as `edel install` decides it.
    let encrypt_default =
        install::encrypts_by_default(install::form_factor(Path::new("/sys")), true);
    let encrypt = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(encrypt_default)
        .build();
    let row = widgets::row(
        &disk_group,
        tr("Encrypt your files"),
        &encrypt.clone().upcast(),
    );
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    let encrypt_line = row.subtitle;
    // The data partition on btrfs, off unless Alimardon flips the default
    // (M8.81b, ADR-013).
    let protect = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(install::PROTECTS_FILES_BY_DEFAULT)
        .build();
    let row = widgets::row(
        &disk_group,
        tr("Protect your files"),
        &protect.clone().upcast(),
    );
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(tr(
        "Checks them for damage and keeps an hourly history of them, to bring back what was changed or deleted.",
    ));
    // Offline is the default, as it needs no network (M8.17b, Reliable).
    let online = gtk::Switch::builder()
        .valign(gtk::Align::Center)
        .active(false)
        .build();
    let row = widgets::row(
        &disk_group,
        tr("Download the newest version"),
        &online.clone().upcast(),
    );
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(tr(
        "Installs today's release from the internet, checked, instead of this stick's copy, which may be older.",
    ));

    let more = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .build();
    let more_group = widgets::group(&more);
    let hostname = entry("");
    let row = widgets::row(&more_group, tr("Computer name"), &hostname.clone().upcast());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    lines.push((Field::Hostname, row.subtitle));
    let presets: Vec<&'static str> = edel::settings::PRESETS.to_vec();
    let preset = widgets::Choice::new(presets.iter().map(|p| edel::presets::title(p)).collect());
    preset.set_width(CONTROL_WIDTH);
    let row = widgets::row(&more_group, tr("Layout"), &preset.widget());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(tr(
        "How windows and panels are laid out. Change it any time in Settings.",
    ));
    // One optional profile (M7.6): None, then the release's, each the apps
    // and add-ons a kind of work needs; the file gets only its name.
    let profiles: Vec<&'static str> = std::iter::once(install::NO_PROFILE)
        .chain(edel::profiles::NAMES.iter().copied())
        .collect();
    let profile = widgets::Choice::new(profiles.iter().map(|p| profile_title(p)).collect());
    profile.set_width(CONTROL_WIDTH);
    let row = widgets::row(&more_group, tr("Profile"), &profile.widget());
    row.reset.set_visible(false);
    row.copy.set_visible(false);
    row.subtitle.set_label(&profile_line(install::NO_PROFILE));
    let profile_line_label = row.subtitle;
    let more = widgets::disclosure(&content, tr("More options"), &more);

    widgets::step_heading(&content, 4, tr("Review and install"));
    let install_group = widgets::group(&content);
    // The answers as they stand, read before anything is erased; each change
    // writes its value again (`Ui::summarize`).
    let review = gtk::Grid::builder()
        .column_spacing(16)
        .row_spacing(6)
        .css_classes(["edel-row"])
        .build();
    let review_disk = review_row(&review, 0, tr("Install on"));
    let review_user = review_row(&review, 1, tr("Username"));
    let review_language = review_row(&review, 2, tr("Language"));
    let review_keyboard = review_row(&review, 3, tr("Keyboard"));
    let review_zone = review_row(&review, 4, tr("Time zone"));
    let review_encrypt = review_row(&review, 5, tr("Your files"));
    install_group.append(&review);
    let plan = widgets::output_row(&install_group);
    // The buttons sit centred under the plan, then a line says what the
    // install asks.
    // The row spans the card, so its line above does; the buttons sit in
    // its middle.
    let button_row = gtk::Box::builder().css_classes(["edel-row"]).build();
    let buttons = gtk::Box::builder()
        .spacing(10)
        .hexpand(true)
        .halign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(6)
        .build();
    button_row.append(&buttons);
    let show_plan = widgets::big_button(tr("Show the plan"), false);
    let erase = widgets::big_button(tr("Erase and install"), true);
    erase.add_css_class("destructive-action");
    erase.set_sensitive(false);
    let restart = widgets::big_button(tr("Restart now"), true);
    restart.set_visible(false);
    buttons.append(&show_plan);
    buttons.append(&erase);
    buttons.append(&restart);
    install_group.append(&button_row);
    let asks = gtk::Label::builder()
        .label(what_it_asks(own))
        .xalign(0.5)
        .justify(gtk::Justification::Center)
        .wrap(true)
        .margin_top(10)
        .css_classes(["edel-row-subtitle"])
        .build();
    content.append(&asks);

    let preset_widget = preset.widget();
    let profile_widget = profile.widget();
    let ui = Rc::new(Ui {
        own,
        hero,
        stage: Cell::new(Stage::Welcome),
        problem,
        asks,
        file_card,
        file_line,
        use_file,
        stop_file,
        found: RefCell::new(None),
        using: Cell::new(false),
        preset_widget,
        profile_widget,
        language,
        languages: codes,
        keyboard,
        keyboards: RefCell::new(keyboard_values),
        zone,
        zones,
        restore,
        more,
        user,
        password,
        again,
        hostname,
        presets,
        preset,
        profiles,
        profile,
        profile_line: profile_line_label,
        disks,
        disk,
        encrypt,
        encrypt_default,
        encrypt_line,
        protect,
        online,
        lines,
        problems: RefCell::new(Vec::new()),
        review_disk,
        review_user,
        review_language,
        review_keyboard,
        review_zone,
        review_encrypt,
        list,
        listed: RefCell::new(None),
        plan,
        show_plan,
        erase,
        restart,
        planned: RefCell::new(None),
        suggested: RefCell::new(keyboard_now),
        suggested_name: RefCell::new(String::new()),
        suggested_zone: RefCell::new(zone_suggested),
        rules,
    });
    ui.connect();
    // Each row's line starts with its own words.
    ui.show_problems(&[]);
    ui.summarize();
    ui.read_list();
    ui.find_file();
    // The page holds its state while it lives; the signals hold it weakly.
    let keep = ui.clone();
    page.connect_destroy(move |_| {
        let _ = &keep;
    });
    // The first question with no suggestion takes the keyboard, after the
    // window gave it to the sidebar's row, so the page is typed into at
    // once, from the keyboard alone.
    let weak = Rc::downgrade(&ui);
    page.connect_map(move |_| {
        let weak = weak.clone();
        glib::idle_add_local_once(move || {
            if let Some(ui) = weak.upgrade() {
                // A file found already takes the keyboard to Use it.
                if ui.file_card.is_visible() && ui.use_file.is_visible() {
                    ui.use_file.grab_focus();
                } else {
                    ui.user.grab_focus();
                }
                eprintln!(
                    "edel-settings: install page shown, {} disks",
                    ui.disks.len()
                );
            }
        });
    });
    page
}

/// The disk the system runs from, which is never offered.
/// What the page says when the disk chosen is gone or another took its
/// name (a stick pulled and another disk plugged in).
const DISKS_CHANGED: &str = n_(
    "The disks changed since this page opened, so nothing was changed. Open this page again to choose the disk.",
);

/// Whether `choice` is still a disk `sys` offers, by the same name, model,
/// size and serial number: the page read the list once, and the kernel gives a name
/// pulled out to the next disk plugged in, which must never be erased in
/// its place.
fn still_offered(sys: &Path, running: Option<&str>, choice: &DiskChoice) -> bool {
    install::disk_choices(sys, running).contains(choice)
}

fn running() -> Option<String> {
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    install::running_disk(&mountinfo, Path::new("/sys"))
}

impl Ui {
    fn connect(self: &Rc<Self>) {
        // The language and the keyboard are choices: nothing to type next.
        let order: Vec<gtk::Widget> = vec![
            self.user.clone().upcast(),
            self.password.clone().upcast(),
            self.again.clone().upcast(),
        ];
        // Return moves on to the next question shown; after the last it
        // shows the plan.
        for (at, widget) in order.iter().enumerate() {
            let rest: Vec<gtk::Widget> = order[at + 1..].to_vec();
            let weak = Rc::downgrade(self);
            let on_return = move || match rest.iter().find(|w| w.is_mapped()) {
                Some(next) => {
                    next.grab_focus();
                }
                None => {
                    if let Some(ui) = weak.upgrade() {
                        ui.show_the_plan();
                    }
                }
            };
            if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
                entry.connect_activate(move |_| on_return());
            } else if let Some(entry) = widget.downcast_ref::<gtk::PasswordEntry>() {
                entry.connect_activate(move |_| on_return());
            }
        }
        let changed = |ui: &Rc<Self>| {
            let weak = Rc::downgrade(ui);
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.stale();
                }
            }
        };
        for entry in [&self.user, &self.hostname] {
            let stale = changed(self);
            entry.connect_changed(move |_| stale());
        }
        for entry in [&self.password, &self.again] {
            let stale = changed(self);
            entry.connect_changed(move |_| stale());
        }
        let stale = changed(self);
        self.encrypt.connect_active_notify(move |_| stale());
        let stale = changed(self);
        self.protect.connect_active_notify(move |_| stale());
        let stale = changed(self);
        self.online.connect_active_notify(move |_| stale());
        let weak = Rc::downgrade(self);
        self.restore.connect_active_notify(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.restore_toggled();
            }
        });
        let weak = Rc::downgrade(self);
        self.encrypt.connect_active_notify(move |_| {
            // Restoring, the password only encrypts.
            if let Some(ui) = weak.upgrade().filter(|ui| ui.restoring()) {
                ui.show_rows();
            }
        });
        let stale = changed(self);
        self.zone.connect_changed(stale);
        let stale = changed(self);
        self.preset.connect_changed(stale);
        let weak = Rc::downgrade(self);
        let stale = changed(self);
        self.profile.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.profile_line
                    .set_label(&profile_line(&ui.profile_value()));
            }
            stale();
        });
        if let Some(disk) = &self.disk {
            disk.connect_changed(changed(self));
        }
        let weak = Rc::downgrade(self);
        self.language.connect_changed(move || {
            if let Some(ui) = weak.upgrade() {
                ui.language_picked();
            }
        });
        // The keyboard applies as soon as the person picks one.
        let weak = Rc::downgrade(self);
        self.keyboard.connect_changed(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.apply_keyboard(&ui.keyboard_value());
            ui.refresh_keyboard_line();
            ui.stale();
        });
        if let Some(disk) = &self.disk {
            let weak = Rc::downgrade(self);
            disk.connect_changed(move || {
                if let Some(ui) = weak.upgrade() {
                    ui.show_disk();
                }
            });
        }
        let weak = Rc::downgrade(self);
        self.user.connect_changed(move |entry| {
            let Some(ui) = weak.upgrade() else { return };
            // The computer name follows the login name until the person
            // types one: `ali-laptop`.
            let user = entry.text();
            let suggestion = if user.is_empty() {
                String::new()
            } else {
                install::suggested_hostname(user.trim(), install::form_factor(Path::new("/sys")))
            };
            if ui.hostname.text() == *ui.suggested_name.borrow() {
                ui.hostname.set_text(&suggestion);
            }
            *ui.suggested_name.borrow_mut() = suggestion;
        });
        let weak = Rc::downgrade(self);
        self.use_file.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.set_using(true);
            }
        });
        let weak = Rc::downgrade(self);
        self.stop_file.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.set_using(false);
            }
        });
        let weak = Rc::downgrade(self);
        self.show_plan.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.show_the_plan();
            }
        });
        let weak = Rc::downgrade(self);
        self.erase.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.erase_pressed();
            }
        });
        let weak = Rc::downgrade(self);
        self.restart.connect_clicked(move |button| {
            button.set_sensitive(false);
            let busy = widgets::busy(button);
            let button = button.clone();
            let weak = weak.clone();
            glib::spawn_future_local(async move {
                // A restart that fails says why on the page, not only in
                // the log (the review of 2026-10-25, again on 2026-10-31).
                let ran = gio::spawn_blocking(cmd::restart).await;
                drop(busy);
                let why = match ran {
                    Ok(run) if run.ok => return,
                    Ok(run) => run.shown(),
                    Err(_) => String::new(),
                };
                button.set_sensitive(true);
                eprintln!("edel-settings: install restart failed: {why}");
                if let Some(ui) = weak.upgrade() {
                    ui.say_problem(&restart_failed(&why));
                }
            });
        });
    }

    /// The language code the language choice shows.
    fn language_code(&self) -> String {
        self.languages
            .get(self.language.selected())
            .cloned()
            .unwrap_or_default()
    }

    /// The layout the keyboard choice shows, such as `ru` or `uz(latin)`.
    fn keyboard_layout(&self) -> String {
        self.keyboards
            .borrow()
            .get(self.keyboard.selected())
            .cloned()
            .unwrap_or_default()
    }

    /// The keyboard the form uses: the layout, with `us` after one that types
    /// no Latin letters.
    fn keyboard_value(&self) -> String {
        install::keyboard_for(&self.keyboard_layout())
    }

    /// The time zone the choice shows, such as `Europe/Berlin`.
    fn zone_value(&self) -> String {
        self.zones
            .get(self.zone.selected())
            .cloned()
            .unwrap_or_default()
    }

    /// The language changed: the keyboard follows it while the person has not
    /// picked one of their own.
    fn language_picked(&self) {
        let zone_suggestion = edel::timezones::suggested(&self.language_code()).to_string();
        if self.zone_value() == *self.suggested_zone.borrow() {
            if let Some(at) = self.zones.iter().position(|z| *z == zone_suggestion) {
                self.zone.set_selected(at);
            }
        }
        *self.suggested_zone.borrow_mut() = zone_suggestion;
        let suggestion = install::suggested_keyboard(&self.language_code());
        if self.keyboard_value() == *self.suggested.borrow() {
            let at = self
                .keyboards
                .borrow()
                .iter()
                .position(|layout| *layout == first_layout(&suggestion));
            // A layout the list lacks leaves the choice as it is.
            if let Some(at) = at {
                self.keyboard.set_selected(at);
            }
        }
        *self.suggested.borrow_mut() = suggestion;
        self.apply_keyboard(&self.keyboard_value());
        self.refresh_keyboard_line();
        self.stale();
    }

    /// The words a row's line shows when its answer has no problem.
    fn default_line(&self, field: Field) -> String {
        match field {
            Field::Keyboard if self.keyboard_value().contains(',') => trf(
                "English (US) is added, to type your username and password; {keys} switches",
                &[("keys", &keys_of(&Files::here(), "next_keyboard_layout"))],
            ),
            Field::User => {
                tr("Lowercase, such as ali. Your home folder takes this name.").to_string()
            }
            Field::Password if self.restoring() => tr(
                "Opens this computer's encrypted files at each start. Your account gets its own password back.",
            )
            .to_string(),
            Field::Password => tr("You type it to log in and to change the system.").to_string(),
            Field::Hostname => tr("How other computers on the network see this one.").to_string(),
            Field::Disk => {
                tr("Everything on it is erased. What it holds now is listed below.").to_string()
            }
            Field::TimeZone => tr("The clock shows this zone's time.").to_string(),
            Field::Language | Field::Keyboard | Field::Again => String::new(),
        }
    }

    /// Shows a row's line: its problem when it has one, else its own words.
    fn show_line(&self, field: Field, line: &gtk::Label) {
        let problem = self
            .problems
            .borrow()
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, words)| words.clone());
        match problem {
            Some(words) => {
                // The terminal's words, as a sentence under a row.
                line.set_label(&crate::status::sentence(&words));
                line.add_css_class("edel-error");
                line.remove_css_class("edel-warn");
            }
            None => {
                line.set_label(&self.default_line(field));
                line.remove_css_class("edel-error");
                // The disk's line warns: what it holds is erased.
                if field == Field::Disk {
                    line.add_css_class("edel-warn");
                } else {
                    line.remove_css_class("edel-warn");
                }
            }
        }
    }

    /// The review's values, as the answers stand now.
    fn summarize(&self) {
        let disk = match self
            .disk
            .as_ref()
            .and_then(|d| self.disks.get(d.selected()))
        {
            Some(disk) => disk.title.clone(),
            None => tr("No disk chosen").to_string(),
        };
        let user = if self.restoring() {
            tr("From the backup disk").to_string()
        } else if self.skipped().contains(&"user") {
            tr("From the settings file").to_string()
        } else {
            let typed = self.user.text().trim().to_string();
            if typed.is_empty() {
                tr("Not given yet").to_string()
            } else {
                typed
            }
        };
        self.review_disk.set_label(&disk);
        self.review_user.set_label(&user);
        self.review_language.set_label(&self.language.chosen_text());
        self.review_keyboard.set_label(&self.keyboard.chosen_text());
        self.review_zone.set_label(&self.zone.chosen_text());
        let encrypted = self.encrypted();
        self.review_encrypt.set_label(if encrypted {
            tr("Encrypted with your password")
        } else {
            tr("Not encrypted")
        });
        self.encrypt_line.set_label(if encrypted {
            tr("Only your password opens them. This computer asks for it at each start.")
        } else {
            tr("Anyone who has this disk can read them.")
        });
    }

    /// Whether the data will be encrypted: as the switch says, while the
    /// install gives a password to encrypt with.
    fn encrypted(&self) -> bool {
        self.password_needed() && self.encrypt.is_active()
    }

    /// `--encrypt` or `--no-encrypt` when the switch says other than this
    /// computer's default; without a password the install leaves it plain.
    /// Restoring, it always says, as nobody's password decides it.
    fn encrypt_asked(&self) -> Option<bool> {
        let on = self.encrypt.is_active();
        if self.restoring() {
            return Some(on);
        }
        (self.password_needed() && on != self.encrypt_default).then_some(on)
    }

    /// The keyboard's line says what a second layout is for, as the
    /// keyboard changes.
    fn refresh_keyboard_line(&self) {
        if let Some((field, line)) = self.lines.iter().find(|(f, _)| *f == Field::Keyboard) {
            self.show_line(*field, line);
        }
    }

    /// The keyboard written to the person's file once it is a layout this
    /// machine knows, so it applies at once; `us`, the default, taken out.
    /// Not on somebody's own USB disk, whose keyboard is theirs (M8.99).
    fn apply_keyboard(&self, value: &str) {
        if self.own {
            return;
        }
        let Ok(layouts) = edel::keyboard::normalize(value, self.rules.as_deref()) else {
            return;
        };
        let wanted = (layouts != "us").then_some(layouts.as_str());
        if Files::here().person_file().region.keyboard.as_deref() == wanted {
            return;
        }
        if let Err(why) = Files::here().set("region.keyboard", wanted) {
            self.say_problem(&why);
        }
    }

    /// The disk chosen, as the page named it.
    fn chosen_disk(&self) -> Option<DiskChoice> {
        self.disk
            .as_ref()
            .and_then(|d| self.disks.get(d.selected()))
            .cloned()
    }

    /// The form as it stands.
    fn form(&self) -> Form {
        Form {
            language: self.language_code(),
            keyboard: self.keyboard_value(),
            user: self.user.text().to_string(),
            password: self.password.text().to_string(),
            again: self.again.text().to_string(),
            disk: self.chosen_disk().map(|d| d.name),
            timezone: self.zone_value(),
            hostname: self.hostname.text().to_string(),
            preset: self.presets[self.preset.selected().min(self.presets.len() - 1)].to_string(),
            profile: self.profile_value(),
            skip: self.skipped(),
            password_needed: self.password_needed(),
            encrypt: self.encrypted(),
        }
    }

    /// The profile chosen, `install::NO_PROFILE` for None.
    fn profile_value(&self) -> String {
        self.profiles[self.profile.selected().min(self.profiles.len() - 1)].to_string()
    }

    /// The question keys the file in use answers; none without one.
    fn skipped(&self) -> Vec<&'static str> {
        match self.found.borrow().as_ref() {
            Some(found) if self.using.get() => found.answered.clone(),
            _ if self.restoring() => RESTORED.to_vec(),
            _ => Vec::new(),
        }
    }

    /// Whether the new computer is restored from a backup disk at its first
    /// start (M8.84). A settings file in use says who has an account.
    fn restoring(&self) -> bool {
        self.restore.is_active() && !self.using.get()
    }

    /// Restore from a backup disk was switched: only the questions the disk
    /// does not answer stay, and Protect your files is on and stays on, as
    /// only such an install takes the backup.
    fn restore_toggled(&self) {
        let on = self.restore.is_active();
        eprintln!("edel-settings: install restore {on}");
        if on {
            self.protect.set_active(true);
        }
        self.protect.set_sensitive(!on);
        self.more.set_visible(!on);
        self.file_card
            .set_visible(!on && self.found.borrow().is_some());
        self.show_rows();
        self.show_problems(&[]);
        self.stale();
    }

    /// A password is asked unless the file in use names several people,
    /// who then log in with what the file gives them.
    /// Restoring, it only encrypts the data.
    fn password_needed(&self) -> bool {
        if self.restoring() {
            return self.encrypt.is_active();
        }
        !(self.using.get() && self.found.borrow().as_ref().is_some_and(|f| f.people > 1))
    }

    /// Looks for a settings file on another disk, once, and offers it.
    fn find_file(self: &Rc<Self>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let done =
                gio::spawn_blocking(|| cmd::edel_as_root(&["install", "--find-settings"], None))
                    .await;
            let Ok(run) = done else { return };
            if !run.ok {
                return;
            }
            let place = run
                .err
                .lines()
                .last()
                .unwrap_or_default()
                .trim_start_matches("edel install: ")
                .to_string();
            match edel::settings::read(&run.out) {
                Ok(read) => {
                    let answered = install::answered(&read.file);
                    ui.file_line.set_label(&trf(
                        "On {device}, answering {what}. Use it, and only the rest is asked.",
                        &[
                            ("device", device_of(&place)),
                            ("what", &answered_words(&answered)),
                        ],
                    ));
                    *ui.found.borrow_mut() = Some(Found {
                        text: run.out.clone(),
                        place,
                        people: read.file.users.len(),
                        answered,
                    });
                    ui.use_file.set_visible(true);
                }
                Err(why) => {
                    ui.file_line.set_label(&trf(
                        "{place}, but it cannot be used: {why}",
                        &[
                            ("place", &crate::status::capital(&place)),
                            ("why", &format!("{why:#}")),
                        ],
                    ));
                    ui.use_file.set_visible(false);
                }
            }
            ui.stop_file.set_visible(false);
            ui.file_card.set_visible(true);
            eprintln!("edel-settings: install found a settings file");
            // Nothing typed yet: the keyboard goes to Use it. The window's
            // own focus is asked, as the entry hands it to its text inside
            // and has_focus is false while the window is not yet active.
            let user_focused = ui
                .user
                .root()
                .and_then(|root| root.focus())
                .is_some_and(|w| w.is_ancestor(&ui.user) || w == ui.user);
            if user_focused && ui.user.text().is_empty() && ui.use_file.is_visible() {
                ui.use_file.grab_focus();
            }
        });
    }

    /// Shows the questions still asked: not those the file in use or the
    /// backup disk answers, nor a password nobody needs.
    fn show_rows(&self) {
        let skip = self.skipped();
        let password = self.password_needed();
        let rows: [(&str, gtk::Widget); 11] = [
            ("region.language", self.language.widget()),
            ("region.keyboard", self.keyboard.widget()),
            ("region.timezone", self.zone.widget()),
            ("user", self.user.clone().upcast()),
            ("password", self.password.clone().upcast()),
            ("password", self.again.clone().upcast()),
            // The data is encrypted with the password, so only asked with it.
            ("encrypt", self.encrypt.clone().upcast()),
            ("restore", self.restore.clone().upcast()),
            ("network.hostname", self.hostname.clone().upcast()),
            ("layout.preset", self.preset_widget.clone()),
            ("system.profiles", self.profile_widget.clone()),
        ];
        for (key, control) in &rows {
            let shown = match *key {
                "password" => password,
                "encrypt" => password || self.restoring(),
                "restore" => !self.using.get(),
                key => !skip.contains(&key),
            };
            if let Some(row) = control.parent() {
                row.set_visible(shown);
            }
        }
    }

    /// Uses the found file, asking only what it leaves open, or stops.
    fn set_using(&self, using: bool) {
        self.using.set(using);
        self.show_rows();
        self.use_file.set_visible(!using);
        self.stop_file.set_visible(using);
        if let Some(found) = self.found.borrow().as_ref() {
            let words = if using {
                trf(
                    "{place}. In use: it answers {what}, so only the rest is asked.",
                    &[
                        ("place", &crate::status::capital(&found.place)),
                        ("what", &answered_words(&found.answered)),
                    ],
                )
            } else {
                trf(
                    "{place}. It answers: {what}. Use it, and only the rest is asked.",
                    &[
                        ("place", &crate::status::capital(&found.place)),
                        ("what", &answered_words(&found.answered)),
                    ],
                )
            };
            self.file_line.set_label(&words);
        }
        eprintln!("edel-settings: install file used {using}");
        self.stale();
        // The keyboard goes to the first question left that is empty.
        let order: [gtk::Widget; 3] = [
            self.user.clone().upcast(),
            self.password.clone().upcast(),
            self.again.clone().upcast(),
        ];
        let empty = |w: &gtk::Widget| {
            w.downcast_ref::<gtk::Editable>()
                .is_none_or(|e| e.text().is_empty())
        };
        match order
            .iter()
            .find(|w| w.parent().is_some_and(|r| r.is_visible()) && empty(w))
        {
            Some(next) => {
                next.grab_focus();
            }
            None => {
                self.show_plan.grab_focus();
            }
        }
    }

    fn say_problem(&self, text: &str) {
        self.problem.set_label(text);
        self.problem.set_visible(!text.is_empty());
    }

    /// An answer changed: the plan shown is no longer this one.
    fn stale(&self) {
        self.asks.set_label(what_it_asks(self.own));
        if self.planned.borrow_mut().take().is_some() {
            widgets::say(&self.plan, "", false);
        }
        self.erase.set_sensitive(false);
        // Once the person changes an answer after a failed install, the hero
        // goes back to the welcome.
        if self.stage.get() == Stage::Failed {
            self.stage.set(Stage::Welcome);
            welcome(&self.hero, self.own);
        }
        self.summarize();
    }

    /// The install did not finish: the hero says so, and the plan's message
    /// says why.
    fn failed(&self) {
        self.stage.set(Stage::Failed);
        self.hero.show(
            "status-problem",
            false,
            true,
            tr("The install did not finish"),
            tr("The message below says what went wrong. Fix it and press Erase and install again."),
        );
    }

    /// Shows each field's problem under its row, and each other row its own
    /// words again.
    fn show_problems(&self, problems: &[(Field, String)]) {
        *self.problems.borrow_mut() = problems.to_vec();
        for (field, line) in &self.lines {
            self.show_line(*field, line);
        }
    }

    /// Checks the answers, writes them and shows `edel install --plan`.
    fn show_the_plan(self: &Rc<Self>) {
        self.say_problem("");
        self.apply_keyboard(&self.keyboard_value());
        let (answers, disk) = match check(&self.form(), self.rules.as_deref()) {
            Ok(done) => {
                self.show_problems(&[]);
                done
            }
            Err(problems) => {
                self.show_problems(&problems);
                if let Some((field, _)) = problems.first() {
                    self.focus(*field);
                }
                return;
            }
        };
        // The disk that brings everything back is never the one erased.
        if self.restoring() && install::is_backup_disk(Path::new("/sys"), &disk) {
            self.say_problem(tr(
                "That is a backup disk, and installing would erase it. Choose another disk to install on.",
            ));
            return;
        }
        let Some(choice) = self.chosen_disk().filter(|c| {
            c.name == disk && still_offered(Path::new("/sys"), running().as_deref(), c)
        }) else {
            self.say_problem(tr(DISKS_CHANGED));
            return;
        };
        let file = answers_file();
        let text = match self.found.borrow().as_ref() {
            Some(found) if self.using.get() => install::merged(&found.text, &answers),
            _ => answers.settings_text(),
        };
        let written = text.map_err(|e| format!("{e:#}")).and_then(|text| {
            write_private(&file, &text).map_err(|e| {
                trf(
                    "could not write {path}: {why}",
                    &[
                        ("path", &file.display().to_string()),
                        ("why", &e.to_string()),
                    ],
                )
            })
        });
        if let Err(why) = written {
            self.say_problem(&why);
            return;
        }
        self.show_plan.set_sensitive(false);
        widgets::say(&self.plan, tr("Working..."), false);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let args = install_args(
                &disk,
                &file,
                true,
                ui.password_needed() && !ui.restoring(),
                ui.encrypt_asked(),
                ui.protect.is_active(),
                ui.online.is_active(),
            );
            let done = gio::spawn_blocking(move || {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cmd::edel_as_root(&args, None)
            })
            .await;
            ui.show_plan.set_sensitive(true);
            let Ok(run) = done else { return };
            widgets::say(&ui.plan, &said(&run), !run.ok);
            eprintln!(
                "edel-settings: install plan for {disk}, exit {:?}",
                run.code
            );
            if run.ok {
                *ui.planned.borrow_mut() = Some(choice);
                ui.erase.set_sensitive(true);
                widgets::focus_with_in_view(ui.erase.upcast_ref(), ui.asks.upcast_ref());
            }
        });
    }

    /// Gives the keyboard to the row of `field`.
    fn focus(&self, field: Field) {
        match field {
            Field::Language => self.language.widget().grab_focus(),
            Field::Keyboard => self.keyboard.widget().grab_focus(),
            Field::TimeZone => self.zone.widget().grab_focus(),
            Field::User => self.user.grab_focus(),
            Field::Password => self.password.grab_focus(),
            Field::Again => self.again.grab_focus(),
            Field::Hostname => self.hostname.grab_focus(),
            Field::Disk => self.disk.as_ref().is_some_and(|d| d.widget().grab_focus()),
        };
    }

    /// Installs: `edel` asks the administrator's password first, or on a
    /// stick the person on a screen of its own (M8.114).
    fn erase_pressed(self: &Rc<Self>) {
        let Some(choice) = self.planned.borrow().clone() else {
            return;
        };
        let disk = choice.name.clone();
        if !still_offered(Path::new("/sys"), running().as_deref(), &choice) {
            self.stale();
            self.say_problem(tr(DISKS_CHANGED));
            return;
        }
        let password = self
            .password_needed()
            .then(|| self.password.text().to_string());
        let args = install_args(
            &disk,
            &answers_file(),
            false,
            password.is_some() && !self.restoring(),
            self.encrypt_asked(),
            self.protect.is_active(),
            self.online.is_active(),
        );
        if self.own {
            self.ask_then_install(choice, args, password);
            return;
        }
        let plan = self.plan.text().to_string();
        self.begin(&disk);
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let done = gio::spawn_blocking(move || {
                let args: Vec<&str> = args.iter().map(String::as_str).collect();
                cmd::edel_as_root(&args, password)
            })
            .await;
            match done {
                Ok(run) if run.code == Some(i32::from(exit::NOT_CONFIRMED)) => {
                    eprintln!("edel-settings: install on {disk} not confirmed");
                    ui.back(&choice, &plan);
                    let said = run.shown();
                    let last = said.trim_end().lines().last().unwrap_or_default();
                    ui.asks
                        .set_label(&crate::status::sentence(crate::status::unprefixed(last)));
                }
                Ok(run) => ui.finish(&disk, &run),
                Err(_) => {
                    let _ = std::fs::remove_file(answers_file());
                    ui.failed();
                }
            }
        });
    }

    /// Installs once the administrator typed their own password (M8.99).
    /// The new person's password goes to `edel` on the line after it. A
    /// wrong one puts the page back as it was, with the plan, and Cancel
    /// leaves it so.
    fn ask_then_install(
        self: &Rc<Self>,
        choice: DiskChoice,
        args: Vec<String>,
        password: Option<String>,
    ) {
        let plan = self.plan.text().to_string();
        let disk = choice.name.clone();
        let (ui, done) = (self.clone(), self.clone());
        ask::ask_full(
            self.erase.upcast_ref(),
            &ALLOW,
            args[ALLOW.args.len()..].to_vec(),
            password,
            move |running| {
                if running {
                    ui.begin(&choice.name);
                    return;
                }
                ui.back(&choice, &plan);
            },
            move |run| done.finish(&disk, &run),
        );
    }

    /// The install was not allowed: the page as it was, with the plan.
    fn back(&self, choice: &DiskChoice, plan: &str) {
        self.stage.set(Stage::Welcome);
        welcome(&self.hero, self.own);
        widgets::say(&self.plan, plan, false);
        *self.planned.borrow_mut() = Some(choice.clone());
        self.erase.set_sensitive(true);
        self.show_plan.set_sensitive(true);
        widgets::focus_with_in_view(self.erase.upcast_ref(), self.asks.upcast_ref());
    }

    /// The install starts: the page says so and takes no other press.
    fn begin(&self, disk: &str) {
        self.asks.set_label(what_it_asks(self.own));
        self.erase.set_sensitive(false);
        self.show_plan.set_sensitive(false);
        widgets::say(
            &self.plan,
            &trf(
                "Installing on {disk}. This takes a few minutes; keep the stick in.",
                &[("disk", disk)],
            ),
            false,
        );
        eprintln!("edel-settings: install started on {disk}");
        self.stage.set(Stage::Installing);
        self.hero.show(
            "page-install",
            true,
            false,
            tr("Installing Edel OS"),
            tr("This takes a few minutes. Keep the computer on."),
        );
    }

    fn forget_passwords(&self) {
        self.password.set_text("");
        self.again.set_text("");
    }

    /// The install is over: the page says how it went.
    fn finish(&self, disk: &str, run: &cmd::Outcome) {
        let _ = std::fs::remove_file(answers_file());
        eprintln!("edel-settings: install on {disk}, exit {:?}", run.code);
        // Only now, as a no to the question or a wrong password asks again.
        self.forget_passwords();
        if !run.ok {
            widgets::say(&self.plan, &said(run), true);
            self.show_plan.set_sensitive(true);
            *self.planned.borrow_mut() = None;
            self.failed();
            return;
        }
        self.stage.set(Stage::Installed);
        self.hero.show(
            "status-ok",
            false,
            false,
            tr("Edel OS is installed"),
            if self.restoring() {
                tr("Restart, take out the USB stick, and choose Restore from a backup disk on the Your account page.")
            } else {
                tr("Restart, take out the USB stick, and your computer starts Edel OS.")
            },
        );
        widgets::say(
            &self.plan,
            &trf(
                "Edel OS is installed on {disk}. Restart, and take the stick out when the screen goes dark.",
                &[("disk", disk)],
            ),
            false,
        );
        self.erase.set_visible(false);
        self.asks.set_visible(false);
        self.show_plan.set_visible(false);
        self.restart.set_visible(true);
        widgets::focus_in_view(self.restart.upcast_ref());
    }

    /// Reads what `edel install --list` says of the disks, once, and shows
    /// the chosen one's part.
    fn read_list(self: &Rc<Self>) {
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let done =
                gio::spawn_blocking(|| cmd::edel_as_root(&["install", "--list"], None)).await;
            if let Ok(run) = done {
                *ui.listed.borrow_mut() = Some(run);
                ui.show_disk();
            }
        });
    }

    /// What `edel install --list` says of the chosen disk, word for word;
    /// the whole message when it failed.
    fn show_disk(&self) {
        let listed = self.listed.borrow();
        let Some(run) = listed.as_ref() else { return };
        if !run.ok {
            widgets::say(&self.list, run.shown().trim_end(), true);
            return;
        }
        let name = self.form().disk.unwrap_or_default();
        widgets::say(
            &self.list,
            disk_block(&run.out, &name).unwrap_or_default(),
            false,
        );
    }
}

/// What the page says when Restart now fails: what happened, why, and
/// the other way to restart (docs/MESSAGES.md).
fn restart_failed(why: &str) -> String {
    let why = why.trim();
    if why.is_empty() {
        tr("Edel OS could not restart the computer. Restart it from the power menu.").to_string()
    } else {
        trf(
            "Edel OS could not restart the computer: {why}. Restart it from the power menu.",
            &[("why", why)],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        Form {
            language: "de_DE.UTF-8".into(),
            keyboard: "de".into(),
            user: "ali".into(),
            password: "secret".into(),
            again: "secret".into(),
            disk: Some("nvme0n1".into()),
            timezone: "Europe/Berlin".into(),
            hostname: "ali-laptop".into(),
            preset: "classic".into(),
            profile: "none".into(),
            skip: Vec::new(),
            password_needed: true,
            encrypt: true,
        }
    }

    #[test]
    fn a_disk_that_took_anothers_name_is_not_the_one_chosen() {
        let sys = std::env::temp_dir().join(format!("edel-settings-disks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&sys);
        let plug = |model: &str, sectors: &str| {
            let block = sys.join("block/sdb");
            std::fs::create_dir_all(block.join("device")).unwrap();
            std::fs::write(block.join("size"), sectors).unwrap();
            std::fs::write(block.join("device/model"), model).unwrap();
        };
        plug("Kingston", "31250000");
        std::fs::write(sys.join("block/sdb/device/serial"), "A1").unwrap();
        let chosen = install::disk_choices(&sys, None).remove(0);
        assert!(still_offered(&sys, None, &chosen));
        std::fs::write(sys.join("block/sdb/device/serial"), "B2").unwrap();
        assert!(
            !still_offered(&sys, None, &chosen),
            "another stick of the same model"
        );
        std::fs::write(sys.join("block/sdb/device/serial"), "A1").unwrap();
        plug("Backup", "1953525168");
        assert!(
            !still_offered(&sys, None, &chosen),
            "the backup disk is now sdb"
        );
        std::fs::remove_dir_all(&sys).unwrap();
    }

    #[test]
    fn an_encrypted_install_needs_a_password_the_start_can_type() {
        let umlaut = Form {
            password: "grüße".into(),
            again: "grüße".into(),
            ..form()
        };
        let problems = check(&umlaut, None).unwrap_err();
        assert!(
            problems.iter().any(
                |(field, why)| *field == Field::Again && why.contains("Encrypt your files off")
            ),
            "{problems:?}"
        );
        assert!(
            check(
                &Form {
                    encrypt: false,
                    ..umlaut
                },
                None
            )
            .is_ok()
        );
    }

    #[test]
    fn the_disk_a_file_is_on_reads_from_the_found_line() {
        assert_eq!(device_of("found a file on /dev/sdb1"), "/dev/sdb1");
        assert_eq!(device_of("anderswo"), "anderswo");
    }

    #[test]
    fn a_whole_form_gives_the_answers_the_terminal_would() {
        let (answers, disk) = check(&form(), None).unwrap();
        assert_eq!(disk, "nvme0n1");
        let text = answers.settings_text().unwrap();
        assert!(text.contains("[users.ali]\nadmin = true\n"), "{text}");
        assert!(text.contains("hostname = \"ali-laptop\""), "{text}");
        assert!(text.contains("keyboard = \"de\""), "{text}");
        assert!(!text.contains("classic"), "Classic applies anyway: {text}");
        assert!(
            !text.contains("secret"),
            "the password is never in the file"
        );
    }

    #[test]
    fn each_problem_lands_under_its_own_row() {
        let bad = Form {
            user: "root".into(),
            again: "other".into(),
            disk: None,
            hostname: "ali laptop".into(),
            ..form()
        };
        let fields: Vec<Field> = check(&bad, None)
            .unwrap_err()
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(
            fields,
            [Field::User, Field::Again, Field::Hostname, Field::Disk]
        );
        let empty = Form {
            password: String::new(),
            again: String::new(),
            ..form()
        };
        let problems = check(&empty, None).unwrap_err();
        assert_eq!(
            problems,
            [(Field::Password, "a password cannot be empty".to_string())]
        );
    }

    #[test]
    fn a_question_the_file_answers_is_not_asked_nor_refused() {
        let with_file = Form {
            user: String::new(),
            hostname: "bad name".into(),
            skip: vec!["user", "network.hostname", "layout.preset"],
            ..form()
        };
        let (answers, disk) = check(&with_file, None).unwrap();
        assert_eq!(disk, "nvme0n1");
        assert_eq!(answers.user, None);
        assert_eq!(answers.hostname, None);
        assert_eq!(answers.preset, None);
        assert_eq!(answers.keyboard.as_deref(), Some("de"));
        let several = Form {
            password: String::new(),
            again: String::new(),
            password_needed: false,
            ..with_file
        };
        assert!(check(&several, None).is_ok(), "no password asked");
        let text = edel::install::merged(
            "format = 1\n[users.bea]\nadmin = true\n[network]\nhostname = \"office-1\"\n",
            &check(&several, None).unwrap().0,
        )
        .unwrap();
        assert!(
            text.contains("hostname = \"office-1\"") && text.contains("[users.bea]"),
            "{text}"
        );
    }

    #[test]
    fn the_zone_is_refused_in_the_words_of_the_terminal() {
        let bad = Form {
            timezone: "../etc".into(),
            ..form()
        };
        let fields: Vec<Field> = check(&bad, None)
            .unwrap_err()
            .into_iter()
            .map(|p| p.0)
            .collect();
        assert_eq!(fields, [Field::TimeZone]);
        let (answers, _) = check(&form(), None).unwrap();
        assert_eq!(answers.timezone.as_deref(), Some("Europe/Berlin"));
    }

    #[test]
    fn the_zone_choice_holds_the_file_zone_and_each_languages() {
        let zones = zone_list("Asia/Tashkent");
        assert!(zones.contains(&"Asia/Tashkent".to_string()));
        for language in edel::languages::LANGUAGES {
            assert!(
                zones.contains(&language.zone.to_string()),
                "{}",
                language.zone
            );
        }
        assert!(!zones.is_empty());
    }

    #[test]
    fn shows_the_chosen_disks_part_of_the_list() {
        let list = "/dev/sda: SanDisk Ultra, 32 GB (removable, running from it, so not offered)\n  sda1: EDEL-ESP (vfat, 67 MB)\n\n/dev/nvme0n1: Samsung SSD 980, 512 GB\n  nvme0n1p3: Windows (ntfs, 420 GB)\n";
        assert_eq!(
            disk_block(list, "nvme0n1"),
            Some("/dev/nvme0n1: Samsung SSD 980, 512 GB\n  nvme0n1p3: Windows (ntfs, 420 GB)")
        );
        assert_eq!(disk_block(list, "nvme0"), None, "a name is never a prefix");
    }

    #[test]
    fn a_failed_install_reads_as_a_sentence_over_what_came_before() {
        let run = |ok, err: &str| cmd::Outcome {
            ok,
            code: Some(if ok { 0 } else { 1 }),
            out: "the plan".into(),
            err: err.into(),
        };
        assert_eq!(said(&run(true, "")), "the plan");
        let mut planned = run(true, "");
        planned.out = "the plan\nedel install: this was only the plan\n".into();
        assert_eq!(said(&planned), "the plan");
        assert_eq!(
            said(&run(
                false,
                "edel install: could not format the data partition /dev/sda4; the disk is only partly installed, so run edel install again"
            )),
            "Could not format the data partition /dev/sda4; the disk is only partly installed, so run edel install again."
        );
        assert_eq!(
            said(&run(false, "warning: x\nedel install: no room")),
            "No room.\n\nwarning: x"
        );
    }

    #[test]
    fn the_plan_and_the_install_are_the_commands_people_type() {
        let file = Path::new("/run/user/100/edel-install.toml");
        assert_eq!(
            install_args("sda", file, true, false, None, false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --plan"
        );
        assert_eq!(
            install_args("sda", file, true, true, None, false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --plan --new-password-stdin"
        );
        assert_eq!(
            install_args("sda", file, false, true, None, false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --yes --new-password-stdin"
        );
        assert_eq!(
            install_args("sda", file, false, false, None, false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --yes",
            "a file of several people gives no password"
        );
        assert_eq!(
            install_args("sda", file, true, true, Some(false), false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --plan --no-encrypt --new-password-stdin"
        );
        assert_eq!(
            install_args("sda", file, false, true, Some(true), false, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --yes --encrypt --new-password-stdin"
        );
        assert_eq!(
            install_args("sda", file, true, true, None, true, false).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --plan --protect-files --new-password-stdin"
        );
        assert_eq!(
            install_args("sda", file, false, false, None, false, true).join(" "),
            "install /dev/sda --settings /run/user/100/edel-install.toml --yes --online"
        );
    }
}

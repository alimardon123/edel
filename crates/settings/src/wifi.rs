//! A Wi-Fi network's own page (roadmap M8.106): the Network page's list
//! and this page share one `gtk::Stack`, as the Apps page does. It shows
//! what the network is (how it is protected, its signal, band, speed and
//! this computer's address on it), lets the person join it by itself or
//! mark it as one with limited data, and shows, copies or shares its
//! password as a QR code a phone's camera reads. Before the password is
//! shown the person types their own, once for each time the page is
//! opened, so somebody who passes by an open computer does not read it off
//! the screen; it guards the screen and not NetworkManager, whose `nmcli`
//! answers the people at the machine (group seat). The password is held
//! only while the page is open, is never logged, and is copied with the
//! hint that keeps it out of the clipboard's history.
//!
//! The page is made when it opens and follows the network list's own look
//! every few seconds: `network.rs` reads, [`update`] shows.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, gio, glib};

use edel::i18n::{n_, tr, trf};
use edel::network::{self, Detail, Profile, Snapshot, Wifi};
use edel::{places, users};

use crate::network::{Ui, act, ask as ask_to_join, join, signal_word};
use crate::{ask, card, icon, qr, widgets};

/// What stands for a hidden password: always as many dots, so they do not
/// tell its length.
const DOTS: &str = "••••••••";

/// What a clipboard's history leaves out, as password managers mark what
/// they copy; shell-ui's history reads the type's name.
const SECRET_HINT: &str = "x-kde-passwordManagerHint";

/// The person's own password, asked before a network's is shown.
static OWN: ask::Ask = ask::Ask {
    title: n_("Show the Wi-Fi password"),
    prompt: n_("Type your own password first, so nobody passing by can see it."),
    button: n_("Continue"),
    args: &["wifi-password"],
    detail: &[],
    note: None,
    name: false,
    danger: false,
    long: false,
};

/// The place a network's page is shown in, beside the list.
pub struct Place {
    pub stack: gtk::Stack,
    pub holder: gtk::Box,
    pub open: RefCell<Option<Rc<Open>>>,
}

/// The page of one network, while it is open.
pub struct Open {
    pub ssid: String,
    /// Whether it was a remembered network when the page was opened or
    /// last looked at
    saved: Cell<bool>,
    in_use: Cell<bool>,
    network: RefCell<Option<Wifi>>,
    device: RefCell<Option<String>>,
    profile: RefCell<Option<Profile>>,
    glance: card::Glance,
    main: gtk::Button,
    forget: gtk::Button,
    choices: gtk::Box,
    auto: gtk::Switch,
    limited: gtk::Switch,
    limited_row: widgets::Row,
    sharing: gtk::Box,
    password_row: gtk::Box,
    password: gtk::Label,
    show: gtk::Button,
    share: gtk::Button,
    code: gtk::Box,
    facts: gtk::Box,
    facts_shown: RefCell<Vec<(String, String)>>,
    /// Set while the page itself moves a switch.
    quiet: Cell<bool>,
    /// The network's password once the person typed their own.
    secret: RefCell<Option<String>>,
}

impl Open {
    /// Shows the password, or dots in its place.
    fn say_password(&self, password: Option<&str>) {
        let letters = password.map_or(0, |p| p.chars().count());
        // A long one wraps in the row; a short one keeps to its line.
        self.password.set_wrap(password.is_some());
        self.password
            .set_width_chars(i32::try_from(letters.min(24)).unwrap_or(-1));
        self.password.set_label(password.unwrap_or(DOTS));
        self.password.set_selectable(password.is_some());
        self.show.set_label(match password {
            Some(_) => tr("Hide"),
            None => tr("Show"),
        });
    }
}

/// The line under the network's name.
fn standing(snapshot: &Snapshot, network: Option<&Wifi>, saved: bool) -> String {
    let Some(network) = network else {
        return if snapshot.wifi_on {
            tr("Saved, not nearby.").to_string()
        } else {
            tr("Saved. Wi-Fi is off.").to_string()
        };
    };
    let signal = [("signal", signal_word(network.bars()))];
    if network.in_use {
        trf("Connected, {signal} signal.", &signal)
    } else if saved {
        trf("Saved, {signal} signal.", &signal)
    } else {
        trf("Not joined yet, {signal} signal.", &signal)
    }
}

/// How the network is protected, in the names routers use.
fn protection(security: &str) -> String {
    if security.is_empty() {
        tr("None, this network is open").to_string()
    } else {
        security.split_whitespace().collect::<Vec<_>>().join(", ")
    }
}

/// The facts about the network, each a title and its value; what is not
/// known is left out.
fn facts(
    network: Option<&Wifi>,
    profile: Option<&Profile>,
    on_it: Option<&Detail>,
) -> Vec<(String, String)> {
    let mut facts = Vec::new();
    let mut fact = |title: &str, value: Option<String>| {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            facts.push((title.to_string(), value));
        }
    };
    fact(
        tr("Security"),
        match (network, profile) {
            (Some(network), _) => Some(protection(&network.security)),
            (None, Some(profile)) => Some(protection(profile.security())),
            (None, None) => None,
        },
    );
    if let Some(network) = network {
        fact(
            tr("Signal"),
            Some(trf(
                "{percent}%, {word}",
                &[
                    ("percent", &network.signal.to_string()),
                    ("word", signal_word(network.bars())),
                ],
            )),
        );
        fact(
            tr("Frequency"),
            match (network.band(), network.channel) {
                (Some(band), Some(channel)) => Some(trf(
                    "{band}, channel {channel}",
                    &[("band", band), ("channel", &channel.to_string())],
                )),
                (Some(band), None) => Some(band.to_string()),
                (None, _) => None,
            },
        );
        fact(
            tr("Speed"),
            network
                .rate
                .map(|rate| trf("Up to {rate} Mbit/s", &[("rate", &rate.to_string())])),
        );
    }
    if let Some(on_it) = on_it {
        fact(tr("Address"), Some(on_it.addresses.join(", ")));
        fact(tr("Router"), on_it.gateway.clone());
        fact(tr("DNS"), Some(on_it.dns.join(", ")));
        fact(tr("Hardware address"), on_it.hardware.clone());
    }
    facts
}

/// Whether the network counts as one with limited data, and whether that
/// is NetworkManager's guess and not a person's word.
fn limited(profile: &Profile, on_it: Option<&Detail>) -> (bool, bool) {
    match profile.metered {
        Some(said) => (said, false),
        None => {
            let guess = on_it.is_some_and(|d| d.metered);
            (guess, guess)
        }
    }
}

/// The page's parts that every network has, not filled yet.
fn build(ssid: &str, holder: &gtk::Box) -> (Open, gtk::Button, widgets::Row, [gtk::Button; 2]) {
    card::clear(holder);
    let back = gtk::Button::builder()
        .halign(gtk::Align::Start)
        .css_classes(["edel-back"])
        .build();
    let words = gtk::Box::builder().spacing(4).build();
    words.append(&icon::image("back", 14));
    words.append(&gtk::Label::new(Some(tr("Network"))));
    back.set_child(Some(&words));
    back.update_property(&[gtk::accessible::Property::Label(tr("Back to the networks"))]);
    holder.append(&back);
    let glance = card::Glance::new(holder, "page-network");

    let main = widgets::action(tr("Connect"), true);
    let forget = widgets::action(tr("Forget"), false);
    forget.add_css_class("edel-danger");
    let buttons = gtk::Box::builder().spacing(10).margin_top(14).build();
    buttons.append(&main);
    buttons.append(&forget);
    holder.append(&buttons);

    let section = || {
        let section = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .build();
        holder.append(&section);
        section
    };
    let choices = section();
    widgets::heading(&choices, tr("Joining"));
    let group = widgets::group(&choices);
    let auto = gtk::Switch::new();
    let auto_row = widgets::row(&group, tr("Join automatically"), auto.upcast_ref());
    auto_row
        .subtitle
        .set_label(tr("Connect by itself whenever this network is nearby."));
    auto_row.reset.set_visible(false);
    let limited = gtk::Switch::new();
    let limited_row = widgets::row(&group, tr("Limited data"), limited.upcast_ref());
    limited_row.reset.set_visible(false);

    let sharing = section();
    widgets::heading(&sharing, tr("Password and sharing"));
    let group = widgets::group(&sharing);
    let password = gtk::Label::builder()
        .label(DOTS)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .xalign(1.0)
        .css_classes(["edel-value"])
        .build();
    let show = widgets::action(tr("Show"), false);
    let copy = widgets::action(tr("Copy"), false);
    let controls = gtk::Box::builder().spacing(10).build();
    controls.append(&password);
    controls.append(&show);
    controls.append(&copy);
    let row = widgets::row(&group, tr("Password"), controls.upcast_ref());
    row.reset.set_visible(false);
    // The words of the row are the password's, so the buttons say more.
    show.update_property(&[gtk::accessible::Property::Label(tr("Show the password"))]);
    copy.update_property(&[gtk::accessible::Property::Label(tr("Copy the password"))]);
    let password_row = controls
        .parent()
        .and_downcast::<gtk::Box>()
        .expect("a row is a box");
    let share = widgets::action(tr("Show code"), false);
    let share_row = widgets::row(&group, tr("Share with a QR code"), share.upcast_ref());
    share_row.subtitle.set_label(tr(
        "Point a phone's camera at the code and it joins this network.",
    ));
    share_row.reset.set_visible(false);
    share_row.copy.set_visible(false);
    let code = gtk::Box::builder()
        .halign(gtk::Align::Center)
        .margin_top(6)
        .margin_bottom(16)
        .visible(false)
        .build();
    group.append(&code);

    let about = section();
    widgets::heading(&about, tr("About this network"));
    let facts = widgets::group(&about);

    for section in [&choices, &sharing] {
        section.set_visible(false);
    }
    let open = Open {
        ssid: ssid.to_string(),
        saved: Cell::new(false),
        in_use: Cell::new(false),
        network: RefCell::new(None),
        device: RefCell::new(None),
        profile: RefCell::new(None),
        glance,
        main,
        forget,
        choices,
        auto,
        limited,
        limited_row,
        sharing,
        password_row,
        password,
        show,
        share,
        code,
        facts,
        facts_shown: RefCell::new(Vec::new()),
        quiet: Cell::new(false),
        secret: RefCell::new(None),
    };
    (open, back, auto_row, [copy, row.copy])
}

/// Opens the page of the network `ssid`.
pub fn open(ui: &Rc<Ui>, ssid: &str) {
    let Some(place) = &ui.place else { return };
    let (open, back, auto_row, [copy, copy_command]) = build(ssid, &place.holder);
    let open = Rc::new(open);
    *place.open.borrow_mut() = Some(open.clone());
    if let Some(snapshot) = ui.snapshot.borrow().as_ref() {
        update(ui, snapshot, None, None);
    }
    place.stack.set_visible_child_name("wifi");
    back.grab_focus();
    eprintln!("edel-settings: network page opens a network");

    back.connect_clicked({
        let ui = ui.clone();
        move |_| close(&ui)
    });
    open.main.connect_clicked({
        let (ui, open) = (ui.clone(), Rc::downgrade(&open));
        move |_| {
            if let Some(open) = open.upgrade() {
                connect(&ui, &open);
            }
        }
    });
    open.forget.connect_clicked({
        let (ui, ssid) = (ui.clone(), ssid.to_string());
        move |button| {
            let (ui, ssid) = (ui.clone(), ssid.clone());
            widgets::confirm(
                button.upcast_ref(),
                &trf("Forget {ssid}?", &[("ssid", &ssid)]),
                tr("This computer stops joining it, and its password is deleted here."),
                tr("Forget"),
                true,
                move || {
                    close(&ui);
                    let name = ssid.clone();
                    let doing = trf("Forgetting {ssid}", &[("ssid", &ssid)]);
                    act(&ui, doing, move || network::forget(&name));
                },
            );
        }
    });
    switch(
        ui,
        &open,
        &open.auto,
        &auto_row.copy,
        network::set_autoconnect,
        network::autoconnect_args,
    );
    switch(
        ui,
        &open,
        &open.limited,
        &open.limited_row.copy,
        network::set_metered,
        network::metered_args,
    );
    open.show.connect_clicked({
        let (ui, open) = (ui.clone(), Rc::downgrade(&open));
        move |_| {
            let Some(open) = open.upgrade() else { return };
            if open.password.label() != DOTS {
                open.say_password(None);
                return;
            }
            with_password(&ui, &open, |open, password| {
                open.say_password(Some(password));
            });
        }
    });
    copy.connect_clicked({
        let (ui, open) = (ui.clone(), Rc::downgrade(&open));
        move |button| {
            let Some(open) = open.upgrade() else { return };
            let button = button.clone();
            with_password(&ui, &open, move |_, password| {
                copy_secret(&button.clipboard(), password);
                button.set_label(tr("Copied"));
                let button = button.downgrade();
                glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
                    if let Some(button) = button.upgrade() {
                        button.set_label(tr("Copy"));
                    }
                });
            });
        }
    });
    copy_command.connect_clicked({
        let line = network::command_line(&network::password_args(ssid));
        move |button| {
            button.clipboard().set_text(&line);
            widgets::copied(button);
        }
    });
    open.share.connect_clicked({
        let (ui, open) = (ui.clone(), Rc::downgrade(&open));
        move |_| {
            let Some(open) = open.upgrade() else { return };
            if open.code.is_visible() {
                hide_code(&open);
                return;
            }
            let asks = open
                .profile
                .borrow()
                .as_ref()
                .is_some_and(Profile::has_password);
            if asks {
                with_password(&ui, &open, |open, password| {
                    show_code(open, Some(password));
                });
            } else {
                show_code(&open, None);
            }
        }
    });
    // The profile and the addresses, which the list does not read.
    crate::network::refresh(ui, false);
}

/// Goes back to the list, forgetting the password the page held.
pub fn close(ui: &Rc<Ui>) {
    let Some(place) = &ui.place else { return };
    let Some(open) = place.open.borrow_mut().take() else {
        return;
    };
    open.secret.borrow_mut().take();
    card::clear(&place.holder);
    place.stack.set_visible_child_name("list");
    ui.focus_row(&open.ssid);
}

/// Shows what NetworkManager says now on the open page, if one is.
pub fn update(
    ui: &Ui,
    snapshot: &Snapshot,
    profile: Option<(Profile, String)>,
    details: Option<&[Detail]>,
) {
    let Some(open) = ui.place.as_ref().and_then(|p| p.open.borrow().clone()) else {
        return;
    };
    let ssid = &open.ssid;
    let network = snapshot.networks.iter().find(|w| w.ssid == *ssid).cloned();
    let saved =
        snapshot.saved.iter().any(|s| s.name == *ssid) || network.as_ref().is_some_and(|w| w.saved);
    let device = snapshot.device_on(ssid).map(|d| d.name.clone());
    let in_use = network.as_ref().is_some_and(|w| w.in_use);
    if !ui.busy.get() {
        open.glance
            .show(in_use, ssid, &standing(snapshot, network.as_ref(), saved));
    }
    open.saved.set(saved);
    open.in_use.set(in_use);
    open.main.set_label(if in_use {
        tr("Disconnect")
    } else {
        tr("Connect")
    });
    if in_use {
        open.main.remove_css_class("edel-action-main");
    } else {
        open.main.add_css_class("edel-action-main");
    }
    open.main.set_visible(network.is_some());
    open.forget.set_visible(saved);
    // A reading that began for a page closed meanwhile is not this one's.
    if let Some((profile, _)) = profile.filter(|(_, name)| name == ssid) {
        *open.profile.borrow_mut() = Some(profile);
    }
    let profile = open.profile.borrow().clone().filter(|_| saved);
    let on_it = details.and_then(|all| all.iter().find(|d| Some(&d.device) == device.as_ref()));

    open.choices.set_visible(profile.is_some());
    if let Some(profile) = &profile {
        open.quiet.set(true);
        open.auto.set_active(profile.autoconnect);
        let (on, guessed) = limited(profile, on_it);
        // Without the addresses a guess is not known, so it is left alone.
        if details.is_some() || profile.metered.is_some() {
            open.limited.set_active(on);
        }
        open.limited_row.subtitle.set_label(if guessed {
            tr(
                "This looks like a phone's hotspot, so apps and updates wait for another network. Turn it off if the data is not limited.",
            )
        } else {
            tr("Apps and updates wait for another network, as on a phone's hotspot.")
        });
        open.quiet.set(false);
    }
    // An open network is shared without a password; a company's sign-in is
    // not to be shared this way at all.
    let has_password = profile.as_ref().is_some_and(Profile::has_password);
    let is_open = match (&network, &profile) {
        (Some(network), _) => !network.secured,
        (None, Some(profile)) => profile.key_mgmt.is_none(),
        (None, None) => false,
    };
    open.password_row.set_visible(has_password);
    open.sharing.set_visible(has_password || is_open);

    if details.is_some() || open.facts_shown.borrow().is_empty() {
        let now = facts(network.as_ref(), profile.as_ref(), on_it);
        if *open.facts_shown.borrow() != now {
            card::clear(&open.facts);
            for (title, value) in &now {
                widgets::fact_row(&open.facts, title, value);
            }
            *open.facts_shown.borrow_mut() = now;
        }
    }
    *open.network.borrow_mut() = network;
    *open.device.borrow_mut() = device;
}

/// Says on the open page what a change is doing.
pub fn doing(ui: &Ui, doing: &str) {
    if let Some(open) = ui.place.as_ref().and_then(|p| p.open.borrow().clone()) {
        open.glance
            .show(true, doing, tr("This can take a few seconds."));
    }
}

/// Connect or Disconnect.
fn connect(ui: &Rc<Ui>, open: &Open) {
    let ssid = &open.ssid;
    if open.in_use.get() {
        if let Some(device) = open.device.borrow().clone() {
            let doing = trf("Disconnecting from {ssid}", &[("ssid", ssid)]);
            act(ui, doing, move || network::leave(&device));
        }
        return;
    }
    let secured = open.network.borrow().as_ref().is_some_and(|w| w.secured);
    if secured && !open.saved.get() {
        // The list asks for a new network's password, in one place.
        let ssid = ssid.clone();
        close(ui);
        ask_to_join(ui, &ssid);
    } else {
        join(ui, ssid, open.saved.get(), None);
    }
}

/// Makes `control` run `set` on a thread of its own, and `copy` give the
/// `nmcli` command that does the same.
fn switch<E: std::fmt::Display + Send + 'static>(
    ui: &Rc<Ui>,
    open: &Rc<Open>,
    control: &gtk::Switch,
    copy: &gtk::Button,
    set: fn(&str, bool) -> Result<(), E>,
    args: fn(&str, bool) -> Vec<String>,
) {
    control.connect_active_notify({
        let (ui, open) = (ui.clone(), Rc::downgrade(open));
        move |control| {
            let Some(open) = open.upgrade().filter(|open| !open.quiet.get()) else {
                return;
            };
            let (ui, name, on) = (ui.clone(), open.ssid.clone(), control.is_active());
            glib::spawn_future_local(async move {
                let done = gio::spawn_blocking(move || set(&name, on)).await;
                ui.failed_with(done.ok().and_then(Result::err));
                crate::network::refresh(&ui, false);
            });
        }
    });
    let (control, ssid) = (control.downgrade(), open.ssid.clone());
    copy.connect_clicked(move |button| {
        let Some(control) = control.upgrade() else {
            return;
        };
        let line = network::command_line(&args(&ssid, control.is_active()));
        button.clipboard().set_text(&line);
        widgets::copied(button);
    });
}

/// Calls `then` with the network's password, once the person typed their
/// own on this page.
fn with_password(ui: &Rc<Ui>, open: &Rc<Open>, then: impl FnOnce(&Open, &str) + 'static) {
    let secret = open.secret.borrow().clone();
    if let Some(secret) = secret {
        then(open, &secret);
        return;
    }
    let (ui, weak) = (ui.clone(), Rc::downgrade(open));
    let (near, name, ui_asked) = (open.show.clone(), open.ssid.clone(), ui.clone());
    let read = move || {
        glib::spawn_future_local(async move {
            let read = gio::spawn_blocking(move || network::password(&name)).await;
            // The person may have gone back meanwhile.
            let Some(open) = weak.upgrade() else { return };
            match read {
                Ok(Ok(Some(secret))) => {
                    then(&open, &secret);
                    *open.secret.borrow_mut() = Some(secret);
                }
                Ok(Ok(None)) => ui.failed_with(Some(tr(
                    "This computer keeps no password for this network.",
                ))),
                Ok(Err(e)) => ui.failed_with(Some(format!("{e:#}"))),
                Err(_) => {}
            }
        });
    };
    // The stick's own account has no password to type.
    let live = users::read(users::current())
        .first()
        .is_some_and(|p| p.name == places::LIVE_USER);
    if live {
        read();
    } else {
        let ui = ui_asked;
        ask::own(near.upcast_ref(), &OWN, move |checked| match checked {
            Ok(()) => read(),
            Err(why) => ui.failed_with(Some(why)),
        });
    }
}

/// Copies `secret` with the hint that keeps it out of clipboard histories.
fn copy_secret(clipboard: &gdk::Clipboard, secret: &str) {
    let content = gdk::ContentProvider::new_union(&[
        gdk::ContentProvider::for_value(&secret.to_value()),
        gdk::ContentProvider::for_bytes(SECRET_HINT, &glib::Bytes::from_static(b"secret")),
    ]);
    if clipboard.set_content(Some(&content)).is_err() {
        eprintln!("edel-settings: the password could not be copied");
    }
}

fn show_code(open: &Open, password: Option<&str>) {
    let text = network::share_text(&open.ssid, password);
    let label = trf("QR code to join {ssid}", &[("ssid", &open.ssid)]);
    if let Some(picture) = qr::picture(&text, &label) {
        card::clear(&open.code);
        open.code.append(&picture);
        open.code.set_visible(true);
        open.share.set_label(tr("Hide code"));
    }
}

fn hide_code(open: &Open) {
    open.code.set_visible(false);
    card::clear(&open.code);
    open.share.set_label(tr("Show code"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use edel::network::{parse_details, parse_profile, parse_wifi};

    const HOME: &str = "*:Home:78:WPA2 WPA3:5180 MHz:36:540 Mbit/s\n";

    #[test]
    fn the_facts_say_what_is_known_and_leave_out_the_rest() {
        let network = parse_wifi(HOME).remove(0);
        let details = parse_details(
            "GENERAL.DEVICE:wlan0\nGENERAL.HWADDR:AA\\:BB\nGENERAL.METERED:no\nIP4.ADDRESS[1]:192.168.1.7/24\nIP4.GATEWAY:192.168.1.1\nIP4.DNS[1]:192.168.1.1\n",
        );
        let all = facts(Some(&network), None, details.first());
        let value = |title: &str| {
            all.iter()
                .find(|(t, _)| t == title)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(value("Security"), Some("WPA2, WPA3"));
        assert_eq!(value("Signal"), Some("78%, strong"));
        assert_eq!(value("Frequency"), Some("5 GHz, channel 36"));
        assert_eq!(value("Speed"), Some("Up to 540 Mbit/s"));
        assert_eq!(value("Router"), Some("192.168.1.1"));
        // A network out of range has only what this computer remembers.
        let profile =
            parse_profile("connection.autoconnect:yes\n802-11-wireless-security.key-mgmt:sae\n");
        assert_eq!(
            facts(None, Some(&profile), None),
            [("Security".to_string(), "WPA3".to_string())]
        );
        assert_eq!(protection(""), "None, this network is open");
    }

    #[test]
    fn a_persons_word_on_limited_data_wins_over_the_guess() {
        let guessed = Detail {
            metered: true,
            ..Detail::default()
        };
        let mut profile = Profile::default();
        assert_eq!(limited(&profile, None), (false, false));
        assert_eq!(limited(&profile, Some(&guessed)), (true, true));
        profile.metered = Some(false);
        assert_eq!(limited(&profile, Some(&guessed)), (false, false));
        profile.metered = Some(true);
        assert_eq!(limited(&profile, None), (true, false));
    }
}

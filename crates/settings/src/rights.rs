//! Why the person at the machine cannot change what belongs to the whole
//! computer, in one place for every page (Alimardon's retest of 2026-12-24).
//! `edel` refuses such a change from anyone who is no administrator, and a
//! stick's own account is none, on purpose: what it changed would be gone
//! at the next start. So the page says so beforehand, in plain words, and
//! its control waits, instead of a switch that turns back with `edel`'s
//! refusal under it.

use std::sync::OnceLock;

use edel::i18n::{n_, tr};
use edel::stick_rights::{ADDONS, KEYS};
use edel::users;

/// What holds the computer's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Edel OS runs from a stick, for trying it.
    Stick,
    /// The ISO keeps nothing after a restart, so add-ons wait (M8.108).
    Iso,
    /// The person is no administrator of this computer.
    Person,
}

/// What a held control's line says, in place of its help.
const STICK: &str = n_("You can change this once Edel OS is installed.");
const ISO: &str =
    n_("This disc keeps nothing after a restart, so add-ons wait until Edel OS is installed.");
const PERSON: &str = n_("Only an administrator can change this.");

impl Held {
    pub fn line(self) -> &'static str {
        tr(match self {
            Held::Stick => STICK,
            Held::Iso => ISO,
            Held::Person => PERSON,
        })
    }
}

/// What holds `key`, given whether the system runs from a stick, whether it
/// is the ISO, whether the person is an administrator, and whether the
/// stick's rule lets this change (`allowed`, `stick_rights`). An
/// administrator is held by nothing; a stick's account may change what
/// `stick_rights` allows and nothing else; the ISO takes no add-on.
pub fn held_by(key: &str, stick: bool, iso: bool, admin: bool, allowed: bool) -> Option<Held> {
    match (stick, admin) {
        (_, true) => None,
        (false, false) => Some(Held::Person),
        (true, false) if iso && key == ADDONS => Some(Held::Iso),
        (true, false) if allowed => None,
        (true, false) => Some(Held::Stick),
    }
}

/// Whether the person is an administrator, and whether the system runs from
/// a stick or the ISO, read once: neither the disk nor a person's group
/// changes while they are logged in.
fn facts() -> (bool, bool, bool) {
    static FACTS: OnceLock<(bool, bool, bool)> = OnceLock::new();
    *FACTS.get_or_init(|| {
        let people = users::read(users::current());
        let admin = people.first().is_some_and(|you| you.admin);
        (
            edel::install::from_a_stick(),
            edel::install::from_iso(),
            admin,
        )
    })
}

/// What holds `key` for the person now (`stick_rights::KEYS` is what a
/// stick's account may set), or none. The add-on list is not one key's
/// answer: see [`held_for_addon`].
pub fn held_for(key: &str) -> Option<Held> {
    let (stick, iso, admin) = facts();
    held_by(key, stick, iso, admin, KEYS.contains(&key))
}

/// What holds the add-on `name` for the person now: the list's rule, with
/// its offer and whether the image carries it by default (`offered`,
/// `default`, as `stick_rights::may_set` takes them).
pub fn held_for_addon(name: &str, offered: &[String], default: &[String]) -> Option<Held> {
    let (stick, iso, admin) = facts();
    let allowed = edel::stick_rights::may_set(&format!("{ADDONS}+={name}"), iso, offered, default);
    held_by(ADDONS, stick, iso, admin, allowed)
}

/// What holds the computer's settings for the person now, or none: the
/// whole computer, as every page that changes a key outside the stick's
/// list shows it.
pub fn held() -> Option<Held> {
    let (stick, iso, admin) = facts();
    held_by("", stick, iso, admin, false)
}

/// Whether the person may change the computer's settings.
pub fn free() -> bool {
    held().is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_administrator_changes_the_computer() {
        assert_eq!(held_by("network.hostname", false, false, true, false), None);
        assert_eq!(held_by("network.hostname", true, false, true, false), None);
        assert_eq!(
            held_by("network.hostname", true, false, false, false),
            Some(Held::Stick),
            "a stick, for what the stick's rule does not allow"
        );
        assert_eq!(
            held_by("network.hostname", false, false, false, false),
            Some(Held::Person),
            "a person who is no administrator"
        );
    }

    #[test]
    fn a_stick_lets_its_list_through_and_an_iso_holds_add_ons() {
        assert_eq!(held_by("region.timezone", true, false, false, true), None);
        assert_eq!(
            held_by(ADDONS, true, true, false, true),
            Some(Held::Iso),
            "the ISO keeps nothing, so no add-on"
        );
        assert_eq!(held_by(ADDONS, true, false, false, true), None);
        assert_eq!(
            held_by(ADDONS, true, false, false, false),
            Some(Held::Stick),
            "an add-on the stick's rule refuses"
        );
    }

    #[test]
    fn held_for_a_stick_an_iso_an_administrator_and_a_person_who_is_none() {
        // A stick's person, a disc, an administrator and a person of an
        // installed disk: the time zone, an add-on, the desktop.
        assert_eq!(
            held_by("region.timezone", true, false, false, true),
            None,
            "stick"
        );
        assert_eq!(
            held_by(ADDONS, true, true, false, true),
            Some(Held::Iso),
            "disc"
        );
        assert_eq!(held_by("desktop", true, false, true, false), None, "admin");
        assert_eq!(
            held_by("desktop", false, false, false, false),
            Some(Held::Person),
            "person"
        );
    }
}

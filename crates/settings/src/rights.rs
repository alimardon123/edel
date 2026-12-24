//! Why the person at the machine cannot change what belongs to the whole
//! computer, in one place for every page (Alimardon's retest of 2026-12-24).
//! `edel` refuses such a change from anyone who is no administrator, and a
//! stick's own account is none, on purpose: what it changed would be gone
//! at the next start. So the page says so beforehand, in plain words, and
//! its control waits, instead of a switch that turns back with `edel`'s
//! refusal under it.

use std::sync::OnceLock;

use edel::i18n::{n_, tr};
use edel::users;

/// What holds the computer's own settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// Edel OS runs from a stick, for trying it.
    Stick,
    /// The person is no administrator of this computer.
    Person,
}

/// What a held control's line says, in place of its help.
const STICK: &str = n_("You can change this once Edel OS is installed.");
const PERSON: &str = n_("Only an administrator can change this.");

impl Held {
    pub fn line(self) -> &'static str {
        tr(match self {
            Held::Stick => STICK,
            Held::Person => PERSON,
        })
    }
}

/// What holds, from whether the system runs from a stick and whether the
/// person is an administrator.
fn of(stick: bool, admin: bool) -> Option<Held> {
    match (stick, admin) {
        (_, true) => None,
        (true, false) => Some(Held::Stick),
        (false, false) => Some(Held::Person),
    }
}

/// What holds the computer's settings for the person now, or none. Read
/// once: neither the disk nor a person's group changes while they are
/// logged in.
pub fn held() -> Option<Held> {
    static HELD: OnceLock<Option<Held>> = OnceLock::new();
    *HELD.get_or_init(|| {
        let people = users::read(users::current());
        let admin = people.first().is_some_and(|you| you.admin);
        of(!admin && edel::install::from_a_stick(), admin)
    })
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
        assert_eq!(of(false, true), None);
        assert_eq!(of(true, true), None);
        assert_eq!(of(true, false), Some(Held::Stick));
        assert_eq!(of(false, false), Some(Held::Person));
    }
}

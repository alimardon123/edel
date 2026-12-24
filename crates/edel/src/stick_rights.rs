//! What a stick's own account (`live`, `places::LIVE_USER`) may change
//! (M8.108, part D), in one place for `edel` and for Settings. Trying Edel
//! OS from a stick changes nothing on the computer. What is set while trying
//! stays on the stick, over restarts too, so the stick's account may change
//! only the settings below, and the add-ons the image offers
//! that it does not carry by default. A disc (the ISO) keeps nothing at
//! all, so it takes no add-on. Everything else stays with an administrator.
//!
//! `edel` reads these rules when `live` asks (privilege.rs,
//! `live_may_change`); Settings reads them to say which controls wait.
//! The one list of keys is here, so the two never disagree.

use crate::i18n::trf;
use anyhow::{Context, Result};

use crate::users::{FIRST_UID, NOBODY};

/// The settings keys the stick's account may set, as `edel settings` names
/// them: the time zone and the place the clock follows, the name of the
/// computer, and the add-ons (`ADDONS`, with the rules of [`may_set`]).
pub const KEYS: [&str; 5] = [
    "region.timezone",
    "location.place",
    "location.online",
    "network.hostname",
    ADDONS,
];

/// The list of add-ons a computer has.
pub const ADDONS: &str = "addons.installed";

/// What an assignment does to its key (M6.11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Assign {
    /// `KEY=VALUE`
    Set,
    /// `KEY+=VALUE`: adds VALUE to a list
    Add,
    /// `KEY-=VALUE`: removes VALUE from a list
    Remove,
}

/// Splits `KEY=VALUE`, `KEY+=VALUE` or `KEY-=VALUE` (M6.11) into the key, what
/// the assignment does and the value, with the spaces around the key and
/// the value taken away.
pub fn split_assignment(assignment: &str) -> Result<(&str, Assign, &str)> {
    let (left, value) = assignment.split_once('=').with_context(|| {
        trf(
            "{assignment}: write KEY=VALUE, such as network.hostname=lab-1",
            &[("assignment", &format!("{assignment:?}"))],
        )
    })?;
    let left = left.trim();
    let (key, how) = if let Some(key) = left.strip_suffix('+') {
        (key, Assign::Add)
    } else if let Some(key) = left.strip_suffix('-') {
        (key, Assign::Remove)
    } else {
        (left, Assign::Set)
    };
    Ok((key.trim(), how, value.trim()))
}

/// Whether the stick's account may make `assignment` (`KEY=VALUE`,
/// `KEY+=VALUE` or `KEY-=VALUE`) on a system that runs from a stick, with
/// `iso` whether that is the ISO, `offered` the add-ons the image offers
/// and `default` the ones it carries by default. The key is taken exactly
/// as written, with no space around it, so a key with a space in it is
/// refused. An add-on is added or taken away only when the image offers it
/// and does not carry it by default, and never on the ISO. Nothing else of
/// the list is set with `=`.
pub fn may_set(assignment: &str, iso: bool, offered: &[String], default: &[String]) -> bool {
    let Some((left, value)) = assignment.split_once('=') else {
        return false;
    };
    let (key, how) = match left.strip_suffix('+') {
        Some(key) => (key, Assign::Add),
        None => match left.strip_suffix('-') {
            Some(key) => (key, Assign::Remove),
            None => (left, Assign::Set),
        },
    };
    if key == ADDONS {
        return how != Assign::Set
            && !iso
            && offered.iter().any(|name| name == value)
            && !default.iter().any(|name| name == value);
    }
    how == Assign::Set && KEYS.contains(&key)
}

/// Whether the stick's account may reset `key` to the release's value. The
/// add-on list is never reset: that would take every add-on away at once.
pub fn may_reset(key: &str) -> bool {
    KEYS.contains(&key) && key != ADDONS
}

/// The settings the Welcome gives a new computer's first person with
/// (`edel settings first-boot --user`), beside add-ons the image offers.
pub const FIRST_KEYS: [&str; 5] = [
    "region.language",
    "region.keyboard",
    "region.timezone",
    "layout.preset",
    "appearance.mode",
];

/// Whether `live`, the account of a computer nobody has an account on yet,
/// may give `assignment` with the first person it makes: only what the
/// Welcome asks. Anything else, such as ssh or developer mode, waits for
/// that person, who is an administrator.
pub fn may_set_first(assignment: &str, offered: &[String]) -> bool {
    let Some((key, value)) = assignment.split_once('=') else {
        return false;
    };
    match key.strip_suffix('+') {
        Some(list) => list == ADDONS && offered.iter().any(|name| name == value),
        None => FIRST_KEYS.contains(&key),
    }
}

/// Whether `passwd` has a person who could log in at the greeter: an
/// account with a user id from 1000 below `nobody`'s (root aside), and a
/// group id, as the account lines of `/etc/passwd` give them. Read by
/// `edel` and by Settings, which must give the same answer.
pub fn has_person(passwd: &str) -> bool {
    passwd.lines().any(|line| {
        let f: Vec<&str> = line.split(':').collect();
        f.len() == 7
            && f[3].parse::<u32>().is_ok()
            && f[2]
                .parse::<u32>()
                .is_ok_and(|uid| (FIRST_UID..NOBODY).contains(&uid))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    /// The image's add-ons for these tests: `printing` is offered and not
    /// carried by default; `desktop` and `intel-laptop` are carried.
    fn offered() -> Vec<String> {
        names(&["desktop", "intel-laptop", "printing"])
    }

    fn default() -> Vec<String> {
        names(&["desktop", "intel-laptop"])
    }

    #[test]
    fn the_first_person_comes_with_the_welcome_s_choices_alone() {
        for key in FIRST_KEYS {
            assert!(may_set_first(&format!("{key}=x"), &offered()), "{key}");
        }
        assert!(may_set_first("addons.installed+=printing", &offered()));
        for refused in [
            "services.ssh=true",
            "system.developer_mode=true",
            "users.eve.admin=true",
            " users.eve.admin=true",
            "addons.installed+=unknown",
            "addons.installed=[\"printing\"]",
            "addons.installed-=desktop",
            "region.timezone-=x",
            "region.timezone",
        ] {
            assert!(!may_set_first(refused, &offered()), "{refused}");
        }
    }

    #[test]
    fn each_key_in_keys_is_allowed_for_the_stick_s_account() {
        for key in KEYS {
            if key == ADDONS {
                continue;
            }
            assert!(
                may_set(&format!("{key}=x"), false, &offered(), &default()),
                "{key} is allowed"
            );
        }
        assert!(may_reset("region.timezone"));
        assert!(may_reset("network.hostname"));
    }

    #[test]
    fn keys_outside_the_list_are_refused_whatever_the_value() {
        let refused = [
            "users.live.admin=true",
            "system.developer_mode=true",
            "system.profiles+=x",
            "services.ssh=true",
            "backup.disk=x",
            "updates.automatic=x",
            " users.x.admin=true",
            "\"region.timezone\".x=1",
            "region.timezone +=x",
        ];
        for assignment in refused {
            assert!(
                !may_set(assignment, false, &offered(), &default()),
                "{assignment} is refused"
            );
        }
    }

    #[test]
    fn a_list_key_takes_no_plain_assignment_and_a_scalar_takes_no_list_word() {
        assert!(!may_set(
            "addons.installed=[]",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed=[\"printing\"]",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "region.timezone+=x",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "region.timezone-=x",
            false,
            &offered(),
            &default()
        ));
    }

    #[test]
    fn an_add_on_is_added_or_taken_away_only_when_offered_and_not_carried_by_default() {
        assert!(may_set(
            "addons.installed+=printing",
            false,
            &offered(),
            &default()
        ));
        assert!(may_set(
            "addons.installed-=printing",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed-=desktop",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed-=intel-laptop",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed+=nosuch",
            false,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed+=",
            false,
            &offered(),
            &default()
        ));
    }

    #[test]
    fn an_add_on_is_never_added_on_the_iso_which_keeps_nothing() {
        assert!(!may_set(
            "addons.installed+=printing",
            true,
            &offered(),
            &default()
        ));
        assert!(!may_set(
            "addons.installed-=printing",
            true,
            &offered(),
            &default()
        ));
        assert!(may_set("region.timezone=x", true, &offered(), &default()));
    }

    #[test]
    fn the_list_is_never_reset_and_the_other_keys_are_reset_as_set() {
        assert!(!may_reset("addons.installed"));
        assert!(!may_reset("services.ssh"));
        assert!(may_reset("location.online"));
    }

    #[test]
    fn a_person_with_an_account_is_seen_and_a_system_account_is_not() {
        let passwd = "root:x:0:0:root:/root:/bin/sh\nnobody:x:65534:65534::/:/bin/false\n";
        assert!(!has_person(passwd), "only system accounts");
        let with_live = format!("{passwd}live:x:1000:1000::/home/live:/bin/sh\n");
        assert!(has_person(&with_live), "an account with uid 1000");
        assert!(
            !has_person("live:x:1000:x::/home/live:/bin/sh\n"),
            "seven fields are needed"
        );
        assert!(
            !has_person("ali:x:1000:nope::/home/ali:/bin/sh\n"),
            "a group id is needed"
        );
    }

    #[test]
    fn a_split_assignment_takes_the_spaces_around_key_and_value_away() {
        assert_eq!(
            split_assignment(" network.hostname = lab-1 ").unwrap(),
            ("network.hostname", Assign::Set, "lab-1")
        );
        assert!(split_assignment("network.hostname").is_err());
    }
}

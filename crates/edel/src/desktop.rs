//! `edel desktop on|off`: takes the desktop away from the next restart, which
//! then starts with a text screen, or brings it back (the desktop add-on of
//! `addons.installed`, the same line the Add-ons page of Settings writes).
//! Settings' desktop row runs `edel desktop on` as root, and its "Take the
//! desktop away?" dialog runs `edel desktop off` the same way. Your files,
//! apps and settings stay; only the add-on's place in the list changes.
//!
//! Turning it off takes every window away, so it asks the password of the
//! person at the machine (privilege.rs); turning it on asks an administrator.
//! Not root, the command runs `doas edel desktop on|off`, so doas asks and
//! prints by itself.

use std::os::unix::process::CommandExt;
use std::process::Command;

use anyhow::{Result, bail};
use edel::addon_state;
use edel::i18n::{tr, trf};
use edel::places;
use edel::services::DESKTOP_ADDON;
use edel::users;

use crate::machine;

/// The settings assignment that adds the desktop add-on to the machine's
/// `addons.installed` (`on`), or takes it out (`off`).
fn assignment(on: bool) -> String {
    if on {
        format!("addons.installed+={DESKTOP_ADDON}")
    } else {
        format!("addons.installed-={DESKTOP_ADDON}")
    }
}

/// `edel desktop on` (`on`) or `edel desktop off`: asks as root through
/// doas when it is not root, then changes the machine's add-ons and applies
/// them, so the next restart shows the desktop, or a text screen.
pub fn turn(on: bool) -> Result<()> {
    if users::current() != Some(0) {
        let word = if on { "on" } else { "off" };
        let why = Command::new(places::AS_ROOT)
            .arg(places::EDEL_BIN)
            .args(["desktop", word])
            .exec();
        bail!(
            "{}",
            trf(
                "could not ask for administrator rights, as {program} did not start: {why}",
                &[("program", places::AS_ROOT), ("why", &why.to_string())]
            )
        );
    }
    if on
        && !addon_state::offered()
            .iter()
            .any(|(name, _)| name == DESKTOP_ADDON)
    {
        bail!(
            "{}",
            tr("this version of Edel OS has no desktop to bring back")
        );
    }
    let installed = addon_state::installed_on_machine()
        .iter()
        .any(|name| name == DESKTOP_ADDON);
    if installed == on {
        println!(
            "{}",
            if on {
                tr("the desktop is on already")
            } else {
                tr("the desktop is off already")
            }
        );
        return Ok(());
    }
    machine::set(&[assignment(on)])?;
    machine::apply(false)?;
    println!(
        "{}",
        if on {
            tr("the desktop comes back at the next restart; edel restart restarts now")
        } else {
            tr(
                "the next restart starts with a text screen; edel desktop on brings the desktop back",
            )
        }
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assignment_adds_or_takes_out_the_desktop() {
        assert_eq!(assignment(true), "addons.installed+=desktop");
        assert_eq!(assignment(false), "addons.installed-=desktop");
    }
}

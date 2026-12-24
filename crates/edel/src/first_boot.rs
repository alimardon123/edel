//! `edel settings first-boot --console` (roadmap M6.6b): on a machine that
//! nobody can log in to, the console asks for its first person before the
//! login prompt. A VM image started with no seed has no person, no root
//! password and no root ssh key, and no image ships a default password, so
//! without this the machine could not be used at all. busybox init runs
//! `/usr/libexec/edel-console` on each console after `openrc default`, so
//! the guard has confirmed the slot before anyone is asked anything; that
//! script runs this and then getty, whatever this did, so a failure here
//! never leaves a console without its login prompt.
//!
//! The answers become the machine's settings file (`users.NAME.admin`,
//! and `users.NAME.ssh_keys` when a key is given), applied at once; a
//! password goes the way the installer's does, hashed into
//! `places::FIRST_PASSWORDS`, which apply gives with `chpasswd -e` and
//! deletes, so it is never in the settings file (ADR-006). A key also
//! turns ssh on (`services.ssh = true`), as the one image ships it off
//! (M8.17) and a key is for logging in from afar. A machine whose greeter
//! starts (the `login` feature, on a machine with a screen) is left alone:
//! its first start is the desktop's (M6.12); the one image on a server or
//! a virtual machine with no graphics card starts none, so its console asks.
//! So does one whose desktop the guard turned off, as it did not start and
//! there was nothing to go back to: the console waits for the guard's word.
//!
//! The Welcome (M6.12) makes the first person with `edel settings first-boot
//! --user NAME --new-password-stdin [KEY=VALUE...]`, which `first_person`
//! runs: refused once anyone has an account, so it never makes a second
//! person. The account `live` may run it through doas while nobody has an
//! account (privilege.rs, `live_may_set_up`), since the stick's and an unset
//! machine's desktop logs in as `live` by itself.

use std::fs;
use std::io;
use std::path::Path;

use anyhow::{Context, Result, bail};

use edel::i18n::{tr, trf};
use edel::places;

use crate::installer;
use crate::machine;
use crate::privilege;

/// Whether anyone can log in: a person has an account, or root has a
/// password or an ssh key. `passwd` and `shadow` are those files' texts,
/// `root_keys` root's `authorized_keys`.
pub fn someone_can_log_in(passwd: &str, shadow: &str, root_keys: &str) -> bool {
    let root_password = shadow.lines().any(|line| {
        let mut fields = line.split(':');
        fields.next() == Some("root")
            && fields
                .next()
                .is_some_and(|hash| hash.starts_with('$') && hash.len() > 3)
    });
    let root_key = root_keys
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'));
    edel::stick_rights::has_person(passwd) || root_password || root_key
}

/// An ssh public key on one line, such as `ssh-ed25519 AAAA... me@laptop`.
pub fn is_ssh_key(line: &str) -> bool {
    let mut words = line.split_whitespace();
    let kind = words.next().unwrap_or_default();
    let body = words.next().unwrap_or_default();
    !line.contains(['\n', '\r', '"', '\\'])
        && (kind.starts_with("ssh-") || kind.starts_with("ecdsa-") || kind.starts_with("sk-"))
        && body.len() >= 16
        && body
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b))
}

/// The `edel settings set` assignments that make `name` an administrator
/// with `key`, when one is given.
pub fn assignments(name: &str, key: Option<&str>) -> Vec<String> {
    let mut out = vec![format!("users.{name}.admin=true")];
    if let Some(key) = key {
        out.push(format!("users.{name}.ssh_keys=[\"{key}\"]"));
    }
    out
}

/// Root's `authorized_keys`, from root's home in `passwd`.
fn root_keys(passwd: &str) -> String {
    let home = passwd
        .lines()
        .find_map(|line| {
            let fields: Vec<&str> = line.split(':').collect();
            (fields.first() == Some(&"root")).then(|| fields.get(5).copied())?
        })
        .unwrap_or("/root");
    fs::read_to_string(Path::new(home).join(".ssh/authorized_keys")).unwrap_or_default()
}

/// Whether anyone can log in to this machine now.
fn can_log_in_now() -> bool {
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    let shadow = fs::read_to_string("/etc/shadow").unwrap_or_default();
    someone_can_log_in(&passwd, &shadow, &root_keys(&passwd))
}

/// Whether this start's login screen shows on the machine's screen: the
/// login feature is here, the machine has a screen and the guard did not
/// turn the desktop off.
fn greeter_starts() -> bool {
    login_is_here() && edel::services::screen_now() && !edel::services::desktop_off_now()
}

/// Why a machine with a screen shows this console and not its desktop, in
/// plain words; none where text is what it should show: no screen, a
/// desktop that starts, or a machine that was never to have one. `off` is
/// the guard's word that the desktop did not start, `login` whether the
/// login feature is here, `wanted` whether the machine's add-ons name the
/// desktop and `safe` whether this start is a safe one, without add-ons.
fn text_because(
    screen: bool,
    off: bool,
    login: bool,
    wanted: bool,
    safe: bool,
) -> Option<&'static str> {
    if !screen {
        None
    } else if off {
        Some(tr(
            "The desktop could not start, so Edel OS shows this text screen instead.",
        ))
    } else if login || !wanted {
        None
    } else if safe {
        Some(tr(
            "Edel OS could not finish its last starts, so this is a safe start: a text screen, without the desktop.",
        ))
    } else {
        Some(tr(
            "The desktop could not be loaded, so Edel OS shows this text screen instead.",
        ))
    }
}

/// Whether the machine's add-ons name the desktop, as its settings file
/// has them now.
fn desktop_wanted() -> bool {
    edel::addon_state::installed_on_machine()
        .iter()
        .any(|name| name == edel::services::DESKTOP_ADDON)
}

/// [`text_because`] for this start.
fn no_desktop() -> Option<&'static str> {
    use edel::services;
    text_because(
        services::screen_now(),
        services::desktop_off_now(),
        login_is_here(),
        desktop_wanted(),
        crate::data::is_safe_start(&fs::read_to_string("/proc/cmdline").unwrap_or_default()),
    )
}

/// Whether the desktop was turned off by choice (`edel desktop off`, the
/// Settings row): a machine with a screen, no login feature, whose add-ons
/// do not name the desktop, while the image still offers it. `screen`,
/// `login`, `wanted` and `offered` are the same facts [`text_because`] reads.
fn off_by_choice(screen: bool, login: bool, wanted: bool, offered: bool) -> bool {
    screen && !login && !wanted && offered
}

/// Whether the login feature, whose greeter is the login screen, is here:
/// built in, or in a mounted add-on.
fn login_is_here() -> bool {
    Path::new(places::FEATURES_DIR)
        .join(format!("{}.toml", edel::services::LOGIN_FEATURE))
        .exists()
}

/// `edel settings first-boot --console`: asks for the first person when
/// nobody can log in. Where a desktop was expected, it first says why there
/// is only text ([`text_because`]), whoever can log in.
pub fn console() -> Result<()> {
    if can_log_in_now() {
        if let Some(why) = no_desktop() {
            println!(
                "\n{why}\n{}\n",
                tr(
                    "Restart the computer (Ctrl+Alt+Del) to try the desktop again. If this screen comes back, log in below, run edel report > report.toml and send that file."
                )
            );
        } else if off_by_choice(
            edel::services::screen_now(),
            login_is_here(),
            desktop_wanted(),
            edel::addon_state::offered()
                .iter()
                .any(|(name, _)| name == edel::services::DESKTOP_ADDON),
        ) {
            println!(
                "\n{}\n",
                tr(
                    "This computer starts without its desktop. To bring it back, log in below, run edel desktop on, then edel restart."
                )
            );
        }
        return Ok(());
    }
    if greeter_starts() {
        // The guard may still turn the desktop off when it does not start
        // (guard.rs), and only decides once its time is up, long after
        // the consoles start: wait for its word, so this console asks
        // then instead of showing a login nobody has.
        while !Path::new(places::CONFIRMED).exists() && !Path::new(places::NO_HEALTHY_SLOT).exists()
        {
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        if greeter_starts() || can_log_in_now() {
            return Ok(());
        }
    }
    // A person at a screen expected the desktop, so first why there is only
    // text, then what to do (Alimardon, 2026-12-21).
    let no_desktop = no_desktop();
    if let Some(why) = no_desktop {
        println!("\n{why}");
    }
    // Asked only when the answers can be kept: a start whose data partition
    // did not mount has a read-only /etc and /data, and asking anyway left
    // a person typing a password that no login then took (the family
    // desktop's stick, 2026-12-21).
    if let Some(why) = cannot_keep(
        crate::data::is_mounted(places::DATA_MOUNT).unwrap_or(false),
        can_write(Path::new(places::DATA_DIR)),
        can_write(Path::new("/etc")),
    ) {
        println!(
            "\n{}\n",
            trf(
                "Edel OS cannot make this computer's first person now: {why}. Restart the computer; if this comes back, write Edel OS to the stick again.",
                &[("why", why)]
            )
        );
        return Ok(());
    }
    if no_desktop.is_some() {
        println!(
            "{}",
            tr(
                "Restart the computer (Ctrl+Alt+Del) to try the desktop again. If this screen comes back, make a username below, log in with it, run edel report > report.toml and send that file."
            )
        );
    }
    println!(
        "\n{}\n",
        tr(
            "Welcome to Edel OS. Nobody can log in to this computer yet, so make its first person now: an administrator who logs in with a password or an ssh key."
        )
    );
    let Some(name) = name_or_restored()? else {
        return Ok(());
    };
    let (hashed, key) = loop {
        let first = privilege::read_secret(tr(
            "New password (or press Return to log in with an ssh key instead): ",
        ))?;
        if first.letters() == 0 {
            let key = installer::ask_until(tr("Your ssh public key, on one line"), None, |v| {
                if is_ssh_key(v) {
                    Ok(v.to_string())
                } else {
                    Err(tr("a public key such as ssh-ed25519 AAAA... me@laptop, as ~/.ssh/id_ed25519.pub holds it").to_string())
                }
            })?;
            break (None, Some(key));
        }
        let again = privilege::read_secret(tr("The same password again: "))?;
        if first.text() == again.text() {
            break (Some(installer::hash(&first)?), None);
        }
        println!("  {}", tr("the two passwords differ; type them again"));
    };
    // Another console may have been answered meanwhile.
    if can_log_in_now() {
        println!(
            "{}",
            tr("Someone was set up on another console, so this one changes nothing.")
        );
        return Ok(());
    }
    if let Some(hash) = &hashed {
        write_private(places::FIRST_PASSWORDS, &format!("{name}:{hash}\n"))?;
    }
    let mut settings = assignments(&name, key.as_deref());
    if key.is_some() && Path::new(places::FEATURES_DIR).join("ssh.toml").exists() {
        settings.push("services.ssh=true".to_string());
    }
    machine::set(&settings)?;
    machine::apply(false)?;
    println!(
        "{}",
        if hashed.is_some() {
            trf(
                "Done. Log in below: type {name} at the login prompt, then the password you chose.",
                &[("name", &name)],
            )
        } else {
            trf(
                "Done. {name} logs in over ssh with that key.",
                &[("name", &name)],
            )
        }
    );
    Ok(())
}

/// The first person's name, or none once everyone is back from a backup disk
/// (M8.84) and the computer restarts, or once another console was answered.
/// A machine that keeps no history cannot be restored, so there only the
/// name is asked.
fn name_or_restored() -> Result<Option<String>> {
    if !crate::backup::protected() {
        return installer::ask_until(tr("New username"), None, edel::install::user_answer)
            .map(Some);
    }
    loop {
        let name = installer::ask_until(
            tr("New username, or press Return to bring everyone back from a backup disk"),
            None,
            |v| match v {
                "" => Ok(String::new()),
                name => edel::install::user_answer(name),
            },
        )?;
        if !name.is_empty() {
            return Ok(Some(name));
        }
        if can_log_in_now() {
            return Ok(None);
        }
        let disks = edel::install::backup_disks();
        if disks.is_empty() {
            println!(
                "  {}",
                tr("no backup disk is plugged in; plug it in, then press Return")
            );
            continue;
        }
        for disk in disks {
            println!("{}", disk.title);
            match crate::restore_machine::restore_machine(&disk.name) {
                Ok(()) => {
                    crate::system_power::run(crate::system_power::Action::Restart)?;
                    return Ok(None);
                }
                Err(why) => println!("  {why:#}"),
            }
        }
    }
}

/// Why a first person made now could not be kept, from whether the data
/// partition is mounted and whether its folder and `/etc` take a file; none
/// when all three hold.
pub fn cannot_keep(
    data_mounted: bool,
    data_writable: bool,
    etc_writable: bool,
) -> Option<&'static str> {
    if !data_mounted {
        Some(tr(
            "its data partition, where accounts and settings are kept, did not mount",
        ))
    } else if !data_writable || !etc_writable {
        Some(tr(
            "its data partition is read-only, so nothing typed here could be kept",
        ))
    } else {
        None
    }
}

/// Whether a file can be made in `dir`, which is made when missing: a
/// file is written and taken out again.
fn can_write(dir: &Path) -> bool {
    let probe = dir.join(".edel-write-check");
    let made = fs::create_dir_all(dir).and_then(|()| fs::write(&probe, ""));
    let _ = fs::remove_file(&probe);
    made.is_ok()
}

/// The first assignment that names a person (`users.`), which first-boot
/// refuses: it makes only the one person `--user` names.
pub fn names_a_person(settings: &[String]) -> Option<&str> {
    settings
        .iter()
        .map(String::as_str)
        .find(|assignment| assignment.trim_start().starts_with("users."))
}

/// `edel settings first-boot --user NAME --new-password-stdin [KEY=VALUE...]`
/// (M6.12): Settings' Welcome makes the computer's first person, an
/// administrator, with the settings its pages chose, and applies them.
/// Refused once anyone has an account, so it never makes a second
/// person; the password goes the installer's way, hashed into
/// `places::FIRST_PASSWORDS`, which apply gives and deletes.
pub fn first_person(name: &str, settings: &[String]) -> Result<()> {
    let passwd = fs::read_to_string("/etc/passwd")
        .with_context(|| trf("could not read {path}", &[("path", "/etc/passwd")]))?;
    if edel::stick_rights::has_person(&passwd) {
        bail!(
            "{}",
            tr(
                "this computer has people with accounts already, so first-boot makes nobody; add a person with edel settings set users.NAME.admin=true"
            )
        );
    }
    if let Err(why) = edel::install::user_answer(name) {
        bail!("{why}");
    }
    if let Some(assignment) = names_a_person(settings) {
        bail!(
            "{}",
            trf(
                "{assignment} names a person; first-boot makes only {name}, so leave it out",
                &[("assignment", assignment), ("name", name)]
            )
        );
    }
    let password = privilege::read_password_line(io::stdin().lock())?;
    if password.letters() == 0 {
        bail!(
            "{}",
            tr("the new password on standard input is empty; nothing was changed")
        );
    }
    let hash = installer::hash(&password)?;
    let mut all = assignments(name, None);
    all.extend(settings.iter().cloned());
    machine::set(&all)?;
    write_private(places::FIRST_PASSWORDS, &format!("{name}:{hash}\n"))?;
    machine::apply(false)?;
    println!("{}", trf("{name} can log in now.", &[("name", name)]));
    Ok(())
}

/// Writes `text` to `path`, readable by root only.
fn write_private(path: &str, text: &str) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    if let Some(dir) = Path::new(path).parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| edel::i18n::trf("could not write {path}", &[("path", path)]))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_by_choice_needs_a_screen_no_login_no_wish_and_an_offer() {
        // Turned off with `edel desktop off` on a screen machine.
        assert!(off_by_choice(true, false, false, true));
        // Still wanted, no login feature, or no offer: not off by choice.
        assert!(!off_by_choice(true, false, true, true));
        assert!(!off_by_choice(true, true, false, true));
        assert!(!off_by_choice(true, false, false, false));
        // No screen: a text machine never had a desktop to take away.
        assert!(!off_by_choice(false, false, false, true));
    }

    #[test]
    fn a_text_screen_says_why_only_where_a_desktop_was_expected() {
        // The guard gave the desktop up, whatever else holds.
        let off = text_because(true, true, true, true, false).unwrap();
        assert!(off.contains("could not start"));
        // The family desktop's stick (2026-12-21): a safe start.
        let safe = text_because(true, false, false, true, true).unwrap();
        assert!(safe.contains("safe start"));
        let missing = text_because(true, false, false, true, false).unwrap();
        assert!(missing.contains("could not be loaded"));
        // A desktop that starts, a server with a monitor, and no screen.
        assert_eq!(text_because(true, false, true, true, false), None);
        assert_eq!(text_because(true, false, false, false, true), None);
        assert_eq!(text_because(false, false, false, true, true), None);
    }

    #[test]
    fn the_first_person_is_asked_only_when_it_can_be_kept() {
        assert_eq!(cannot_keep(true, true, true), None);
        assert!(
            cannot_keep(false, false, false)
                .unwrap()
                .contains("did not mount")
        );
        assert!(
            cannot_keep(true, false, true)
                .unwrap()
                .contains("read-only")
        );
        assert!(
            cannot_keep(true, true, false)
                .unwrap()
                .contains("read-only")
        );
        let dir = std::env::temp_dir().join(format!("edel-can-write-{}", std::process::id()));
        assert!(can_write(&dir.join("edel")));
        assert!(!dir.join("edel/.edel-write-check").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    const PASSWD: &str =
        "root:x:0:0:root:/root:/bin/sh\nsshd:x:22:22:sshd:/dev/null:/sbin/nologin\n";

    #[test]
    fn nobody_can_log_in_to_a_fresh_image() {
        assert!(!someone_can_log_in(PASSWD, "root:*:20000:0:::::\n", ""));
        assert!(!someone_can_log_in(
            PASSWD,
            "root:!:20000:0:::::\n",
            "# none yet\n\n"
        ));
    }

    #[test]
    fn a_person_or_roots_password_or_key_is_enough() {
        let person = format!("{PASSWD}ali:x:1000:1000:Ali:/home/ali:/bin/bash\n");
        assert!(someone_can_log_in(&person, "root:*::::::\n", ""));
        assert!(someone_can_log_in(
            PASSWD,
            "root:$6$salt$hash:20000:0:::::\n",
            ""
        ));
        assert!(someone_can_log_in(
            PASSWD,
            "root:*::::::\n",
            "ssh-ed25519 AAAAC3Nza me\n"
        ));
    }

    #[test]
    fn a_public_key_is_one_line_of_a_known_kind() {
        assert!(is_ssh_key(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIFake ali@laptop"
        ));
        assert!(is_ssh_key(
            "ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTY= x"
        ));
        assert!(!is_ssh_key("ssh-ed25519"));
        assert!(!is_ssh_key("hello world, this is no key"));
        assert!(!is_ssh_key(
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAA \"quoted\""
        ));
        assert!(!is_ssh_key("ssh-ed25519 AAAA$(reboot)AAAAAAAAAA"));
    }

    #[test]
    fn only_a_users_assignment_names_a_person() {
        let with: Vec<String> = ["region.timezone=Europe/Berlin", "users.bob.admin=true"]
            .map(String::from)
            .to_vec();
        assert_eq!(names_a_person(&with), Some("users.bob.admin=true"));
        let without: Vec<String> = ["region.timezone=Europe/Berlin", "layout.preset=mac-like"]
            .map(String::from)
            .to_vec();
        assert_eq!(names_a_person(&without), None);
        let spaced = [" users.bob.admin=true".to_string()];
        assert!(names_a_person(&spaced).is_some());
    }

    #[test]
    fn the_answers_make_an_administrator_with_the_key() {
        assert_eq!(assignments("ali", None), ["users.ali.admin=true"]);
        assert_eq!(
            assignments("ali", Some("ssh-ed25519 AAAA me")),
            [
                "users.ali.admin=true",
                "users.ali.ssh_keys=[\"ssh-ed25519 AAAA me\"]"
            ]
        );
    }
}

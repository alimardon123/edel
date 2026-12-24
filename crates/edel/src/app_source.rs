//! Where a person's apps come from (roadmap M10.19): our own store, which
//! is asked first, and Flathub. This installs an app from the first that
//! has it, with as few questions to the network as it can.
//!
//! Our apps' libraries share nearly every file, and Flatpak fetches only
//! the files a home lacks, one request each. The computer already holds
//! those of its default apps, so they are copied from there first
//! ([`share`]): a person's first app is then a small download, not some
//! 5,200 files and 195 MB.

use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use edel::apps::{FLATHUB, FLATHUB_REMOTE, INSTALLATION, OWN_REMOTE, remote_add_args};
use edel::i18n::tr;
use edel::places::{DEFAULT_APPS, FLATHUB_REPO_FILE, OWN_APPS_REPO_FILE};

use crate::app_progress;
use crate::default_apps::{packed_app, runtime_of};
use crate::machine::{Account, as_user};
use crate::update::run;

/// `flatpak --user` as `account`.
fn flatpak(account: &Account, args: &[&str]) -> Command {
    let mut command = as_user(account, "flatpak", &["--user"]);
    command.args(args);
    command
}

/// What `command` prints, trimmed; none when it fails or prints nothing.
fn said(command: &mut Command) -> Option<String> {
    let out = command.stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

/// Adds for `account` the remotes apps come from where they are missing:
/// ours, from the slot's own file, which holds its key, and Flathub. Gives
/// the names of all they have, ours and Flathub first.
pub(crate) fn add_remotes(account: &Account) -> Result<Vec<String>> {
    let listed = said(&mut flatpak(account, &["remotes", "--columns=name"])).unwrap_or_default();
    let mut names: Vec<String> = listed.lines().map(|l| l.trim().to_string()).collect();
    // The image's own file (M8.108) when the machine has it, as it is the
    // same store and needs no network to add.
    let flathub = if std::path::Path::new(FLATHUB_REPO_FILE).exists() {
        FLATHUB_REPO_FILE
    } else {
        FLATHUB_REMOTE
    };
    for (name, from) in [(OWN_REMOTE, OWN_APPS_REPO_FILE), (FLATHUB, flathub)] {
        // Not every machine has our file, and one it could not add stops
        // only the apps it alone has.
        let missing = name == OWN_REMOTE && !std::path::Path::new(from).exists();
        if missing || names.iter().any(|n| n == name) {
            continue;
        }
        let mut add = vec!["remote-add", "--if-not-exists"];
        add.extend(remote_add_args(from));
        add.extend([name, from]);
        // Flatpak warns when it added a store it cannot reach yet, which
        // only an install from there needs, and that says so itself.
        let out = flatpak(account, &add)
            .output()
            .context("could not start flatpak")?;
        if out.status.success() {
            names.push(name.to_string());
        } else {
            eprintln!("warning: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
    }
    if names.is_empty() {
        bail!("no store of apps could be added; check the network");
    }
    names.sort_by_key(|name| match name.as_str() {
        OWN_REMOTE => 0,
        FLATHUB => 1,
        _ => 2,
    });
    Ok(names)
}

/// Copies into `account`'s own installation the libraries the computer's
/// default apps of ours hold; what is there already costs nothing. Nothing
/// is installed by it, and Flatpak clears away what no app came to use.
/// False when the computer has none yet, or they could not be read.
fn share(account: &Account) -> bool {
    let info = |what: &str, id: &str| {
        said(
            Command::new("flatpak")
                .arg(format!("--installation={INSTALLATION}"))
                .args(["info", what, id]),
        )
    };
    let Some(commit) = packed_app()
        .and_then(|app| info("--show-runtime", &app))
        .and_then(|runtime| info("--show-commit", &runtime))
    else {
        return false;
    };
    let to = format!("--repo={}/.local/share/flatpak/repo", account.home);
    let from = format!("{DEFAULT_APPS}/repo");
    as_user(account, "ostree", &[&to, "pull-local", &from, &commit])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Installs for `account`, who has no app of ours yet, the runtime our
/// store has packed into a few large files, and says which it is, to be
/// taken out again: where [`share`] cannot help, a first app takes some 260
/// requests this way in place of 5,200, which GitHub Pages, the store's
/// home for now, refuses part way.
fn lend(account: &Account, ids: &[String]) -> Option<String> {
    let packed = packed_app()?;
    let has_ours = said(&mut flatpak(
        account,
        &["list", "--app", "--columns=origin"],
    ))
    .is_some_and(|origins| origins.lines().any(|o| o.trim() == OWN_REMOTE));
    // The packed app brings that runtime itself, and keeps it.
    if has_ours || ids.contains(&packed) {
        return None;
    }
    let runtime = runtime_of(&mut flatpak(account, &[]), OWN_REMOTE, &packed).ok()?;
    app_progress::show(
        &mut flatpak(account, &["install", "--no-auto-pin", OWN_REMOTE, &runtime]),
        tr("shared libraries"),
        false,
    )
    .ok()?;
    Some(runtime)
}

/// Installs each of `ids` for `account` from our store where it has the
/// app, else, or when that fails, from Flathub; gives those that failed.
pub(crate) fn install<'a>(account: &Account, ids: &'a [String]) -> Vec<&'a str> {
    let mut shared = false;
    let mut lent = None;
    let mut failed = Vec::new();
    for (at, id) in ids.iter().enumerate() {
        // The name a person knows it by, or near it: a title may need the
        // whole catalogue read, and this is no place to wait.
        let name = id.rsplit('.').next().unwrap_or(id);
        let label = match ids.len() {
            1 => name.to_string(),
            all => format!("{}/{all} {name}", at + 1),
        };
        // Named with the app, its runtime is looked for in no other store.
        let runtime = runtime_of(&mut flatpak(account, &[]), OWN_REMOTE, id);
        let ours = runtime.is_ok_and(|runtime| {
            if !shared {
                shared = true;
                if !share(account) {
                    lent = lend(account, ids);
                }
            }
            let args = ["install", "--or-update", "--no-auto-pin", OWN_REMOTE];
            let mut install = flatpak(account, &args);
            app_progress::show(install.args([&runtime, id]), &label, false).is_ok()
        });
        let mut install = flatpak(account, &["install", FLATHUB, id]);
        if !ours && app_progress::show(&mut install, &label, false).is_err() {
            failed.push(id.as_str());
        }
    }
    if let Some(runtime) = lent {
        // Its files stay where an app now shares them.
        if let Err(err) = run(
            flatpak(account, &["uninstall", "--noninteractive", &runtime]).stdout(Stdio::null()),
        ) {
            eprintln!("warning: {err:#}");
        }
    }
    failed
}

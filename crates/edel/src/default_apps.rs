//! The default apps after the system (roadmap M6.2): `edel update`, once
//! it has done with the slots, brings the data partition's Flatpak
//! installation (`places::DEFAULT_APPS`) to the list the running slot
//! records (`places::DEFAULT_APPS_LIST`): it installs what is missing,
//! updates what is there through Flatpak's own downloads of what changed,
//! and takes out an app the release dropped, after giving it to each
//! person who used it (their `~/.var/app/ID` exists) in their own
//! installation, so swapping a default app never takes one away (ADR-008).
//! Most default apps come from our own repository, Alpine's own apps as we
//! build them (M10.13), and the others from Flathub; an app that a release
//! takes from the other place is moved there with its data kept.
//! Apps never roll back with the system: Flatpak keeps their own history,
//! and `edel app undo-update` puts one back with its data (M7.20,
//! `app_update`), from the copies taken here just before each update.
//! It also takes out the runtimes no app uses any more, never one that a
//! person's own app takes from this installation (M6.2a).
//! It keeps the translations of the languages the machine and its people
//! chose (`region.language`) besides English, the one the image carries:
//! `languages` fetches them once that set changes, at each `edel update`
//! and from the hourly `edel update --automatic` whatever it is set to,
//! never while a game plays or over a metered connection.
//! On a connection with limited data (a phone's hotspot, `network::metered`)
//! the first install waits: `when_online` says so in `places::APPS_STATE`
//! (`edel::apps_fetch`), which shell-ui asks the person about, and the install starts when the person
//! says so with `edel boot default-apps --now` (`now`, which writes
//! `places::APPS_NOW`), or once the machine is on another network.
//! A failure here never fails the system's update; it is said and tried
//! again at the next `edel update`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};
use edel::apps::{APPS_REMOTE, DefaultApps, FLATHUB_REMOTE, INSTALLATION, OWN_REMOTE};
use edel::apps_fetch::{self, AppsFetch};
use edel::i18n::{tr, trf};
use edel::places::{
    self, APPS_NOW, APPS_STATE, DEFAULT_APPS, DEFAULT_APPS_LIST, OWN_APPS_REPO_FILE,
};
use edel::users;

use crate::machine::{self, Account};
use crate::own_files::OwnFiles;
use crate::update::run;

/// One thing to do to the default apps, in the order `plan` gives them.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Install the listed apps the installation lacks, from their remote, in
    /// the list's order.
    Install {
        remote: &'static str,
        ids: Vec<String>,
    },
    /// Take an app from the other remote from now on (M10.13), its data
    /// kept.
    Move { remote: &'static str, id: String },
    /// Update every app and runtime in the installation.
    Update,
    /// Give a dropped app to a person who used it, in their own
    /// installation.
    Keep { person: String, id: String },
    /// Take a dropped app out of the installation.
    Remove(String),
    /// Take out runtimes no app uses any more, keeping `keep`, the runtimes
    /// people's own apps take from this installation (M6.2a).
    Tidy { keep: Vec<String> },
}

/// What brings the installation to `list` (pure): `installed` is what it
/// holds, each app with the remote it came from, `used` each dropped app's people, those with its data, and
/// `relied` the runtimes people's own apps take from it (M6.2a).
pub fn plan(
    list: &DefaultApps,
    installed: &BTreeMap<String, String>,
    used: &[(String, Vec<String>)],
    relied: &BTreeSet<String>,
) -> Vec<Step> {
    let mut steps = Vec::new();
    for from in [APPS_REMOTE, OWN_REMOTE] {
        let missing: Vec<String> = list
            .remotes()
            .filter(|(id, remote)| *remote == from && !installed.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        if !missing.is_empty() {
            steps.push(Step::Install {
                remote: from,
                ids: missing,
            });
        }
    }
    let installs = !steps.is_empty();
    for (id, remote) in list.remotes() {
        if installed.get(id).is_some_and(|now| now != remote) {
            steps.push(Step::Move {
                remote,
                id: id.clone(),
            });
        }
    }
    if !installed.is_empty() {
        steps.push(Step::Update);
    }
    for id in list.flatpak_dropped.iter().filter(|id| {
        installed.contains_key(*id) && !list.remotes().any(|(listed, _)| listed == *id)
    }) {
        for (person, ids) in used {
            if ids.contains(id) {
                steps.push(Step::Keep {
                    person: person.clone(),
                    id: id.clone(),
                });
            }
        }
        steps.push(Step::Remove(id.clone()));
    }
    // Last, once nothing else is left to use a runtime (M6.2a).
    if !installed.is_empty() || installs {
        steps.push(Step::Tidy {
            keep: relied.iter().cloned().collect(),
        });
    }
    steps
}

/// The runtimes a person's own apps use from the installation (M6.2a,
/// pure): `apps_runtimes` are the runtimes of their apps, `own_runtimes`
/// the runtimes they have themselves and `ours` those the installation
/// holds. Refs are compared exactly, after trimming.
pub fn relied_on(
    apps_runtimes: &[String],
    own_runtimes: &[String],
    ours: &BTreeSet<String>,
) -> BTreeSet<String> {
    let own: BTreeSet<&str> = own_runtimes
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect();
    let ours: BTreeSet<&str> = ours
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .collect();
    apps_runtimes
        .iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty() && !own.contains(r) && ours.contains(r))
        .map(String::from)
        .collect()
}

/// The remote a person's own copy of a dropped app comes from, `origin`
/// the one it came from and `url` that of `APPS_REMOTE`: our own
/// repository (M10.13), Flathub under its usual name when the default apps
/// come from Flathub, so the person has one remote for it (M6.1), else the
/// default apps' own.
pub fn person_remote(origin: &str, url: &str) -> (&'static str, String) {
    if origin == OWN_REMOTE {
        (OWN_REMOTE, OWN_APPS_REPO_FILE.to_string())
    } else if url.starts_with("https://dl.flathub.org/") {
        ("flathub", FLATHUB_REMOTE.to_string())
    } else {
        (APPS_REMOTE, url.to_string())
    }
}

/// `flatpak` on the default apps' installation.
fn flatpak() -> Command {
    let mut command = Command::new("flatpak");
    command.arg(format!("--installation={INSTALLATION}"));
    command
}

/// The apps the installation holds, each with the remote it came from;
/// none when it is not there.
fn installed() -> BTreeMap<String, String> {
    listed(flatpak().args(["list", "--app", "--columns=application,origin"]))
        .iter()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            Some((fields.next()?.to_string(), fields.next()?.to_string()))
        })
        .collect()
}

/// The non-empty, trimmed lines of a listing command's output; none when
/// the command fails or does not run (M6.2a).
fn listed(command: &mut Command) -> Vec<String> {
    match command.stderr(Stdio::null()).output() {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(String::from)
            .collect(),
        _ => Vec::new(),
    }
}

/// Takes out the runtimes no app uses any more (M6.2a), keeping `keep`: each
/// of them is pinned for the removal, so `--unused` leaves it, and the pins
/// this step added are taken off again, also when the removal failed. A
/// runtime that cannot be pinned is not removed at all.
fn tidy(keep: &[String]) -> Result<()> {
    let pinned: BTreeSet<String> = listed(flatpak().arg("pin")).into_iter().collect();
    let mut added: Vec<&String> = Vec::new();
    let mut result: Result<()> = Ok(());
    // `flatpak pin` lists a pin as `runtime/NAME/ARCH/BRANCH`; a person's
    // own pin is never added again, nor taken off afterwards.
    for runtime in keep
        .iter()
        .filter(|r| !pinned.contains(*r) && !pinned.contains(&format!("runtime/{r}")))
    {
        match run(flatpak().args(["pin", "--runtime", runtime])) {
            Ok(()) => added.push(runtime),
            Err(err) => {
                result = Err(err.context(trf(
                    "could not keep the runtime {runtime} for a person's own apps",
                    &[("runtime", runtime)],
                )));
                break;
            }
        }
    }
    if result.is_ok() {
        result = run(flatpak().args(["uninstall", "--noninteractive", "-y", "--unused"]));
    }
    for runtime in added {
        if let Err(err) = run(flatpak().args(["pin", "--remove", "--runtime", runtime])) {
            if result.is_ok() {
                result = Err(err);
            }
        }
    }
    result
}

/// The languages the machine and its people chose (`region.language`), as
/// [`edel::apps::languages_for`] keeps them.
fn wanted_languages(accounts: &[Account]) -> String {
    let mut chosen: Vec<String> = edel::settings::on_machine("region.language")
        .into_iter()
        .collect();
    for account in accounts
        .iter()
        .filter(|a| machine::is_person(a) && a.name != "root")
    {
        let file = edel::places::person_settings_in(Path::new(&account.home));
        if let Ok(text) = fs::read_to_string(file) {
            chosen.extend(edel::settings::chosen("region.language", None, Some(&text)));
        }
    }
    edel::apps::languages_for(chosen.iter().map(String::as_str))
}

/// The languages to set in the installation, when they differ from what
/// it keeps; none when they do not or there is no installation.
fn languages_to_set(accounts: &[Account]) -> Option<String> {
    if !Path::new(DEFAULT_APPS).is_dir() {
        return None;
    }
    let wanted = wanted_languages(accounts);
    let now = listed(flatpak().args(["config", "--get", "languages"]));
    (now.first() != Some(&wanted)).then_some(wanted)
}

/// Keeps the translations of `accounts`' languages in the installation:
/// when the set differs from the installation's, sets it, and with
/// `fetch` downloads the translations of the runtimes and apps there
/// (their `.Locale` extensions) at once. False when nothing changed or
/// there is no installation.
pub fn languages(accounts: &[Account], fetch: bool) -> Result<bool> {
    let Some(wanted) = languages_to_set(accounts) else {
        return Ok(false);
    };
    run(flatpak().args(["config", "--set", "languages", &wanted]))?;
    if fetch {
        let locales: Vec<String> = listed(flatpak().args(["list", "--runtime", "--columns=ref"]))
            .into_iter()
            .filter(|r| r.split('/').next().is_some_and(|n| n.ends_with(".Locale")))
            .collect();
        if !locales.is_empty() {
            run(flatpak()
                .args(["update", "--noninteractive", "-y"])
                .args(&locales))?;
        }
    }
    Ok(true)
}

/// The languages step of the hourly `edel update --automatic`: the
/// translations a newly chosen language needs, fetched within the hour
/// whatever `updates.automatic` says, as choosing the language asked for
/// them, but never while a game plays (M7.7c) or over a metered
/// connection: then the next hour tries again. Said on one line; a
/// failure is said and tried again next hour.
pub fn follow_languages() {
    let Ok(passwd) = fs::read_to_string("/etc/passwd") else {
        return;
    };
    let accounts = machine::accounts(&passwd);
    if languages_to_set(&accounts).is_none() {
        return;
    }
    let waits = if crate::shell::playing_now() {
        Some(tr("a game is playing"))
    } else if edel::network::metered() {
        Some(tr("the connection is metered"))
    } else {
        None
    };
    if let Some(why) = waits {
        println!(
            "edel update: {}",
            trf(
                "the default apps' translations for the languages chosen wait, as {why}; the next hour tries again",
                &[("why", why)]
            )
        );
        return;
    }
    match languages(&accounts, true) {
        Ok(true) => println!(
            "edel update: {}",
            tr("fetched the default apps' translations for the languages chosen")
        ),
        Ok(false) => {}
        Err(err) => eprintln!(
            "warning: {}: {err:#}",
            tr(
                "could not fetch the default apps' translations for the languages chosen; the next hour tries again"
            )
        ),
    }
}

/// Makes the default apps' installation on the data partition as `edel
/// image build` does for a disk that carries them: Flathub's remote, from
/// the slot's own file, English only, and one Mesa driver a runtime.
fn prepare() -> Result<()> {
    fs::create_dir_all(DEFAULT_APPS).with_context(|| format!("could not make {DEFAULT_APPS}"))?;
    let file = edel::places::FLATHUB_REPO_FILE;
    run(flatpak()
        .args(["remote-add", "--if-not-exists"])
        .args(edel::apps::remote_add_args(file))
        .args([APPS_REMOTE, file]))?;
    run(flatpak().args(["config", "--set", "languages", edel::apps::LANGUAGES]))?;
    run(flatpak().args(["mask", edel::apps::MESA_MASK]))
}

/// Adds our own repository's remote (M10.13) where the installation lacks
/// it, from the slot's own file, which holds its key.
fn add_own_remote() -> Result<()> {
    run(flatpak()
        .args(["remote-add", "--if-not-exists"])
        .args(edel::apps::remote_add_args(OWN_APPS_REPO_FILE))
        .args([OWN_REMOTE, OWN_APPS_REPO_FILE]))
}

/// Takes `id` from `remote` from now on (M10.13). Flatpak refuses to fetch
/// an app that is installed from somewhere else, so its runtime, which holds
/// nearly all of it, is installed first beside the app people have: a
/// machine that goes offline then keeps that app. Only then does the old one
/// go, which leaves its data, and the new one, now a small fetch, takes its
/// place; one lost between the two is installed as missing next time.
fn move_to(id: &str, remote: &str) -> Result<()> {
    let runtime = runtime_of(&mut flatpak(), remote, id)?;
    let quiet = ["install", "--noninteractive", "-y", "--or-update"];
    // not pinned, so it goes with the app when a person removes it
    run(flatpak()
        .args(quiet)
        .args(["--no-auto-pin", remote, &runtime]))?;
    run(flatpak().args(["uninstall", "--noninteractive", "-y", id]))?;
    run(flatpak().args(quiet).args([remote, id]))
}

/// The runtime `remote` says `id` needs, as Flatpak names it, asked of the
/// installation `flatpak` works on.
pub(crate) fn runtime_of(flatpak: &mut Command, remote: &str, id: &str) -> Result<String> {
    let out = flatpak
        .args(["remote-info", "--show-runtime", remote, id])
        .output()
        .context("cannot run flatpak")?;
    let runtime = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() || runtime.is_empty() {
        bail!("{remote} does not say which runtime {id} needs");
    }
    Ok(format!("runtime/{runtime}"))
}

/// The app of ours whose runtime publishing packs into a few large files
/// (`ci/alpine-apps/pack.sh`): the first of the default apps we build.
pub(crate) fn packed_app() -> Option<String> {
    let text = fs::read_to_string(DEFAULT_APPS_LIST).ok()?;
    DefaultApps::read(&text).flatpak_own.into_iter().next()
}

/// The listed default apps the installation lacks.
fn missing() -> Vec<String> {
    let Ok(text) = fs::read_to_string(DEFAULT_APPS_LIST) else {
        return Vec::new();
    };
    let have = installed();
    DefaultApps::read(&text)
        .remotes()
        .map(|(id, _)| id.clone())
        .filter(|id| !have.contains_key(id))
        .collect()
}

/// Whether NetworkManager says the machine reaches the internet; a
/// machine without it tries anyway.
fn online() -> bool {
    match Command::new("nmcli")
        .args(["-t", "-f", "CONNECTIVITY", "general"])
        .stderr(Stdio::null())
        .output()
    {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim() == "full",
        _ => true,
    }
}

/// How often `edel boot default-apps` looks for the internet again.
const ONLINE_WAIT: std::time::Duration = std::time::Duration::from_secs(30);
/// How long it waits after an install that failed online, as Flathub may
/// be down.
const FAILED_WAIT: std::time::Duration = std::time::Duration::from_secs(600);

/// The free room the first app from Flathub needs on a stick, in MiB:
/// Firefox with its runtime took 1,422 on 2026-12-24, and Flatpak keeps 500
/// free (its `min-free-space-size`).
const FLATHUB_ROOM_MIB: u64 = 2000;

/// Whether the apps still to come cannot fit (pure): on a stick that is
/// being tried (`stick`), with `free_mib` left, where some come from Flathub
/// (`flathub`) and nothing of it is there yet (`runtime` false). Without
/// this a small stick would download hundreds of megabytes, fail and try
/// again, on a phone's data too.
fn too_full(stick: bool, flathub: bool, runtime: bool, free_mib: u64) -> bool {
    stick && flathub && !runtime && free_mib < FLATHUB_ROOM_MIB
}

/// [`too_full`] for this machine, with the apps it lacks.
fn no_room(lacking: &[String]) -> bool {
    let own = fs::read_to_string(DEFAULT_APPS_LIST)
        .map(|text| DefaultApps::read(&text).flatpak_own)
        .unwrap_or_default();
    let apps = Path::new(DEFAULT_APPS);
    let (free, total) = crate::datafs::space(apps);
    total > 0
        && too_full(
            edel::install::from_a_stick(),
            lacking.iter().any(|id| !own.contains(id)),
            apps.join("runtime/org.freedesktop.Platform").exists(),
            free / (1024 * 1024),
        )
}

/// `edel boot default-apps`, from the `edel-apps` service at each start
/// (2026-12-11): a stick does not carry the default apps, so once the
/// machine is online this installs those it lacks, with
/// [`follow`], and exits; it exits at once when none is missing, so a
/// machine that has them runs nothing. Each round's outcome goes into
/// `APPS_STATE`, which shell-ui tells the person.
pub fn when_online() -> Result<()> {
    let mut said = false;
    let mut told_wait = false;
    let mut told_full = false;
    loop {
        let lacking = missing();
        if lacking.is_empty() {
            if said {
                println!("edel-apps: installed the default apps");
                // The yes was for these; a later release's new app asks.
                let _ = fs::remove_file(APPS_NOW);
                say_state(Some(AppsFetch::Ready));
            }
            return Ok(());
        }
        if !said {
            println!(
                "edel-apps: {} install once this machine is online",
                lacking.join(", ")
            );
            said = true;
        }
        let online_now = online();
        let metered = online_now && edel::network::metered();
        let asked = asked_at();
        let allowed = asked.is_some();
        let mut wait = ONLINE_WAIT;
        match next(online_now, metered, allowed) {
            // The question is over; a failure stays told until a new try. A
            // person who asked for the apps hears what they wait for.
            Next::Offline => {
                if allowed {
                    say_state(Some(AppsFetch::Offline));
                } else if apps_fetch::read(Path::new(APPS_STATE)) == Some(AppsFetch::Wait) {
                    say_state(None);
                }
            }
            Next::Wait => {
                say_state(Some(AppsFetch::Wait));
                if !told_wait {
                    println!(
                        "edel-apps: this connection has limited data, so the default apps wait; edel boot default-apps --now downloads them anyway"
                    );
                    told_wait = true;
                }
            }
            Next::Fetch if no_room(&lacking) => {
                say_state(Some(AppsFetch::Full));
                if !told_full {
                    println!(
                        "edel-apps: {} need {FLATHUB_ROOM_MIB} MiB free, which this stick does not have; use one of 8 GB or more, or install Edel OS",
                        lacking.join(", ")
                    );
                    told_full = true;
                }
            }
            Next::Fetch => {
                let total = lacking.len();
                let mut done = 0;
                say_state(Some(AppsFetch::Downloading { done, total }));
                let fetched = follow_telling(&mut || {
                    done += 1;
                    // Ready as soon as the last one is there: what follows
                    // only looks after the others.
                    say_state(Some(if done < total {
                        AppsFetch::Downloading { done, total }
                    } else {
                        AppsFetch::Ready
                    }));
                });
                if let Err(err) = fetched {
                    eprintln!("warning: edel-apps: {err:#}; trying again in 10 minutes");
                    wait = FAILED_WAIT;
                }
                if missing().is_empty() {
                    continue;
                }
                say_state(Some(AppsFetch::Failed));
            }
        }
        wait_for_now(wait, asked);
    }
}

/// What one round of `when_online` does (pure): offline, nothing can be
/// fetched and the round waits; a metered connection waits too, unless the
/// person said to download anyway (`allowed`); else the apps are fetched.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Offline,
    Wait,
    Fetch,
}

/// The next step for a round, given whether the machine is `online`,
/// whether that connection is `metered` and whether the person `allowed`
/// the download over it (`edel boot default-apps --now`).
pub fn next(online: bool, metered: bool, allowed: bool) -> Next {
    if !online {
        Next::Offline
    } else if metered && !allowed {
        Next::Wait
    } else {
        Next::Fetch
    }
}

/// How often a waiting round checks whether the person has said to download
/// anyway, so that a yes acts within a few seconds.
const ASK_STEP: std::time::Duration = std::time::Duration::from_secs(2);

/// When a person last asked for the apps now (`APPS_NOW`); none when nobody
/// did.
fn asked_at() -> Option<std::time::SystemTime> {
    fs::metadata(APPS_NOW).ok()?.modified().ok()
}

/// Waits `total`, or until a person asks for the apps now, again after
/// `asked`, when that was before.
fn wait_for_now(total: std::time::Duration, asked: Option<std::time::SystemTime>) {
    let mut slept = std::time::Duration::ZERO;
    while slept < total && asked_at() == asked {
        std::thread::sleep(ASK_STEP);
        slept += ASK_STEP;
    }
}

/// Says in `APPS_STATE` where the download stands, where that changed; a
/// failure to write it is said and stops nothing.
fn say_state(state: Option<AppsFetch>) {
    let path = Path::new(APPS_STATE);
    if apps_fetch::read(path) == state {
        return;
    }
    if let Err(err) = apps_fetch::write(path, state) {
        eprintln!("warning: edel-apps: could not write {APPS_STATE}: {err}");
    }
}

/// `edel boot default-apps --now`: the person at the machine says to
/// download the default apps over a connection with limited data. As root
/// it writes `APPS_NOW`, which the waiting `when_online` reads within a few
/// seconds; anyone else runs that through doas, as `system_power::charge_full`
/// does, so the rule of the apps feature (group seat) lets the people at the
/// machine say it with no password.
pub fn now() -> Result<()> {
    if users::current() != Some(0) {
        let argv = [
            places::AS_ROOT,
            "-n",
            places::EDEL_BIN,
            "boot",
            "default-apps",
            "--now",
        ];
        let hint = tr(
            "; the rule for the default apps comes with the apps feature (doas), so check that it is installed",
        );
        let status = match Command::new(argv[0]).args(&argv[1..]).status() {
            Ok(status) => status,
            Err(err) => {
                let why = err.to_string();
                let message = trf("could not start the download: {why}", &[("why", &why)]);
                bail!("{message}{hint}");
            }
        };
        if !status.success() {
            let exit = status.to_string();
            let message = trf(
                "could not start the download: edel exited with {status}",
                &[("status", &exit)],
            );
            bail!("{message}{hint}");
        }
        return Ok(());
    }
    let mark = Path::new(APPS_NOW);
    if let Some(folder) = mark.parent() {
        fs::create_dir_all(folder).with_context(|| {
            trf(
                "could not make {path}; run as root",
                &[("path", &folder.display().to_string())],
            )
        })?;
    }
    fs::write(mark, "").with_context(|| {
        trf(
            "could not write {path}; run as root",
            &[("path", &mark.display().to_string())],
        )
    })?;
    println!(
        "{}",
        tr("the default apps download now, on this connection")
    );
    Ok(())
}

/// The address of the default apps' remote, from the installation.
fn remote_url() -> Option<String> {
    let out = flatpak()
        .args(["remotes", "--columns=name,url"])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|line| {
            let mut fields = line.split_whitespace();
            (fields.next() == Some(APPS_REMOTE)).then(|| fields.next().map(String::from))?
        })
}

/// The people (root aside) who have data of each of `ids`.
fn used_by(accounts: &[Account], ids: &[String]) -> Vec<(String, Vec<String>)> {
    accounts
        .iter()
        .filter(|a| machine::is_person(a) && a.name != "root")
        .map(|a| {
            let had: Vec<String> = ids
                .iter()
                .filter(|id| Path::new(&a.home).join(".var/app").join(id).is_dir())
                .cloned()
                .collect();
            (a.name.clone(), had)
        })
        .filter(|(_, had)| !had.is_empty())
        .collect()
}

/// Gives `id`, which came from the remote `origin`, to `account` in their
/// own installation, as that person.
fn keep_for(account: &Account, id: &str, origin: &str, url: &str) -> Result<()> {
    // Never another store's build: it can be older than the one that wrote
    // the person's data.
    let (name, address) = person_remote(origin, url);
    let mut add = vec!["--user", "remote-add", "--if-not-exists"];
    add.extend(edel::apps::remote_add_args(&address));
    add.extend([name, address.as_str()]);
    run(&mut machine::as_user(account, "flatpak", &add))?;
    run(&mut machine::as_user(
        account,
        "flatpak",
        &["--user", "install", "--noninteractive", "-y", name, id],
    ))
}

/// Brings the default apps to the running slot's list; called by `edel
/// update` after the slots. Each step that fails is said; the others go
/// on, and the error names what failed.
pub fn follow() -> Result<()> {
    follow_telling(&mut || {})
}

/// Installs `ids` from `remote`, one at a time and in the list's order:
/// Flatpak would choose its own, and our first app comes packed
/// (ci/alpine-apps/pack.sh) and holds nearly all the libraries of the next
/// ones. Before that one, the computer's own files it shares go into the
/// store (M10.37), which saves most of the download; without them it comes
/// whole.
fn install_each(remote: &str, ids: &[String], installed_one: &mut dyn FnMut()) -> Result<()> {
    let first = packed_app().is_some_and(|app| remote == OWN_REMOTE && ids.contains(&app));
    let lent = first.then(|| {
        let store = Path::new(DEFAULT_APPS).join("repo");
        OwnFiles::lend(&store, remote, Path::new("/usr"))
    });
    if let Some(Err(err)) = &lent {
        println!("edel update: the apps' libraries are downloaded whole: {err:#}");
    }
    let installed = ids.iter().try_for_each(|id| {
        run(flatpak().args(["install", "--noninteractive", "-y", remote, id]))?;
        installed_one();
        Ok(())
    });
    if let Some(Ok(lent)) = lent {
        lent.take_back();
    }
    installed
}

/// [`follow`], calling `installed_one` after each missing app it installed.
fn follow_telling(installed_one: &mut dyn FnMut()) -> Result<()> {
    // One change to the apps at a time: `edel app undo-update` and `edel
    // app update` take the same lock (M7.20).
    let _lock = crate::update::Lock::take("apps", "edel update")?;
    let list = match fs::read_to_string(DEFAULT_APPS_LIST) {
        Ok(text) => DefaultApps::read(&text),
        Err(_) => return Ok(()),
    };
    if list.remotes().next().is_none() && !Path::new(DEFAULT_APPS).is_dir() {
        return Ok(());
    }
    // A stick carries no default apps (`[vm] carry_apps`), so nor their
    // installation's remote, until this first adds it.
    if remote_url().is_none() {
        prepare()?;
    }
    if !list.flatpak_own.is_empty() {
        add_own_remote()?;
        OwnFiles::clear(&Path::new(DEFAULT_APPS).join("repo"), OWN_REMOTE);
    }
    let have = installed();
    let passwd = fs::read_to_string("/etc/passwd").context("could not read /etc/passwd")?;
    let accounts = machine::accounts(&passwd);
    let url = remote_url().unwrap_or_default();
    // The runtimes people's own apps take from this installation, which
    // `Step::Tidy` keeps (M6.2a).
    let ours: BTreeSet<String> = listed(flatpak().args(["list", "--runtime", "--columns=ref"]))
        .into_iter()
        .collect();
    let mut relied = BTreeSet::new();
    for account in accounts
        .iter()
        .filter(|a| machine::is_person(a) && a.name != "root")
    {
        if !Path::new(&account.home)
            .join(".local/share/flatpak/app")
            .is_dir()
        {
            continue;
        }
        let apps = listed(&mut machine::as_user(
            account,
            "flatpak",
            &["--user", "list", "--app", "--columns=runtime"],
        ));
        let own = listed(&mut machine::as_user(
            account,
            "flatpak",
            &["--user", "list", "--runtime", "--columns=ref"],
        ));
        relied.extend(relied_on(&apps, &own, &ours));
    }
    // And the runtimes an app ran on before its last update, so its undo
    // finds them (M7.20).
    relied.extend(crate::app_update::runtimes_to_keep());
    let used = used_by(&accounts, &list.flatpak_dropped);
    let mut failed = Vec::new();
    // The languages first, so installing and updating below fetch their
    // translations.
    if let Err(err) = languages(&accounts, false) {
        let said = tr("keeping the translations of the languages chosen");
        println!("edel update: {said}");
        failed.push(format!("{said}: {err:#}"));
    }
    for step in plan(&list, &have, &used, &relied) {
        let (said, result) = match &step {
            Step::Install { remote, ids } => (
                trf(
                    "installing the default apps {apps}",
                    &[("apps", &ids.join(", "))],
                ),
                install_each(remote, ids, installed_one),
            ),
            Step::Move { remote, id } => (
                trf(
                    "taking {app} from its new place, its data kept",
                    &[("app", id)],
                ),
                move_to(id, remote),
            ),
            Step::Update => (tr("updating the default apps").to_string(), {
                // Each person's data first, so the update can be undone
                // (M7.20); the whole installation then updates, its
                // runtimes too, and held apps are left as they are.
                let pending = crate::app_update::before_update(None);
                let updated = run(flatpak().args(["update", "--noninteractive", "-y"]));
                crate::app_update::after_update(pending);
                updated
            }),
            Step::Keep { person, id } => (
                trf(
                    "keeping {app} for {person}, who used it, in their own apps",
                    &[("app", id), ("person", person)],
                ),
                accounts
                    .iter()
                    .find(|a| &a.name == person)
                    .context("the person is gone")
                    .and_then(|a| keep_for(a, id, have.get(id).map_or("", String::as_str), &url)),
            ),
            Step::Remove(id) => (
                trf("taking {app} out of the default apps", &[("app", id)]),
                run(flatpak().args(["uninstall", "--noninteractive", "-y", id])),
            ),
            Step::Tidy { keep } => (
                tr("taking out the runtimes no app uses any more").to_string(),
                tidy(keep),
            ),
        };
        println!("edel update: {said}");
        // One line at the end says what failed and why, not a line here too.
        if let Err(err) = result {
            failed.push(format!("{said}: {err:#}"));
        }
    }
    if failed.is_empty() {
        return Ok(());
    }
    bail!(
        "{}",
        trf(
            "the default apps were not all brought up to date ({what}); the system's update is not affected, and the next edel update tries again",
            &[("what", &failed.join("; "))]
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn from(remote: &str, list: &[&str]) -> BTreeMap<String, String> {
        list.iter()
            .map(|s| (s.to_string(), remote.to_string()))
            .collect()
    }

    fn install(list: &[&str]) -> Step {
        Step::Install {
            remote: APPS_REMOTE,
            ids: ids(list),
        }
    }

    #[test]
    fn a_first_update_installs_the_list_and_a_later_one_updates_it() {
        let list = DefaultApps {
            flatpak: ids(&["org.edel.TestA"]),
            flatpak_own: vec![],
            flatpak_dropped: vec![],
        };
        let none = BTreeSet::new();
        assert_eq!(
            plan(&list, &BTreeMap::new(), &[], &none),
            [install(&["org.edel.TestA"]), Step::Tidy { keep: vec![] }]
        );
        let have = from(APPS_REMOTE, &["org.edel.TestA"]);
        assert_eq!(
            plan(&list, &have, &[], &none),
            [Step::Update, Step::Tidy { keep: vec![] }]
        );
    }

    #[test]
    fn tidy_keeps_the_runtimes_people_use_and_comes_last() {
        let list = DefaultApps {
            flatpak: ids(&["org.edel.TestA"]),
            flatpak_own: vec![],
            flatpak_dropped: vec![],
        };
        let have = from(APPS_REMOTE, &["org.edel.TestA"]);
        let relied: BTreeSet<String> = ids(&["org.freedesktop.Platform/x86_64/24.08"])
            .into_iter()
            .collect();
        assert_eq!(
            plan(&list, &have, &[], &relied).last(),
            Some(&Step::Tidy {
                keep: ids(&["org.freedesktop.Platform/x86_64/24.08"])
            })
        );
    }

    #[test]
    fn nothing_installed_and_nothing_to_install_gives_no_steps() {
        let list = DefaultApps {
            flatpak: vec![],
            flatpak_own: vec![],
            flatpak_dropped: vec![],
        };
        let none = BTreeSet::new();
        assert!(plan(&list, &BTreeMap::new(), &[], &none).is_empty());
    }

    #[test]
    fn a_runtime_a_persons_app_uses_is_kept_unless_they_have_it_themselves() {
        let ours: BTreeSet<String> = ids(&[
            "org.freedesktop.Platform/x86_64/24.08",
            "org.gnome.Platform/x86_64/47",
        ])
        .into_iter()
        .collect();
        let apps = ids(&[
            "org.freedesktop.Platform/x86_64/24.08",
            "org.gnome.Platform/x86_64/47",
            "",
            "org.kde.Platform/x86_64/6.7",
        ]);
        let own = ids(&["org.gnome.Platform/x86_64/47 "]);
        assert_eq!(
            relied_on(&apps, &own, &ours),
            ids(&["org.freedesktop.Platform/x86_64/24.08"])
                .into_iter()
                .collect::<BTreeSet<String>>()
        );
    }

    #[test]
    fn a_swapped_app_is_kept_for_who_used_it_and_taken_out_after() {
        let list = DefaultApps {
            flatpak: ids(&["org.edel.TestB"]),
            flatpak_own: vec![],
            flatpak_dropped: ids(&["org.edel.TestA"]),
        };
        let have = from(APPS_REMOTE, &["org.edel.TestA"]);
        let used = vec![
            ("ci".to_string(), ids(&["org.edel.TestA"])),
            ("ali".to_string(), ids(&["org.other.App"])),
        ];
        let none = BTreeSet::new();
        assert_eq!(
            plan(&list, &have, &used, &none),
            [
                install(&["org.edel.TestB"]),
                Step::Update,
                Step::Keep {
                    person: "ci".into(),
                    id: "org.edel.TestA".into()
                },
                Step::Remove("org.edel.TestA".into()),
                Step::Tidy { keep: vec![] },
            ]
        );
        // Once taken out, nothing more happens to it.
        let after = from(APPS_REMOTE, &["org.edel.TestB"]);
        assert_eq!(
            plan(&list, &after, &used, &none),
            [Step::Update, Step::Tidy { keep: vec![] }]
        );
    }

    #[test]
    fn a_dropped_app_from_flathub_is_kept_from_flathub() {
        assert_eq!(
            person_remote(APPS_REMOTE, "https://dl.flathub.org/repo/"),
            ("flathub", FLATHUB_REMOTE.to_string())
        );
        assert_eq!(
            person_remote(APPS_REMOTE, "http://10.0.2.2:8002/"),
            (APPS_REMOTE, "http://10.0.2.2:8002/".to_string())
        );
    }

    #[test]
    fn an_app_our_repository_now_has_moves_there_and_the_others_stay() {
        let list = DefaultApps {
            flatpak: ids(&["org.mozilla.firefox"]),
            flatpak_own: ids(&["org.gnome.TextEditor", "org.edel.TestB"]),
            flatpak_dropped: vec![],
        };
        let have = from(
            APPS_REMOTE,
            &["org.mozilla.firefox", "org.gnome.TextEditor"],
        );
        let none = BTreeSet::new();
        assert_eq!(
            plan(&list, &have, &[], &none),
            [
                Step::Install {
                    remote: OWN_REMOTE,
                    ids: ids(&["org.edel.TestB"])
                },
                Step::Move {
                    remote: OWN_REMOTE,
                    id: "org.gnome.TextEditor".into()
                },
                Step::Update,
                Step::Tidy { keep: vec![] },
            ]
        );
        // Once there, it is only updated.
        let mut after = have;
        after.extend(from(
            OWN_REMOTE,
            &["org.gnome.TextEditor", "org.edel.TestB"],
        ));
        assert_eq!(
            plan(&list, &after, &[], &none),
            [Step::Update, Step::Tidy { keep: vec![] }]
        );
        assert_eq!(
            person_remote(OWN_REMOTE, "https://dl.flathub.org/repo/"),
            (OWN_REMOTE, OWN_APPS_REPO_FILE.to_string())
        );
    }

    #[test]
    fn offline_waits_and_a_metered_connection_waits_unless_the_person_said_now() {
        assert_eq!(next(false, false, false), Next::Offline);
        assert_eq!(next(false, true, true), Next::Offline);
        assert_eq!(next(true, false, false), Next::Fetch);
        assert_eq!(next(true, false, true), Next::Fetch);
        assert_eq!(next(true, true, false), Next::Wait);
        assert_eq!(next(true, true, true), Next::Fetch);
    }

    #[test]
    fn only_a_small_stick_with_nothing_of_flathub_yet_has_no_room() {
        assert!(too_full(true, true, false, 1225));
        assert!(!too_full(true, true, false, 5000));
        assert!(
            !too_full(true, true, true, 600),
            "an update of what is there"
        );
        assert!(!too_full(true, false, false, 600), "only our own apps");
        assert!(!too_full(false, true, false, 1225), "an installed computer");
    }

    #[test]
    fn the_apps_feature_lets_the_seat_download_now() {
        let rule = include_str!("../../../features/apps/etc/doas.d/edel-app.conf");
        let line = format!(
            "permit nopass :seat as root cmd {} args boot default-apps --now\n",
            places::EDEL_BIN
        );
        assert!(rule.contains(&line), "the apps rules name {line}");
    }
}

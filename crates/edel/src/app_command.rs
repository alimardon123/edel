//! The everyday commands for apps (roadmap M10.19, M10.24): `edel app
//! find`, `info`, `install`, `remove`, `list` and `update`, which people
//! type as `app find` and so on (`features/apps/usr/bin/app`).
//!
//! An app is named by its id or its exact title, never by a near match
//! ([`pick`]), which is only suggested. An administrator's install and
//! remove change `apps.installed` with `edel settings set` and `edel settings apply`, run through doas, the
//! one path Settings uses too, so this file writes no settings of its own;
//! that list is for each administrator. Anyone else gets the app for
//! themselves alone, as the app store gives it, with nothing of the machine
//! changed. Removing takes the app from the list and from the person who
//! asked, never from another person's home.
//!
//! Flatpak's own catalogue answers what there is; ours is named first where
//! both have an app, as `machine::install_apps` takes it from there.

use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, bail};
use edel::app_undo;
use edel::apps::{APPS_REMOTE, FLATHUB, INSTALLATION, OWN_REMOTE, is_flatpak_id};
use edel::exit::{Coded, OFFLINE, REFUSED};
use edel::i18n::{tr, trf};
use edel::places;

use crate::agent_copy::APPS_IN_HOME;
use crate::app_catalogue::{self, Wait};
use crate::app_info;
use crate::app_progress;
use crate::app_source;
use crate::app_tools::{self, PREFIX};
use crate::app_update;
use crate::machine::{self, Account};
use crate::states;
use crate::update::{only_the_plan, run};

/// The most apps `find` shows on a terminal.
const MOST_SHOWN: usize = 20;

/// One app, installed or to be had.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct App {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    /// The remotes that have it, ours first
    pub(crate) remotes: Vec<String>,
    pub(crate) summary: String,
    /// Its licence as AppStream names it, and its maker's page; only the
    /// catalogues know them
    pub(crate) licence: String,
    pub(crate) website: String,
    /// Whether it is one of the machine's default apps
    pub(crate) default: bool,
}

/// The columns [`read`] takes, in its order; Flatpak puts a tab between
/// them where its output is no terminal.
const LISTED: &str = "--columns=application,name,version,origin,description";

/// The apps of a listing with [`LISTED`]'s columns, each id
/// once; a line that is no app, such as "No matches found", is skipped.
fn read(listing: &str) -> Vec<App> {
    let mut apps: Vec<App> = Vec::new();
    for line in listing.lines() {
        let mut fields = line.split('\t').map(str::trim);
        let id = fields.next().unwrap_or_default();
        if !is_flatpak_id(id) {
            continue;
        }
        let mut next = || fields.next().unwrap_or_default().to_string();
        let (name, version, remotes, summary) = (next(), next(), next(), next());
        let mut remotes: Vec<String> = remotes
            .split(',')
            .filter(|r| !r.is_empty())
            .map(String::from)
            .collect();
        if let Some(seen) = apps.iter_mut().find(|a| a.id == id) {
            remotes.retain(|r| !seen.remotes.contains(r));
            seen.remotes.extend(remotes);
            seen.remotes.sort_by_key(|r| r != OWN_REMOTE);
            continue;
        }
        remotes.sort_by_key(|r| r != OWN_REMOTE);
        apps.push(App {
            name: if name.is_empty() { id.into() } else { name },
            id: id.into(),
            version,
            remotes,
            summary,
            ..App::default()
        });
    }
    apps
}

/// The word `--toml` gives a remote, which never changes: `edel` for our
/// own apps, `flathub`, or the remote's own name.
fn source(remote: &str) -> &str {
    match remote {
        OWN_REMOTE => "edel",
        APPS_REMOTE => FLATHUB,
        other => other,
    }
}

/// How a person reads where `app` comes from.
fn from(app: &App) -> &str {
    match app.remotes.first().map(|r| source(r)) {
        Some("edel") => "Edel OS",
        Some(FLATHUB) => "Flathub",
        Some(app_tools::REMOTE) => "Alpine Linux",
        Some(other) => other,
        None => "",
    }
}

/// What a typed name stands for among some apps.
#[derive(Debug, PartialEq)]
enum Picked<'a> {
    One(&'a App),
    Several(Vec<&'a App>),
    None,
}

/// The app `typed` names: an exact id first, then an exact title, in
/// capitals or not. A near match is never one.
fn pick<'a>(typed: &str, apps: &'a [App]) -> Picked<'a> {
    let typed = typed.trim().to_lowercase();
    if let Some(app) = apps.iter().find(|a| a.id.to_lowercase() == typed) {
        return Picked::One(app);
    }
    let titled: Vec<&App> = apps
        .iter()
        .filter(|a| a.name.to_lowercase() == typed)
        .collect();
    match titled.as_slice() {
        [] => Picked::None,
        [one] => Picked::One(one),
        _ => Picked::Several(titled),
    }
}

/// The one app `typed` names among `apps`. When two fit, a person at a
/// terminal is asked; elsewhere nothing is changed and the ids are listed.
/// `none` is the failure when none fits.
fn choose(typed: &str, apps: &[App], none: impl FnOnce() -> anyhow::Error) -> Result<App> {
    let several = match pick(typed, apps) {
        Picked::One(app) => return Ok(app.clone()),
        Picked::None => return Err(none()),
        Picked::Several(several) => several,
    };
    if !(io::stdin().is_terminal() && io::stdout().is_terminal()) {
        let ids: Vec<&str> = several.iter().map(|a| a.id.as_str()).collect();
        bail!(
            "{}",
            trf(
                "more than one app is called {name}, so nothing was changed; name one by its id: {ids}",
                &[("name", typed), ("ids", &ids.join(", "))]
            )
        );
    }
    println!(
        "{}",
        trf("more than one app is called {name}:", &[("name", typed)])
    );
    for (at, app) in several.iter().enumerate() {
        println!("  {}  {}  {}  {}", at + 1, app.id, from(app), app.summary);
    }
    print!(
        "{} ",
        tr("Which one? Type its number, or only Enter for none:")
    );
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    line.trim()
        .parse::<usize>()
        .ok()
        .and_then(|n| several.get(n.checked_sub(1)?))
        .map(|app| (*app).clone())
        .with_context(|| tr("no app chosen, so nothing was changed"))
}

/// The person whose apps the command works on: who runs it, or who ran doas.
fn person() -> Result<Account> {
    let uid = edel::users::current();
    let passwd = std::fs::read_to_string("/etc/passwd").context("could not read /etc/passwd")?;
    let asked = std::env::var(places::AS_ROOT_USER).unwrap_or_default();
    machine::accounts(&passwd)
        .into_iter()
        .find(|a| match uid {
            Some(0) => a.uid != 0 && a.name == asked,
            _ => Some(a.uid) == uid,
        })
        .ok_or_else(|| {
            refused(
                tr("an app belongs to the person who uses it, and root uses none; run it as that person")
                    .to_string(),
            )
        })
}

fn refused(words: String) -> anyhow::Error {
    anyhow::Error::new(Coded::new(REFUSED, format!("{}: {words}", tr("refused"))))
}

pub(crate) fn offline(words: String) -> anyhow::Error {
    anyhow::Error::new(Coded::new(OFFLINE, words))
}

/// `flatpak` on `person`'s own apps, as that person, in the language the
/// command runs in, so the titles are those they see.
fn flatpak(person: &Account, args: &[&str]) -> Command {
    let mut all = vec!["--user"];
    all.extend(args);
    let mut command = machine::as_user(person, "flatpak", &all);
    for name in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    command
}

/// What `command` prints; none when it fails. A system with no Flatpak is
/// said, as only the desktop has it.
fn printed(command: &mut Command) -> Result<Option<String>> {
    match command.stderr(Stdio::null()).output() {
        Ok(out) if out.status.success() => {
            Ok(Some(String::from_utf8_lossy(&out.stdout).into_owned()))
        }
        Ok(_) => Ok(None),
        Err(err) if err.kind() == io::ErrorKind::NotFound => bail!(
            "{}",
            tr("this system has no Flatpak, which apps come with; it is part of the desktop")
        ),
        Err(err) => Err(err).context("could not start flatpak"),
    }
}

/// The apps `person` can start: their own, then the default apps they have
/// no copy of.
fn installed(person: &Account) -> Result<Vec<App>> {
    let list = ["list", "--app", LISTED];
    let mut apps = read(&printed(&mut flatpak(person, &list))?.unwrap_or_default());
    for mut app in Whose::Default.installed()? {
        if apps.iter().all(|a| a.id != app.id) {
            app.default = true;
            apps.push(app);
        }
    }
    apps.extend(app_tools::installed(person));
    apps.sort_by_key(|a| a.name.to_lowercase());
    Ok(apps)
}

/// Whose apps are updated: a person's own, or the default apps, as root.
enum Whose {
    Own(Account),
    Default,
}

impl Whose {
    fn asked() -> Result<Whose> {
        match edel::users::current() {
            Some(0) => Ok(Whose::Default),
            _ => Ok(Whose::Own(person()?)),
        }
    }

    /// `flatpak` on these apps.
    fn flatpak(&self, args: &[&str]) -> Command {
        match self {
            Whose::Own(person) => flatpak(person, args),
            Whose::Default => {
                let mut command = Command::new("flatpak");
                command
                    .arg(format!("--installation={INSTALLATION}"))
                    .args(args);
                command
            }
        }
    }

    fn installed(&self) -> Result<Vec<App>> {
        let listed = printed(&mut self.flatpak(&["list", "--app", LISTED]))?;
        Ok(read(&listed.unwrap_or_default()))
    }

    /// Those that stay on a version since their update was undone.
    fn held(&self) -> Result<BTreeSet<String>> {
        let masked = printed(&mut self.flatpak(&["mask"]))?;
        Ok(app_undo::held(&masked.unwrap_or_default()))
    }

    /// Those the network has a newer version of, with that version.
    fn updates(&self) -> Result<Vec<App>> {
        let listed = printed(&mut self.flatpak(&["remote-ls", "--updates", "--app", LISTED]))?;
        listed.map(|l| read(&l)).ok_or_else(|| {
            offline(
                tr("could not look for updates; connect to the network and try again").to_string(),
            )
        })
    }
}

/// The languages the command runs in, the first the nearest, as AppStream
/// writes them: `pt-BR`, then `pt`.
fn languages() -> Vec<String> {
    let set = ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.is_empty()));
    named_languages(&set.unwrap_or_default())
}

/// The languages of a value such as `pt_BR.UTF-8` or `de:fr`.
fn named_languages(value: &str) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for one in value.split(':') {
        let whole = one
            .split(['.', '@'])
            .next()
            .unwrap_or(one)
            .replace('_', "-");
        let base = whole.split('-').next().unwrap_or(&whole).to_string();
        for name in [whole, base] {
            if !name.is_empty() && !all.contains(&name) {
                all.push(name);
            }
        }
    }
    all
}

/// What the catalogues have for `words`, the best fit first; `named` when
/// they are one app's name, not a search.
fn search(person: &Account, words: &str, named: bool) -> Result<Vec<App>> {
    let tools = app_tools::search(&app_tools::all(), words);
    // A tool's name is never looked for in the catalogues.
    if words.trim().starts_with(PREFIX) {
        return Ok(tools);
    }
    let remotes = app_source::add_remotes(person)?;
    let wait = match named {
        _ if leads(&tools, words) => Wait::Never,
        true => Wait::ForNamed,
        false if tools.is_empty() => Wait::ForAny,
        false => Wait::Never,
    };
    match app_catalogue::search(person, &remotes, words, &languages(), wait) {
        Some(apps) => Ok(with_tools(apps, tools, words)),
        // The tools are on this system, so they answer without a network.
        None if !tools.is_empty() => Ok(tools),
        None => Err(offline(
            tr("could not read the list of apps; connect to the network and try again").to_string(),
        )),
    }
}

/// The apps and tools a search finds, the tools after the apps; but a tool
/// named exactly as the words are comes first.
fn with_tools(apps: Vec<App>, tools: Vec<App>, words: &str) -> Vec<App> {
    let (first, after) = if leads(&tools, words) {
        (tools, apps)
    } else {
        (apps, tools)
    };
    first.into_iter().chain(after).collect()
}

/// Whether the first of `tools` is named exactly as `words` are.
fn leads(tools: &[App], words: &str) -> bool {
    tools
        .first()
        .is_some_and(|t| t.name.eq_ignore_ascii_case(words.trim()))
}

/// Whether an app is a terminal tool, which is never a Flatpak app.
fn is_tool(app: &App) -> bool {
    app.id.starts_with(PREFIX)
}

/// The app in the catalogues that `typed` names.
fn available(person: &Account, typed: &str) -> Result<App> {
    let mut apps = search(person, typed, true)?;
    // Some apps have no page in the catalogue; their id finds them still.
    if apps.is_empty() && is_flatpak_id(typed) {
        let all = printed(&mut flatpak(person, &["remote-ls", "--app", LISTED]))?;
        apps = read(&all.unwrap_or_default());
    }
    choose(typed, &apps, || {
        let near = meant(person, typed, &apps);
        anyhow::anyhow!(match near {
            Some(near) => trf(
                "no app is called {name}; did you mean {near}?",
                &[("name", typed), ("near", &near)]
            ),
            None => trf(
                "no app is called {name}; app find looks for one by what it does",
                &[("name", typed)]
            ),
        })
    })
}

/// The apps someone who typed `typed` most likely meant, three at most, as
/// a question names them: those of `found` whose title holds it, else the
/// nearest titles there are. They are only ever said, never installed.
fn meant(person: &Account, typed: &str, found: &[App]) -> Option<String> {
    let part = typed.trim().to_lowercase();
    let holds = |a: &&App| a.name.to_lowercase().contains(&part);
    let held: Vec<&App> = found.iter().filter(holds).take(3).collect();
    if !held.is_empty() {
        return either(&held);
    }
    let remotes = app_source::add_remotes(person).ok()?;
    let near = app_catalogue::nearest(person, &remotes, app_tools::apps(), typed, &languages());
    either(&near.iter().collect::<Vec<_>>())
}

/// `apps` as a question names them: `Firefox (org.mozilla.firefox) or ...`.
fn either(apps: &[&App]) -> Option<String> {
    let each: Vec<String> = apps
        .iter()
        .map(|a| format!("{} ({})", a.name, a.id))
        .collect();
    (!each.is_empty()).then(|| each.join(&format!(" {} ", tr("or"))))
}

/// The installed app that `typed` names.
fn mine(person: &Account, typed: &str) -> Result<App> {
    let here = installed(person)?;
    choose(typed, &here, || {
        refused(match either(&app_catalogue::near(typed, &here)) {
            Some(near) => trf(
                "{app} is not installed; did you mean {near}?",
                &[("app", typed), ("near", &near)],
            ),
            None => trf("{app} is not installed", &[("app", typed)]),
        })
    })
}

/// The apps `typed` names, each once, as `find` finds them; one that is
/// none stops it all, so nothing is half done.
fn each(typed: &[String], find: impl Fn(&str) -> Result<App>) -> Result<Vec<App>> {
    let mut apps: Vec<App> = Vec::new();
    for name in typed {
        let app = find(name)?;
        if apps.iter().all(|a| a.id != app.id) {
            apps.push(app);
        }
    }
    Ok(apps)
}

/// The apps as a sentence names them: `Firefox (org.mozilla.firefox), ...`.
fn said(apps: &[&App]) -> String {
    let each: Vec<String> = apps
        .iter()
        .map(|a| format!("{} ({})", a.name, a.id))
        .collect();
    each.join(", ")
}

/// The id of the installed app `typed` names, for the commands that take
/// one; an id is taken as it is.
pub(crate) fn id_of(typed: &str) -> Result<String> {
    if is_flatpak_id(typed) {
        return Ok(typed.to_string());
    }
    let person = if edel::users::current() == Some(0) {
        root()
    } else {
        person()?
    };
    Ok(mine(&person, typed)?.id)
}

/// Root, for the commands that work on the default apps when it runs them.
fn root() -> Account {
    machine::accounts("root:x:0:0:root:/root:/bin/sh")
        .into_iter()
        .next()
        .expect("one whole passwd line is one account")
}

/// `app find WORDS`.
pub(crate) fn find(words: &[String], as_toml: bool) -> Result<()> {
    let person = person()?;
    let words = words.join(" ");
    // First, as it also says when the system has no Flatpak.
    let here = installed(&person)?;
    let apps = search(&person, &words, false)?;
    let is_here = |app: &App| here.iter().any(|a| a.id == app.id);
    if as_toml {
        return states::print(&states::FoundApps {
            app: apps
                .iter()
                .map(|app| states::FoundApp {
                    id: app.id.clone(),
                    name: app.name.clone(),
                    version: known(&app.version),
                    summary: known(&app.summary),
                    icon: app_catalogue::icon(&person, &app.remotes, &app.id),
                    sources: app.remotes.iter().map(|r| source(r).to_string()).collect(),
                    installed: is_here(app),
                })
                .collect(),
        });
    }
    if apps.is_empty() {
        println!(
            "{}",
            match meant(&person, &words, &[]) {
                Some(near) => trf(
                    "no app found for {words}; did you mean {near}?",
                    &[("words", &words), ("near", &near)]
                ),
                None => trf("no app found for {words}", &[("words", &words)]),
            }
        );
        return Ok(());
    }
    let shown = if io::stdout().is_terminal() {
        MOST_SHOWN
    } else {
        usize::MAX
    };
    for app in apps.iter().take(shown) {
        let mut facts = vec![app.id.as_str(), from(app)];
        if !app.version.is_empty() {
            facts.insert(1, &app.version);
        }
        if is_here(app) {
            facts.push(tr("installed"));
        }
        println!("{}  {}", app.name, app.summary);
        println!("    {}", facts.join(", "));
    }
    if apps.len() > shown {
        println!(
            "{}",
            trf(
                "and {count} more; another word finds fewer",
                &[("count", &(apps.len() - shown).to_string())]
            )
        );
    }
    Ok(())
}

/// A key's value for a form: absent, never an empty text.
fn known(value: &str) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

/// `app info NAME`.
pub(crate) fn info(typed: &str, as_toml: bool) -> Result<()> {
    let person = person()?;
    let here = installed(&person)?;
    let mine = match pick(typed, &here) {
        Picked::One(app) => Some(app.clone()),
        _ => None,
    };
    // What the catalogues say of it; without the network an app that is
    // here still has its own facts.
    let id = mine.as_ref().map_or(typed, |a| a.id.as_str());
    let listed = match (available(&person, id), &mine) {
        (Ok(app), _) => app,
        (Err(_), Some(mine)) => mine.clone(),
        (Err(err), None) => return Err(err),
    };
    let mine = mine.or_else(|| here.into_iter().find(|a| a.id == listed.id));
    let id = listed.id.as_str();
    let remote = listed.remotes.first().map_or("", String::as_str);
    let columns = "--columns=application,download-size,installed-size";
    let tool = is_tool(&listed);
    // Both ask the network, so at once; the tools' list has a tool's sizes.
    let (metadata, sizes) = std::thread::scope(|scope| {
        if tool {
            return (None, None);
        }
        let sizes = scope.spawn(|| {
            printed(&mut flatpak(
                &person,
                &["remote-ls", "--app", columns, remote],
            ))
        });
        let metadata = printed(&mut match &mine {
            Some(app) if app.default => Whose::Default.flatpak(&["info", "--show-metadata", id]),
            Some(_) => flatpak(&person, &["info", "--show-metadata", id]),
            None => flatpak(&person, &["remote-info", "--show-metadata", remote, id]),
        });
        let sizes = sizes.join().ok().and_then(Result::ok).flatten();
        (metadata.ok().flatten(), sizes)
    });
    let (download, on_disk) = sizes
        .and_then(|listing| app_info::sizes(&listing, id))
        .or_else(|| app_tools::sizes(id))
        .unzip();
    let version = mine.as_ref().map_or(&listed.version, |a| &a.version);
    let app = states::AppInfo {
        id: id.to_string(),
        name: listed.name.clone(),
        version: known(version),
        newest: known(&listed.version).filter(|v| mine.is_some() && v != version),
        summary: known(&listed.summary),
        sources: listed
            .remotes
            .iter()
            .map(|r| source(r).to_string())
            .collect(),
        installed: mine.is_some(),
        licence: known(&app_info::licence(&listed.licence)),
        website: known(&listed.website),
        download,
        on_disk,
        may_reach: metadata.map(|m| app_info::reach(&m)),
    };
    if as_toml {
        return states::print(&app);
    }
    println!("{} ({})", app.name, app.id);
    if let Some(summary) = &app.summary {
        println!("{summary}");
    }
    let is_here = match (&mine, &app.newest) {
        (None, _) => tr("not installed").to_string(),
        (Some(_), None) => tr("installed").to_string(),
        (Some(_), Some(newest)) => {
            trf("installed; {version} is the newest", &[("version", newest)])
        }
    };
    let version = match &app.version {
        Some(version) => format!("{version}, {is_here}"),
        None => is_here,
    };
    let size = app.download.as_ref().zip(app.on_disk.as_ref()).map(|(d, o)| {
        let sizes = [("download", d.as_str()), ("on_disk", o.as_str())];
        match tool {
            true => trf("{download} to download, {on_disk} on the disk, and the libraries it shares with other tools", &sizes),
            false => trf("{download} to download, {on_disk} on the disk, and the libraries it shares with other apps", &sizes),
        }
    });
    let reach = app.may_reach.as_ref().map(|all| match all.is_empty() {
        true => tr("only its own files and those you open in it").to_string(),
        false => all.join("; "),
    });
    for (label, value) in [
        (tr("version"), Some(version)),
        (tr("from"), Some(from(&listed).to_string())),
        (tr("licence"), app.licence),
        (tr("website"), app.website),
        (tr("size"), size),
        (tr("may reach"), reach),
    ] {
        if let Some(value) = value {
            println!("  {label}: {value}");
        }
    }
    Ok(())
}

/// `app list`.
pub(crate) fn list(as_toml: bool) -> Result<()> {
    let person = person().unwrap_or_else(|_| root());
    let apps = installed(&person)?;
    let own = Whose::Own(person);
    let (held_own, held_default) = (own.held()?, Whose::Default.held()?);
    let is_held = |app: &App| match app.default {
        true => held_default.contains(&app.id),
        false => held_own.contains(&app.id),
    };
    let listed = machine::listed_apps();
    if as_toml {
        return states::print(&states::InstalledApps {
            app: apps
                .iter()
                .map(|app| states::InstalledApp {
                    id: app.id.clone(),
                    name: app.name.clone(),
                    version: known(&app.version),
                    source: app.remotes.first().map(|r| source(r).to_string()),
                    default: app.default,
                    held: is_held(app),
                    in_settings: listed.ids.contains(&app.id),
                })
                .collect(),
        });
    }
    if apps.is_empty() {
        println!(
            "{}",
            tr("no apps yet; app find looks for one and app install installs it")
        );
    }
    for app in &apps {
        let mut facts = vec![app.id.as_str(), from(app)];
        if !app.version.is_empty() {
            facts.insert(1, &app.version);
        }
        if app.default {
            facts.push(tr("default app"));
        }
        if is_held(app) {
            facts.push(tr("stays on this version"));
        }
        println!("{}  ({})", app.name, facts.join(", "));
    }
    Ok(())
}

/// Who gets an installed app, and so who one is taken from: the machine's
/// list, for each administrator, or one person's own apps.
#[derive(Debug, PartialEq)]
enum Way {
    /// `apps.installed`, for these people.
    Listed(Vec<String>),
    Own,
}

/// How `person` installs: an administrator the settings file names changes
/// its list, anyone else their own apps.
fn way(person: &str, admins: &[String]) -> Way {
    if admins.iter().any(|a| a == person) {
        Way::Listed(admins.to_vec())
    } else {
        Way::Own
    }
}

/// `edel settings ARGS` as root, through doas unless this is root already:
/// the one path that changes and applies the machine's settings.
fn settings(args: &[&str]) -> Command {
    let mut command = if edel::users::current() == Some(0) {
        Command::new(places::EDEL_BIN)
    } else {
        let mut command = Command::new(places::AS_ROOT);
        command.args(["-n", places::EDEL_BIN]);
        command
    };
    command.arg("settings").args(args);
    command
}

/// Adds `ids` to `apps.installed`, or with `-=` takes them out, silently
/// unless it fails.
fn change_list(op: &str, ids: &[&str]) -> Result<()> {
    let out = settings(&["set"])
        .args(ids.iter().map(|id| format!("apps.installed{op}{id}")))
        .output()
        .with_context(|| trf("could not start {program}", &[("program", places::AS_ROOT)]))?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    bail!(
        "{}",
        trf(
            "could not change the machine's list of apps: {why}",
            &[("why", why.trim())]
        )
    )
}

/// `app install NAME...`.
pub(crate) fn install(typed: &[String], plan: bool) -> Result<()> {
    let started = Instant::now();
    let person = person()?;
    let here = installed(&person)?;
    // Before the catalogues, so an app that is here needs no network; two
    // apps of one title may be one here and one there, so only an id says.
    let all = each(typed, |name| match here.iter().find(|a| a.id == name) {
        Some(app) => Ok(app.clone()),
        None => available(&person, name),
    })?;
    let (there, apps): (Vec<&App>, Vec<&App>) = all
        .iter()
        .partition(|app| here.iter().any(|a| a.id == app.id));
    for app in there {
        let names = [("name", app.name.as_str()), ("id", app.id.as_str())];
        println!("{}", trf("{name} ({id}) is already installed", &names));
    }
    // A tool is the person's own, whoever asks, and never on the machine's list.
    let (tools, apps): (Vec<&App>, Vec<&App>) = apps.into_iter().partition(|app| is_tool(app));
    install_tools(&person, &tools)?;
    if apps.is_empty() {
        return Ok(());
    }
    let listed = machine::listed_apps();
    let way = way(&person.name, &listed.admins);
    let who = match &way {
        Way::Listed(admins) => admins.join(", "),
        Way::Own => person.name.clone(),
    };
    // Those the machine's list does not have yet.
    let new: Vec<&str> = apps
        .iter()
        .map(|a| a.id.as_str())
        .filter(|id| way != Way::Own && !listed.ids.iter().any(|i| i == id))
        .collect();
    for app in &apps {
        let words = [
            ("name", app.name.as_str()),
            ("id", app.id.as_str()),
            ("source", from(app)),
            ("who", who.as_str()),
        ];
        println!(
            "{}",
            match plan {
                true => trf("installs {name} ({id}) from {source} for {who}", &words),
                false => trf("installing {name} ({id}) from {source} for {who}", &words),
            }
        );
    }
    if plan {
        for id in new {
            println!("change: apps.installed += {id}");
        }
        only_the_plan("edel app install");
        return Ok(());
    }
    let done = match &way {
        Way::Listed(_) => {
            if !new.is_empty() {
                change_list("+=", &new)?;
            }
            run(&mut settings(&["apply"]))
        }
        Way::Own => {
            let ids: Vec<String> = apps.iter().map(|a| a.id.clone()).collect();
            machine::install_apps(&person, &ids)
        }
    };
    // Applying does everything the settings file asks for, so something
    // else in it may fail while the apps themselves are here.
    let here = installed(&person)?;
    let (came, not): (Vec<&App>, Vec<&App>) = apps
        .into_iter()
        .partition(|app| here.iter().any(|a| a.id == app.id));
    let took = app_progress::time(started.elapsed());
    for app in &came {
        let version = here
            .iter()
            .find(|a| a.id == app.id)
            .map_or("", |a| a.version.as_str());
        // Some apps name no version.
        let name = format!("{} {version}", app.name);
        let words = [("name", name.trim_end()), ("time", took.as_str())];
        println!(
            "{}",
            match came.len() {
                1 => trf("installed {name} in {time}; it is in the launcher", &words),
                _ => trf("installed {name}", &words),
            }
        );
    }
    if came.len() > 1 {
        let words = [("count", came.len().to_string()), ("time", took)];
        let words = words
            .each_ref()
            .map(|(name, value)| (*name, value.as_str()));
        println!(
            "{}",
            trf("{count} apps in {time}; they are in the launcher", &words)
        );
    }
    if not.is_empty() {
        return Ok(());
    }
    // For one's own apps Flatpak has said why, and only the machine's list
    // has an `edel settings apply` to run again.
    if let (Err(err), Way::Listed(_)) = (done, &way) {
        eprintln!("warning: {err:#}");
    }
    let ids: Vec<&str> = not.iter().map(|a| a.id.as_str()).collect();
    let (apps, ids) = (said(&not), ids.join(" "));
    let words = [("apps", apps.as_str()), ("ids", ids.as_str())];
    Err(offline(match way {
        // The list keeps it, so the next apply gets it too.
        Way::Listed(_) => trf(
            "could not install {apps} now; connect to the network and run app install {ids} again; apps.installed keeps what you asked for",
            &words,
        ),
        Way::Own => trf(
            "could not install {apps}; connect to the network and try again",
            &words,
        ),
    }))
}

/// Installs the terminal tools `tools` names, for `person` alone. A tool whose
/// every command is a program of the system already is said to be part of it.
fn install_tools(person: &Account, tools: &[&App]) -> Result<()> {
    let ids: Vec<&str> = tools.iter().map(|t| t.id.as_str()).collect();
    if ids.is_empty() || app_tools::as_the_person(person, "install", &ids)? {
        return Ok(());
    }
    let started = Instant::now();
    let system = app_tools::system_programs();
    let listed = app_tools::all();
    let mut packages: Vec<String> = Vec::new();
    for app in tools {
        let package = app.id.trim_start_matches(PREFIX).to_string();
        match listed.iter().find(|t| t.package == package) {
            Some(tool) if app_tools::in_system(tool, &system) => {
                println!(
                    "{}",
                    trf("{name} is part of Edel OS already", &[("name", &package)])
                );
            }
            _ => {
                let words = [
                    ("name", package.as_str()),
                    ("id", app.id.as_str()),
                    ("source", from(app)),
                    ("who", person.name.as_str()),
                ];
                println!(
                    "{}",
                    trf("installing {name} ({id}) from {source} for {who}", &words)
                );
                packages.push(package);
            }
        }
    }
    if packages.is_empty() {
        return Ok(());
    }
    app_tools::install(person, &packages)?;
    let here = app_tools::installed(person);
    let took = app_progress::time(started.elapsed());
    for package in &packages {
        let id = format!("{PREFIX}{package}");
        let version = here
            .iter()
            .find(|a| a.id == id)
            .map_or("", |a| a.version.as_str());
        let name = format!("{package} {version}");
        let command = listed
            .iter()
            .find(|t| &t.package == package)
            .map_or(package.clone(), app_tools::main_command);
        let words = [
            ("name", name.trim_end()),
            ("time", took.as_str()),
            ("command", command.as_str()),
        ];
        println!(
            "{}",
            trf(
                "installed {name} in {time}; type {command} to start it",
                &words
            )
        );
    }
    Ok(())
}

/// The add-on that brings `id`, if one does.
fn brought_by<'a>(id: &str, listed: &'a machine::ListedApps) -> Option<&'a str> {
    listed
        .of_addons
        .iter()
        .find(|(_, ids)| ids.iter().any(|i| i == id))
        .map(|(name, _)| name.as_str())
}

/// `app remove NAME... [--data]`.
pub(crate) fn remove(typed: &[String], data: bool, plan: bool) -> Result<()> {
    let person = person()?;
    let (tools, apps): (Vec<App>, Vec<App>) = each(typed, |name| mine(&person, name))?
        .into_iter()
        .partition(is_tool);
    let listed = machine::listed_apps();
    let way = way(&person.name, &listed.admins);
    // All are checked before one goes.
    for app in &apps {
        let names = [("name", app.name.as_str()), ("id", app.id.as_str())];
        if app.default {
            bail!(refused(trf(
                "{name} ({id}) is one of the default apps, which come with the system and stay",
                &names
            )));
        }
        if let (Way::Listed(_), Some(addon)) = (&way, brought_by(&app.id, &listed)) {
            bail!(refused(trf(
                "{name} comes with the add-on {addon}, which would bring it back; take the add-on out with {as_root} edel settings set addons.installed-={addon}, then remove the app",
                &[names[0], ("addon", addon), ("as_root", places::AS_ROOT)]
            )));
        }
    }
    let on_the_list: Vec<&str> = apps
        .iter()
        .map(|a| a.id.as_str())
        .filter(|id| way != Way::Own && listed.ids.iter().any(|i| i == id))
        .collect();
    let its_data = |app: &App| format!("~/{}/{}", APPS_IN_HOME, app.id);
    if plan {
        for app in tools.iter().chain(&apps) {
            let names = [("name", app.name.as_str()), ("id", app.id.as_str())];
            println!("{}", trf("removes {name} ({id})", &names));
            if is_tool(app) {
                continue;
            }
            if on_the_list.contains(&app.id.as_str()) {
                println!("change: apps.installed -= {}", app.id);
            }
            println!("{}", data_line(data, &its_data(app), true));
        }
        only_the_plan("edel app remove");
        return Ok(());
    }
    let ids: Vec<&str> = tools.iter().map(|t| t.id.as_str()).collect();
    if !ids.is_empty() && !app_tools::as_the_person(&person, "remove", &ids)? {
        let packages: Vec<String> = tools
            .iter()
            .map(|t| t.id.trim_start_matches(PREFIX).to_string())
            .collect();
        app_tools::remove(&person, &packages)?;
        for tool in &tools {
            let names = [("name", tool.name.as_str()), ("id", tool.id.as_str())];
            println!("{}", trf("removed {name} ({id})", &names));
        }
    }
    if !on_the_list.is_empty() {
        change_list("-=", &on_the_list)?;
    }
    for app in &apps {
        let names = [("name", app.name.as_str()), ("id", app.id.as_str())];
        // Its own lines name libraries, and ours says the app.
        run(flatpak(&person, &["uninstall", "--noninteractive", &app.id]).stdout(Stdio::null()))
            .with_context(|| trf("could not remove {name} ({id})", &names))?;
        if data {
            // Not Flatpak's own --delete-data, which fails without a desktop
            // session (its answers about permissions need one), as over ssh.
            let folder = format!("{}/{APPS_IN_HOME}/{}", person.home, app.id);
            run(&mut machine::as_user(&person, "rm", &["-rf", &folder]))
                .with_context(|| trf("could not delete {path}", &[("path", &its_data(app))]))?;
        }
        println!("{}", trf("removed {name} ({id})", &names));
        println!("{}", data_line(data, &its_data(app), false));
    }
    // What only these apps used goes too; a failure costs only room.
    if let Err(err) =
        run(flatpak(&person, &["uninstall", "--noninteractive", "--unused"]).stdout(Stdio::null()))
    {
        eprintln!("warning: {err:#}");
    }
    // The others keep the apps: their homes are theirs.
    let others: Vec<&str> = match &way {
        Way::Listed(admins) if !on_the_list.is_empty() => admins
            .iter()
            .map(String::as_str)
            .filter(|a| *a != person.name)
            .collect(),
        _ => Vec::new(),
    };
    if !others.is_empty() {
        println!(
            "{}",
            trf(
                "whoever else has it keeps it: {people}",
                &[("people", &others.join(", "))]
            )
        );
    }
    Ok(())
}

/// What becomes of an app's data at `path`, in a plan or once it is done.
fn data_line(goes: bool, path: &str, plan: bool) -> String {
    let words = [("path", path)];
    match (goes, plan) {
        (true, true) => trf("its data in {path} goes too, for good", &words),
        (true, false) => trf("its data in {path} is gone", &words),
        (false, _) => trf("its data stays in {path}; --data takes it too", &words),
    }
}

/// `app update`: every app of the person's own, or as root every default
/// app, but those held.
pub(crate) fn update_all(plan: bool) -> Result<()> {
    let whose = Whose::asked()?;
    let before = whose.installed()?;
    let (stay, go) = split(&whose.updates()?, &before, &whose.held()?);
    if !plan {
        // The default apps' data is copied first, so this can be undone.
        let pending = match whose {
            Whose::Default => app_update::before_update(None),
            Whose::Own(_) => Vec::new(),
        };
        // Whole, so the runtimes the apps share are updated too, which is
        // not worth a word when no app is.
        app_progress::show(
            &mut whose.flatpak(&["update"]),
            tr("updating"),
            go.is_empty(),
        )
        .map_err(|err| {
            offline(trf(
                "not every app could be updated; connect to the network and try again ({why})",
                &[("why", &format!("{err:#}"))],
            ))
        })?;
        app_update::after_update(pending);
    }
    // A person's tools are updated too; a failure there says why, and the
    // apps stay done.
    let tools = match (&whose, plan) {
        (Whose::Own(person), false) => app_tools::update(person).unwrap_or_else(|err| {
            eprintln!("warning: {err:#}");
            Vec::new()
        }),
        _ => Vec::new(),
    };
    for tool in &tools {
        say_update(tool, &tool.version, plan);
    }
    for (app, version) in &go {
        say_update(app, version, plan);
    }
    if go.is_empty() && tools.is_empty() {
        println!("{}", tr("these apps are up to date"));
    }
    for app in &stay {
        println!(
            "{}",
            trf(
                "{name} stays on its version since its update was undone; app update {id} updates it",
                &[("name", &app.name), ("id", &app.id)]
            )
        );
    }
    if matches!(whose, Whose::Own(_)) {
        println!(
            "{}",
            tr("the default apps are updated with the system, by edel update")
        );
    }
    if plan {
        only_the_plan("edel app update");
    }
    Ok(())
}

/// `app update NAME --plan`.
pub(crate) fn plan_update(typed: &str) -> Result<()> {
    let id = id_of(typed)?;
    let whose = Whose::asked()?;
    app_update::which(&id, matches!(whose, Whose::Default), "update")?;
    let updates = whose.updates()?;
    match updates.iter().find(|a| a.id == id) {
        Some(app) => say_update(app, &app.version, true),
        None => println!("{}", trf("{app} is up to date", &[("app", &id)])),
    }
    only_the_plan("edel app update");
    Ok(())
}

/// One app's line of an update, in its plan or once it is done.
fn say_update(app: &App, version: &str, plan: bool) {
    let words = [("name", app.name.as_str()), ("version", version)];
    let line = match (plan, version.is_empty()) {
        (true, true) => trf("updates {name}", &words),
        (true, false) => trf("updates {name} to {version}", &words),
        (false, true) => trf("updated {name}", &words),
        (false, false) => trf("updated {name} to {version}", &words),
    };
    println!("{line}");
}

/// The installed apps that stay, as they are held, and those of `updates`
/// that go to a new version, each with it.
fn split<'a>(
    updates: &[App],
    installed: &'a [App],
    held: &BTreeSet<String>,
) -> (Vec<&'a App>, Vec<(&'a App, String)>) {
    let (stay, free): (Vec<&App>, Vec<&App>) = installed.iter().partition(|a| held.contains(&a.id));
    let go = free
        .into_iter()
        .filter_map(|app| {
            let update = updates.iter().find(|u| u.id == app.id)?;
            Some((app, update.version.clone()))
        })
        .collect();
    (stay, go)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listing as Flatpak prints it, two remotes and a line that is none.
    const LISTING: &str = "org.gnome.Calculator\tCalculator\t51.1\tflathub,edel\tDo sums\n\
        org.kde.kalk\tCalculator\t26.12.0\tflathub\tCalculate\n\
        org.mozilla.firefox\tFirefox\t162.0\tflathub\tBrowse\n\
        dev.qwery.AddWater\tAdd Water\t1.3\tflathub\tKeep Firefox in fashion\n\
        org.edel.TestA\t\t\tedel\t\n\
        No matches found\n";

    #[test]
    fn a_listing_reads_with_our_source_first_and_each_app_once() {
        let apps = read(LISTING);
        assert_eq!(apps.len(), 5);
        assert_eq!(apps[0].remotes, ["edel", "flathub"]);
        assert_eq!(from(&apps[0]), "Edel OS");
        assert_eq!(from(&apps[1]), "Flathub");
        // An app with no page in the catalogue is called by its id.
        assert_eq!(apps[4].name, "org.edel.TestA");
        // One app of two remotes on two lines, as remote-ls gives it.
        let twice = read("a.b.C\tSee\t1\tflathub\t\na.b.C\tSee\t2\tedel\t\n");
        assert_eq!(twice.len(), 1);
        assert_eq!(twice[0].remotes, ["edel", "flathub"]);
        // The default apps' remote is Flathub under a name of its own.
        assert_eq!(source(APPS_REMOTE), "flathub");
    }

    #[test]
    fn titles_are_in_the_languages_the_command_runs_in() {
        assert_eq!(named_languages("pt_BR.UTF-8"), ["pt-BR", "pt"]);
        assert_eq!(named_languages("de_AT:de:fr"), ["de-AT", "de", "fr"]);
        assert!(named_languages("").is_empty());
    }

    #[test]
    fn a_name_is_an_exact_id_then_an_exact_title_and_never_a_near_one() {
        let apps = read(LISTING);
        let one = |typed: &str| match pick(typed, &apps) {
            Picked::One(app) => app.id.clone(),
            other => panic!("{typed}: {other:?}"),
        };
        assert_eq!(one("org.kde.kalk"), "org.kde.kalk");
        assert_eq!(one("firefox"), "org.mozilla.firefox");
        assert_eq!(one("add water"), "dev.qwery.AddWater");
        match pick("Calculator", &apps) {
            Picked::Several(two) => assert_eq!(two.len(), 2),
            other => panic!("{other:?}"),
        }
        for near in ["fire", "firefoxes", "water", "org.mozilla", ""] {
            assert_eq!(pick(near, &apps), Picked::None, "{near}");
        }
    }

    #[test]
    fn two_that_fit_change_nothing_and_name_the_ids() {
        // cargo's tests have no terminal on both ends, as a script has none.
        if io::stdin().is_terminal() && io::stdout().is_terminal() {
            return;
        }
        let err = choose("calculator", &read(LISTING), || anyhow::anyhow!("none")).unwrap_err();
        assert_eq!(
            err.to_string(),
            "more than one app is called calculator, so nothing was changed; name one by its id: org.gnome.Calculator, org.kde.kalk"
        );
        assert_eq!(edel::exit::code_of(&err), edel::exit::FAILED);
    }

    #[test]
    fn a_tool_named_exactly_comes_before_apps_and_others_after_them() {
        let app = |id: &str, name: &str| App {
            id: id.into(),
            name: name.into(),
            ..App::default()
        };
        let apps = vec![app("org.a.Vim", "Vim Plus")];
        let tools = vec![app("tool:vim", "vim")];
        let named = with_tools(apps.clone(), tools.clone(), "VIM");
        assert_eq!(named[0].id, "tool:vim");
        let mentioned = with_tools(apps, tools, "editor");
        assert_eq!(mentioned[0].id, "org.a.Vim");
        assert_eq!(mentioned[1].id, "tool:vim");
        assert!(!is_tool(&mentioned[0]) && is_tool(&mentioned[1]));
    }

    #[test]
    fn an_administrator_changes_the_list_and_anyone_else_their_own_apps() {
        let admins = ["ali".to_string(), "bo".to_string()];
        assert_eq!(way("ali", &admins), Way::Listed(admins.to_vec()));
        assert_eq!(way("cy", &admins), Way::Own);
        assert_eq!(way("ali", &[]), Way::Own);
    }

    #[test]
    fn an_app_an_add_on_brings_is_known_by_the_add_on() {
        let listed = machine::ListedApps {
            of_addons: [("ai-agents".to_string(), vec!["a.b.C".to_string()])].into(),
            ..Default::default()
        };
        assert_eq!(brought_by("a.b.C", &listed), Some("ai-agents"));
        assert_eq!(brought_by("a.b.D", &listed), None);
    }

    #[test]
    fn a_held_app_stays_and_the_others_with_an_update_go() {
        let apps = read(LISTING);
        let updates = read(
            "org.mozilla.firefox\tFirefox\t163.0\tflathub\t\norg.kde.kalk\tCalculator\t27\tflathub\t\n",
        );
        let held = ["org.kde.kalk".to_string()].into();
        let (stay, go) = split(&updates, &apps, &held);
        assert_eq!(stay.len(), 1);
        assert_eq!(stay[0].id, "org.kde.kalk");
        assert_eq!(go.len(), 1);
        assert_eq!(
            (go[0].0.id.as_str(), go[0].1.as_str()),
            ("org.mozilla.firefox", "163.0")
        );
    }

    #[test]
    fn a_plan_says_what_becomes_of_the_data() {
        assert_eq!(
            data_line(true, "~/x", true),
            "its data in ~/x goes too, for good"
        );
        assert_eq!(
            data_line(false, "~/x", false),
            "its data stays in ~/x; --data takes it too"
        );
    }
}

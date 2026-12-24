//! Terminal tools (roadmap M8.108, part A): an Alpine package that brings a
//! command, installed into one person's own folder with no root. Its
//! commands are links to `places::TOOL_RUNNER`, which lays the tool's `usr`
//! over the system's `/usr` for that program alone, so a tool runs on its
//! own libraries and a base update or rollback never breaks it. Nothing of
//! the system changes: no service, no settings, no root.
//!
//! The tree is `places::TOOLS_IN_HOME`: `usr/bin`, `usr/sbin`, `usr/lib`,
//! `etc/apk` and apk's cache are folders, `bin`, `sbin` and `lib` link into
//! `usr`, and apk keeps its database under `lib/apk`. What can be had is the
//! list `places::TOOLS_LIST`, which the image build writes. `app_command`
//! decides which name means a tool; this file does the tool's own work.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, BufReader, IsTerminal, Read};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread;

use anyhow::{Context, Result, bail};

use edel::exit::Coded;
use edel::i18n::{tr, trf};
use edel::places;

use crate::app_command::{App, offline};
use crate::app_lists;
use crate::app_progress;
use crate::bom;
use crate::machine::{self, Account};
use crate::update::{Lock, run};

/// The remote a tool comes from, as the app list names it.
pub(crate) const REMOTE: &str = "alpine";
/// What starts the id of a tool, `tool:PACKAGE`, which tells it from an app.
pub(crate) const PREFIX: &str = "tool:";
/// apk, the image's own, run as the person who owns the tree.
const APK: &str = "/sbin/apk";
const KEYS: &str = "/etc/apk/keys";
const REPOSITORIES: &str = "/etc/apk/repositories";
/// The image's Alpine release, whose branch the tree is made from.
const RELEASE: &str = "/etc/alpine-release";
/// The folders a tree has, and its links into `usr`.
const FOLDERS: &[&str] = &["usr/bin", "usr/sbin", "usr/lib", "etc/apk", "var/cache/apk"];
const LINKS: &[(&str, &str)] = &[("bin", "usr/bin"), ("sbin", "usr/sbin"), ("lib", "usr/lib")];
/// How long apk waits for another apk to let go of the tree's database.
const WAIT: &str = "60";
/// A day in minutes: apk uses its index this long before it fetches again.
const FRESH: &str = "1440";
/// The folder of a person's links to each tool's commands, in their home.
const BIN_IN_HOME: &str = ".local/bin";
/// Where the tree keeps its lock, beside its database.
const LOCK: &str = "lock";

/// One terminal tool, as the list gives it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tool {
    pub(crate) package: String,
    pub(crate) version: String,
    /// The bytes it downloads and takes on the disk, as the list has them.
    pub(crate) download: u64,
    pub(crate) on_disk: u64,
    pub(crate) commands: Vec<String>,
    pub(crate) summary: String,
}

/// The tools of a list text, one per line of six tab-separated fields
/// (`package`, `version`, `download`, `on disk`, the commands separated by
/// spaces, `summary`). A line that does not read is skipped.
pub(crate) fn read(text: &str) -> Vec<Tool> {
    text.lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let &[package, version, download, on_disk, commands, summary] = fields.as_slice()
            else {
                return None;
            };
            if package.is_empty() {
                return None;
            }
            Some(Tool {
                package: package.into(),
                version: version.into(),
                download: download.parse().ok()?,
                on_disk: on_disk.parse().ok()?,
                commands: commands.split_whitespace().map(String::from).collect(),
                summary: summary.into(),
            })
        })
        .collect()
}

/// Every tool the list has; none when the list is not on this system.
pub(crate) fn all() -> Vec<Tool> {
    read(&app_lists::tools_text())
}

/// One app of the catalogue's shape for a tool.
fn app(package: &str, name: &str, version: &str, summary: &str) -> App {
    App {
        id: format!("{PREFIX}{package}"),
        name: name.into(),
        version: upstream(version),
        remotes: vec![REMOTE.into()],
        summary: summary.into(),
        ..App::default()
    }
}

/// Every tool of the list in the catalogue's shape.
pub(crate) fn apps() -> Vec<App> {
    let shape = |t: Tool| app(&t.package, &t.package, &t.version, &t.summary);
    all().into_iter().map(shape).collect()
}

/// What `words` finds among `tools`, the best first: a package with exactly
/// that name; a command with exactly that name, but only when no package has
/// the name; names that begin so; then tools where every word is found in the
/// name, a command, or the start of a word of the summary. `tool:NAME` finds
/// exactly that package.
pub(crate) fn search(tools: &[Tool], words: &str) -> Vec<App> {
    let typed = words.trim().to_lowercase();
    if let Some(package) = typed.strip_prefix(PREFIX) {
        return tools
            .iter()
            .filter(|t| t.package.to_lowercase() == package)
            .map(|t| app(&t.package, &t.package, &t.version, &t.summary))
            .collect();
    }
    let parts: Vec<&str> = typed.split_whitespace().collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let named = tools.iter().any(|t| t.package.to_lowercase() == typed);
    let mut found: Vec<(u8, App)> = Vec::new();
    for tool in tools {
        let package = tool.package.to_lowercase();
        let commands: Vec<String> = tool.commands.iter().map(|c| c.to_lowercase()).collect();
        let rank = if package == typed {
            0
        } else if !named && commands.contains(&typed) {
            1
        } else if package.starts_with(&typed) {
            2
        } else if parts.iter().all(|w| holds(tool, &package, &commands, w)) {
            3
        } else {
            continue;
        };
        // Found by its command alone, the tool is named as the command typed.
        let name = match rank {
            1 => words.trim(),
            _ => tool.package.as_str(),
        };
        found.push((rank, app(&tool.package, name, &tool.version, &tool.summary)));
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, app)| app).collect()
}

/// Whether one word of a search is found in a tool: in its name, in a
/// command, or where a word of its summary begins.
fn holds(tool: &Tool, package: &str, commands: &[String], word: &str) -> bool {
    package.contains(word)
        || commands.iter().any(|c| c.contains(word))
        || tool
            .summary
            .split_whitespace()
            .any(|s| s.to_lowercase().starts_with(word))
}

/// The packages a tree's world file asks for, each without its version
/// constraint (`name>=1.2` is `name`); a conflict (`!name`) is no package.
pub(crate) fn world_names(world: &str) -> Vec<String> {
    world
        .split_whitespace()
        .filter(|w| !w.starts_with('!'))
        .filter_map(|w| w.split(['<', '>', '=', '~', '@']).next())
        .filter(|name| !name.is_empty())
        .map(String::from)
        .collect()
}

/// The tools installed in a tree, from its world file, each with its version
/// from the database and its summary from the list.
pub(crate) fn installed_in(world: &str, db: &str, tools: &[Tool]) -> Vec<App> {
    let versions: BTreeMap<String, String> = bom::parse_installed(db)
        .into_iter()
        .map(|p| (p.name, p.version))
        .collect();
    world_names(world)
        .into_iter()
        .map(|package| {
            let listed = tools.iter().find(|t| t.package == package);
            let version = versions.get(&package).map_or("", String::as_str);
            let summary = listed.map_or("", |t| t.summary.as_str());
            app(&package, &package, version, summary)
        })
        .collect()
}

/// The commands each package of a database brings: its files in the
/// `bin` and `sbin` folders, as `(package, command)`. A database line `F:`
/// names a folder and `R:` a file of it; `bin` is `usr/bin` and `sbin` is
/// `usr/sbin`, as the system's links are.
pub(crate) fn commands_in(db: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for record in db.split("\n\n") {
        let mut package = String::new();
        let mut folder = "";
        let mut commands = Vec::new();
        for line in record.lines() {
            match line.split_once(':') {
                Some(("P", name)) => package = name.into(),
                Some(("F", dir)) => folder = dir,
                Some(("R", file))
                    if matches!(folder, "bin" | "usr/bin" | "sbin" | "usr/sbin")
                        && !file.contains('/') =>
                {
                    commands.push(file.to_string())
                }
                _ => {}
            }
        }
        out.extend(commands.into_iter().map(|c| (package.clone(), c)));
    }
    out
}

/// The commands that get a link: all of them but those the system has as a
/// program of its own, which is not busybox's link. Sorted, each once.
pub(crate) fn link_names(commands: &[String], taken: &BTreeSet<String>) -> Vec<String> {
    commands
        .iter()
        .filter(|c| !taken.contains(c.as_str()))
        .cloned()
        .collect::<BTreeSet<String>>()
        .into_iter()
        .collect()
}

/// Whether every command of a tool is a program of its own in the system
/// already (busybox's small versions are not), so the tool adds nothing.
pub(crate) fn in_system(tool: &Tool, system: &BTreeSet<String>) -> bool {
    !tool.commands.is_empty() && tool.commands.iter().all(|c| system.contains(c.as_str()))
}

/// The programs of the system's `/usr/bin` and `/usr/sbin` that are not a
/// link to busybox: the names no tool's link may take.
pub(crate) fn system_programs() -> BTreeSet<String> {
    ["/usr/bin", "/usr/sbin"]
        .iter()
        .flat_map(|dir| fs::read_dir(dir).into_iter().flatten().flatten())
        .filter(|entry| !busybox_link(&entry.path()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Whether a path is a link to busybox, which is how Alpine makes most of
/// the system's commands.
fn busybox_link(path: &Path) -> bool {
    fs::read_link(path).is_ok_and(|t| t.file_name().is_some_and(|n| n == "busybox"))
}

/// The share of apk's `--progress-fd` line that is done, from 0 to 1: the
/// `DONE/TOTAL` word of `35469/16437111 install`. None for any other line.
pub(crate) fn progress(line: &str) -> Option<f64> {
    let first = line.split_whitespace().next()?;
    let (done, total) = first.split_once('/')?;
    let (done, total): (u64, u64) = (done.parse().ok()?, total.parse().ok()?);
    (total > 0).then(|| (done as f64 / total as f64).min(1.0))
}

/// The Alpine branch of a release: `3.25` for `3.25.0`.
pub(crate) fn branch(release: &str) -> String {
    release
        .trim()
        .split('.')
        .take(2)
        .collect::<Vec<&str>>()
        .join(".")
}

/// A version as people say it: apk's `2.72.0-r0` is `2.72.0`.
pub(crate) fn upstream(version: &str) -> String {
    match version.rsplit_once("-r") {
        Some((head, rev)) if !rev.is_empty() && rev.bytes().all(|b| b.is_ascii_digit()) => {
            head.into()
        }
        _ => version.into(),
    }
}

/// The command a person types for a tool: the one named as the package, else
/// its first.
pub(crate) fn main_command(tool: &Tool) -> String {
    if tool.commands.contains(&tool.package) {
        tool.package.clone()
    } else {
        tool.commands
            .first()
            .cloned()
            .unwrap_or_else(|| tool.package.clone())
    }
}

/// Whether apk may be given `package`: only a name of the list or of the
/// tree's installed set, never what was typed.
pub(crate) fn passable(package: &str, tools: &[Tool], installed: &[String]) -> bool {
    tools.iter().any(|t| t.package == package) || installed.iter().any(|i| i == package)
}

/// apk's words: the options that keep to the tree, then `command`, then the
/// packages. `--initdb` only the first time, and `--usermode` only on `add`,
/// as apk refuses it for the others.
fn apk_words(root: &str, initdb: bool, command: &[&str], packages: &[String]) -> Vec<String> {
    let mut words: Vec<String> = [
        "--root",
        root,
        "--keys-dir",
        KEYS,
        "--repositories-file",
        REPOSITORIES,
        "--wait",
        WAIT,
        "--no-scripts",
    ]
    .map(String::from)
    .into();
    if initdb {
        words.push("--initdb".into());
    }
    words.extend(command.iter().map(|w| w.to_string()));
    words.extend(packages.iter().cloned());
    words
}

/// The tree of `person`'s terminal tools.
pub(crate) fn tree(person: &Account) -> PathBuf {
    Path::new(&person.home).join(places::TOOLS_IN_HOME)
}

/// A file of the tree, read as text; empty when it is not there.
fn read_tree(root: &Path, relative: &str) -> String {
    fs::read_to_string(root.join(relative)).unwrap_or_default()
}

/// The tools `person` has, from the tree's world file.
pub(crate) fn installed(person: &Account) -> Vec<App> {
    let root = tree(person);
    let world = read_tree(&root, "etc/apk/world");
    if world.trim().is_empty() {
        return Vec::new();
    }
    installed_in(&world, &read_tree(&root, bom::INSTALLED_DB), &all())
}

/// Runs `edel app VERB IDS` as `person` when root was asked (`doas app
/// install`), and says whether it did. Root never writes in a person's
/// home itself: a link put there could lead it to a file of the system.
pub(crate) fn as_the_person(person: &Account, verb: &str, ids: &[&str]) -> Result<bool> {
    if edel::users::current() != Some(0) {
        return Ok(false);
    }
    let words: Vec<&str> = ["app", verb].iter().chain(ids).copied().collect();
    run(&mut machine::as_user(person, places::EDEL_BIN, &words))?;
    Ok(true)
}

/// Makes the tree's folders and links when they are missing.
fn make_tree(root: &Path) -> Result<()> {
    for folder in FOLDERS {
        let path = root.join(folder);
        fs::create_dir_all(&path).with_context(|| {
            trf(
                "could not make {path}",
                &[("path", &path.display().to_string())],
            )
        })?;
    }
    for (link, target) in LINKS {
        let path = root.join(link);
        if fs::symlink_metadata(&path).is_err() {
            symlink(target, &path)?;
        }
    }
    Ok(())
}

/// Runs apk as `person` with `words`. Its progress is drawn on a terminal,
/// from the lines that begin `DONE/TOTAL`; its own words, on stderr, are the
/// error when it fails.
fn run_apk(person: &Account, words: &[String], label: &str) -> Result<()> {
    let mut child = machine::as_user(person, APK, words)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start apk")?;
    let stderr = child.stderr.take();
    // What apk says on failure waits, so that it does not land in the line.
    let said = thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_string(&mut text);
        }
        text
    });
    let shown = io::stdout().is_terminal();
    if let Some(stdout) = child.stdout.take() {
        let mut stdout = BufReader::new(stdout);
        let mut line = String::new();
        while stdout.read_line(&mut line).is_ok_and(|n| n > 0) {
            if let (true, Some(share)) = (shown, progress(&line)) {
                app_progress::draw(&app_progress::line(label, share, "", None));
            }
            line.clear();
        }
    }
    let status = child.wait().context("could not wait for apk")?;
    if shown {
        app_progress::draw("");
    }
    let said = said.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    let said = said.trim();
    if said.is_empty() {
        bail!("{}", tr("apk stopped without saying why"));
    }
    if unreachable(said) {
        return Err(offline(
            tr("could not reach Alpine Linux, where terminal tools come from; connect to the network and try again").to_string(),
        ));
    }
    bail!("{}", said)
}

/// Whether what apk said means that it reached no package index or no
/// server, not that a package is missing or an old version is gone.
fn unreachable(said: &str) -> bool {
    said.contains("updating and opening ") || said.contains(": DNS: ")
}

/// The Alpine branch the running system is made from.
fn system_branch() -> Result<String> {
    let release = fs::read_to_string(RELEASE).context("could not read /etc/alpine-release")?;
    Ok(branch(&release))
}

/// Notes in the tree the branch its tools are from; the note is also what
/// tells a program that it runs inside a tool.
fn mark(root: &Path, branch: &str) -> Result<()> {
    let marker = root.join(places::IN_A_TOOL.trim_start_matches('/'));
    fs::write(&marker, branch).with_context(|| {
        trf(
            "could not write {path}",
            &[("path", &marker.display().to_string())],
        )
    })
}

/// The tree's lock, so two commands never change it at once.
fn lock(root: &Path) -> Result<Lock> {
    Lock::take_at(&root.join(LOCK), "edel app")
}

/// Installs `packages` from the list into `person`'s tree, then links their
/// commands. A tree of another Alpine branch is upgraded first, so its
/// libraries match the new branch's.
pub(crate) fn install(person: &Account, packages: &[String]) -> Result<()> {
    let root = tree(person);
    let world = read_tree(&root, "etc/apk/world");
    let tools = all();
    if let Some(package) = packages
        .iter()
        .find(|p| !passable(p, &tools, &world_names(&world)))
    {
        bail!(
            "{}",
            trf(
                "{package} is not one of the terminal tools",
                &[("package", package)]
            )
        );
    }
    make_tree(&root)?;
    let _lock = lock(&root)?;
    let first = !root.join(bom::INSTALLED_DB).exists();
    let branch = system_branch()?;
    let root_text = root.to_string_lossy().into_owned();
    if !first && read_tree(&root, places::IN_A_TOOL.trim_start_matches('/')) != branch {
        run_apk(
            person,
            &apk_words(
                &root_text,
                false,
                &["upgrade", "--available", "--cache-max-age", "0", "--quiet"],
                &[],
            ),
            tr("updating"),
        )?;
    }
    mark(&root, &branch)?;
    let add = |initdb: bool, cache: &str| {
        apk_words(
            &root_text,
            initdb,
            &[
                "add",
                "--usermode",
                "--cache-max-age",
                cache,
                "--quiet",
                "--progress-fd",
                "1",
            ],
            packages,
        )
    };
    // Alpine takes old versions away, so once more with a fresh index.
    if let Err(err) = run_apk(person, &add(first, FRESH), tr("installing")) {
        if err.is::<Coded>() {
            return Err(err);
        }
        let first = !root.join(bom::INSTALLED_DB).exists();
        run_apk(person, &add(first, "0"), tr("installing"))?;
    }
    relink(person)
}

/// Removes `packages` from `person`'s tree, then unlinks their commands.
pub(crate) fn remove(person: &Account, packages: &[String]) -> Result<()> {
    let root = tree(person);
    let world = world_names(&read_tree(&root, "etc/apk/world"));
    if let Some(package) = packages.iter().find(|p| !world.contains(p)) {
        bail!(
            "{}",
            trf(
                "{package} is not one of the terminal tools installed",
                &[("package", package)]
            )
        );
    }
    let _lock = lock(&root)?;
    let words = apk_words(
        &root.to_string_lossy(),
        false,
        &["del", "--quiet", "--progress-fd", "1"],
        packages,
    );
    run_apk(person, &words, tr("removing"))?;
    relink(person)
}

/// What the tool of `id` downloads and takes on the disk, as people read it;
/// none for an id that is no tool's.
pub(crate) fn sizes(id: &str) -> Option<(String, String)> {
    let package = id.strip_prefix(PREFIX)?;
    let tool = all().into_iter().find(|t| t.package == package)?;
    // Many tools are smaller than a megabyte, where a disk's words begin.
    let words = |bytes: u64| match bytes {
        0..1_000_000 => format!("{} kB", bytes.div_ceil(1000)),
        _ => edel::install::size(bytes),
    };
    Some((words(tool.download), words(tool.on_disk)))
}

/// Upgrades every tool `person` has to the newest there is, and gives the
/// ones that changed, each with its new version. None when they have none.
pub(crate) fn update(person: &Account) -> Result<Vec<App>> {
    let root = tree(person);
    if !root.join(bom::INSTALLED_DB).exists() {
        return Ok(Vec::new());
    }
    let _lock = lock(&root)?;
    let words = apk_words(
        &root.to_string_lossy(),
        false,
        &[
            "upgrade",
            "--available",
            "--cache-max-age",
            "0",
            "--quiet",
            "--progress-fd",
            "1",
        ],
        &[],
    );
    let before = installed(person);
    run_apk(person, &words, tr("updating"))?;
    mark(&root, &system_branch()?)?;
    relink(person)?;
    let changed = |tool: &App| {
        before
            .iter()
            .any(|b| b.id == tool.id && b.version != tool.version)
    };
    Ok(installed(person).into_iter().filter(changed).collect())
}

/// Whether `path` is a link to the tool runner.
fn points_to_runner(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
        && fs::read_link(path).is_ok_and(|t| t == Path::new(places::TOOL_RUNNER))
}

/// Links each command of `person`'s tools in `~/.local/bin` to the tool
/// runner, made beside its name and renamed over. A command the system has as
/// a program of its own gets no link; a link of ours that stands for nothing
/// any more goes; anything else there is left alone with a warning. The home's
/// folder is never followed when it is a link.
pub(crate) fn relink(person: &Account) -> Result<()> {
    let root = tree(person);
    let world = world_names(&read_tree(&root, "etc/apk/world"));
    let commands: Vec<String> = commands_in(&read_tree(&root, bom::INSTALLED_DB))
        .into_iter()
        .filter(|(package, _)| world.contains(package))
        .map(|(_, command)| command)
        .collect();
    let taken = system_programs();
    let wanted = link_names(&commands, &taken);
    let bin = Path::new(&person.home).join(BIN_IN_HOME);
    if fs::symlink_metadata(&bin).is_ok_and(|m| !m.is_dir()) {
        eprintln!(
            "warning: {}",
            trf(
                "{path} is not a folder, so no terminal tool is linked there",
                &[("path", &bin.display().to_string())]
            )
        );
        return Ok(());
    }
    fs::create_dir_all(&bin)?;
    for entry in fs::read_dir(&bin)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !wanted.contains(&name) && points_to_runner(&entry.path()) {
            fs::remove_file(entry.path())?;
        }
    }
    for name in &wanted {
        let path = bin.join(name);
        if fs::symlink_metadata(&path).is_ok() && !points_to_runner(&path) {
            eprintln!(
                "warning: {}",
                trf(
                    "{path} is not a link of a terminal tool, so {name} is not linked there",
                    &[("path", &path.display().to_string()), ("name", name)]
                )
            );
            continue;
        }
        let temp = bin.join(format!(".edel-tool-{name}"));
        let _ = fs::remove_file(&temp);
        symlink(places::TOOL_RUNNER, &temp)?;
        fs::rename(&temp, &path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two tools as the list has them, tab-separated, and a line that is none.
    const LIST: &str = "ripgrep\t14.1.0-r0\t1000\t4000\trg\tfast regex search of files\n\
        fastfetch\t2.72.0-r0\t500\t2000\tfastfetch\tshow the system at a glance\n\
        vim\t9.1-r0\t3000\t9000\tvim vi view\tthe text editor\n\
        broken line\n";

    fn tools() -> Vec<Tool> {
        read(LIST)
    }

    fn names(apps: &[App]) -> Vec<&str> {
        apps.iter().map(|a| a.id.as_str()).collect()
    }

    #[test]
    fn a_list_line_reads_into_a_tool_and_a_bad_line_is_skipped() {
        let tools = tools();
        assert_eq!(tools.len(), 3);
        assert_eq!(tools[0].package, "ripgrep");
        assert_eq!(tools[0].commands, ["rg"]);
        assert_eq!((tools[0].download, tools[0].on_disk), (1000, 4000));
        assert_eq!(tools[2].commands, ["vim", "vi", "view"]);
        assert!(read("a\tb\tx\t1\tc\td\n").is_empty());
    }

    #[test]
    fn a_package_with_the_name_is_found_before_a_command_of_another() {
        let mut list = tools();
        list.push(Tool {
            package: "rg".into(),
            version: "1.0-r0".into(),
            download: 1,
            on_disk: 1,
            commands: vec!["rgtool".into()],
            summary: "a package of its own".into(),
        });
        let found = search(&list, "rg");
        assert_eq!(found[0].id, "tool:rg");
        assert_eq!(found[1].id, "tool:ripgrep");
    }

    #[test]
    fn a_command_finds_its_package_when_no_package_has_its_name() {
        let found = search(&tools(), "rg");
        assert_eq!(names(&found), ["tool:ripgrep"]);
        assert_eq!(found[0].name, "rg");
        assert_eq!(found[0].remotes, [REMOTE]);
        assert_eq!(found[0].version, "14.1.0");
    }

    #[test]
    fn the_tool_prefix_finds_exactly_that_package() {
        assert_eq!(names(&search(&tools(), "tool:vim")), ["tool:vim"]);
        assert!(search(&tools(), "tool:vi").is_empty());
    }

    #[test]
    fn names_that_begin_so_come_before_words_of_a_summary() {
        let found = search(&tools(), "fast");
        assert_eq!(names(&found), ["tool:fastfetch", "tool:ripgrep"]);
    }

    #[test]
    fn every_word_must_be_found_in_a_name_a_command_or_a_summary_word() {
        assert_eq!(names(&search(&tools(), "text editor")), ["tool:vim"]);
        assert!(search(&tools(), "text pictures").is_empty());
        assert!(search(&tools(), "   ").is_empty());
    }

    #[test]
    fn the_world_file_names_each_package_without_its_version() {
        let world = "ripgrep\nfastfetch>=2.7 vim~9.1\n!conflict\n\n";
        assert_eq!(world_names(world), ["ripgrep", "fastfetch", "vim"]);
    }

    #[test]
    fn the_database_lists_the_commands_of_bin_and_sbin_folders() {
        let db = "P:ripgrep\nV:14.1.0-r0\nF:usr/bin\nR:rg\n\n\
            P:fastfetch\nV:2.72.0-r0\nF:bin\nR:fastfetch\nF:usr/share\nR:readme\n\n\
            P:lib\nV:1-r0\nF:usr/lib\nR:libx.so\nF:sbin\nR:tool\nR:sub/no\n";
        assert_eq!(
            commands_in(db),
            [
                ("ripgrep".to_string(), "rg".to_string()),
                ("fastfetch".to_string(), "fastfetch".to_string()),
                ("lib".to_string(), "tool".to_string()),
            ]
        );
    }

    #[test]
    fn installed_reads_versions_from_the_database_and_summaries_from_the_list() {
        let db = "P:fastfetch\nV:2.72.0-r0\nA:x86_64\n\nP:other\nV:1-r0\n";
        let found = installed_in("fastfetch\n", db, &tools());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "tool:fastfetch");
        assert_eq!(found[0].version, "2.72.0");
        assert_eq!(found[0].summary, "show the system at a glance");
    }

    #[test]
    fn a_command_the_system_has_gets_no_link() {
        let taken: BTreeSet<String> = ["vim".to_string()].into();
        let commands = ["rg".to_string(), "vim".to_string(), "rg".to_string()];
        assert_eq!(link_names(&commands, &taken), ["rg"]);
    }

    #[test]
    fn a_tool_whose_every_command_is_a_system_program_is_part_of_it() {
        let system: BTreeSet<String> = ["vim", "vi", "view", "ls"].map(String::from).into();
        let tools = tools();
        assert!(in_system(&tools[2], &system));
        assert!(!in_system(&tools[0], &system));
    }

    #[test]
    fn progress_reads_done_of_total_and_no_other_line() {
        assert_eq!(
            progress("35469/16437111 install\n"),
            Some(35469.0 / 16437111.0)
        );
        assert_eq!(progress("4/4 install"), Some(1.0));
        assert_eq!(progress("OK: 5 MiB in 12 packages"), None);
        assert_eq!(progress("https://dl.example/x"), None);
        assert_eq!(progress("3/0 nothing"), None);
    }

    #[test]
    fn no_network_is_told_from_a_version_that_is_gone() {
        assert!(unreachable(
            "WARNING: updating and opening https://dl-cdn.alpinelinux.org/alpine/v3.25/main/x86_64/APKINDEX.tar.gz: DNS: transient error (try again later)\nERROR: unable to select packages:\n  jq (no such package):"
        ));
        assert!(unreachable(
            "ERROR: jq-1.8.1-r0: DNS: transient error (try again later)"
        ));
        assert!(!unreachable(
            "ERROR: jq-1.8.1-r0: package mentioned in index not found (try 'apk update')"
        ));
    }

    #[test]
    fn the_branch_is_the_first_two_parts_of_the_release() {
        assert_eq!(branch("3.25.0\n"), "3.25");
        assert_eq!(branch("3.25"), "3.25");
    }

    #[test]
    fn a_version_drops_its_apk_revision() {
        assert_eq!(upstream("2.72.0-r0"), "2.72.0");
        assert_eq!(upstream("1.2-rc1"), "1.2-rc1");
        assert_eq!(upstream("9.1"), "9.1");
    }

    #[test]
    fn the_command_a_person_types_is_the_package_named_or_the_first() {
        let tools = tools();
        assert_eq!(main_command(&tools[1]), "fastfetch");
        assert_eq!(main_command(&tools[0]), "rg");
    }

    #[test]
    fn only_listed_or_installed_packages_are_passed_to_apk() {
        let tools = tools();
        let installed = ["fastfetch".to_string()];
        assert!(passable("ripgrep", &tools, &[]));
        assert!(passable("fastfetch", &[], &installed));
        assert!(!passable("rg", &tools, &installed));
        assert!(!passable("--allow-untrusted", &tools, &installed));
    }

    #[test]
    fn apk_words_keep_to_the_tree_and_initdb_is_only_asked_once() {
        let words = apk_words("/h/tools", true, &["del"], &["vim".to_string()]);
        assert_eq!(&words[..2], ["--root", "/h/tools"]);
        assert!(words.contains(&"--initdb".to_string()));
        assert_eq!(words.last().map(String::as_str), Some("vim"));
        let again = apk_words("/h/tools", false, &["del"], &[]);
        assert!(!again.contains(&"--initdb".to_string()));
    }
}

//! Which app each process belongs to, so the Task Manager shows one row per
//! app with everything it runs, not one row per process. A process joins the
//! app of its own program, of its Flatpak sandbox, or of the process that
//! started it; what matches nothing is named after its program. The desktop
//! and the system's parts are groups of their own, other people's processes
//! share one group that is only ever shown, and a process whose parent is
//! missing or part of a cycle is treated as a top. The rules are tried in
//! order for each process, parents before children, and the first that fits
//! decides (`Ctx::resolve_one`). Plain data and plain functions, so the
//! grouping is tested without a machine or a display.

use std::collections::{HashMap, HashSet};

use edel::apps::{self, App};
use edel::i18n::{n_, tr};

use crate::model::{Group, Identity, Process, Section, Usage};

/// The apps people have, read when the window opens and again when a window
/// shows an app id that has none here.
pub struct Known {
    apps: Vec<App>,
}

impl Known {
    /// The apps in the directories people's desktop files are read from.
    pub fn read() -> Known {
        Known {
            apps: apps::read_all(&apps::dirs()),
        }
    }

    /// The apps given, for the tests.
    #[cfg(test)]
    pub fn from(apps: Vec<App>) -> Known {
        Known { apps }
    }

    /// Whether a window shows an app id that no app here has, so the apps
    /// are worth reading again. An empty id can never be found, so it does
    /// not count.
    pub fn lacks(&self, windows: &[String]) -> bool {
        windows
            .iter()
            .any(|w| !w.is_empty() && apps::of_window(&self.apps, w).is_none())
    }

    /// Whether a window with this app id belongs to the group `key`.
    pub fn shows(&self, window: &str, key: &str) -> bool {
        shows(window, key, &self.apps)
    }
}

/// One row of [`TABLE`]: the key, the name, what it is for (empty when the
/// name says it), the programs with exactly that name, and the programs
/// whose name starts with one of the prefixes.
type Part = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);

/// The system's parts. Their words are marked here, and `describe`
/// translates them when a group is made.
const TABLE: &[Part] = &[
    (
        "system:desktop",
        n_("Desktop"),
        n_("Windows, panel and menus"),
        &[
            "edel-compositor",
            "edel-shell-ui",
            "edel-session",
            "dbus-run-session",
            "Xwayland",
            "xwayland-satellite",
            "pw-dump",
            "pw-cli",
        ],
        &[],
    ),
    (
        "system:sound",
        n_("Sound"),
        "",
        &["pipewire", "pipewire-pulse", "wireplumber"],
        &[],
    ),
    (
        "system:typing",
        n_("Typing"),
        n_("Languages and input methods"),
        &["fcitx5"],
        &["fcitx5-"],
    ),
    (
        "system:services",
        n_("Desktop services"),
        n_("Portals, passwords and accessibility"),
        &[],
        &[
            "xdg-desktop-portal",
            "xdg-document-portal",
            "xdg-permission-store",
            "dbus-daemon",
            "dbus-launch",
            "dbus-broker",
            "at-spi",
            "gvfs",
            "oo7-",
            "gnome-keyring",
            "dconf-service",
            "flatpak-portal",
            "flatpak-session-helper",
            "geoclue",
        ],
    ),
];

/// Programs that only start others: a Flatpak app's sandbox is theirs, so
/// they take the app of the sandboxed process below them.
const WRAPPERS: &[&str] = &["bwrap", "xdg-dbus-proxy", "flatpak"];

/// Programs that run scripts: their script's name is the program's.
const INTERPRETERS: &[&str] = &[
    "sh", "bash", "ash", "busybox", "env", "gjs", "node", "perl", "ruby",
];

/// The user ids of other people's processes: from 1000 to 59999.
const PEOPLE: std::ops::Range<u32> = 1000..60000;

/// Apps made for web pages (M8.7), named `edel-web-` and each its own group.
const WEB_PREFIX: &str = "edel-web-";

/// The prefix of a group that is a program with no app.
const PROGRAM_PREFIX: &str = "program:";

/// The prefix of the groups of the system's parts.
const SYSTEM_PREFIX: &str = "system:";

/// The group a process belongs to and whether it was put there by its
/// Flatpak sandbox (rules 2, 3b and 5): a child with no sandbox of its own
/// is then in its parent's group, as the sandbox is.
#[derive(Clone)]
struct Resolved {
    key: String,
    sandbox: bool,
}

/// The shared facts of one round: the processes, their tree, the desktop's
/// own processes and the apps.
struct Ctx<'a> {
    processes: &'a [Process],
    parent: Vec<Option<usize>>,
    children: Vec<Vec<usize>>,
    programs: Vec<String>,
    desktop: HashSet<usize>,
    known: &'a Known,
    me: u32,
}

/// The apps' groups for one reading: every process in one group, the groups
/// sorted by section and then name. `windows` holds the app id of each
/// window, `me` the user id of the Task Manager's person.
pub fn group(processes: Vec<Process>, windows: &[String], known: &Known, me: u32) -> Vec<Group> {
    let keys = {
        let ctx = Ctx::new(&processes, known, me);
        ctx.keys()
    };
    let mut by_key: HashMap<String, Vec<Process>> = HashMap::new();
    for (process, key) in processes.into_iter().zip(keys) {
        by_key.entry(key).or_default().push(process);
    }
    let mut groups: Vec<Group> = by_key
        .into_iter()
        .map(|(key, members)| build(key, members, windows, known))
        .collect();
    groups.sort_by(|a, b| {
        a.section
            .cmp(&b.section)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.key.cmp(&b.key))
    });
    groups
}

impl<'a> Ctx<'a> {
    /// The tree and the desktop of one round.
    fn new(processes: &'a [Process], known: &'a Known, me: u32) -> Ctx<'a> {
        let index: HashMap<i32, usize> = processes
            .iter()
            .enumerate()
            .map(|(i, p)| (p.id.pid, i))
            .collect();
        let parent: Vec<Option<usize>> = processes
            .iter()
            .enumerate()
            .map(|(i, p)| index.get(&p.parent).copied().filter(|&j| j != i))
            .collect();
        let mut children = vec![Vec::new(); processes.len()];
        for (i, p) in parent.iter().enumerate() {
            if let Some(j) = p {
                children[*j].push(i);
            }
        }
        let programs: Vec<String> = processes.iter().map(|p| program(&p.identity)).collect();
        let mut ctx = Ctx {
            processes,
            parent,
            children,
            programs,
            desktop: HashSet::new(),
            known,
            me,
        };
        ctx.desktop = ctx.desktop_ancestors();
        ctx
    }

    /// The group key of each process, in the order given.
    fn keys(&self) -> Vec<String> {
        let mut done: Vec<Option<Resolved>> = vec![None; self.processes.len()];
        for i in order(&self.parent, &self.children) {
            let resolved = self.resolve_one(i, &done);
            done[i] = Some(resolved);
        }
        done.into_iter()
            .map(|r| r.map_or_else(String::new, |r| r.key))
            .collect()
    }

    /// The processes above the desktop's own: each one of ours that is an
    /// ancestor of the compositor (the session's script and its D-Bus). The
    /// walk stops at pid 1 and at another person's process.
    fn desktop_ancestors(&self) -> HashSet<usize> {
        let mut set = HashSet::new();
        for (c, process) in self.processes.iter().enumerate() {
            let compositor = process.identity.uid == self.me
                && !process.identity.kernel
                && self.programs[c] == "edel-compositor";
            if !compositor {
                continue;
            }
            let mut at = self.parent[c];
            while let Some(j) = at {
                let ancestor = &self.processes[j];
                if ancestor.id.pid <= 1 || ancestor.identity.uid != self.me || !set.insert(j) {
                    break;
                }
                at = self.parent[j];
            }
        }
        set
    }

    /// The first descendant of `i` that runs in a Flatpak sandbox, closest
    /// first.
    fn sandboxed_below(&self, i: usize) -> Option<usize> {
        let mut queue: Vec<usize> = self.children[i].clone();
        let mut seen = HashSet::new();
        let mut at = 0;
        while let Some(&c) = queue.get(at) {
            at += 1;
            if !seen.insert(c) {
                continue;
            }
            if self.processes[c].identity.flatpak.is_some() {
                return Some(c);
            }
            queue.extend_from_slice(&self.children[c]);
        }
        None
    }

    /// The group of process `i`, its parent already done when it can be.
    /// The rules, first that fits: 1 the kernel's and other people's, 2 a
    /// Flatpak sandbox, 3 the desktop and the system's parts, 3b a child of a
    /// sandbox, 4 the app of its program, 5 a wrapper's sandboxed child, 6
    /// its parent's group, 7 its program's name.
    fn resolve_one(&self, i: usize, done: &[Option<Resolved>]) -> Resolved {
        let process = &self.processes[i];
        let identity = &process.identity;
        let program = self.programs[i].as_str();
        let apps = &self.known.apps;
        let parent_index = self.parent[i];
        let parent = parent_index.and_then(|j| done[j].as_ref());
        let plain = |key: &str| Resolved {
            key: key.to_string(),
            sandbox: false,
        };

        if identity.kernel {
            return plain("system:system");
        }
        if identity.uid != self.me {
            let key = if PEOPLE.contains(&identity.uid) {
                "system:others"
            } else {
                "system:system"
            };
            return plain(key);
        }
        if let Some(id) = &identity.flatpak {
            let key = sandbox_key(&identity.argv, id, parent.map(|p| p.key.as_str()), apps);
            return Resolved { key, sandbox: true };
        }
        if self.desktop.contains(&i) {
            return plain("system:desktop");
        }
        let part = TABLE.iter().find(|row| {
            row.3.contains(&program) || row.4.iter().any(|prefix| program.starts_with(prefix))
        });
        if let Some(row) = part {
            return plain(row.0);
        }
        if let Some(p) = parent.filter(|p| p.sandbox) {
            return Resolved {
                key: p.key.clone(),
                sandbox: true,
            };
        }
        if let Some(app) = program_app(program, identity, apps) {
            return plain(&app.id);
        }
        if WRAPPERS.contains(&program)
            && let Some(d) = self.sandboxed_below(i)
            && let inner = &self.processes[d].identity
            && let Some(id) = &inner.flatpak
        {
            let key = sandbox_key(&inner.argv, id, None, apps);
            return Resolved { key, sandbox: true };
        }
        if let (Some(j), Some(p)) = (parent_index, parent) {
            let up = &self.processes[j];
            if up.id.pid > 1 && up.identity.uid == self.me && !p.key.starts_with(SYSTEM_PREFIX) {
                return plain(&p.key);
            }
        }
        plain(&program_key(program, apps))
    }
}

/// An order in which every process comes after its parent where the tree
/// allows it: the tops first, then every process not yet reached, in turn,
/// which is how a cycle gets its top.
fn order(parent: &[Option<usize>], children: &[Vec<usize>]) -> Vec<usize> {
    let n = parent.len();
    let mut seen = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let roots = (0..n).filter(|&i| parent[i].is_none()).chain(0..n);
    for root in roots {
        if seen[root] {
            continue;
        }
        seen[root] = true;
        let mut at = order.len();
        order.push(root);
        while at < order.len() {
            let i = order[at];
            at += 1;
            for &c in &children[i] {
                if !seen[c] {
                    seen[c] = true;
                    order.push(c);
                }
            }
        }
    }
    order
}

/// The key of a process in a Flatpak sandbox (rule 2): its parent's group
/// when that is a web app's, else the web app named after `--name` in its
/// command line, else the sandbox's app id.
fn sandbox_key(argv: &[String], id: &str, parent: Option<&str>, apps: &[App]) -> String {
    let web = |key: &str| {
        apps.iter()
            .any(|a| a.id == key && a.id.starts_with(WEB_PREFIX))
    };
    if let Some(p) = parent.filter(|p| web(p)) {
        return p.to_string();
    }
    let named = argv
        .iter()
        .position(|w| w == "--name")
        .and_then(|at| argv.get(at + 1));
    match named {
        Some(n) if web(n) => n.clone(),
        _ => id.to_string(),
    }
}

/// The app whose program is this process's (rule 4). Where several apps
/// share the program (Settings and Install Edel OS both run `edel-settings`),
/// the one whose further words all stand in the process's command line with
/// the most of them wins, then the one with no further words, then the first.
/// Sandboxed apps, wrappers and interpreters never match by their program.
fn program_app<'a>(program: &str, identity: &Identity, apps: &'a [App]) -> Option<&'a App> {
    let matching: Vec<&App> = apps
        .iter()
        .filter(|a| {
            let own = app_program(a);
            !own.is_empty()
                && own == program
                && !a.sandboxed()
                && own != "flatpak"
                && !is_interpreter(own)
        })
        .collect();
    let mut best: Option<(&App, usize)> = None;
    for &app in &matching {
        let further = app.argv.get(1..).unwrap_or_default();
        if further.is_empty() || !further.iter().all(|w| identity.argv.contains(w)) {
            continue;
        }
        if best.is_none_or(|(_, most)| further.len() > most) {
            best = Some((app, further.len()));
        }
    }
    best.map(|(app, _)| app)
        .or_else(|| matching.iter().copied().find(|a| a.argv.len() <= 1))
        .or_else(|| matching.first().copied())
}

/// The program an app's desktop file starts: the last part of its command.
fn app_program(app: &App) -> &str {
    app.argv.first().map_or("", |first| last_part(first))
}

/// The app whose id or name is the program's, without case (rule 7).
fn program_key(program: &str, apps: &[App]) -> String {
    apps.iter()
        .find(|a| a.id.eq_ignore_ascii_case(program) || a.name.eq_ignore_ascii_case(program))
        .map_or_else(
            || format!("{PROGRAM_PREFIX}{program}"),
            |app| app.id.clone(),
        )
}

/// The program a process runs: the last part of its command's first word,
/// a leading `-` (a login shell) and everything from ` -` on (Chromium's
/// children write their whole command line into one word) left out. For an
/// interpreter, the script it runs, unless an option such as `-c` comes
/// before the script or there is none. Its name when the command is empty.
pub fn program(identity: &Identity) -> String {
    let name = identity
        .argv
        .first()
        .map(|first| {
            let first = first.strip_prefix('-').unwrap_or(first);
            let first = first.split_once(" -").map_or(first, |(word, _)| word);
            last_part(first).to_string()
        })
        .unwrap_or_default();
    if name.is_empty() {
        return identity.comm.clone();
    }
    if is_interpreter(&name) {
        for word in identity.argv.iter().skip(1) {
            if matches!(word.as_str(), "-c" | "-m" | "-e") {
                break;
            }
            // An option, or a variable `env` sets for the program after it.
            if word.starts_with('-') || (name == "env" && word.contains('=')) {
                continue;
            }
            let script = last_part(word);
            if !script.is_empty() {
                return script.to_string();
            }
            break;
        }
    }
    name
}

/// Whether a program is one of the interpreters, or a Python of any version.
fn is_interpreter(name: &str) -> bool {
    INTERPRETERS.contains(&name)
        || name
            .strip_prefix("python")
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
}

/// The part of a path after its last `/`.
fn last_part(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The name, what it is for and the icon of a group, from the system's
/// table, the program's name, or the app of its key.
fn describe(key: &str, apps: &[App]) -> (String, String, Option<String>) {
    if let Some((_, name, note, ..)) = TABLE.iter().find(|row| row.0 == key) {
        return (tr(name).to_string(), tr(note).to_string(), None);
    }
    match key {
        "system:system" => return (tr("System").to_string(), String::new(), None),
        "system:others" => return (tr("Other people").to_string(), String::new(), None),
        _ => {}
    }
    if let Some(name) = key.strip_prefix(PROGRAM_PREFIX) {
        return (name.to_string(), String::new(), None);
    }
    match apps::of_window(apps, key) {
        Some(app) => (app.name.clone(), String::new(), app.icon.clone()),
        None => (
            key.rsplit('.').next().unwrap_or(key).to_string(),
            String::new(),
            None,
        ),
    }
}

/// Whether a window with app id `window` belongs to the group `key`: the
/// program's name for a program group, the app id otherwise.
fn shows(window: &str, key: &str, apps: &[App]) -> bool {
    let name_part = key.strip_prefix(PROGRAM_PREFIX).unwrap_or(key);
    apps::belongs(window, name_part) || apps::of_window(apps, window).is_some_and(|a| a.id == key)
}

/// One group from its processes: the name, the section, the sums of what
/// the processes use, and the processes most processor first.
fn build(key: String, mut processes: Vec<Process>, windows: &[String], known: &Known) -> Group {
    let apps = &known.apps;
    let (name, note, icon) = describe(&key, apps);
    let section = if key.starts_with(SYSTEM_PREFIX) {
        Section::System
    } else if windows.iter().any(|w| shows(w, &key, apps)) {
        Section::Apps
    } else {
        Section::Background
    };
    let usage = total(processes.iter().map(|p| &p.usage));
    processes.sort_by(|a, b| {
        b.usage
            .processor
            .total_cmp(&a.usage.processor)
            .then(b.usage.memory.cmp(&a.usage.memory))
            .then(a.id.pid.cmp(&b.id.pid))
    });
    Group {
        key,
        name,
        note,
        icon,
        section,
        usage,
        processes,
    }
}

/// What several use together. The disk is `None` only when none of them has
/// a known rate.
pub fn total<'a>(usages: impl Iterator<Item = &'a Usage>) -> Usage {
    usages.fold(Usage::default(), |mut sum, usage| {
        sum.processor += usage.processor;
        sum.memory = sum.memory.saturating_add(usage.memory);
        sum.disk = match (sum.disk, usage.disk) {
            (sum_disk, Some(d)) => Some(sum_disk.unwrap_or(0).saturating_add(d)),
            (sum_disk, None) => sum_disk,
        };
        sum.received = sum.received.saturating_add(usage.received);
        sum.sent = sum.sent.saturating_add(usage.sent);
        sum.about |= usage.about;
        sum.graphics = match (sum.graphics, usage.graphics) {
            (Some(all), Some(one)) => Some((all + one).min(100.0)),
            (all, one) => all.or(one),
        };
        sum
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ProcessId;
    use std::sync::Arc;

    const ME: u32 = 1000;

    fn app(id: &str, name: &str, exec: &str) -> App {
        let text = format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n");
        let mut app = apps::parse(&text).expect("a test desktop file parses");
        app.id = id.to_string();
        app
    }

    fn known() -> Known {
        Known::from(vec![
            app("org.mozilla.firefox", "Firefox", "firefox %u"),
            app("foot", "Foot", "foot"),
            app("org.gnome.gedit", "Text Editor", "gedit %U"),
            app("edel-settings", "Settings", "edel-settings"),
            app("edel-install", "Install Edel OS", "edel-settings install"),
            app("edel-web-mail", "Mail", "edel-web-mail"),
        ])
    }

    /// A process of user `uid` with the command `argv`, child of `parent`.
    fn process(pid: i32, parent: i32, uid: u32, argv: &[&str]) -> Process {
        let comm = argv
            .first()
            .map_or_else(String::new, |a| last_part(a).to_string());
        Process {
            id: ProcessId {
                pid,
                started: pid as u64,
            },
            parent,
            identity: Arc::new(Identity {
                comm,
                argv: argv.iter().map(|s| s.to_string()).collect(),
                uid,
                flatpak: None,
                kernel: false,
            }),
            threads: 1,
            usage: Usage::default(),
        }
    }

    /// `p` inside the Flatpak sandbox of app `id`.
    fn in_flatpak(mut p: Process, id: &str) -> Process {
        let mut identity = (*p.identity).clone();
        identity.flatpak = Some(id.to_string());
        p.identity = Arc::new(identity);
        p
    }

    fn groups(processes: Vec<Process>, windows: &[&str]) -> Vec<Group> {
        let windows: Vec<String> = windows.iter().map(|w| w.to_string()).collect();
        group(processes, &windows, &known(), ME)
    }

    fn find<'a>(groups: &'a [Group], key: &str) -> &'a Group {
        groups
            .iter()
            .find(|g| g.key == key)
            .unwrap_or_else(|| panic!("no group {key}"))
    }

    fn pids(group: &Group) -> Vec<i32> {
        let mut pids: Vec<i32> = group.processes.iter().map(|p| p.id.pid).collect();
        pids.sort();
        pids
    }

    /// The compositor, a child of the session, with the desktop's helper.
    fn desktop_with(extra: Vec<Process>) -> Vec<Process> {
        let mut all = vec![
            process(1, 0, 0, &["init"]),
            process(10, 1, ME, &["edel-compositor"]),
        ];
        all.extend(extra);
        all
    }

    #[test]
    fn firefox_with_its_children_is_one_app_and_leaves_the_others_alone() {
        let processes = desktop_with(vec![
            process(20, 10, ME, &["/usr/lib/firefox/firefox"]),
            process(21, 20, ME, &["/usr/lib/firefox/firefox", "-contentproc"]),
            process(22, 21, ME, &["/usr/lib/firefox/plugin-container"]),
            process(31, 10, ME, &["/usr/libexec/helper"]),
        ]);
        let all = groups(processes, &["org.mozilla.firefox"]);
        let firefox = find(&all, "org.mozilla.firefox");
        assert_eq!(pids(firefox), vec![20, 21, 22]);
        assert_eq!(firefox.name, "Firefox");
        assert_eq!(firefox.section, Section::Apps);
        let helper = find(&all, "program:helper");
        assert_eq!(pids(helper), vec![31]);
        assert_eq!(helper.section, Section::Background);
        assert_eq!(pids(find(&all, "system:desktop")), vec![10]);
    }

    #[test]
    fn a_program_started_in_a_terminal_is_the_terminals_unless_it_has_an_app() {
        let processes = desktop_with(vec![
            process(40, 10, ME, &["foot"]),
            process(41, 40, ME, &["/home/u/.cargo/bin/cargo", "build"]),
            process(42, 40, ME, &["gedit", "notes.txt"]),
        ]);
        let all = groups(processes, &["foot", "org.gnome.gedit"]);
        assert_eq!(pids(find(&all, "foot")), vec![40, 41]);
        assert_eq!(pids(find(&all, "org.gnome.gedit")), vec![42]);
        assert_eq!(find(&all, "org.gnome.gedit").name, "Text Editor");
    }

    #[test]
    fn the_bwrap_of_a_flatpak_app_and_its_children_go_to_that_app() {
        let processes = desktop_with(vec![
            process(50, 10, ME, &["bwrap", "--args", "5"]),
            in_flatpak(
                process(51, 50, ME, &["/app/bin/calc"]),
                "org.gnome.Calculator",
            ),
            process(52, 51, ME, &["/app/bin/helper"]),
        ]);
        let all = groups(processes, &[]);
        let calculator = find(&all, "org.gnome.Calculator");
        assert_eq!(pids(calculator), vec![50, 51, 52]);
        assert_eq!(calculator.name, "Calculator");
        assert_eq!(calculator.section, Section::Background);
    }

    #[test]
    fn a_web_app_beside_firefox_is_its_own_group() {
        let processes = desktop_with(vec![
            process(20, 10, ME, &["firefox"]),
            in_flatpak(
                process(
                    80,
                    10,
                    ME,
                    &["/app/bin/epiphany", "--name", "edel-web-mail"],
                ),
                "org.gnome.Epiphany",
            ),
        ]);
        let all = groups(processes, &["org.mozilla.firefox", "edel-web-mail"]);
        assert_eq!(pids(find(&all, "edel-web-mail")), vec![80]);
        assert_eq!(find(&all, "edel-web-mail").name, "Mail");
        assert_eq!(pids(find(&all, "org.mozilla.firefox")), vec![20]);
    }

    #[test]
    fn other_peoples_and_kernel_processes_are_grouped_as_the_system() {
        let processes = vec![
            process(1, 0, 0, &["init"]),
            Process {
                identity: Arc::new(Identity {
                    comm: "kthreadd".into(),
                    argv: Vec::new(),
                    uid: 0,
                    flatpak: None,
                    kernel: true,
                }),
                ..process(2, 0, 0, &[])
            },
            process(60, 1, 1001, &["/usr/bin/vim"]),
            process(61, 1, 60000, &["/usr/bin/tool"]),
        ];
        let all = groups(processes, &[]);
        let others = find(&all, "system:others");
        assert_eq!(others.name, "Other people");
        assert_eq!(others.section, Section::System);
        assert_eq!(pids(others), vec![60]);
        let system = find(&all, "system:system");
        assert_eq!(system.name, "System");
        assert_eq!(pids(system), vec![1, 2, 61]);
    }

    #[test]
    fn the_session_above_the_compositor_is_the_desktop() {
        let processes = vec![
            process(1, 0, 0, &["init"]),
            process(4, 1, ME, &["edel-session"]),
            process(5, 4, ME, &["dbus-run-session", "--", "sh"]),
            process(6, 5, ME, &["sh", "/usr/libexec/edel-session-start"]),
            process(10, 6, ME, &["/usr/bin/edel-compositor"]),
        ];
        let all = groups(processes, &[]);
        let desktop = find(&all, "system:desktop");
        assert_eq!(pids(desktop), vec![4, 5, 6, 10]);
        assert_eq!(desktop.section, Section::System);
        assert_eq!(desktop.name, "Desktop");
        assert_eq!(desktop.note, "Windows, panel and menus");
    }

    #[test]
    fn settings_and_install_share_a_program_and_are_told_apart() {
        let processes = desktop_with(vec![
            process(70, 10, ME, &["edel-settings"]),
            process(71, 10, ME, &["edel-settings", "install"]),
        ]);
        let all = groups(processes, &[]);
        assert_eq!(pids(find(&all, "edel-settings")), vec![70]);
        assert_eq!(pids(find(&all, "edel-install")), vec![71]);
        assert_eq!(find(&all, "edel-install").name, "Install Edel OS");
    }

    #[test]
    fn a_cycle_and_a_missing_parent_still_group() {
        let processes = vec![
            process(90, 91, ME, &["sleep"]),
            process(91, 90, ME, &["sleep"]),
            process(95, 999, ME, &["/usr/bin/tool"]),
        ];
        let all = groups(processes, &[]);
        assert_eq!(pids(find(&all, "program:sleep")), vec![90, 91]);
        assert_eq!(pids(find(&all, "program:tool")), vec![95]);
    }

    #[test]
    fn a_group_adds_up_its_processes_and_lists_the_busiest_first() {
        let mut low = process(20, 1, ME, &["firefox"]);
        low.usage = Usage {
            processor: 5.0,
            memory: 100,
            disk: None,
            received: 7,
            ..Usage::default()
        };
        let mut high = process(21, 20, ME, &["/usr/lib/firefox/firefox", "-contentproc"]);
        high.usage = Usage {
            processor: 10.0,
            memory: 300,
            disk: Some(40),
            sent: 3,
            ..Usage::default()
        };
        let all = groups(vec![low, high], &["org.mozilla.firefox"]);
        let firefox = find(&all, "org.mozilla.firefox");
        assert_eq!(firefox.usage.processor, 15.0);
        assert_eq!(firefox.usage.memory, 400);
        assert_eq!(firefox.usage.disk, Some(40));
        assert_eq!(firefox.usage.received, 7);
        assert_eq!(firefox.usage.sent, 3);
        assert_eq!(pids(firefox), vec![20, 21]);
        assert_eq!(firefox.processes[0].id.pid, 21);
    }

    #[test]
    fn the_program_is_the_command_name_or_the_script_it_runs() {
        let of = |argv: &[&str], comm: &str| {
            program(&Identity {
                comm: comm.into(),
                argv: argv.iter().map(|s| s.to_string()).collect(),
                uid: ME,
                flatpak: None,
                kernel: false,
            })
        };
        assert_eq!(of(&["-bash"], "bash"), "bash");
        assert_eq!(
            of(
                &["/usr/bin/python3.12", "-u", "/usr/bin/gedit"],
                "python3.12"
            ),
            "gedit"
        );
        assert_eq!(of(&["sh", "-c", "x"], "sh"), "sh");
        assert_eq!(of(&["python3", "-m", "pip"], "python3"), "python3");
        assert_eq!(
            of(&["/usr/lib/chromium/chromium --type=renderer"], "chromium"),
            "chromium"
        );
        assert_eq!(of(&[], "kworker"), "kworker");
    }

    #[test]
    fn known_lacks_only_the_window_ids_without_an_app() {
        let known = known();
        assert!(!known.lacks(&["foot".to_string(), String::new()]));
        assert!(known.lacks(&["unknown.app".to_string()]));
        assert!(!known.lacks(&[]));
    }
}

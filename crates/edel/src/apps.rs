//! The apps people have (M5.3b), as shell-ui's launcher and panel and the
//! compositor's title bars (M5.6a) find them, read from the XDG `.desktop`
//! files each time they are asked for, so an app just installed is there: the
//! person's `~/.local/share/applications`, then each of
//! `$XDG_DATA_DIRS` (else `/usr/local/share` and `/usr/share`), then
//! Flatpak's exports; the first file with a given id wins, as the
//! Desktop Entry spec says. No GLib: the format is a few lines of
//! `key=value` under `[Desktop Entry]`. Plain data, tested without a
//! display.

use std::path::{Path, PathBuf};

use crate::graphics;
use crate::i18n;

/// One app people can start.
#[derive(Debug, Clone, PartialEq)]
pub struct App {
    /// Its desktop file id, `foot` for `foot.desktop`, which is also the
    /// app id its windows usually carry.
    pub id: String,
    pub name: String,
    /// What the app is, in a few words: its `GenericName` (Firefox's "Web
    /// Browser"), else its `Comment`; None when neither is set.
    pub about: Option<String>,
    /// What to run, split into words with the field codes taken out.
    pub argv: Vec<String>,
    pub terminal: bool,
    /// Its icon: a name in the icon themes, or a file's path (M5.4c).
    pub icon: Option<String>,
    /// What it is for, as the spec's categories (`WebBrowser`).
    pub categories: Vec<String>,
    keywords: Vec<String>,
    /// What else it can start, as its file's `Actions=` lists them
    /// (M8.53): a right click on its cell in the panel shows them.
    pub actions: Vec<Action>,
    /// Whether it asks for the stronger of two graphics chips (M8.39b):
    /// `PrefersNonDefaultGPU=true`, as Steam and most games say.
    pub wants_strong: bool,
}

/// One of an app's own actions (`[Desktop Action ID]`), such as Firefox's
/// New private window: its name and what to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Action {
    pub name: String,
    pub argv: Vec<String>,
}

/// The most of an app's actions kept: a menu of more is too long to read.
pub const MOST_ACTIONS: usize = 4;

impl App {
    /// Whether the app runs in Flatpak's sandbox: its desktop file, as
    /// Flatpak exports it, runs `flatpak run`. Its id alone does not say:
    /// apps of the image such as Settings and Fcitx 5 have reverse-DNS ids
    /// too and run with everything the person can reach.
    pub fn sandboxed(&self) -> bool {
        let program = self.argv.first().map(|p| Path::new(p).file_name());
        program == Some(Some(std::ffi::OsStr::new("flatpak")))
            && self.argv.get(1).is_some_and(|w| w == "run")
    }
}

/// The default apps' Flatpak installation (M6.2), by the id Flatpak's
/// `--installation=` takes; it lies at `places::DEFAULT_APPS`.
pub const INSTALLATION: &str = "edel";

/// The remote the default apps of Flathub come from, in their
/// installation only (M6.2), under a name of its own, so the remote people
/// see stays `flathub` in their own installation.
pub const APPS_REMOTE: &str = "edel-apps";

/// The remote of our own repository (M10.13), Alpine's own apps as we
/// build them, from `places::OWN_APPS_REPO_FILE`.
pub const OWN_REMOTE: &str = "edel";

/// The languages the default apps' installation keeps translations for,
/// as `flatpak config --set languages` takes them: English, the one
/// language Edel OS itself is in until `po/` holds a translation. Unset,
/// Flatpak keeps every language's, which made the runtimes' translations
/// about 1.5 GB of the 4.5 GB installation (CI's stick, 2026-10-26).
pub const LANGUAGES: &str = "en";

/// The Mesa drivers the default apps' installation never fetches, as
/// `flatpak mask` takes them: each freedesktop runtime asks for its Mesa
/// twice, `org.freedesktop.Platform.GL.default` of `YY.08` and of
/// `YY.08-extra`, the same Mesa with the video codecs too, and Flatpak uses
/// the first one installed, so the plain one is masked and `-extra` alone
/// is fetched: about 88 MiB less a runtime (CI's stick, 2026-10-26). A
/// runtime named otherwise matches nothing and keeps both, which costs only
/// room.
pub const MESA_MASK: &str = "org.freedesktop.Platform.GL.default/*/*.08";

/// The languages a machine's default apps keep translations for, as
/// `flatpak config --set languages` takes them: [`LANGUAGES`] and the
/// language of each of `chosen`, the `region.language` values of the
/// machine and its people (`de_DE.UTF-8` gives `de`, as Flatpak splits
/// its translations by language), each once, in order (`en;de`).
pub fn languages_for<'a>(chosen: impl IntoIterator<Item = &'a str>) -> String {
    let mut kept: Vec<&str> = vec![LANGUAGES];
    for value in chosen {
        let language = value.split(['_', '.', '@']).next().unwrap_or("").trim();
        let plain = !language.is_empty() && language.chars().all(|c| c.is_ascii_lowercase());
        if plain && !kept.contains(&language) {
            kept.push(language);
        }
    }
    kept.join(";")
}

/// The default apps of a slot (M6.2), as `edel image build` records them
/// in `places::DEFAULT_APPS_LIST`: those the data partition's installation
/// should hold, and those a release dropped, which stay for each person
/// who used them.
#[derive(Debug, Default, PartialEq, serde::Deserialize)]
pub struct DefaultApps {
    #[serde(default)]
    pub flatpak: Vec<String>,
    /// Those that come from our own repository (M10.13), not Flathub.
    #[serde(default)]
    pub flatpak_own: Vec<String>,
    #[serde(default)]
    pub flatpak_dropped: Vec<String>,
}

impl DefaultApps {
    /// Every default app and the remote it comes from.
    pub fn remotes(&self) -> impl Iterator<Item = (&String, &'static str)> {
        let from = |remote| move |id| (id, remote);
        self.flatpak
            .iter()
            .map(from(APPS_REMOTE))
            .chain(self.flatpak_own.iter().map(from(OWN_REMOTE)))
    }

    /// The file's text, as the build writes it.
    pub fn text(&self) -> String {
        let list = |ids: &[String]| {
            ids.iter()
                .map(|id| format!("{id:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        format!(
            "# The default apps of this slot (roadmap M6.2), written by edel image\n\
             # build; edel update installs and updates them on the data partition.\n\
             format = 1\n\
             flatpak = [{}]\n\
             flatpak_own = [{}]\n\
             flatpak_dropped = [{}]\n",
            list(&self.flatpak),
            list(&self.flatpak_own),
            list(&self.flatpak_dropped)
        )
    }

    /// The file read leniently, as a machine reads what another release
    /// wrote (ADR-008): an id that is not one is left out.
    pub fn read(text: &str) -> DefaultApps {
        let mut apps: DefaultApps = toml::from_str(text).unwrap_or_default();
        apps.flatpak.retain(|id| is_flatpak_id(id));
        apps.flatpak_own.retain(|id| is_flatpak_id(id));
        apps.flatpak_dropped.retain(|id| is_flatpak_id(id));
        apps
    }
}

/// What `flatpak remote-add` needs besides the name and the address
/// (M6.2): `--from` for a `.flatpakrepo` file, which brings its key, and
/// `--no-gpg-verify` for a local or plain-http test repository, which has
/// none; an https repository must carry its own key.
pub fn remote_add_args(from: &str) -> &'static [&'static str] {
    if from.ends_with(".flatpakrepo") {
        &["--from"]
    } else if from.starts_with("file://") || from.starts_with("http://") {
        &["--no-gpg-verify"]
    } else {
        &[]
    }
}

/// The file in `places::FLATPAK_INSTALLATIONS` that tells Flatpak where
/// the default apps' installation lies (M6.2), at `path`: the data
/// partition's place on a machine, the build's folder while an image is
/// made.
pub fn installation_conf(path: &str) -> String {
    format!(
        "# The default apps of Edel OS (roadmap M6.2), on the data partition,\n\
         # written by edel image build.\n\
         [Installation \"{INSTALLATION}\"]\n\
         Path={path}\n\
         DisplayName=Edel OS's default apps\n\
         StorageType=harddisk\n"
    )
}

/// The file's name in `places::FLATPAK_INSTALLATIONS`.
pub fn installation_file() -> String {
    format!("{INSTALLATION}.conf")
}

/// Flathub, the one remote Edel OS installs apps from (M6.1): `edel
/// settings apply` adds it for each admin person who has none, as that
/// person, with `flatpak --user remote-add --if-not-exists`.
pub const FLATHUB_REMOTE: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

/// Flathub's remote in a person's own installation, by its usual name.
pub const FLATHUB: &str = "flathub";

/// Whether `id` is a Flatpak app id (M6.1): reverse-DNS, three or more
/// dot-separated parts, each starting with a letter or `_` and holding
/// only letters, digits and `_`, the last part `-` too, and under 256
/// characters, such as `io.mpv.Mpv` or `io.github.Qalculate.qalculate-qt`.
pub fn is_flatpak_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    id.len() < 256
        && parts.len() >= 3
        && parts.iter().enumerate().all(|(at, part)| {
            let last = at + 1 == parts.len();
            let mut chars = part.chars();
            chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || (last && c == '-'))
        })
}

/// The directories `.desktop` files are read from, first wins.
pub fn dirs() -> Vec<PathBuf> {
    data_dirs()
        .into_iter()
        .map(|d| d.join("applications"))
        .collect()
}

/// The XDG data directories, first wins: the person's, then
/// `$XDG_DATA_DIRS`, then Flatpak's exports; apps and icons live below.
pub fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    // Empty is unset, and relative paths are left out, as the spec says.
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .or_else(|| home.as_ref().map(|h| h.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut out: Vec<PathBuf> = data_home.iter().cloned().collect();
    out.extend(
        data_dirs
            .split(':')
            .map(PathBuf::from)
            .filter(|d| d.is_absolute()),
    );
    out.extend(data_home.map(|d| d.join("flatpak/exports/share")));
    out.push("/var/lib/flatpak/exports/share".into());
    out.push(Path::new(crate::places::DEFAULT_APPS).join("exports/share"));
    out.push(crate::places::APPS_TO_COME.into());
    let mut seen = Vec::new();
    for dir in out {
        if !seen.contains(&dir) {
            seen.push(dir);
        }
    }
    seen
}

/// Every app in `dirs`, by name.
pub fn read_all(dirs: &[PathBuf]) -> Vec<App> {
    let mut ids: Vec<String> = Vec::new();
    let mut apps = Vec::new();
    for dir in dirs {
        let mut files = Vec::new();
        walk(dir, &mut files);
        files.sort();
        for file in files {
            // The id is the path below the directory, / as -.
            let Ok(rel) = file.strip_prefix(dir) else {
                continue;
            };
            let id = rel.to_string_lossy().replace('/', "-");
            if ids.contains(&id) {
                continue;
            }
            if let Some(mut app) = std::fs::read_to_string(&file).ok().and_then(|t| parse(&t)) {
                app.id = id.strip_suffix(".desktop").unwrap_or(&id).to_string();
                apps.push(app);
            }
            ids.push(id);
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // Directories are followed only when they are not symlinks, so a
        // loop cannot recurse for ever; linked files, as Flatpak's
        // exports are, are read.
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&path, out);
        } else if path.extension().is_some_and(|e| e == "desktop") {
            out.push(path);
        }
    }
}

/// An entry of the launcher that is no app's file, such as the shell's own
/// Lock or Restart (shell-ui, M5.3b): `id` names it, `keywords` are its
/// search words, `;` apart, and `argv` holds only its name, so the search
/// has a program name to read. Nothing is ever run from it.
pub fn system_action(id: &str, name: &str, keywords: &str) -> App {
    App {
        id: id.to_string(),
        name: name.to_string(),
        about: None,
        argv: vec![name.to_string()],
        terminal: false,
        icon: None,
        categories: Vec::new(),
        keywords: keywords
            .split(';')
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .collect(),
        actions: Vec::new(),
        wants_strong: false,
    }
}

/// The app a `.desktop` file describes, if people can start it from a
/// launcher: an application, not hidden, with a name and a command.
pub fn parse(text: &str) -> Option<App> {
    let mut inside = false;
    let (mut name, mut exec, mut keywords) = (None, None, Vec::new());
    let (mut icon, mut categories) = (None, Vec::new());
    let (mut terminal, mut shown, mut application) = (false, true, false);
    let (mut store, mut wants_strong) = (false, false);
    // The plain keys only: a localised `GenericName[de]` is not read here.
    let (mut generic, mut comment) = (None, None);
    // The ids `Actions=` lists, and each `[Desktop Action ID]` group's name
    // and command as read, in the file's order.
    let mut listed: Vec<String> = Vec::new();
    let mut groups: Vec<(String, Option<String>, Option<String>)> = Vec::new();
    let mut group: Option<usize> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            group = line
                .strip_prefix("[Desktop Action ")
                .and_then(|rest| rest.strip_suffix(']'))
                .map(|id| {
                    groups.push((id.to_string(), None, None));
                    groups.len() - 1
                });
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        if let Some(g) = group {
            match key {
                "Name" => groups[g].1 = Some(unescape(value).replace(char::is_control, " ")),
                "Exec" => groups[g].2 = Some(value.to_string()),
                _ => {}
            }
            continue;
        }
        if !inside {
            continue;
        }
        match key {
            "Actions" => {
                listed = value
                    .split(';')
                    .filter(|a| !a.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            "Type" => application = value == "Application",
            // One line, whatever escapes it holds.
            "Name" => name = Some(unescape(value).replace(char::is_control, " ")),
            "GenericName" => generic = Some(unescape(value).replace(char::is_control, " ")),
            "Comment" => comment = Some(unescape(value).replace(char::is_control, " ")),
            "Exec" => exec = Some(value.to_string()),
            "Terminal" => terminal = value == "true",
            "PrefersNonDefaultGPU" => wants_strong = value == "true",
            "Icon" if !value.is_empty() => icon = Some(value.to_string()),
            "Categories" => {
                categories = value
                    .split(';')
                    .filter(|c| !c.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            "MimeType" => store = value.split(';').any(|m| m == STORE_LINKS),
            "NoDisplay" | "Hidden" if value == "true" => shown = false,
            // Shown only on other desktops.
            "OnlyShowIn" => shown &= value.split(';').any(|d| d == "Edel"),
            "NotShowIn" => shown &= !value.split(';').any(|d| d == "Edel"),
            "Keywords" => {
                keywords = value
                    .split(';')
                    .filter(|k| !k.is_empty())
                    .map(|k| k.to_lowercase())
                    .collect();
            }
            _ => {}
        }
    }
    if store && !categories.iter().any(|c| c == PACKAGE_MANAGER) {
        categories.push(PACKAGE_MANAGER.to_string());
    }
    let argv = split_exec(&exec?);
    let name = name.filter(|n| !n.is_empty())?;
    if !application || !shown || argv.is_empty() {
        return None;
    }
    // An empty GenericName gives way to the Comment, as a blank line says nothing.
    let about = generic
        .filter(|a| !a.is_empty())
        .or(comment)
        .filter(|a| !a.is_empty());
    Some(App {
        id: String::new(),
        name,
        about,
        argv,
        terminal,
        icon,
        categories,
        keywords,
        actions: actions(&listed, &groups),
        wants_strong,
    })
}

/// The actions `listed` names, in its order, from the `groups` that give a
/// name and a command, at most [`MOST_ACTIONS`].
fn actions(listed: &[String], groups: &[(String, Option<String>, Option<String>)]) -> Vec<Action> {
    listed
        .iter()
        .filter_map(|id| {
            let (_, name, exec) = groups.iter().find(|(g, ..)| g == id)?;
            let name = name.clone().filter(|n| !n.is_empty())?;
            let argv = split_exec(exec.as_deref()?);
            (!argv.is_empty()).then_some(Action { name, argv })
        })
        .take(MOST_ACTIONS)
        .collect()
}

/// What each role a preset can pin stands for (M5.4c): the apps whose
/// `.desktop` files give that category. People's own choice of default
/// apps comes with M6.2 and M6.10.
const ROLES: &[(&str, &str)] = &[
    ("files", "FileManager"),
    ("browser", "WebBrowser"),
    ("mail", "Email"),
    ("editor", "TextEditor"),
    ("terminal", "TerminalEmulator"),
    ("music", "Audio"),
    ("settings", "Settings"),
    // The store (M6.4), Bazaar by default.
    ("store", PACKAGE_MANAGER),
    // The stick's install button (M8.22's shortcut): only a stick has an
    // app of this category, so the pin is left out everywhere else.
    ("install", "X-Edel-Install"),
];

/// The category of an app that adds and removes software.
const PACKAGE_MANAGER: &str = "PackageManager";

/// The links every software centre opens (`appstream:` names an app in
/// the catalogue). Bazaar lists only `GTK;Utility;` as categories, so an
/// app that opens these links counts as a package manager too.
const STORE_LINKS: &str = "x-scheme-handler/appstream";

/// The app `pin` names: a role (`browser`) or a desktop file id
/// (`org.mozilla.firefox`); none when nothing installed fits.
pub fn pinned<'a>(apps: &'a [App], pin: &str) -> Option<&'a App> {
    match ROLES.iter().find(|(role, _)| *role == pin) {
        Some(_) => apps_of_role(apps, pin).first().copied(),
        None => apps.iter().find(|a| a.id == pin),
    }
}

/// The apps of `role`'s category (M6.10), in the order `apps` gives them,
/// but our own terminal before others (M8.117), so the first is the one
/// [`default_app`] picks when no key names one.
/// None for a role `ROLES` does not hold.
pub fn apps_of_role<'a>(apps: &'a [App], role: &str) -> Vec<&'a App> {
    let Some((_, category)) = ROLES.iter().find(|(r, _)| *r == role) else {
        return Vec::new();
    };
    let mut fit: Vec<&App> = (apps.iter())
        .filter(|a| a.categories.iter().any(|c| c == category))
        .collect();
    fit.sort_by_key(|a| a.id != crate::places::TERMINAL_APP);
    fit
}

/// The default app each role has in `[default_apps]` (M6.10): the role
/// and the settings key that names its app.
pub const DEFAULT_APP_KEYS: &[(&str, &str)] = &[
    ("files", "default_apps.files"),
    ("browser", "default_apps.browser"),
    ("editor", "default_apps.editor"),
    ("terminal", "default_apps.terminal"),
    ("mail", "default_apps.mail"),
];

/// The MIME types each role's default app opens (M6.10), in the order
/// the system's `mimeapps.list` lists them. A terminal has no MIME type,
/// so it is not here.
const MIME_TYPES: &[(&str, &[&str])] = &[
    (
        "browser",
        &[
            "x-scheme-handler/http",
            "x-scheme-handler/https",
            "text/html",
        ],
    ),
    ("files", &["inode/directory"]),
    ("editor", &["text/plain"]),
    ("mail", &["x-scheme-handler/mailto"]),
];

/// The app a role opens (M6.10): the one `chosen` names when it is
/// installed (an empty name is none), else the first app of the role's
/// category, as `pinned` finds it.
pub fn default_app<'a>(apps: &'a [App], role: &str, chosen: Option<&str>) -> Option<&'a App> {
    chosen
        .filter(|id| !id.is_empty())
        .and_then(|id| apps.iter().find(|a| a.id == id))
        .or_else(|| pinned(apps, role))
}

/// The first line of the `mimeapps.list` [`mime_defaults`] writes (M6.10).
/// A file that starts with it is Edel OS's to change; any other is the
/// administrator's, and nothing writes or removes it.
pub const MIME_COMMENT: &str = "# Written by edel settings apply from [default_apps] (M6.10); edit the settings file, not this file.";

/// The text of the system's `mimeapps.list` for the default apps a
/// settings file sets (M6.10), given as (role, desktop file id) pairs.
/// Empty when no MIME type is set, so nothing is written for a file that
/// sets none, or only the terminal.
pub fn mime_defaults(chosen: &[(&str, &str)]) -> String {
    let mut lines = Vec::new();
    for (role, types) in MIME_TYPES {
        let Some((_, id)) = chosen.iter().find(|(r, _)| r == role) else {
            continue;
        };
        for mime in types.iter() {
            lines.push(format!("{mime}={id}.desktop;\n"));
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let mut text = format!("{MIME_COMMENT}\n[Default Applications]\n");
    for line in lines {
        text.push_str(&line);
    }
    text
}

/// A string value's escapes: `\s`, `\n`, `\t`, `\r` and `\\`.
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            // Others, such as Exec's \", are for the next reader.
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

/// `Exec` split into words: double quotes group, a backslash in them
/// escapes the next character, and the field codes (`%f`, `%U` and the
/// rest) go, as the launcher opens no files; `%%` is `%`.
fn split_exec(exec: &str) -> Vec<String> {
    let exec = unescape(exec);
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quoted = false;
    let mut any = false;
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '\\' if quoted => {
                if let Some(next) = chars.next() {
                    word.push(next);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                any = false;
            }
            '%' => {
                if chars.next() == Some('%') {
                    word.push('%');
                }
            }
            c => word.push(c),
        }
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    words.retain(|w| !w.is_empty());
    words
}

/// The apps matching `query`, best first: the name itself, then a name
/// that starts with it, then a word of the name that does, then a name,
/// keyword or command that holds it; case aside. An empty query matches
/// every app, in their order (by name).
pub fn search<'a>(apps: &'a [App], query: &str) -> Vec<&'a App> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<(u8, &App)> = apps
        .iter()
        .filter_map(|app| {
            if query.is_empty() {
                return Some((0, app));
            }
            rank_of(app, &query).map(|rank| (rank, app))
        })
        .collect();
    // Stable: within a rank the apps stay by name.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, app)| app).collect()
}

/// How well `query`, in lower case, finds `app`: by its name, its command
/// and its keywords ([`rank`]).
pub fn rank_of(app: &App, query: &str) -> Option<u8> {
    let command = app.argv[0].rsplit('/').next().unwrap_or("").to_lowercase();
    let words = app.keywords.iter().map(String::as_str);
    let words = words.chain([command.as_str()]);
    rank(&app.name.to_lowercase(), words, query)
}

/// How well `query` finds a thing called `name` that `words` tell of too,
/// all in lower case: 0 for its name, 1 for the start of it, 2 for the start
/// of a word in it, 3 for the start of one of `words`, 4 for anywhere else.
pub fn rank<'a>(name: &str, words: impl IntoIterator<Item = &'a str>, query: &str) -> Option<u8> {
    if name == query {
        return Some(0);
    }
    if name.starts_with(query) {
        return Some(1);
    }
    if name.split_whitespace().any(|w| w.starts_with(query)) {
        return Some(2);
    }
    let mut inside = name.contains(query);
    for word in words {
        if word.starts_with(query) {
            return Some(3);
        }
        inside |= word.contains(query);
    }
    inside.then_some(4)
}

/// What to run for `app`: its command, in foot if it wants a terminal.
pub fn command(app: &App) -> Vec<String> {
    command_of(app, &app.argv)
}

/// What to run for `argv`, `app`'s command or one of its actions' (M8.53):
/// in foot if the app wants a terminal, and on the machine's strong
/// graphics chip if it asks for one and that is the faster (M8.39b).
pub fn command_of(app: &App, argv: &[String]) -> Vec<String> {
    command_on(app, argv, on_strong_by_itself(app, graphics::strong()))
}

/// Whether `app` opens on the machine's `strong` chip with nobody choosing
/// it.
pub fn on_strong_by_itself(app: &App, strong: Option<graphics::Strong>) -> bool {
    app.wants_strong && strong.is_some_and(|s| s.faster)
}

/// What to run for `argv` of `app`, on the strong graphics chip or not.
/// In a terminal the chip is the program's, never the terminal's.
pub fn command_on(app: &App, argv: &[String], strong: bool) -> Vec<String> {
    let argv = if strong {
        graphics::on_other(argv)
    } else {
        argv.to_vec()
    };
    if !app.terminal {
        return argv;
    }
    // Its window is named after the app until the app names it (M8.107).
    let mut out = vec!["foot".to_string(), format!("--title={}", app.name)];
    out.push("--".to_string());
    out.extend(argv);
    out
}

/// Whether a window with app id `app_id` belongs to the app whose desktop
/// file id is `id`: the same, whatever the case, or the same last part, as
/// `org.mozilla.firefox` and `firefox` are.
pub fn belongs(app_id: &str, id: &str) -> bool {
    // A folder of apps (`app_folders`) is no app.
    if app_id.is_empty() || id.is_empty() || id.contains(':') {
        return false;
    }
    let last = |s: &str| s.rsplit('.').next().unwrap_or(s).to_lowercase();
    app_id.eq_ignore_ascii_case(id) || last(app_id) == last(id)
}

/// The app a window with app id `app_id` belongs to, its own desktop
/// file first.
pub fn of_window<'a>(apps: &'a [App], app_id: &str) -> Option<&'a App> {
    apps.iter()
        .find(|a| a.id.eq_ignore_ascii_case(app_id))
        .or_else(|| apps.iter().find(|a| belongs(app_id, &a.id)))
}

/// The groups of the app menu (M8.110), in the order it lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Internet,
    Office,
    Graphics,
    Media,
    Games,
    Developer,
    Learning,
    Tools,
    System,
}

impl Group {
    /// Every group, in the order the menu lists them.
    pub const ALL: [Group; 9] = [
        Group::Internet,
        Group::Office,
        Group::Graphics,
        Group::Media,
        Group::Games,
        Group::Developer,
        Group::Learning,
        Group::Tools,
        Group::System,
    ];

    /// Its name as the menu shows it, translated.
    pub fn title(self) -> &'static str {
        match self {
            Group::Internet => i18n::tr("Internet"),
            Group::Office => i18n::tr("Office"),
            Group::Graphics => i18n::tr("Graphics"),
            Group::Media => i18n::tr("Music and video"),
            Group::Games => i18n::tr("Games"),
            Group::Developer => i18n::tr("Developer"),
            Group::Learning => i18n::tr("Learning"),
            Group::Tools => i18n::tr("Tools"),
            Group::System => i18n::tr("System"),
        }
    }

    /// Its icon in the shell's set (`design/icons/`).
    pub fn icon(self) -> &'static str {
        match self {
            Group::Internet => "globe",
            Group::Office => "document",
            Group::Graphics => "picture",
            Group::Media => "music",
            Group::Games => "game",
            Group::Developer => "developer",
            Group::Learning => "learning",
            Group::Tools => "tools",
            Group::System => "gear",
        }
    }

    /// The name logs and tests use, in lower case.
    pub fn name(self) -> &'static str {
        match self {
            Group::Internet => "internet",
            Group::Office => "office",
            Group::Graphics => "graphics",
            Group::Media => "media",
            Group::Games => "games",
            Group::Developer => "developer",
            Group::Learning => "learning",
            Group::Tools => "tools",
            Group::System => "system",
        }
    }
}

/// Which categories put an app in which group (M8.110), in the order the
/// rules are tried: the first row with a category the app has wins.
const GROUPS: &[(Group, &[&str])] = &[
    (Group::Games, &["Game"]),
    (Group::Developer, &["Development"]),
    (
        Group::System,
        &[
            "System",
            "Settings",
            "TerminalEmulator",
            "PackageManager",
            "FileManager",
        ],
    ),
    (Group::Graphics, &["Graphics", "Photography"]),
    (Group::Media, &["AudioVideo", "Audio", "Video"]),
    (
        Group::Internet,
        &["Network", "WebBrowser", "Email", "InstantMessaging", "Chat"],
    ),
    (Group::Learning, &["Education", "Science"]),
    (Group::Office, &["Office"]),
];

/// The one group an app is listed in (M8.110), from its categories: the
/// first rule in [`GROUPS`] with a category the app has, whole names only.
/// An app with none of them, `Utility` for one, is in Tools.
pub fn group(app: &App) -> Group {
    GROUPS
        .iter()
        .find(|(_, names)| {
            app.categories
                .iter()
                .any(|category| names.contains(&category.as_str()))
        })
        .map_or(Group::Tools, |(group, _)| *group)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_default_apps_keep_english_and_each_chosen_language() {
        assert_eq!(languages_for([]), "en");
        assert_eq!(
            languages_for(["de_DE.UTF-8", "en_GB.UTF-8", "pt_BR.UTF-8", "de_AT.UTF-8"]),
            "en;de;pt"
        );
        assert_eq!(languages_for(["C", "POSIX", "", "uz_UZ@cyrillic"]), "en;uz");
    }

    const FOOT: &str = "[Desktop Entry]\nType=Application\nExec=foot\nIcon=foot\nTerminal=false\nCategories=System;TerminalEmulator;\nKeywords=shell;prompt;command;commandline;\nName=Foot\nGenericName=Terminal\n\n[Desktop Action new]\nName=Other\nExec=other\n";

    #[test]
    fn a_desktop_file_gives_its_name_and_command() {
        let foot = parse(FOOT).unwrap();
        assert_eq!(foot.name, "Foot");
        assert_eq!(foot.argv, ["foot"]);
        assert!(!foot.terminal);
        // Hidden, not an application, or for another desktop: none.
        assert_eq!(
            parse(&format!("{FOOT}\n[Desktop Entry]\nNoDisplay=true")),
            None
        );
        assert_eq!(parse("[Desktop Entry]\nType=Link\nName=Web\nExec=x"), None);
        assert_eq!(
            parse("[Desktop Entry]\nType=Application\nName=K\nExec=k\nOnlyShowIn=KDE;"),
            None
        );
        assert!(
            parse("[Desktop Entry]\nType=Application\nName=E\nExec=e\nOnlyShowIn=KDE;Edel;")
                .is_some()
        );
        assert_eq!(
            parse("[Desktop Entry]\nType=Application\nName=X"),
            None,
            "no Exec"
        );
        let two = parse("[Desktop Entry]\nType=Application\nName=Two\\nLines\nExec=x").unwrap();
        assert_eq!(two.name, "Two Lines", "one line");
    }

    #[test]
    fn an_app_is_described_by_its_generic_name_else_its_comment() {
        let both = parse(FOOT).unwrap();
        assert_eq!(both.about.as_deref(), Some("Terminal"), "GenericName wins");
        let comment = parse("[Desktop Entry]\nType=Application\nName=C\nExec=c\nComment=Draws\\sthings\nComment[de]=Zeichnet\n").unwrap();
        assert_eq!(
            comment.about.as_deref(),
            Some("Draws things"),
            "Comment alone, unescaped"
        );
        let neither =
            parse("[Desktop Entry]\nType=Application\nName=N\nExec=n\nGenericName=\n").unwrap();
        assert_eq!(neither.about, None, "neither gives none");
    }

    #[test]
    fn an_app_s_actions_are_those_it_lists_in_its_order() {
        let text = "[Desktop Entry]\nType=Application\nName=Fox\nExec=fox %u\n\
                    Actions=private;window;gone;nameless;\n\n\
                    [Desktop Action window]\nName=New window\nExec=fox --new-window %u\n\n\
                    [Desktop Action private]\nName=New private window\nExec=fox --private\n\n\
                    [Desktop Action nameless]\nExec=fox --x\n\n\
                    [Desktop Action unlisted]\nName=Unlisted\nExec=fox --y\n";
        let fox = parse(text).unwrap();
        assert_eq!(fox.name, "Fox", "an action's Name is not the app's");
        assert_eq!(fox.argv, ["fox"], "nor its Exec");
        let got: Vec<(&str, Vec<&str>)> = fox
            .actions
            .iter()
            .map(|a| (a.name.as_str(), a.argv.iter().map(String::as_str).collect()))
            .collect();
        assert_eq!(
            got,
            [
                ("New private window", vec!["fox", "--private"]),
                ("New window", vec!["fox", "--new-window"]),
            ]
        );
        assert!(
            parse(FOOT).unwrap().actions.is_empty(),
            "none listed, none kept"
        );
        let many: String = (0..6)
            .map(|i| format!("\n[Desktop Action a{i}]\nName=A{i}\nExec=a{i}\n"))
            .collect();
        let six = parse(&format!(
            "[Desktop Entry]\nType=Application\nName=Six\nExec=six\nActions=a0;a1;a2;a3;a4;a5;\n{many}"
        ))
        .unwrap();
        assert_eq!(six.actions.len(), MOST_ACTIONS);
    }

    /// The entries the features ship over their packages' (M8.107): the
    /// terminal, ours before foot (M8.117), which is still found; foot's
    /// helpers and fcitx5's window, which the image lacks, not listed; and
    /// Settings found by fcitx, as it turns the input method on.
    #[test]
    fn the_shipped_entries_list_only_what_people_start() {
        let shipped = |feature: &str| {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../features")
                .join(feature)
                .join("usr/share/applications");
            assert!(dir.is_dir(), "{} is there", dir.display());
            dir
        };
        let apps = read_all(&["terminal", "input-method", "settings"].map(shipped));
        let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Foot", "Settings", "Terminal"]);
        for (typed, id) in [
            ("terminal", crate::places::TERMINAL_APP),
            ("foot", "foot"),
            ("fcitx", "io.github.alimardon123.edel.Settings"),
        ] {
            assert_eq!(search(&apps, typed)[0].id, id, "{typed}");
        }
        assert_eq!(pinned(&apps, "terminal").unwrap().argv, ["edel-terminal"]);
        assert_eq!(
            default_app(&apps, "terminal", Some("foot")).unwrap().id,
            "foot"
        );
    }

    #[test]
    fn a_terminal_app_s_action_runs_in_foot_too() {
        let mut app = parse(FOOT).unwrap();
        app.terminal = true;
        let argv = vec!["top".to_string()];
        assert_eq!(
            command_of(&app, &argv),
            ["foot", "--title=Foot", "--", "top"]
        );
    }

    #[test]
    fn exec_splits_into_words_without_field_codes() {
        assert_eq!(split_exec("gimp %U"), ["gimp"]);
        assert_eq!(
            split_exec(r#""/opt/My App/run" --name "a \"b\"" %f"#),
            ["/opt/My App/run", "--name", "a \"b\""]
        );
        assert_eq!(split_exec("printf 100%%"), ["printf", "100%"]);
        assert_eq!(
            split_exec("flatpak run --branch=stable org.gnome.Calculator @@u %U @@"),
            [
                "flatpak",
                "run",
                "--branch=stable",
                "org.gnome.Calculator",
                "@@u",
                "@@"
            ]
        );
    }

    #[test]
    fn search_puts_names_that_start_with_the_query_first() {
        let app = |name: &str, exec: &str| {
            parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\nKeywords=shell;"
            ))
            .unwrap()
        };
        let apps = vec![
            app("Foot Client", "footclient"),
            app("Foot", "foot"),
            app("Files", "nautilus"),
            app("Bigfoot", "bigfoot"),
            app("Text Editor", "gnome-text-editor"),
        ];
        let names = |q: &str| {
            search(&apps, q)
                .iter()
                .map(|a| a.name.clone())
                .collect::<Vec<_>>()
        };
        // The name itself first, then those starting with it.
        assert_eq!(names("foot"), ["Foot", "Foot Client", "Bigfoot"]);
        assert_eq!(names("fo"), ["Foot Client", "Foot", "Bigfoot"]);
        assert_eq!(names("ed"), ["Text Editor"]);
        assert_eq!(names("nautilus"), ["Files"]);
        assert_eq!(names("SHELL").len(), 5, "by keyword");
        assert_eq!(names("").len(), 5);
        assert!(names("zzz").is_empty());
    }

    #[test]
    fn the_first_file_with_an_id_wins_and_apps_sort_by_name() {
        let root = std::env::temp_dir().join(format!("edel-apps-{}", std::process::id()));
        let (mine, system) = (root.join("mine"), root.join("system"));
        std::fs::create_dir_all(mine.join("sub")).unwrap();
        std::fs::create_dir_all(&system).unwrap();
        let entry =
            |name: &str| format!("[Desktop Entry]\nType=Application\nName={name}\nExec=x\n");
        std::fs::write(mine.join("foot.desktop"), entry("My Foot")).unwrap();
        std::fs::write(system.join("foot.desktop"), entry("Foot")).unwrap();
        std::fs::write(system.join("abc.desktop"), entry("Abc")).unwrap();
        std::fs::write(mine.join("sub/tool.desktop"), entry("Tool")).unwrap();
        std::fs::write(system.join("notes.txt"), "not an app").unwrap();
        // An id may itself end in .desktop, as Telegram's does.
        std::fs::write(
            system.join("org.telegram.desktop.desktop"),
            entry("Telegram"),
        )
        .unwrap();
        // A linked file is read, as Flatpak's exports are; a linked
        // directory, here a loop, is not followed.
        let elsewhere = root.join("elsewhere");
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("flat.desktop"), entry("Flat")).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("flat.desktop"), system.join("flat.desktop"))
            .unwrap();
        std::os::unix::fs::symlink(&mine, mine.join("loop")).unwrap();
        let apps = read_all(&[mine, system]);
        std::fs::remove_dir_all(&root).unwrap();
        let names: Vec<_> = apps.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["Abc", "Flat", "My Foot", "Telegram", "Tool"]);
        assert_eq!(apps[3].id, "org.telegram.desktop");
    }

    #[test]
    fn a_terminal_app_runs_in_foot() {
        let top =
            parse("[Desktop Entry]\nType=Application\nName=top\nExec=htop\nTerminal=true").unwrap();
        assert_eq!(command(&top), ["foot", "--title=top", "--", "htop"]);
        assert_eq!(
            command_on(&top, &top.argv, true),
            ["foot", "--title=top", "--", "env", "DRI_PRIME=1", "htop"],
            "the program is on the strong chip, not its terminal"
        );
    }

    #[test]
    fn an_app_that_asks_for_the_strong_chip_opens_on_it_when_it_is_faster() {
        let game = parse(
            "[Desktop Entry]\nType=Application\nName=G\nExec=flatpak run a.b.G @@u %U @@\nPrefersNonDefaultGPU=true",
        )
        .unwrap();
        let plain = parse("[Desktop Entry]\nType=Application\nName=P\nExec=p").unwrap();
        let chip = |faster| {
            Some(graphics::Strong {
                maker: "NVIDIA",
                faster,
            })
        };
        assert!(on_strong_by_itself(&game, chip(true)));
        assert!(!on_strong_by_itself(&game, chip(false)), "a slow one");
        assert!(!on_strong_by_itself(&game, None), "one chip");
        assert!(!on_strong_by_itself(&plain, chip(true)));
        assert_eq!(
            command_on(&game, &game.argv, true)[..4],
            ["env", "DRI_PRIME=1", "flatpak", "run"]
        );
        assert_eq!(command_on(&game, &game.argv, false), game.argv);
        assert!(game.sandboxed(), "its own command stays as it was");
    }

    #[test]
    fn a_flatpak_id_is_reverse_dns_with_a_dash_only_in_its_last_part() {
        for good in [
            "io.mpv.Mpv",
            "org.gnome.Calculator",
            "io.github.Qalculate.qalculate-qt",
            "_x.y.z_1",
        ] {
            assert!(is_flatpak_id(good), "{good} is a Flatpak id");
        }
        for bad in [
            "",
            "mpv",
            "io.mpv",
            "io..mpv",
            "1o.mpv.Mpv",
            "com.github.user-name.app",
            "io.mp v.Mpv",
            "io.mpv.Mp/v",
            ".io.mpv",
        ] {
            assert!(!is_flatpak_id(bad), "{bad:?} is not a Flatpak id");
        }
        let long = format!("a.b.{}", "c".repeat(256));
        assert!(!is_flatpak_id(&long), "256 characters or more is too long");
    }

    #[test]
    fn the_apps_of_a_role_are_its_category_in_the_given_order() {
        let app = |id: &str, category: &str| App {
            id: id.to_string(),
            ..parse(&format!(
                "[Desktop Entry]\nType=Application\nName={id}\nExec={id}\nCategories={category};\n"
            ))
            .unwrap()
        };
        let apps = vec![
            app("org.gnome.Nautilus", "FileManager"),
            app("org.mozilla.firefox", "WebBrowser"),
            app("org.gnome.Epiphany", "WebBrowser"),
        ];
        let ids = |role: &str| -> Vec<String> {
            apps_of_role(&apps, role)
                .iter()
                .map(|a| a.id.clone())
                .collect()
        };
        assert_eq!(
            ids("browser"),
            ["org.mozilla.firefox", "org.gnome.Epiphany"]
        );
        assert_eq!(ids("files"), ["org.gnome.Nautilus"]);
        assert!(ids("mail").is_empty(), "no app of the category, none");
        assert!(ids("nonesuch").is_empty(), "a role ROLES does not hold");
        assert_eq!(
            apps_of_role(&apps, "browser")
                .first()
                .map(|a| a.id.as_str()),
            default_app(&apps, "browser", None).map(|a| a.id.as_str()),
            "the first is the one default_app picks"
        );
    }

    #[test]
    fn a_default_app_is_the_chosen_one_when_installed_else_the_first_of_its_role() {
        // `read_all` gives each app its id from its file name; `parse` does not.
        let app = |id: &str, category: &str| App {
            id: id.to_string(),
            ..parse(&format!(
                "[Desktop Entry]\nType=Application\nName={id}\nExec={id}\nCategories={category};\n"
            ))
            .unwrap()
        };
        let apps = vec![
            app("org.gnome.Nautilus", "FileManager"),
            app("org.mozilla.firefox", "WebBrowser"),
            app("org.gnome.Epiphany", "WebBrowser"),
        ];
        let id_of = |found: Option<&App>| found.map(|a| a.id.clone());
        assert_eq!(
            id_of(default_app(&apps, "browser", Some("org.gnome.Epiphany"))),
            Some("org.gnome.Epiphany".into()),
            "the chosen app, when installed"
        );
        assert_eq!(
            id_of(default_app(&apps, "browser", Some("org.example.Missing"))),
            Some("org.mozilla.firefox".into()),
            "a chosen app that is not installed falls back to the category"
        );
        assert_eq!(
            id_of(default_app(&apps, "browser", None)),
            Some("org.mozilla.firefox".into()),
            "nothing chosen takes the category's first app"
        );
        assert_eq!(
            id_of(default_app(&apps, "browser", Some(""))),
            Some("org.mozilla.firefox".into()),
            "an empty choice is none"
        );
        assert!(
            default_app(&apps, "terminal", None).is_none(),
            "no app of the role"
        );
    }

    #[test]
    fn mime_defaults_write_each_role_under_its_types_in_table_order() {
        assert_eq!(
            mime_defaults(&[
                ("mail", "org.example.Mail"),
                ("editor", "org.gnome.TextEditor"),
                ("browser", "org.mozilla.firefox"),
                ("files", "org.gnome.Nautilus"),
            ]),
            "# Written by edel settings apply from [default_apps] (M6.10); edit the settings file, not this file.\n\
             [Default Applications]\n\
             x-scheme-handler/http=org.mozilla.firefox.desktop;\n\
             x-scheme-handler/https=org.mozilla.firefox.desktop;\n\
             text/html=org.mozilla.firefox.desktop;\n\
             inode/directory=org.gnome.Nautilus.desktop;\n\
             text/plain=org.gnome.TextEditor.desktop;\n\
             x-scheme-handler/mailto=org.example.Mail.desktop;\n"
        );
    }

    #[test]
    fn mime_defaults_is_empty_when_no_mime_type_is_set() {
        assert_eq!(mime_defaults(&[]), "");
        assert_eq!(
            mime_defaults(&[("terminal", "foot")]),
            "",
            "a terminal has no MIME type"
        );
    }

    #[test]
    fn flathub_is_added_from_the_one_constant() {
        assert_eq!(
            FLATHUB_REMOTE,
            "https://dl.flathub.org/repo/flathub.flatpakrepo"
        );
    }

    #[test]
    fn flatpak_finds_the_default_apps_where_the_build_put_them() {
        let conf = installation_conf("/data/edel/apps");
        assert!(
            conf.contains("[Installation \"edel\"]\nPath=/data/edel/apps\n"),
            "{conf}"
        );
        assert_eq!(installation_file(), "edel.conf");
        assert!(
            data_dirs()
                .iter()
                .any(|d| d == &Path::new(crate::places::DEFAULT_APPS).join("exports/share"))
        );
    }

    #[test]
    fn a_remote_is_added_with_its_key_or_as_a_test_repository() {
        assert_eq!(remote_add_args(FLATHUB_REMOTE), ["--from"]);
        assert_eq!(
            remote_add_args("file:///src/out/apps-repo"),
            ["--no-gpg-verify"]
        );
        assert_eq!(
            remote_add_args("http://10.0.2.2:8002/"),
            ["--no-gpg-verify"]
        );
        assert!(remote_add_args("https://example.org/repo").is_empty());
    }

    #[test]
    fn the_default_apps_list_reads_back_and_drops_what_is_no_id() {
        let apps = DefaultApps {
            flatpak: vec!["org.edel.TestB".into()],
            flatpak_own: vec!["org.edel.TestC".into()],
            flatpak_dropped: vec!["org.edel.TestA".into()],
        };
        assert_eq!(DefaultApps::read(&apps.text()), apps);
        assert_eq!(
            apps.remotes()
                .map(|(id, r)| (id.as_str(), r))
                .collect::<Vec<_>>(),
            [
                ("org.edel.TestB", APPS_REMOTE),
                ("org.edel.TestC", OWN_REMOTE)
            ]
        );
        let odd =
            DefaultApps::read("format = 1\nflatpak = [\"org.edel.TestB\", \"nope\"]\nnew = 1\n");
        assert_eq!(odd.flatpak, ["org.edel.TestB"]);
        assert_eq!(DefaultApps::read("not toml ["), DefaultApps::default());
    }

    #[test]
    fn the_store_role_finds_the_package_manager() {
        let store = parse(
            "[Desktop Entry]\nType=Application\nName=Bazaar\nExec=bazaar-daemon %U\nCategories=GTK;Utility;\nMimeType=x-scheme-handler/appstream;x-scheme-handler/flatpak;\n",
        )
        .unwrap();
        let apps = [store];
        assert_eq!(
            pinned(&apps, "store").map(|a| a.name.as_str()),
            Some("Bazaar")
        );
        let other = parse(
            "[Desktop Entry]\nType=Application\nName=Viewer\nExec=viewer\nCategories=Utility;\nMimeType=x-scheme-handler/appstreamx;\n",
        )
        .unwrap();
        assert_eq!(pinned(&[other], "store"), None);
    }

    #[test]
    fn the_install_role_finds_the_stick_button_and_nothing_else() {
        let button = parse(
            "[Desktop Entry]\nType=Application\nName=Install Edel OS\nExec=edel-settings --page install\nCategories=System;X-Edel-Install;\n",
        )
        .unwrap();
        let apps = [button];
        assert_eq!(
            pinned(&apps, "install").map(|a| a.name.as_str()),
            Some("Install Edel OS")
        );
        assert_eq!(pinned(&[], "install"), None);
    }

    /// Each default app the launcher shows before it is there (M8.108) is
    /// one the machine installs, and a press on it asks for that.
    #[test]
    fn apps_to_come_are_default_apps_and_ask_for_their_download() {
        let features = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../features");
        let list = std::fs::read_to_string(features.join("apps.toml")).unwrap();
        let list: DefaultApps = toml::from_str(&list).unwrap();
        let folder = features
            .join("apps")
            .join(&crate::places::APPS_TO_COME[1..])
            .join("applications");
        let to_come = read_all(&[folder]);
        assert!(!to_come.is_empty());
        for app in to_come {
            assert!(list.flatpak.contains(&app.id), "{}", app.id);
            assert_eq!(app.argv, crate::apps_fetch::NOW);
        }
        let last = data_dirs().pop();
        assert_eq!(last, Some(crate::places::APPS_TO_COME.into()));
    }

    fn in_categories(categories: &[&str]) -> App {
        App {
            id: "test".to_string(),
            name: "Test".to_string(),
            about: None,
            argv: vec!["test".to_string()],
            terminal: false,
            icon: None,
            categories: categories.iter().map(|c| c.to_string()).collect(),
            keywords: Vec::new(),
            actions: Vec::new(),
            wants_strong: false,
        }
    }

    #[test]
    fn each_rule_puts_an_app_in_its_group() {
        for (group, names) in GROUPS {
            for name in names.iter() {
                assert_eq!(
                    super::group(&in_categories(&[name])),
                    *group,
                    "{name} is in {}",
                    group.name()
                );
            }
        }
        assert_eq!(super::group(&in_categories(&["Game"])), Group::Games);
        assert_eq!(
            super::group(&in_categories(&["Development"])),
            Group::Developer
        );
        assert_eq!(super::group(&in_categories(&["System"])), Group::System);
        assert_eq!(super::group(&in_categories(&["Graphics"])), Group::Graphics);
        assert_eq!(super::group(&in_categories(&["AudioVideo"])), Group::Media);
        assert_eq!(super::group(&in_categories(&["Network"])), Group::Internet);
        assert_eq!(
            super::group(&in_categories(&["Education"])),
            Group::Learning
        );
        assert_eq!(super::group(&in_categories(&["Office"])), Group::Office);
    }

    #[test]
    fn the_first_rule_that_fits_wins_for_a_mixed_app() {
        assert_eq!(
            super::group(&in_categories(&["Network", "Development"])),
            Group::Developer
        );
        assert_eq!(
            super::group(&in_categories(&["Office", "Game"])),
            Group::Games
        );
    }

    #[test]
    fn an_app_with_no_known_category_is_in_tools() {
        assert_eq!(super::group(&in_categories(&["Utility"])), Group::Tools);
        assert_eq!(super::group(&in_categories(&[])), Group::Tools);
        // Whole names only: a category that starts like one does not fit.
        assert_eq!(super::group(&in_categories(&["Gamelike"])), Group::Tools);
    }

    #[test]
    fn a_store_is_in_system_whatever_its_other_categories() {
        let store = parse(
            "[Desktop Entry]\nType=Application\nName=Bazaar\nExec=bazaar\nCategories=GTK;Utility;\nMimeType=x-scheme-handler/appstream;\n",
        );
        let app = store.expect("the store parses");
        assert_eq!(super::group(&app), Group::System);
    }

    #[cfg(feature = "icons")]
    #[test]
    fn every_group_has_a_title_and_an_icon_in_the_shell_set() {
        for group in Group::ALL {
            assert!(!group.title().is_empty(), "{} has a title", group.name());
            assert!(
                crate::icons::BUILT_IN
                    .iter()
                    .any(|(name, _)| *name == group.icon()),
                "{} icon {} is in icons::BUILT_IN",
                group.name(),
                group.icon()
            );
        }
        let names: Vec<&str> = Group::ALL.iter().map(|g| g.name()).collect();
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), Group::ALL.len(), "names are unique");
    }
}

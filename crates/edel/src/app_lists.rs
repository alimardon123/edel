//! The lists the system ships (M8.108), made by `edel image build` into the
//! slot and read here: the apps Flathub had when the image was built
//! (`places::APP_LIST`, read by `app_catalogue`), and the terminal tools,
//! the Alpine packages that bring a command and need no desktop
//! (`places::TOOLS_LIST`), one tab-separated line each:
//! `package`, `version`, download bytes, bytes on disk, the commands with
//! spaces between them, and the summary.
//!
//! The hint for a command that is not there (bash calls `edel app
//! not-found` through `command_not_found_handle`) reads the tools list too,
//! so it names the package that brings the command.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};
use edel::i18n::{tr, trf};
use edel::places::TOOLS_LIST;
use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;

/// The fewest apps or tools a list may hold: a list cut shorter came from a
/// broken download or a broken index, and the build stops there.
pub(crate) const MIN: usize = 1000;

/// Libraries of a desktop: a package that needs one is no terminal tool.
const NEEDS_DESKTOP: &[&str] = &[
    "so:libgtk-",
    "so:libQt",
    "so:libX11.",
    "so:libwayland-client",
    "so:libadwaita",
    "so:libSDL",
    "so:libxcb.",
    "so:libwebkit",
];

/// Packages that are never a tool: they decide who may change the system,
/// or are Edel OS's own.
const NOT_TOOLS: &[&str] = &[
    "doas",
    "sudo",
    "sudo-rs",
    "shadow",
    "su-exec",
    "flatpak",
    "bubblewrap",
    "apk-tools",
];

/// The package managers other systems have, which a person may type; Alpine
/// packages some of them, but there is nothing here for them to manage.
const OTHER_MANAGERS: &[&str] = &[
    "apt", "apt-get", "dnf", "yum", "pacman", "zypper", "brew", "snap", "winget",
];

/// `bytes` compressed with gzip, as the lists are kept.
pub(crate) fn gzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = GzEncoder::new(Vec::new(), Compression::default());
    out.write_all(bytes)?;
    Ok(out.finish()?)
}

/// `bytes` decompressed from gzip.
pub(crate) fn gunzip(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .context("the list is no gzip file")?;
    Ok(out)
}

/// The gzipped list at `path`, decompressed.
pub(crate) fn unzip(path: &Path) -> Result<Vec<u8>> {
    gunzip(&fs::read(path).with_context(|| format!("reading {}", path.display()))?)
}

/// The terminal tools of the slot, as their lines; empty when the list is
/// not there, as on a machine built without it.
pub(crate) fn tools_text() -> String {
    unzip(Path::new(TOOLS_LIST))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// The package that brings `command`, from the tools list's `text`: the
/// package of the same name first, else the first that brings it.
pub(crate) fn tool_for<'a>(text: &'a str, command: &str) -> Option<&'a str> {
    let mut first = None;
    for line in text.lines() {
        let mut columns = line.split('\t');
        let Some(package) = columns.next() else {
            continue;
        };
        // The version, the sizes, then the commands.
        let Some(commands) = columns.nth(3) else {
            continue;
        };
        if !commands.split(' ').any(|word| word == command) {
            continue;
        }
        if package == command {
            return Some(package);
        }
        first.get_or_insert(package);
    }
    first
}

/// The index files of an apk cache, read as text, in the order of their
/// names so that a package in two indexes is taken the same way each time.
pub(crate) fn read_indexes(cache: &Path) -> Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in
        fs::read_dir(cache).with_context(|| format!("reading the apk cache {}", cache.display()))?
    {
        let path = entry?.path();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if name.starts_with("APKINDEX.") && name.ends_with(".tar.gz") {
            files.push(path);
        }
    }
    files.sort();
    let mut texts = Vec::new();
    for file in files {
        let out = std::process::Command::new("tar")
            .arg("-xzOf")
            .arg(&file)
            .arg("APKINDEX")
            .output()
            .with_context(|| format!("reading {}", file.display()))?;
        if !out.status.success() {
            bail!("could not read the package index {}", file.display());
        }
        texts.push(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Ok(texts)
}

/// The terminal tools of the package indexes `texts` (each an APKINDEX
/// file's text), as the tools list's text and how many there are: packages
/// that bring a command and need no desktop library, sorted by name, the
/// first index's line for a package in two of them.
pub(crate) fn tools(texts: &[String]) -> (String, usize) {
    let mut lines: BTreeMap<String, String> = BTreeMap::new();
    for text in texts {
        for record in text.split("\n\n") {
            if let Some((name, line)) = tool_line(record) {
                lines.entry(name).or_insert(line);
            }
        }
    }
    let mut out = String::new();
    for line in lines.values() {
        out += line;
        out.push('\n');
    }
    (out, lines.len())
}

/// One package's record of an index, as its name and its tools line; none
/// when it brings no command or needs a desktop library, or is not a tool.
fn tool_line(record: &str) -> Option<(String, String)> {
    let (mut name, mut version, mut download, mut disk, mut summary) = ("", "", "", "", "");
    let (mut needs, mut provides) = ("", "");
    for line in record.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key {
            "P" => name = value,
            "V" => version = value,
            "S" => download = value,
            "I" => disk = value,
            "T" => summary = value,
            "D" => needs = value,
            "p" => provides = value,
            _ => {}
        }
    }
    if name.is_empty() || NOT_TOOLS.contains(&name) || OTHER_MANAGERS.contains(&name) {
        return None;
    }
    if needs
        .split_whitespace()
        .any(|word| NEEDS_DESKTOP.iter().any(|lib| word.starts_with(lib)))
    {
        return None;
    }
    // A provided command reads `cmd:NAME=VERSION`.
    let commands: Vec<&str> = provides
        .split_whitespace()
        .filter_map(|word| word.strip_prefix("cmd:"))
        .map(|word| word.split('=').next().unwrap_or_default())
        .collect();
    if commands.is_empty() {
        return None;
    }
    let summary = summary.replace(['\t', '\n'], " ");
    let line = format!(
        "{name}\t{version}\t{download}\t{disk}\t{}\t{summary}",
        commands.join(" ")
    );
    Some((name.to_string(), line))
}

/// What to say for `name` typed as a command that is not there: the way to
/// find apps and tools, for a package manager of another system, else the
/// package that brings it, else that it is not found.
pub(crate) fn hint(name: &str, tools: &str) -> String {
    if OTHER_MANAGERS.contains(&name) {
        return tr(
            "Edel OS installs apps and terminal tools with app: app install NAME, and app find WORDS looks for one",
        )
        .to_string();
    }
    if let Some(package) = tool_for(tools, name) {
        return trf(
            "{command} is not installed; app install {package} installs it",
            &[("command", name), ("package", package)],
        );
    }
    trf("{name}: command not found", &[("name", name)])
}

/// Prints [`hint`] for `name` on stderr, as `edel app not-found` does.
pub(crate) fn not_found(name: &str) {
    eprintln!("{}", hint(name, &tools_text()));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two packages as an APKINDEX has them, with what the filters look at.
    const INDEX: &str = "P:fastfetch
V:2.72.0-r0
S:265000
I:1110000
T:Fast system information tool
D:so:libc.musl-x86_64.so.1
p:cmd:fastfetch=2.72.0-r0

P:gtk-thing
V:1.0-r0
S:1000
I:2000
T:A window
D:so:libgtk-4.so.1 so:libc.musl-x86_64.so.1
p:cmd:gtk-thing=1.0-r0

P:doas
V:6.8-r0
S:1
I:2
T:Run as another
D:so:libc.musl-x86_64.so.1
p:cmd:doas=6.8-r0

P:libfoo
V:1-r0
S:1
I:2
T:A library
D:so:libc.musl-x86_64.so.1
p:so:libfoo.so.1=1

P:git
V:2.52-r0
S:9000000
I:40000000
T:Distributed\tversion control
D:so:libc.musl-x86_64.so.1
p:cmd:git=2.52-r0 cmd:git-shell=2.52-r0

";

    #[test]
    fn a_tool_is_a_package_with_a_command_and_no_desktop_library() {
        let (text, count) = tools(&[INDEX.to_string()]);
        assert_eq!(count, 2);
        assert_eq!(
            text,
            "fastfetch\t2.72.0-r0\t265000\t1110000\tfastfetch\tFast system information tool\n\
             git\t2.52-r0\t9000000\t40000000\tgit git-shell\tDistributed version control\n"
        );
    }

    #[test]
    fn the_first_index_keeps_a_package_two_of_them_have() {
        let later = "P:git\nV:9-r0\nS:1\nI:2\nT:Other\np:cmd:git=9-r0\n".to_string();
        let (text, count) = tools(&[INDEX.to_string(), later]);
        assert_eq!(count, 2);
        assert!(text.contains("git\t2.52-r0"), "{text}");
    }

    #[test]
    fn a_command_is_found_in_the_list_with_its_own_package_first() {
        let text = "tool-a\t1\t1\t1\tsame other\tA\nsame\t1\t1\t1\tsame\tB\n";
        assert_eq!(tool_for(text, "same"), Some("same"));
        assert_eq!(tool_for(text, "other"), Some("tool-a"));
        assert_eq!(tool_for(text, "sam"), None);
        assert_eq!(tool_for("", "same"), None);
    }

    #[test]
    fn the_hint_names_the_package_then_the_app_store_then_says_no_such_command() {
        let text = "fastfetch\t2.72.0-r0\t1\t1\tfastfetch\tA tool\n";
        assert_eq!(
            hint("fastfetch", text),
            "fastfetch is not installed; app install fastfetch installs it"
        );
        assert_eq!(
            hint("apt", text),
            "Edel OS installs apps and terminal tools with app: app install NAME, and app find WORDS looks for one"
        );
        assert_eq!(hint("nosuch", text), "nosuch: command not found");
    }

    #[test]
    fn a_list_reads_back_through_gzip() {
        let text = "fastfetch\t2.72.0-r0\t1\t1\tfastfetch\tA tool\n";
        let packed = gzip(text.as_bytes()).unwrap();
        assert_eq!(gunzip(&packed).unwrap(), text.as_bytes());
    }

    #[test]
    fn a_short_list_is_below_the_minimum() {
        let (_, count) = tools(&[INDEX.to_string()]);
        assert!(count < MIN);
    }
}

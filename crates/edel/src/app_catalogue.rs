//! The apps a person can get, searched in the catalogues Flatpak keeps in
//! their home (roadmap M10.19): one AppStream file for each store, which
//! `flatpak update --appstream` fetches and checks.
//!
//! `flatpak search` answers the same question in about 1.5 s, as it builds
//! a full index each time. Reading the file once, for only the fields an
//! answer needs, takes about a tenth of that and keeps nothing of its own,
//! so there is no index to grow stale.

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Result, bail};
use edel::apps::{FLATHUB, OWN_REMOTE, is_flatpak_id};
use edel::i18n::tr;
use edel::network::metered;
use edel::places::APP_LIST;
use edel::settings::distance;
use quick_xml::Reader;
use quick_xml::events::{BytesRef, Event};

use crate::app_command::App;
use crate::app_lists;
use crate::app_progress;
use crate::machine::{Account, as_user};

/// How old a catalogue may be before a newer one is looked for, as
/// Flatpak's own search has it.
const FRESH: Duration = Duration::from_secs(24 * 60 * 60);

/// Where `account`'s installation keeps `remote`'s catalogue.
fn folder(account: &Account, remote: &str) -> PathBuf {
    PathBuf::from(&account.home)
        .join(".local/share/flatpak/appstream")
        .join(remote)
        .join(std::env::consts::ARCH)
}

/// Whether `remote`'s catalogue was fetched within [`FRESH`]; Flatpak dates
/// its `.timestamp` each time it asks, whether or not there was a new one.
fn is_fresh(account: &Account, remote: &str) -> bool {
    std::fs::metadata(folder(account, remote).join(".timestamp"))
        .and_then(|file| file.modified())
        .is_ok_and(|then| then.elapsed().is_ok_and(|age| age < FRESH))
}

/// The picture of the app `id` that came with the catalogue of one of
/// `remotes`; none where no such catalogue was fetched yet.
pub(crate) fn icon(account: &Account, remotes: &[String], id: &str) -> Option<String> {
    let sizes = ["128x128", "64x64"];
    remotes.iter().find_map(|remote| {
        let icons = folder(account, remote).join("active/icons");
        let mut files = sizes
            .map(|size| icons.join(size).join(format!("{id}.png")))
            .into_iter();
        files
            .find(|file| file.is_file())?
            .to_str()
            .map(String::from)
    })
}

/// `flatpak` fetching `remote`'s catalogue where there is a newer one.
fn fetch(account: &Account, remote: &str) -> Command {
    let mut flatpak = as_user(
        account,
        "flatpak",
        &["--user", "update", "--appstream", remote],
    );
    flatpak
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    flatpak
}

/// When a search waits for the catalogues it lacks to be fetched.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Wait {
    /// Never, as what was asked for is found elsewhere.
    Never,
    /// When nothing was found.
    ForAny,
    /// When no app is called exactly as asked.
    ForNamed,
}

/// The apps of `remotes` that fit `words`, best first, each once with every
/// remote that has it, in `remotes`' order; none without any catalogue.
///
/// The kept catalogues answer at once, however old, and Flathub without one
/// answers from the list the image carries (`places::APP_LIST`). A catalogue
/// that is old or missing is fetched behind the answer, for the next one,
/// unless the connection is metered; `wait` says when it is waited for.
pub(crate) fn search(
    account: &Account,
    remotes: &[String],
    words: &str,
    languages: &[String],
    wait: Wait,
) -> Option<Vec<App>> {
    let (kept, missing): (Vec<&String>, Vec<&String>) =
        remotes.iter().partition(|remote| answers(account, remote));
    let old: Vec<&String> = kept
        .iter()
        .copied()
        .filter(|remote| !is_fresh(account, remote))
        .collect();
    let found = kept_ones(account, &kept, words, languages);
    let apps = |found: Vec<(Fit, App)>| found.into_iter().map(|(_, app)| app).collect();
    let is_named = |(fit, _): &(Fit, App)| *fit == Fit::Named;
    let wait_for: Vec<&String> = match (&found, wait) {
        (_, Wait::Never) => Vec::new(),
        (None, _) => missing.clone(),
        (Some(found), _) if found.is_empty() => missing.iter().chain(&old).copied().collect(),
        (Some(found), Wait::ForNamed) if !found.iter().any(is_named) => missing.clone(),
        _ => Vec::new(),
    };
    if !wait_for.is_empty() {
        app_progress::waiting(
            tr("fetching the list of apps, which takes a moment the first time"),
            || {
                for remote in wait_for {
                    let _ = fetch(account, remote).status();
                }
            },
        );
        let now: Vec<&String> = remotes.iter().filter(|r| answers(account, r)).collect();
        return kept_ones(account, &now, words, languages).map(apps);
    }
    if !metered() {
        for remote in missing.into_iter().chain(old) {
            // Not waited for: it ends by itself, in a group of its own so that
            // Ctrl+C at the next command does not stop it.
            let _ = fetch(account, remote).process_group(0).spawn();
        }
    }
    found.map(apps)
}

/// Whether `remote` answers from a catalogue: its own kept one, or for
/// Flathub the list the image carries.
fn answers(account: &Account, remote: &str) -> bool {
    folder(account, remote).join("active").exists()
        || (remote == FLATHUB && Path::new(APP_LIST).exists())
}

/// [`search`] in the catalogues as they are, each app with how it fits.
fn kept_ones(
    account: &Account,
    remotes: &[&String],
    words: &str,
    languages: &[String],
) -> Option<Vec<(Fit, App)>> {
    let mut found: Vec<(Fit, App)> = Vec::new();
    let mut read_one = false;
    for remote in remotes {
        match catalogue(account, remote).and_then(|text| read(&text, words, languages)) {
            Ok(apps) => {
                read_one = true;
                for (fit, app) in apps {
                    add(&mut found, fit, app, remote);
                }
            }
            Err(err) => eprintln!("warning: no list of apps from {remote}: {err:#}"),
        }
    }
    found.sort_by(|(a, x), (b, y)| (a, x.name.to_lowercase()).cmp(&(b, y.name.to_lowercase())));
    read_one.then_some(found)
}

/// `remote`'s catalogue as bytes: its kept file, or for Flathub without one
/// the list the image carries.
fn catalogue(account: &Account, remote: &str) -> Result<Vec<u8>> {
    if remote == FLATHUB && !folder(account, remote).join("active").exists() {
        return app_lists::unzip(Path::new(APP_LIST));
    }
    bytes(
        account,
        &folder(account, remote).join("active/appstream.xml"),
    )
}

/// The file's bytes. Root reads it as the person, so it follows no link
/// out of their home.
fn bytes(account: &Account, file: &Path) -> Result<Vec<u8>> {
    if edel::users::current() == Some(account.uid) {
        return Ok(std::fs::read(file)?);
    }
    let out = as_user(account, "cat", &[file])
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() {
        bail!("could not read {}", file.display());
    }
    Ok(out.stdout)
}

/// Adds what `remote` has, to the app itself where another has it too.
fn add(found: &mut Vec<(Fit, App)>, fit: Fit, mut app: App, remote: &str) {
    match found.iter_mut().find(|(_, seen)| seen.id == app.id) {
        Some((best, seen)) => {
            *best = fit.min(*best);
            seen.remotes.push(remote.to_string());
        }
        None => {
            app.remotes = vec![remote.to_string()];
            found.push((fit, app));
        }
    }
}

/// The apps of `remotes`, and of the terminal `tools`, the mistyped `typed`
/// is [`near`]. Read from the kept catalogues only.
pub(crate) fn nearest(
    account: &Account,
    remotes: &[String],
    tools: Vec<App>,
    typed: &str,
    languages: &[String],
) -> Vec<App> {
    let kept: Vec<&String> = remotes.iter().filter(|r| answers(account, r)).collect();
    // Every title begins with nothing, so no words give every app.
    let apps = kept_ones(account, &kept, "", languages).unwrap_or_default();
    let all: Vec<App> = apps.into_iter().map(|(_, app)| app).chain(tools).collect();
    near(typed, &all).into_iter().cloned().collect()
}

/// The apps of `apps`, three at most, whose title or whose id's last part
/// is nearest to the mistyped `typed`, ours first, when they are near
/// enough to be meant: one letter in four may be wrong, and two at least
/// where there are more than four.
pub(crate) fn near<'a>(typed: &str, apps: &'a [App]) -> Vec<&'a App> {
    let typed = typed.trim().to_lowercase();
    let length = typed.chars().count();
    let most = match length {
        0..=2 => return Vec::new(),
        3 | 4 => 1,
        _ => (length / 4).max(2),
    };
    let mut near: Vec<(usize, bool, &App)> = apps
        .iter()
        .filter_map(|app| {
            let last = app.id.rsplit('.').next().unwrap_or_default();
            let far = [&app.name, last]
                .iter()
                .map(|name| distance(&typed, &name.to_lowercase()))
                .min()?;
            let theirs = app.remotes.iter().all(|r| r != OWN_REMOTE);
            (far <= most).then_some((far, theirs, app))
        })
        .collect();
    near.sort_by_key(|(far, theirs, _)| (*far, *theirs));
    let best = near.first().map(|(far, ..)| *far);
    near.into_iter()
        .take_while(|(far, ..)| Some(*far) == best)
        .take(3)
        .map(|(.., app)| app)
        .collect()
}

/// How well an app fits what was typed, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fit {
    /// Its id or its whole title
    Named,
    /// Its title begins so
    Begins,
    /// Its title holds every word
    Titled,
    /// Its title, id, keywords and summary hold every word between them
    About,
}

/// What an entry says, gathered while it is read.
#[derive(Default)]
struct Entry {
    app: App,
    /// The name in English, which people type too
    english: String,
    keywords: String,
    /// How near the language of the name and the summary is, 0 for none yet
    name_rank: usize,
    summary_rank: usize,
}

impl Entry {
    /// How it fits `typed`, in lower case; none when a word is nowhere.
    fn fit(&self, typed: &str) -> Option<Fit> {
        let titles = [self.app.name.to_lowercase(), self.english.to_lowercase()];
        let id = self.app.id.to_lowercase();
        if id == typed || titles.iter().any(|t| t == typed) {
            return Some(Fit::Named);
        }
        if titles.iter().any(|t| t.starts_with(typed)) {
            return Some(Fit::Begins);
        }
        let mut words = typed.split_whitespace();
        if titles
            .iter()
            .any(|t| words.clone().all(|word| t.contains(word)))
        {
            return Some(Fit::Titled);
        }
        let said = format!("{} {}", self.keywords, self.app.summary).to_lowercase();
        // A word here fits from its start, or `art` would find `start`.
        let begins = |word: &str| {
            said.split(|c: char| !c.is_alphanumeric())
                .any(|w| w.starts_with(word))
        };
        words
            .all(|word| {
                titles.iter().any(|t| t.contains(word)) || id.contains(word) || begins(word)
            })
            .then_some(Fit::About)
    }
}

/// The field a text belongs to.
#[derive(Clone, Copy, PartialEq)]
enum Field {
    Name(usize),
    Summary(usize),
    Keyword,
    Bundle,
    Licence,
    Website,
}

/// How near `language` is to those the person reads, the first nearest;
/// 1 for none, which is English, and 0 for one they do not read.
fn rank(language: Option<&str>, languages: &[String]) -> usize {
    match language {
        None => 1,
        Some(language) => languages
            .iter()
            .position(|l| l.eq_ignore_ascii_case(language))
            .map_or(0, |at| languages.len() - at + 1),
    }
}

/// The apps of one AppStream catalogue that fit `words`, each with how.
fn read(file: &[u8], words: &str, languages: &[String]) -> Result<Vec<(Fit, App)>> {
    let typed = words.trim().to_lowercase();
    let mut found = Vec::new();
    walk(file, languages, |entry| {
        if let Some(fit) = entry.fit(&typed) {
            found.push((fit, entry.app));
        }
    })?;
    Ok(found)
}

/// The list the image carries (`places::APP_LIST`): the same AppStream
/// text, in English only and with what an answer does not need left out,
/// so [`read`] takes it too. Also how many apps it holds.
pub(crate) fn list(file: &[u8]) -> Result<(String, usize)> {
    let mut xml =
        String::from("<?xml version=\"1.0\"?>\n<components version=\"0.8\" origin=\"flatpak\">\n");
    let mut count = 0;
    walk(file, &["en".to_string()], |entry| {
        count += 1;
        let app = &entry.app;
        xml += &format!(
            "<component type=\"desktop-application\"><name>{}</name><summary>{}</summary>",
            escape(&app.name),
            escape(&app.summary),
        );
        if !entry.keywords.trim().is_empty() {
            xml += &format!(
                "<keywords><keyword>{}</keyword></keywords>",
                escape(entry.keywords.trim())
            );
        }
        xml += &format!(
            "<project_license>{}</project_license><url type=\"homepage\">{}</url><releases><release version=\"{}\"/></releases><bundle type=\"flatpak\">app/{}/stable</bundle></component>\n",
            escape(&app.licence),
            escape(&app.website),
            escape(&app.version),
            escape(&app.id),
        );
    })?;
    xml += "</components>\n";
    Ok((xml, count))
}

/// `text` with the characters XML reads as markup written as their names.
fn escape(text: &str) -> std::borrow::Cow<'_, str> {
    quick_xml::escape::escape(text)
}

/// Each app of one AppStream catalogue, as `each` gets it in the file's
/// order, with what it says in `languages` (the names and summaries of the
/// person's own, then English, which is no tag).
fn walk(file: &[u8], languages: &[String], mut each: impl FnMut(Entry)) -> Result<()> {
    let mut reader = Reader::from_reader(file);
    let mut entry = Entry::default();
    let mut field = None;
    let mut text = String::new();
    // 1 is `components`, 2 a `component`, 3 what it says.
    let mut depth = 0;
    loop {
        match reader.read_event()? {
            Event::Start(tag) => {
                depth += 1;
                let name = tag.local_name();
                field = match (depth, name.as_ref()) {
                    (2, _) => {
                        entry = Entry::default();
                        None
                    }
                    (3, name @ (b"name" | b"summary")) => {
                        let language = tag.try_get_attribute("xml:lang")?;
                        let language = language.as_ref().map(|l| String::from_utf8_lossy(&l.value));
                        match (name, rank(language.as_deref(), languages)) {
                            (_, 0) => None,
                            (b"name", near) => Some(Field::Name(near)),
                            (_, near) => Some(Field::Summary(near)),
                        }
                    }
                    (3, b"bundle") => Some(Field::Bundle),
                    (3, b"project_license") => Some(Field::Licence),
                    (3, b"url") => tag
                        .try_get_attribute("type")?
                        .is_some_and(|kind| kind.value.as_ref() == b"homepage")
                        .then_some(Field::Website),
                    (4, b"keyword") => Some(Field::Keyword),
                    (4, b"release") => {
                        newest(&mut entry, &tag)?;
                        None
                    }
                    // Most of the file, and nothing an answer needs.
                    (3, b"description" | b"screenshots" | b"icon" | b"content_rating") => {
                        let end = tag.to_end();
                        reader.read_to_end(end.name())?;
                        depth -= 1;
                        None
                    }
                    _ => None,
                };
                text.clear();
            }
            Event::Empty(tag) if depth == 3 && tag.local_name().as_ref() == b"release" => {
                newest(&mut entry, &tag)?;
            }
            Event::Text(part) if field.is_some() => text.push_str(&part.decode()?),
            Event::GeneralRef(part) if field.is_some() => text.push_str(&character(&part)?),
            Event::End(_) => {
                match field.take() {
                    Some(Field::Name(near)) => {
                        if near == 1 {
                            entry.english.clone_from(&text);
                        }
                        if near > entry.name_rank {
                            entry.name_rank = near;
                            entry.app.name.clone_from(&text);
                        }
                    }
                    Some(Field::Summary(near)) if near > entry.summary_rank => {
                        entry.summary_rank = near;
                        entry.app.summary.clone_from(&text);
                    }
                    Some(Field::Keyword) => {
                        entry.keywords.push_str(&text);
                        entry.keywords.push(' ');
                    }
                    Some(Field::Licence) => text.trim().clone_into(&mut entry.app.licence),
                    Some(Field::Website) => text.trim().clone_into(&mut entry.app.website),
                    // `app/ID/ARCH/BRANCH`; a runtime or an app's own
                    // extension begins with `runtime/`.
                    Some(Field::Bundle) => {
                        if let Some(id) =
                            text.strip_prefix("app/").and_then(|r| r.split('/').next())
                        {
                            entry.app.id = id.to_string();
                        }
                    }
                    _ => {}
                }
                if depth == 2 && is_flatpak_id(&entry.app.id) {
                    if entry.app.name.is_empty() {
                        entry.app.name.clone_from(&entry.app.id);
                    }
                    each(std::mem::take(&mut entry));
                }
                depth -= 1;
            }
            Event::Eof if depth == 0 => return Ok(()),
            Event::Eof => bail!("the catalogue ends too early"),
            _ => {}
        }
    }
}

/// Takes the version of the first release, which is the newest.
fn newest(entry: &mut Entry, tag: &quick_xml::events::BytesStart) -> Result<()> {
    if entry.app.version.is_empty() {
        if let Some(version) = tag.try_get_attribute("version")? {
            entry.app.version = String::from_utf8_lossy(&version.value).into_owned();
        }
    }
    Ok(())
}

/// What `&amp;` or `&#38;` stands for; one of no meaning is left out.
fn character(part: &BytesRef) -> Result<String> {
    if let Some(char) = part.resolve_char_ref()? {
        return Ok(char.to_string());
    }
    let name = part.decode()?;
    Ok(quick_xml::escape::resolve_predefined_entity(&name)
        .unwrap_or_default()
        .to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"<?xml version="1.0"?>
<components version="0.8" origin="flatpak">
  <component type="desktop-application">
    <id>org.gnome.Calculator.desktop</id>
    <name xml:lang="de">Taschenrechner</name>
    <name>Calculator</name>
    <summary>Do sums &amp; more</summary>
    <description><p>Not an <em>editor</em></p></description>
    <keywords><keyword>arithmetic</keyword><keyword xml:lang="de">Rechnen</keyword></keywords>
    <project_license>GPL-3.0-or-later</project_license>
    <url type="bugtracker">https://a.b/bugs</url><url type="homepage">https://a.b</url>
    <releases><release version="51.1" date="2026-01-01"/><release version="50.0"/></releases>
    <bundle type="flatpak" runtime="r/x86_64/1">app/org.gnome.Calculator/x86_64/stable</bundle>
  </component>
  <component type="desktop-application">
    <id>org.a.Photos</id><name>Darkroom</name><summary>Edit photos from the start</summary>
    <developer><name>Calculator People</name></developer>
    <releases><release version="2"><description><p>x</p></description></release></releases>
    <bundle type="flatpak">app/org.a.Photos/x86_64/stable</bundle>
  </component>
  <component type="desktop-application">
    <id>org.b.Calc</id><name>Calculator Plus</name><summary/>
    <bundle type="flatpak">app/org.b.Calc/x86_64/stable</bundle>
  </component>
  <component type="runtime">
    <id>org.gnome.Platform</id><name>Calculator libraries</name>
    <bundle type="flatpak">runtime/org.gnome.Platform/x86_64/51</bundle>
  </component>
</components>"#;

    fn ids(words: &str, languages: &[&str]) -> Vec<(Fit, String)> {
        let languages: Vec<String> = languages.iter().map(|l| l.to_string()).collect();
        read(FILE.as_bytes(), words, &languages)
            .unwrap()
            .into_iter()
            .map(|(fit, app)| (fit, app.id))
            .collect()
    }

    #[test]
    fn an_entry_reads_with_its_newest_version_and_its_own_words() {
        let apps = read(FILE.as_bytes(), "org.gnome.calculator", &[]).unwrap();
        assert_eq!(apps.len(), 1);
        let (fit, app) = &apps[0];
        assert_eq!(*fit, Fit::Named);
        assert_eq!(app.id, "org.gnome.Calculator");
        assert_eq!(app.name, "Calculator");
        assert_eq!(app.version, "51.1");
        assert_eq!(app.summary, "Do sums & more");
        assert_eq!(app.licence, "GPL-3.0-or-later");
        assert_eq!(app.website, "https://a.b");
        // In the person's language where it has one, and found by both.
        let german = ["de-AT".to_string(), "de".to_string()];
        for typed in ["taschenrechner", "calculator"] {
            let apps = read(FILE.as_bytes(), typed, &german).unwrap();
            assert_eq!(apps[0].1.name, "Taschenrechner", "{typed}");
            assert_eq!(apps[0].1.summary, "Do sums & more");
        }
    }

    #[test]
    fn words_find_an_app_by_title_keyword_and_summary_and_no_runtime() {
        let gnome = "org.gnome.Calculator".to_string();
        let plus = "org.b.Calc".to_string();
        let photos = "org.a.Photos".to_string();
        // A developer's name is not the app's, and a runtime is no app.
        assert_eq!(
            ids("Calculator", &[]),
            [(Fit::Named, gnome.clone()), (Fit::Begins, plus.clone())]
        );
        assert_eq!(ids("plus", &[]), [(Fit::Titled, plus)]);
        assert_eq!(ids("photo edit", &[]), [(Fit::About, photos)]);
        assert_eq!(ids("arith", &[]), [(Fit::About, gnome)]);
        // The middle of a word, a description and a missing word do not fit.
        for none in ["tart", "editor", "photo calculator"] {
            assert!(ids(none, &[]).is_empty(), "{none}");
        }
    }

    #[test]
    fn a_typing_mistake_finds_the_app_that_was_meant() {
        // No words give every app, and still no runtime.
        assert_eq!(ids("", &[]).len(), 3);
        let apps: Vec<App> = [
            ("org.mozilla.firefox", "Firefox"),
            ("io.mpv.Mpv", "mpv Media Player"),
            ("org.gnome.TextEditor", "Text Editor"),
            ("org.sugarlabs.Calculate", "Calculate"),
            ("org.gnome.Calculator", "Calculator"),
        ]
        .map(|(id, name)| {
            let from = match name {
                "Calculator" => OWN_REMOTE,
                _ => FLATHUB,
            };
            App {
                id: id.into(),
                name: name.into(),
                remotes: vec![from.into()],
                ..App::default()
            }
        })
        .into();
        let meant = |typed: &str| -> Vec<&str> {
            near(typed, &apps).iter().map(|a| a.name.as_str()).collect()
        };
        assert_eq!(meant("firefx"), ["Firefox"]);
        assert_eq!(meant("Fierfox"), ["Firefox"]);
        assert_eq!(meant("text editer"), ["Text Editor"]);
        assert_eq!(meant("mpw"), ["mpv Media Player"]);
        // As near as each other, ours first.
        assert_eq!(meant("calculatr"), ["Calculator", "Calculate"]);
        // Too short or too far to say.
        for none in ["mp", "vlc", "gimp", "photo", "firewall"] {
            assert!(meant(none).is_empty(), "{none}");
        }
    }

    #[test]
    fn a_file_cut_short_is_no_catalogue() {
        assert!(read(&FILE.as_bytes()[..900], "calculator", &[]).is_err());
    }

    #[test]
    fn an_app_two_stores_have_is_one_with_the_first_store_first() {
        let mut found = Vec::new();
        for remote in ["edel", "flathub"] {
            for (fit, app) in read(FILE.as_bytes(), "calculator", &[]).unwrap() {
                add(&mut found, fit, app, remote);
            }
        }
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].1.remotes, ["edel", "flathub"]);
    }
}

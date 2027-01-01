//! The search: what a person looks for, and the walk through the folders
//! that finds it. Names come first, as they take a moment only; then, where
//! it was asked for, the words inside the files.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering as Seen};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use edel::i18n::tr;
use memchr::memmem::Finder;
use serde::{Deserialize, Serialize};

use crate::folder::{Entry, Facts, News, Wake, facts};
use crate::kinds::Kind;
use crate::tags::Tag;
use crate::twice;

/// The most a search finds.
pub const MOST: usize = 5000;
/// Finds are told this often, not each on its own.
const OFTEN: Duration = Duration::from_millis(120);
/// How much of one file is read for its words.
const DEEP: u64 = 64 << 20;
const PIECE: usize = 256 << 10;

/// A few kinds a person thinks of as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Group {
    Folders,
    Documents,
    Pictures,
    Videos,
    Music,
    Archives,
    Code,
}

impl Group {
    pub const ALL: [Group; 7] = [
        Group::Folders,
        Group::Documents,
        Group::Pictures,
        Group::Videos,
        Group::Music,
        Group::Archives,
        Group::Code,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Group::Folders => tr("Folders"),
            Group::Documents => tr("Documents"),
            Group::Pictures => tr("Pictures"),
            Group::Videos => tr("Videos"),
            Group::Music => tr("Music"),
            Group::Archives => tr("Archives"),
            Group::Code => tr("Code"),
        }
    }

    fn has(self, kind: Kind) -> bool {
        match self {
            Group::Folders => kind == Kind::Folder,
            Group::Documents => matches!(
                kind,
                Kind::Document | Kind::Sheet | Kind::Slides | Kind::Text
            ),
            Group::Pictures => kind == Kind::Picture,
            Group::Videos => kind == Kind::Video,
            Group::Music => kind == Kind::Sound,
            Group::Archives => kind == Kind::Archive,
            Group::Code => matches!(kind, Kind::Code | Kind::Web),
        }
    }
}

/// When a file changed last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Age {
    Today,
    Week,
    Month,
    Year,
    Older,
}

impl Age {
    pub const ALL: [Age; 5] = [Age::Today, Age::Week, Age::Month, Age::Year, Age::Older];

    pub fn words(self) -> &'static str {
        match self {
            Age::Today => tr("Today"),
            Age::Week => tr("Last 7 days"),
            Age::Month => tr("Last 30 days"),
            Age::Year => tr("Last 12 months"),
            Age::Older => tr("Older than a year"),
        }
    }

    /// The seconds since 1970 it lies between.
    fn span(self) -> Range<i64> {
        let now = jiff::Zoned::now();
        let days = |days: i64| {
            let day = now.date().saturating_sub(jiff::Span::new().days(days));
            let start = day.to_zoned(now.time_zone().clone());
            start.map_or(i64::MIN, |at| at.timestamp().as_second())
        };
        match self {
            Age::Today => days(0)..i64::MAX,
            Age::Week => days(6)..i64::MAX,
            Age::Month => days(29)..i64::MAX,
            Age::Year => days(364)..i64::MAX,
            Age::Older => i64::MIN..days(364),
        }
    }
}

/// How big a file is; a folder has no size here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Big {
    Small,
    Middle,
    Large,
    Huge,
}

impl Big {
    pub const ALL: [Big; 4] = [Big::Small, Big::Middle, Big::Large, Big::Huge];

    pub fn words(self) -> &'static str {
        match self {
            Big::Small => tr("Under 1 MB"),
            Big::Middle => tr("1 to 100 MB"),
            Big::Large => tr("Over 100 MB"),
            Big::Huge => tr("Over 1 GB"),
        }
    }

    fn span(self) -> Range<u64> {
        const MB: u64 = 1_000_000;
        match self {
            Big::Small => 0..MB,
            Big::Middle => MB..100 * MB + 1,
            Big::Large => 100 * MB + 1..u64::MAX,
            Big::Huge => 1000 * MB + 1..u64::MAX,
        }
    }
}

/// Where it looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reach {
    /// The open folder and every folder in it.
    #[default]
    Inside,
    /// The open folder alone.
    Only,
    /// Everything a person has.
    Home,
}

/// What a person looks for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Want {
    pub words: String,
    pub reach: Reach,
    pub group: Option<Group>,
    pub age: Option<Age>,
    pub big: Option<Big>,
    pub tag: Option<Tag>,
    /// The words may stand in the file too, not in its name alone.
    pub inside: bool,
    /// Only files that are there twice, whatever their names.
    pub twice: bool,
}

impl Want {
    /// Whether anything is looked for yet.
    pub fn any(&self) -> bool {
        !self.words.trim().is_empty()
            || self.group.is_some()
            || self.age.is_some()
            || self.big.is_some()
            || self.tag.is_some()
            || self.twice
    }

    /// What a search is called until a person names it.
    pub fn name(&self) -> String {
        let words = Some(self.words.trim()).filter(|words| !words.is_empty());
        let all = [
            words,
            self.group.map(Group::words),
            self.age.map(Age::words),
            self.big.map(Big::words),
            self.tag.map(Tag::words),
            self.twice.then(|| tr("There twice")),
        ];
        all.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }

    fn each(&self) -> Vec<String> {
        self.words
            .to_lowercase()
            .split_whitespace()
            .map(str::to_owned)
            .collect()
    }

    /// Where the words stand in `name`, first to last, none over another.
    pub fn marks(&self, name: &str) -> Vec<Range<usize>> {
        let low = name.to_lowercase();
        // A few letters get longer when small; then nothing would fit.
        if low.len() != name.len() {
            return Vec::new();
        }
        let words = self.each();
        let mut all: Vec<_> = words
            .iter()
            .filter_map(|word| low.find(word).map(|at| at..at + word.len()))
            .filter(|one| name.is_char_boundary(one.start) && name.is_char_boundary(one.end))
            .collect();
        all.sort_by_key(|one| (one.start, one.end));
        let mut out: Vec<Range<usize>> = Vec::new();
        for one in all {
            match out.last_mut() {
                Some(last) if one.start <= last.end => last.end = last.end.max(one.end),
                _ => out.push(one),
            }
        }
        out
    }
}

/// Tells what was found, now and then.
struct Tell {
    number: u64,
    out: Sender<News>,
    wake: Wake,
    found: Vec<Entry>,
    total: usize,
    told: Instant,
}

impl Tell {
    fn add(&mut self, entry: Entry) {
        self.found.push(entry);
        self.total += 1;
        self.now_and_then();
    }

    fn now_and_then(&mut self) {
        if !self.found.is_empty() && self.told.elapsed() > OFTEN {
            self.say(false);
            self.told = Instant::now();
        }
    }

    fn say(&mut self, last: bool) {
        let found = std::mem::take(&mut self.found);
        let _ = self.out.send(News::Found(self.number, found, last));
        (self.wake)();
    }
}

/// Finds what `want` asks for from the folder `at` on, until `stop`. Links
/// are not followed, so a loop of them ends. What it finds is named by its
/// path from `at`, or by its whole path where it looks through the home.
pub fn search(
    number: u64,
    at: PathBuf,
    want: Want,
    hidden: bool,
    stop: Arc<AtomicBool>,
    out: Sender<News>,
    wake: Wake,
) {
    std::thread::spawn(move || {
        let mut tell = Tell {
            number,
            out,
            wake,
            found: Vec::new(),
            total: 0,
            told: Instant::now(),
        };
        let start = match want.reach {
            Reach::Home => crate::places::home(),
            _ => PathBuf::new(),
        };
        let words = want.each();
        let (ages, sizes) = (want.age.map(Age::span), want.big.map(Big::span));
        let fits = |kind: Kind, facts: Option<Facts>| {
            let age = |span: &Range<i64>| facts.is_some_and(|one| span.contains(&one.changed));
            let size = |span: &Range<u64>| {
                kind != Kind::Folder && facts.is_some_and(|one| span.contains(&one.size))
            };
            want.group.is_none_or(|group| group.has(kind))
                && ages.as_ref().is_none_or(age)
                && sizes.as_ref().is_none_or(size)
                && want
                    .tag
                    .is_none_or(|tag| facts.is_some_and(|one| one.tags.has(tag)))
        };
        // The words in a file say nothing about its twin.
        let deep = want.inside && !want.twice;
        let mut later = Vec::new();
        let mut left = VecDeque::from([start]);
        while let Some(inside) = left.pop_front() {
            if tell.total >= MOST {
                break;
            }
            let Ok(all) = std::fs::read_dir(at.join(&inside)) else {
                continue;
            };
            for one in all.flatten() {
                if stop.load(Seen::Relaxed) {
                    return;
                }
                let name = one.file_name();
                let shown = name.to_string_lossy();
                if !hidden && shown.starts_with('.') {
                    continue;
                }
                let what = one.file_type().ok();
                let folder = what.is_some_and(|what| what.is_dir());
                let path = inside.join(&name);
                if folder && want.reach != Reach::Only {
                    left.push_back(path.clone());
                }
                let low = shown.to_lowercase();
                let named = words.iter().all(|word| low.contains(word));
                // Only a real file is read: a pipe would never end.
                let file = what.is_some_and(|what| what.is_file());
                if !named && !(deep && file) {
                    continue;
                }
                let mut entry = Entry::of(path.into_os_string(), folder);
                if !named && !has_words(entry.kind) {
                    continue;
                }
                entry.facts = facts(&one.path());
                if !fits(entry.kind, entry.facts) {
                    continue;
                }
                match named && !want.twice {
                    _ if want.twice && !file => {}
                    true => tell.add(entry),
                    false => later.push(entry),
                }
            }
            tell.now_and_then();
        }
        if want.twice {
            let mut number = 0;
            twice::find(&at, later, &stop, |set| {
                number += 1;
                for mut one in set {
                    one.set = number;
                    tell.add(one);
                }
                tell.total < MOST
            });
        } else if tell.total < MOST {
            read_all(&at, later, &words, &stop, &mut tell);
        }
        if !stop.load(Seen::Relaxed) {
            tell.say(true);
        }
    });
}

/// Looks for the words in the files themselves, a few files at a time.
fn read_all(at: &Path, files: Vec<Entry>, words: &[String], stop: &AtomicBool, tell: &mut Tell) {
    if files.is_empty() {
        return;
    }
    let many = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let next = AtomicUsize::new(0);
    let tell = Mutex::new(tell);
    std::thread::scope(|scope| {
        for _ in 0..many {
            scope.spawn(|| {
                while let Some(one) = files.get(next.fetch_add(1, Seen::Relaxed)) {
                    if stop.load(Seen::Relaxed) {
                        return;
                    }
                    if !holds(&at.join(&one.name), words, stop) {
                        continue;
                    }
                    let mut tell = tell.lock().unwrap_or_else(PoisonError::into_inner);
                    if tell.total >= MOST {
                        return;
                    }
                    tell.add(one.clone());
                }
            });
        }
    });
}

/// Whether files of this kind have words that can be read.
fn has_words(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::Folder | Kind::Picture | Kind::Video | Kind::Sound | Kind::Archive | Kind::Font
    )
}

/// The text's place in an office document, which is a zip file.
fn packed(path: &Path) -> Option<&'static [&'static str]> {
    let end = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match &end[..] {
        "odt" | "ods" | "odp" => &["content.xml"],
        "docx" => &["word/document.xml"],
        "xlsx" => &["xl/sharedStrings.xml"],
        "pptx" => &["ppt/slides/*.xml"],
        "epub" => &["*.xhtml", "*.html", "*.htm"],
        _ => return None,
    })
}

/// Whether the words of this file are to be taken out of an archive.
pub fn is_packed(path: &Path) -> bool {
    packed(path).is_some()
}

/// The first words of an office document, about `most` bytes, a line for
/// each of its paragraphs.
pub fn start_of(path: &Path, most: u64) -> Option<String> {
    let mut tool = unpack(path, packed(path)?)?;
    let mut text = tool.0.stdout.take()?.take(DEEP);
    let mut unmark = Unmark {
        between: b'\n',
        ..Unmark::default()
    };
    let (mut out, mut read) = (Vec::new(), vec![0; PIECE]);
    while (out.len() as u64) < most {
        match text.read(&mut read) {
            Ok(0) | Err(_) => break,
            Ok(n) => unmark.add(&read[..n], &mut out),
        }
    }
    out.truncate(most as usize);
    let mut text = String::from_utf8_lossy(&out)
        .trim_end_matches('\u{fffd}')
        .to_owned();
    for (code, letter) in [
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&amp;", "&"),
    ] {
        text = text.replace(code, letter);
    }
    let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    Some(lines.collect::<Vec<_>>().join("\n"))
}

/// Ended with the search, wherever it is.
struct Tool(Child);

impl Drop for Tool {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Writes these parts of an archive to its output.
fn unpack(path: &Path, parts: &[&str]) -> Option<Tool> {
    // Away from any terminal, where it would ask for a password.
    let mut tool = Command::new("setsid");
    tool.args([crate::pack::TOOL, "-xOf"]).arg(path).args(parts);
    tool.stdin(Stdio::null()).stderr(Stdio::null());
    Some(Tool(tool.stdout(Stdio::piped()).spawn().ok()?))
}

fn holds(path: &Path, words: &[String], stop: &AtomicBool) -> bool {
    let Some(parts) = packed(path) else {
        let file = std::fs::File::open(path);
        return file.is_ok_and(|file| stands_in(file.take(DEEP), words, false, stop));
    };
    let Some(mut tool) = unpack(path, parts) else {
        return false;
    };
    let text = tool.0.stdout.take();
    text.is_some_and(|text| stands_in(text.take(DEEP), words, true, stop))
}

/// Whether every word stands somewhere in the text, however it is written.
fn stands_in(mut text: impl Read, words: &[String], marked: bool, stop: &AtomicBool) -> bool {
    let mut left: Vec<Finder> = words.iter().map(Finder::new).collect();
    // What the next piece begins with again, so no word is cut in two.
    let keep = words.iter().map(String::len).max().unwrap_or(0) * 4 + 8;
    let plain = words.iter().all(|word| word.is_ascii());
    let mut unmark = Unmark::default();
    let (mut piece, mut read) = (Vec::with_capacity(PIECE + keep), vec![0; PIECE]);
    let mut first = true;
    loop {
        let n = match text.read(&mut read) {
            Ok(0) | Err(_) => return false,
            Ok(n) => n,
        };
        // A text has no zeros in it.
        if stop.load(Seen::Relaxed) || (first && !marked && read[..n].contains(&0)) {
            return false;
        }
        first = false;
        match marked {
            true => unmark.add(&read[..n], &mut piece),
            false => piece.extend_from_slice(&read[..n]),
        }
        let low = match plain {
            true => piece.to_ascii_lowercase(),
            false => String::from_utf8_lossy(&piece).to_lowercase().into_bytes(),
        };
        left.retain(|word| word.find(&low).is_none());
        if left.is_empty() {
            return true;
        }
        piece.drain(..piece.len().saturating_sub(keep));
    }
}

/// Takes the marks out of XML, as a word may have one in its middle.
struct Unmark {
    /// What stands between two paragraphs.
    between: u8,
    /// The mark one is in.
    mark: Option<Vec<u8>>,
}

impl Default for Unmark {
    fn default() -> Unmark {
        Unmark {
            between: b' ',
            mark: None,
        }
    }
}

impl Unmark {
    fn add(&mut self, text: &[u8], out: &mut Vec<u8>) {
        for byte in text {
            match (&mut self.mark, byte) {
                (None, b'<') => self.mark = Some(Vec::new()),
                (None, _) => out.push(*byte),
                (Some(mark), b'>') => {
                    // Paragraphs, cells, tabs and line ends part words.
                    let name = mark.split(|b| *b == b' ').next().unwrap_or(mark);
                    let name = name.rsplit(|b| *b == b':').next().unwrap_or(name);
                    let name = name.strip_suffix(b"/").unwrap_or(name);
                    let name = name.strip_prefix(b"/").unwrap_or(name);
                    let parts: [&[u8]; 13] = [
                        b"p",
                        b"h",
                        b"s",
                        b"tab",
                        b"br",
                        b"line-break",
                        b"si",
                        b"li",
                        b"td",
                        b"div",
                        b"h1",
                        b"h2",
                        b"h3",
                    ];
                    if parts.contains(&name) {
                        out.push(self.between);
                    }
                    self.mark = None;
                }
                (Some(mark), _) if mark.len() < 24 => mark.push(*byte),
                _ => {}
            }
        }
    }
}

/// Where a find lies, as a person says it: from the folder searched, or
/// from the home.
pub fn lies_in(name: &OsStr) -> String {
    let Some(folder) = Path::new(name).parent() else {
        return String::new();
    };
    let folder = match folder.strip_prefix(crate::places::home()) {
        Ok(inside) => Path::new(tr("Home")).join(inside),
        Err(_) => folder.to_path_buf(),
    };
    let steps = folder.iter().map(|step| step.to_string_lossy());
    steps.collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Place {
        fn new(name: &str) -> Place {
            let id = std::process::id();
            let at = std::env::temp_dir().join(format!("edel-files-seek-{name}-{id}"));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(at.join("a/b")).unwrap();
            Place(at)
        }

        fn put(&self, name: &str, holds: impl AsRef<[u8]>) {
            std::fs::write(self.0.join(name), holds).unwrap();
        }

        fn find(&self, want: Want) -> Vec<String> {
            let (out, news) = std::sync::mpsc::channel();
            let (at, stop) = (self.0.clone(), Arc::default());
            search(1, at, want, false, stop, out, Arc::new(|| {}));
            let mut found = Vec::new();
            while let Ok(News::Found(1, more, last)) = news.recv() {
                let names = more.into_iter().map(|one| one.name);
                found.extend(names.map(|name| name.into_string().unwrap()));
                if last {
                    break;
                }
            }
            found.sort();
            found
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn words(words: &str) -> Want {
        Want {
            words: words.into(),
            ..Want::default()
        }
    }

    #[test]
    fn names_are_found_in_folders_inside_and_never_through_links() {
        let place = Place::new("names");
        place.put("a/b/Rose garden.txt", "x");
        place.put("a/tulip", "rose");
        std::os::unix::fs::symlink(&place.0, place.0.join("a/loop")).unwrap();
        assert_eq!(place.find(words("rose")), ["a/b/Rose garden.txt"]);
        // Each word, in any order.
        assert_eq!(place.find(words("garden ro")), ["a/b/Rose garden.txt"]);
        let only = Want {
            reach: Reach::Only,
            ..words("rose")
        };
        assert!(place.find(only).is_empty());
    }

    #[test]
    fn kind_date_and_size_narrow_it_without_any_word() {
        let place = Place::new("filters");
        place.put("a/new.jpg", "x");
        place.put("a/old.jpg", "x");
        place.put("a/big.txt", vec![b'x'; 1_500_000]);
        let old = std::fs::File::options()
            .write(true)
            .open(place.0.join("a/old.jpg"))
            .unwrap();
        let long_ago = std::time::SystemTime::now() - Duration::from_secs(500 * 86400);
        old.set_modified(long_ago).unwrap();
        let mut want = Want {
            group: Some(Group::Pictures),
            ..Want::default()
        };
        assert_eq!(place.find(want.clone()), ["a/new.jpg", "a/old.jpg"]);
        want.age = Some(Age::Today);
        assert_eq!(place.find(want.clone()), ["a/new.jpg"]);
        want.age = Some(Age::Older);
        assert_eq!(place.find(want.clone()), ["a/old.jpg"]);
        want = Want {
            big: Some(Big::Middle),
            ..Want::default()
        };
        assert_eq!(place.find(want), ["a/big.txt"]);
    }

    #[test]
    fn words_inside_are_found_however_they_are_written() {
        let place = Place::new("inside");
        place.put("a/letter.txt", "Dear all,\nthe Garden opens on MONDAY.");
        place.put("a/other.txt", "The garden is closed.");
        place.put("a/ДОМ.md", "Привет, САД");
        place.put("a/program", b"\0garden monday");
        place.put("a/picture.jpg", "garden monday");
        // Over the end of a piece.
        let mut long = vec![b' '; PIECE - 3];
        long.extend_from_slice(b"garden monday");
        place.put("a/b/long.log", long);
        let status = Command::new("mkfifo").arg(place.0.join("a/pipe")).status();
        assert!(status.unwrap().success());
        let inside = |text: &str| Want {
            inside: true,
            ..words(text)
        };
        let found = place.find(inside("monday garden"));
        assert_eq!(found, ["a/b/long.log", "a/letter.txt"]);
        assert_eq!(place.find(inside("сад")), ["a/ДОМ.md"]);
        assert!(place.find(words("monday")).is_empty());
    }

    #[test]
    fn words_in_office_documents_are_found_across_their_marks() {
        if !crate::pack::there() {
            eprintln!("bsdtar is not here");
            return;
        }
        let place = Place::new("office");
        place.put(
            "content.xml",
            "<office:text><text:p>Gar<text:span a='1'>den</text:span></text:p>\
             <text:p>party</text:p></office:text>",
        );
        let made = Command::new(crate::pack::TOOL)
            .args(["--format", "zip", "-cf", "a/plan.odt", "content.xml"])
            .current_dir(&place.0)
            .status();
        assert!(made.unwrap().success());
        std::fs::remove_file(place.0.join("content.xml")).unwrap();
        place.put("a/broken.docx", "not a zip");
        let inside = |text: &str| Want {
            inside: true,
            ..words(text)
        };
        assert_eq!(place.find(inside("garden party")), ["a/plan.odt"]);
        let start = start_of(&place.0.join("a/plan.odt"), 4096);
        assert_eq!(start.as_deref(), Some("Garden\nparty"));
        // Two paragraphs are not one word, and marks are not words.
        assert!(place.find(inside("gardenparty")).is_empty());
        assert!(place.find(inside("span")).is_empty());
    }

    #[test]
    fn the_words_are_marked_in_a_name() {
        let marks = |text: &str, name: &str| {
            let all = words(text).marks(name).into_iter();
            all.map(|one| name[one].to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(marks("lake", "Frozen Lake.jpg"), ["Lake"]);
        assert_eq!(marks("oze en froz", "Frozen Lake.jpg"), ["Frozen"]);
        assert_eq!(marks("la fr", "Frozen Lake.jpg"), ["Fr", "La"]);
        assert!(marks("", "Frozen").is_empty());
        assert!(marks("i", "İ").is_empty());
    }
}

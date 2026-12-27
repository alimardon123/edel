//! What is offered while a person types: the rest of a command they typed
//! before, or else of a file's or folder's name.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// The end of the history file that is read, bytes: thousands of commands.
const READ: u64 = 256 * 1024;

/// The commands of before, oldest first.
#[derive(Debug, Default)]
pub struct Past(Vec<String>);

impl Past {
    /// What bash kept from the shells before this one; nothing where it
    /// keeps nothing.
    pub fn read(file: &Path) -> Past {
        let mut past = Past::default();
        let Ok(mut file) = std::fs::File::open(file) else {
            return past;
        };
        let long = file.metadata().map_or(0, |about| about.len());
        let from = long.saturating_sub(READ);
        let mut bytes = Vec::new();
        if file.seek(SeekFrom::Start(from)).is_err()
            || file.take(READ).read_to_end(&mut bytes).is_err()
        {
            return past;
        }
        // The first line may be cut where the reading began.
        let text = String::from_utf8_lossy(&bytes);
        for line in text.lines().skip(usize::from(from > 0)) {
            past.add(line);
        }
        past
    }

    /// Remembers a command. One typed after a space is not to be kept, as in
    /// the shell itself, and a `#` line is the history's time or a comment.
    pub fn add(&mut self, line: &str) {
        let line = line.trim_end();
        let odd =
            line.is_empty() || line.starts_with([' ', '#']) || line.contains(char::is_control);
        if !odd && self.0.last().is_none_or(|last| last != line) {
            self.0.push(line.to_string());
        }
    }

    /// What is left to type of the newest command that begins with `typed`
    /// and that `fits` says yes to, given the whole of it.
    pub fn rest(&self, typed: &str, fits: impl Fn(&str) -> bool) -> Option<&str> {
        if typed.trim().is_empty() || typed.starts_with(' ') {
            return None;
        }
        let begins = |line: &&String| line.len() > typed.len() && line.starts_with(typed);
        let mut lines = self.0.iter().rev().filter(begins);
        lines.find(|line| fits(line))?.strip_prefix(typed)
    }
}

/// The name a person is typing: the folder it lies in and how it begins.
#[derive(Debug, PartialEq)]
pub struct Name {
    pub folder: PathBuf,
    pub start: String,
    /// After `cd`, where a file is of no use.
    only_folders: bool,
}

/// The last word of `typed` as a name of something in `here`, where it can
/// be one: not an option and nothing in quotes. With nothing typed of it yet
/// it is one after `cd` alone.
pub fn name(typed: &str, here: &Path, home: &Path) -> Option<Name> {
    let (before, word) = typed.rsplit_once(' ').unwrap_or(("", typed));
    let only_folders = before.trim() == "cd";
    // The first word is a program, which only a path can name here.
    let program = before.trim().is_empty() && !word.contains('/');
    if program || word.starts_with('-') || !word.chars().all(plain) {
        return None;
    }
    if word.is_empty() && !only_folders {
        return None;
    }
    let (folder, start) = match word.rsplit_once('/') {
        Some((folder, start)) => (format!("{folder}/"), start),
        None => (String::new(), word),
    };
    let folder = match folder.strip_prefix('~') {
        Some(rest) => home.join(rest.strip_prefix('/')?),
        None => here.join(&folder),
    };
    Some(Name {
        folder,
        start: start.into(),
        only_folders,
    })
}

/// Whether a letter means only itself to a shell, within a path.
pub fn plain(c: char) -> bool {
    c.is_alphanumeric() || "/._-+,:@%~".contains(c)
}

/// The most names of a folder that are looked at.
const NAMES: usize = 5000;

/// What lies in one folder. It is read beside the window, so that a disk
/// that does not answer stops nothing but the offers.
#[derive(Debug)]
pub struct Folder {
    of: PathBuf,
    /// Each with whether it is a folder, in the order of the alphabet.
    names: Vec<(String, bool)>,
    coming: Option<Receiver<Vec<(String, bool)>>>,
}

impl Folder {
    /// Starts reading; `done` is called once it can be asked.
    pub fn read(of: &Path, done: impl FnOnce() + Send + 'static) -> Folder {
        let (send, coming) = channel();
        let folder = of.to_path_buf();
        let read = move || {
            let _ = send.send(names(&folder));
            done();
        };
        // Where no thread can be had, nothing is offered.
        let _ = std::thread::Builder::new().name("names".into()).spawn(read);
        Folder {
            of: of.into(),
            names: Vec::new(),
            coming: Some(coming),
        }
    }

    pub fn is(&self, of: &Path) -> bool {
        self.of == of
    }

    /// Whether the names came since this was last asked.
    pub fn came(&mut self) -> bool {
        let names = self.coming.as_ref().and_then(|from| from.try_recv().ok());
        let Some(names) = names else {
            return false;
        };
        (self.names, self.coming) = (names, None);
        true
    }

    /// Whether it is still being read.
    pub fn waits(&self) -> bool {
        self.coming.is_some()
    }

    /// Whether this line makes sense for a person who is in this folder: a
    /// `cd` to a folder that is not there does not.
    pub fn fits(&self, line: &str) -> bool {
        let Some(to) = line.strip_prefix("cd ").map(str::trim) else {
            return true;
        };
        let elsewhere = to.starts_with(['/', '~', '.', '-']) || !to.chars().all(plain);
        let first = to.split('/').next();
        elsewhere
            || self
                .names
                .iter()
                .any(|(is, folder)| *folder && Some(is.as_str()) == first)
    }

    /// What is left to type of the first name that begins so, as a shell
    /// reads it. A hidden one is offered only to who types its dot.
    pub fn rest(&self, name: &Name) -> Option<String> {
        let (word, folder) = self.names.iter().find(|(is, folder)| {
            is.len() > name.start.len()
                && is.starts_with(&name.start)
                && (*folder || !name.only_folders)
                && (!is.starts_with('.') || name.start.starts_with('.'))
        })?;
        let mut rest = String::new();
        for c in word[name.start.len()..].chars() {
            if !plain(c) {
                rest.push('\\');
            }
            rest.push(c);
        }
        if *folder {
            rest.push('/');
        }
        Some(rest)
    }
}

fn names(folder: &Path) -> Vec<(String, bool)> {
    let Ok(all) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let named = |entry: std::fs::DirEntry| {
        let name = entry.file_name().into_string().ok()?;
        // A name with a key such as Enter in it could run a command.
        let odd = name.contains(char::is_control);
        (!odd).then(|| (name, entry.path().is_dir()))
    };
    let mut names: Vec<_> = all.flatten().take(NAMES).filter_map(named).collect();
    names.sort_by_cached_key(|(name, _)| name.to_lowercase());
    names
}

/// Whether these bytes are the right arrow or End alone, the keys that take
/// what is offered; at the end of a line they do nothing else.
pub fn takes(sent: &[u8]) -> bool {
    matches!(sent, b"\x1b[C" | b"\x1bOC" | b"\x1b[F" | b"\x1bOF")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_command_that_begins_so_is_offered() {
        let mut past = Past::default();
        for line in ["git status", "git stash", "ls", "git push", "ls"] {
            past.add(line);
        }
        assert_eq!(past.rest("git st", |_| true), Some("ash"));
        assert_eq!(past.rest("git sta", |_| true), Some("sh"));
        assert_eq!(past.rest("git stat", |_| true), Some("us"));
        assert_eq!(past.rest("g", |_| true), Some("it push"));
        assert_eq!(past.rest("ls", |_| true), None);
        assert_eq!(past.rest("cargo", |_| true), None);
    }

    #[test]
    fn nothing_is_offered_for_nothing_and_a_secret_is_not_kept() {
        let mut past = Past::default();
        for line in [" secret", "#1735257600", "", "bell\x07"] {
            past.add(line);
        }
        assert!(past.0.is_empty());
        past.add("ls -l");
        assert_eq!(past.rest("", |_| true), None);
        assert_eq!(past.rest(" ls", |_| true), None);
    }

    #[test]
    fn only_the_end_of_a_long_history_is_read_and_no_cut_line() {
        let file = std::env::temp_dir().join(format!("edel-past-{}", std::process::id()));
        let long: String = (0..40_000).map(|n| format!("echo {n}\n")).collect();
        std::fs::write(&file, &long).unwrap();
        let past = Past::read(&file);
        std::fs::remove_file(&file).unwrap();
        assert!(past.0.len() < 40_000);
        assert!(past.0.iter().all(|line| line.starts_with("echo ")));
        assert_eq!(past.rest("echo 3999", |_| true), Some("9"));
        assert!(Past::read(&file).0.is_empty());
    }

    #[test]
    fn only_a_bare_key_takes_it() {
        assert!(takes(b"\x1b[C") && takes(b"\x1bOF"));
        assert!(!takes(b"\x1b[1;5C") && !takes(b"l\x1b[C") && !takes(b""));
    }

    #[test]
    fn the_name_being_typed_is_found_in_its_folder() {
        let at = |typed: &str| {
            let name = name(typed, Path::new("/work"), Path::new("/home/ann"))?;
            Some((name.folder.display().to_string(), name.start))
        };
        let is = |folder: &str, start: &str| Some((folder.to_string(), start.to_string()));
        assert_eq!(at("cat no"), is("/work/", "no"));
        assert_eq!(at("cat a/b/no"), is("/work/a/b/", "no"));
        assert_eq!(at("cd ~/Pro"), is("/home/ann/", "Pro"));
        assert_eq!(at("cd /et"), is("/", "et"));
        assert_eq!(at("./ru"), is("/work/./", "ru"));
        assert_eq!(at("cd "), is("/work/", ""));
        for none in [
            "ca",
            "cat ",
            "ls -l",
            "cat 'no",
            "cat $HO",
            "cat ~ann/x",
            "",
        ] {
            assert_eq!(at(none), None, "{none}");
        }
    }

    #[test]
    fn a_name_is_offered_as_the_shell_reads_it() {
        let top = std::env::temp_dir().join(format!("edel-names-{}", std::process::id()));
        std::fs::create_dir_all(top.join("Pictures of may")).unwrap();
        for file in ["Plan.txt", ".hidden", "Pic\nreboot"] {
            std::fs::write(top.join(file), "").unwrap();
        }
        let (send, done) = channel();
        let mut folder = Folder::read(&top, move || send.send(()).unwrap());
        done.recv().unwrap();
        assert!(folder.came() && !folder.came() && !folder.waits());
        std::fs::remove_dir_all(&top).unwrap();
        let rest = |typed: &str| folder.rest(&name(typed, &top, &top).unwrap());
        assert_eq!(rest("ls P").as_deref(), Some("ictures\\ of\\ may/"));
        assert_eq!(rest("cat Pl").as_deref(), Some("an.txt"));
        assert_eq!(rest("cd Pl"), None, "a file is no place to go");
        assert_eq!(rest("cat .").as_deref(), Some("hidden"));
        assert_eq!(rest("cd ").as_deref(), Some("Pictures\\ of\\ may/"));
        assert_eq!(rest("cat x"), None);
        assert!(folder.fits("cd /etc") && folder.fits("ls gone"));
        assert!(!folder.fits("cd gone/x"));
    }
}

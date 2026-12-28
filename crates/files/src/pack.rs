//! Zip files and their like, read and written by libarchive's `bsdtar`: it
//! knows every usual kind, and as a program of its own, a broken file that
//! trips it takes nothing of ours with it. It refuses names that lead out of
//! the folder it works in, and we never tell it otherwise.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};

use crate::disk::{Progress, Why, ending};

type Done<T = ()> = Result<T, Why>;

pub const TOOL: &str = "bsdtar";
/// Unpacks a single file that is no tree of files.
const ONE: &str = "bsdcat";
/// What the tool writes when it wants a password, each time it does.
const ASKS: &[u8] = b"Enter passphrase:";

/// Whether this machine has the tool.
pub fn there() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    *THERE.get_or_init(|| has(TOOL))
}

/// Whether this machine has the program.
pub fn has(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|at| at.join(program).is_file())
}

/// What an archive's name says it is.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Tree,
    /// One file made smaller, "letter.txt.gz".
    Single,
}

fn kind(name: &OsStr) -> Option<Kind> {
    let end = ending(name).to_ascii_lowercase();
    match &end[..] {
        b".zip" | b".7z" | b".rar" | b".tar" | b".tgz" | b".txz" | b".tbz2" | b".tzst" => {
            Some(Kind::Tree)
        }
        b".gz" | b".xz" | b".bz2" | b".zst" => Some(Kind::Single),
        tar if tar.starts_with(b".tar.") => Some(Kind::Tree),
        _ => None,
    }
}

pub fn unpacks(name: &OsStr) -> bool {
    kind(name).is_some()
}

/// The name without what says that it is packed.
pub fn stem(name: &OsStr) -> OsString {
    let bytes = name.as_bytes();
    OsStr::from_bytes(&bytes[..bytes.len() - ending(name).len()]).to_owned()
}

/// Writes `what`, all of it in the folder `from`, into the new file `to`.
pub fn pack(from: &Path, what: &[PathBuf], to: &Path, progress: &Progress) -> Done {
    let mut tool = Command::new(TOOL);
    // The names come through a pipe, where neither a "-" nor a "@" at their
    // beginning means anything.
    tool.args(["--format", "zip", "--null", "-T", "-", "-cf"]);
    tool.arg(to).current_dir(from);
    let mut names = Vec::new();
    for one in what {
        let name = one.strip_prefix(from).map_err(|_| Why::Changed)?;
        names.extend_from_slice(name.as_os_str().as_bytes());
        names.push(0);
    }
    run(tool, None, Some(names), 0, progress).map(drop)
}

/// Whether [`unpack`] makes a folder of what is in `archive`.
pub fn is_tree(archive: &Path) -> bool {
    archive.file_name().and_then(kind) == Some(Kind::Tree)
}

/// Unpacks into the empty folder `to`; gives the names of what that disk or
/// server cannot keep, such as links.
pub fn unpack(
    archive: &Path,
    to: &Path,
    password: Option<&str>,
    progress: &Progress,
) -> Done<Vec<String>> {
    if is_tree(archive) {
        let mut tool = Command::new(TOOL);
        // Whose the files were means nothing here.
        tool.args(["--no-same-owner", "-xf"]).arg(archive);
        tool.arg("-C").arg(to);
        let word = password.map(|word| format!("{word}\n").into_bytes());
        return run(tool, None, word, usize::from(password.is_some()), progress);
    }
    let name = stem(archive.file_name().ok_or(Why::BadName)?);
    let new = File::create_new(to.join(name)).map_err(why)?;
    let mut tool = Command::new(ONE);
    tool.arg(archive);
    run(tool, Some(new), None, 0, progress)
}

pub fn why(error: std::io::Error) -> Why {
    Why::System(crate::trash::errno(&error))
}

/// Ends the tool on every way out.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs it to its end, giving it `say` to read; it may ask for a password
/// `answers` times, which `say` holds. `out` is where it writes to, if not
/// to a file it was told.
pub fn run(
    tool: Command,
    out: Option<File>,
    say: Option<Vec<u8>>,
    answers: usize,
    progress: &Progress,
) -> Done<Vec<String>> {
    // Away from any terminal, where it would ask for the password.
    let mut away = Command::new("setsid");
    away.arg(tool.get_program()).args(tool.get_args());
    if let Some(at) = tool.get_current_dir() {
        away.current_dir(at);
    }
    if let Some(out) = out {
        away.stdout(out);
    }
    away.env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = Running(away.spawn().map_err(|error| match error.kind() {
        ErrorKind::NotFound => Why::NoTool,
        _ => why(error),
    })?);
    let mut into = child.0.stdin.take();
    if let (Some(pipe), Some(say)) = (&mut into, &say) {
        let _ = pipe.write_all(say);
    }
    if answers == 0 && say.is_some() {
        into = None;
    }
    let mut errors = child.0.stderr.take();
    let said = Arc::new(Mutex::new(Vec::<u8>::new()));
    let hears = said.clone();
    let hear = std::thread::spawn(move || {
        let mut some = [0; 4096];
        while let Some(Ok(n @ 1..)) = errors.as_mut().map(|errors| errors.read(&mut some)) {
            let mut said = hears.lock().unwrap_or_else(PoisonError::into_inner);
            // Enough to tell what is wrong.
            if said.len() < 64 * 1024 {
                said.extend_from_slice(&some[..n]);
            }
        }
    });
    let asked = || {
        let said = said.lock().unwrap_or_else(PoisonError::into_inner);
        asks_in(&said) > answers
    };
    let id = child.0.id();
    let signal = |signal| {
        if let Some(id) = Pid::from_raw(id as i32) {
            let _ = kill_process(id, signal);
        }
    };
    let ended = loop {
        if let Some(ended) = child.0.try_wait().map_err(why)? {
            break ended;
        }
        if asked() {
            return Err(Why::Locked);
        }
        if progress.pause.load(Relaxed) {
            signal(Signal::STOP);
            let go = progress.check();
            signal(Signal::CONT);
            go?;
        }
        progress.check()?;
        progress.set(read_by(id));
        std::thread::sleep(Duration::from_millis(20));
    };
    drop(into);
    let _ = hear.join();
    if ended.success() {
        return Ok(Vec::new());
    }
    let said = said.lock().unwrap_or_else(PoisonError::into_inner);
    let says = |words: &str| {
        said.windows(words.len())
            .any(|part| part == words.as_bytes())
    };
    Err(
        if asks_in(&said) > answers || says("ncorrect passphrase") || says("invalid password") {
            Why::Locked
        } else if says("No space left") || says("Disk quota") {
            Why::NoRoom
        } else if says("encrypted, but currently not supported") {
            Why::LockedForUs
        } else if says("Permission denied") {
            Why::System(rustix::io::Errno::ACCESS)
        } else if let Some(names) = without(&String::from_utf8_lossy(&said)) {
            return Ok(names);
        } else if answers > 0 {
            // An old zip takes one wrong password in 256, and gives nonsense.
            Why::Locked
        } else {
            Why::Broken
        },
    )
}

/// The names of links that could not be made, where nothing else went wrong;
/// that a server keeps no dates or permissions loses nothing.
fn without(said: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for line in said.lines().filter(|line| !line.is_empty()) {
        let link = [
            "Input/output error",
            "Operation not supported",
            "Operation not permitted",
        ];
        match line.split_once(": Can't create '") {
            Some((name, why)) if link.iter().any(|end| why.ends_with(end)) => {
                names.push(name.to_owned());
            }
            _ if line.contains(": Can't restore time") || line.contains(": Can't set ") => {}
            _ if line.ends_with("Error exit delayed from previous errors.") => {}
            _ => return None,
        }
    }
    (!said.trim().is_empty()).then_some(names)
}

fn asks_in(said: &[u8]) -> usize {
    said.windows(ASKS.len())
        .filter(|part| *part == ASKS)
        .count()
}

/// The bytes a program has read, which is how far it is.
fn read_by(id: u32) -> u64 {
    let io = std::fs::read_to_string(format!("/proc/{id}/io")).unwrap_or_default();
    let read = io.lines().find_map(|line| line.strip_prefix("rchar: "));
    read.and_then(|bytes| bytes.parse().ok()).unwrap_or(0)
}

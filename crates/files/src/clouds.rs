//! Folders in a cloud, such as Google Drive, through `rclone`, which knows
//! them all. The person signs in at the cloud's own page in their browser, so
//! no password is ever seen here; the pass that gives is kept in one file for
//! each cloud, locked with a key that is in the keyring. An open cloud is a
//! folder like any other. What is put there waits on this computer until it
//! is sent, and is sent after a restart too.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use edel::i18n::{tr, trf};

use crate::folder::Wake;
use crate::{keyring, pack, places};

const TOOL: &str = "rclone";
/// The name each file gives its one cloud.
const ONE: &str = "cloud:";
const END: &str = ".conf";
/// How long nothing may be sent before the person is told.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Google,
    OneDrive,
    Dropbox,
    Box,
    PCloud,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Google,
        Kind::OneDrive,
        Kind::Dropbox,
        Kind::Box,
        Kind::PCloud,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Google => "Google Drive",
            Kind::OneDrive => "OneDrive",
            Kind::Dropbox => "Dropbox",
            Kind::Box => "Box",
            Kind::PCloud => "pCloud",
        }
    }

    /// What `rclone` calls it.
    fn word(self) -> &'static str {
        match self {
            Kind::Google => "drive",
            Kind::OneDrive => "onedrive",
            Kind::Dropbox => "dropbox",
            Kind::Box => "box",
            Kind::PCloud => "pcloud",
        }
    }

    /// Google lets in only programs it knows. `rclone`'s own entry there ends
    /// in 2026, and we have none, so a person makes one of their own.
    pub fn wants_key(self) -> bool {
        self == Kind::Google
    }
}

/// How a person gets that entry of their own.
pub const KEY_PAGE: &str = "https://rclone.org/drive/#making-your-own-client-id";

/// A program's entry at the cloud.
#[derive(Default, Clone)]
pub struct Key {
    pub id: String,
    pub secret: String,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cloud {
    /// Its name in the side list, and the name of its file.
    pub name: String,
    /// Its folder, while it is open.
    pub at: Option<PathBuf>,
    /// Files that are not sent yet.
    pub waiting: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// `rclone` is not on this computer, or could not be fetched.
    NoTool,
    NotFetched,
    NoKeyring,
    /// The cloud does not know this computer any more.
    SignIn,
    NoAnswer,
    /// A program still has a file of it open.
    Busy,
    /// So many files were not sent.
    Waiting(usize),
    Said(String),
}

impl Trouble {
    pub fn words(&self) -> String {
        match self {
            Trouble::NoTool => tr("This needs the program rclone, which is not here").into(),
            Trouble::NotFetched => tr("It could not be fetched. Is there a network?").into(),
            Trouble::NoKeyring => tr("The keyring, which keeps this safe, does not open").into(),
            Trouble::SignIn => tr("Sign in again, as the cloud no longer lets you in").into(),
            Trouble::NoAnswer => tr("The cloud does not answer. Is there a network?").into(),
            Trouble::Busy => tr("A program still has a file there open").into(),
            Trouble::Waiting(1) => tr("1 file is not sent yet").into(),
            Trouble::Waiting(n) => trf("{n} files are not sent yet", &[("n", &n.to_string())]),
            Trouble::Said(words) => words.clone(),
        }
    }
}

pub enum News {
    All(Vec<Cloud>),
    /// The page to sign in at; true where the browser did not open by itself.
    Page(String, bool),
    In(PathBuf),
    /// True where it is signed in to and only did not open.
    Failed(Trouble, bool),
    Out(String, Result<(), Trouble>),
    /// `rclone` was fetched.
    Fetched,
}

struct Going {
    program: Program,
    /// News of an earlier one is not of this one.
    number: usize,
}

/// The program at work, to be ended if the person stops.
type Program = Arc<Mutex<Option<Child>>>;

pub struct Clouds {
    pub all: Vec<Cloud>,
    /// Those being closed.
    pub leaving: Vec<String>,
    going: Option<Going>,
    count: usize,
    news: Receiver<(usize, News)>,
    say: Sender<(usize, News)>,
    /// One is enough to look what waits to be sent.
    looking: Arc<Mutex<()>>,
    wake: Wake,
}

impl Clouds {
    pub fn start(wake: Wake) -> Clouds {
        let (say, news) = channel();
        let clouds = Clouds {
            all: Vec::new(),
            leaving: Vec::new(),
            going: None,
            count: 0,
            news,
            say,
            looking: Arc::default(),
            wake,
        };
        clouds.look();
        clouds
    }

    #[cfg(test)]
    pub fn made_up(all: Vec<Cloud>) -> Clouds {
        let mut clouds = Clouds::start(Arc::new(|| ()));
        clouds.all = all;
        clouds
    }

    #[cfg(test)]
    pub fn tell(&self, news: News) {
        let _ = self.say.send((0, news));
    }

    /// Reads which there are and which are open, again and again while
    /// something is being sent.
    pub fn look(&self) {
        if cfg!(test) {
            return;
        }
        let (say, wake) = (self.say.clone(), self.wake.clone());
        let looking = self.looking.clone();
        thread::spawn(move || {
            let Ok(_one) = looking.try_lock() else {
                return;
            };
            loop {
                let all = listed();
                let sends = all.iter().any(|one| one.at.is_some() && one.waiting > 0);
                if say.send((0, News::All(all))).is_err() {
                    return;
                }
                wake();
                if !sends {
                    return;
                }
                thread::sleep(Duration::from_secs(1));
            }
        });
    }

    pub fn hear(&mut self) -> Vec<News> {
        let mut out = Vec::new();
        let all: Vec<_> = self.news.try_iter().collect();
        for (number, news) in all {
            let current = self.going.as_ref().map(|going| going.number);
            if number > 0 && current != Some(number) {
                continue;
            }
            match &news {
                News::All(all) => {
                    self.all.clone_from(all);
                    continue;
                }
                News::Page(..) => {}
                News::In(_) | News::Failed(..) | News::Fetched => {
                    self.going = None;
                    self.look();
                }
                News::Out(name, _) => {
                    self.leaving.retain(|one| one != name);
                    self.look();
                }
            }
            out.push(news);
        }
        out
    }

    pub fn is_going(&self) -> bool {
        self.going.is_some()
    }

    /// Does `what` on a thread; what it gives is told unless it was stopped.
    fn go(&mut self, what: impl FnOnce(&Program, &dyn Fn(News)) -> News + Send + 'static) {
        self.stop();
        self.count += 1;
        let number = self.count;
        let program = Program::default();
        self.going = Some(Going {
            program: program.clone(),
            number,
        });
        let (say, wake) = (self.say.clone(), self.wake.clone());
        thread::spawn(move || {
            let tell = |news| {
                let _ = say.send((number, news));
                wake();
            };
            tell(what(&program, &tell));
        });
    }

    /// Signs in to a cloud that is new and opens it. Gives its name.
    pub fn add(&mut self, kind: Kind, key: Option<Key>) -> String {
        let taken = |name: &str| self.all.iter().any(|one| one.name == name);
        let mut name = kind.name().to_owned();
        for number in 2.. {
            if !taken(&name) {
                break;
            }
            name = format!("{} {number}", kind.name());
        }
        let own = name.clone();
        self.go(move |program, tell| {
            if let Err(why) = add(&own, kind, key, program, tell) {
                // Nobody is signed in there, so it is nothing to keep.
                let _ = remove(&own);
                return News::Failed(why, false);
            }
            opened(&own, program)
        });
        name
    }

    pub fn open(&mut self, name: &str) {
        let name = name.to_owned();
        self.go(move |program, _| opened(&name, program));
    }

    /// Signs in once more to one that is known.
    pub fn again(&mut self, name: &str) {
        let name = name.to_owned();
        self.go(move |program, tell| match again(&name, program, tell) {
            Ok(()) => opened(&name, program),
            Err(why) => News::Failed(why, true),
        });
    }

    /// Fetches `rclone` into the person's own programs.
    pub fn fetch(&mut self) {
        self.go(|program, _| {
            let mut app = Command::new("app");
            app.args(["install", "tool:rclone"]);
            match said(app, program, |_| ()) {
                Ok(_) if tool().is_some() => News::Fetched,
                _ => News::Failed(Trouble::NotFetched, false),
            }
        });
    }

    pub fn stop(&mut self) {
        if let Some(going) = self.going.take()
            && let Ok(mut program) = going.program.lock()
            && let Some(program) = program.as_mut()
        {
            let _ = program.kill();
        }
    }

    /// Closes it once all is sent.
    pub fn leave(&mut self, name: &str) {
        if self.leaving.iter().any(|one| one == name) {
            return;
        }
        self.leaving.push(name.to_owned());
        self.look();
        let (say, wake, name) = (self.say.clone(), self.wake.clone(), name.to_owned());
        thread::spawn(move || {
            let done = leave(&name);
            let _ = say.send((0, News::Out(name, done)));
            wake();
        });
    }

    /// Only one that is closed and has sent everything.
    pub fn forget(&mut self, name: &str) -> Result<(), Trouble> {
        match unsent(&kept_at(name)) {
            0 => {}
            n => return Err(Trouble::Waiting(n)),
        }
        remove(name)?;
        self.all.retain(|one| one.name != name);
        Ok(())
    }

    /// Only one that is closed; false where the name cannot be had.
    pub fn call(&mut self, name: &str, new: &str) -> bool {
        let fits = !new.is_empty()
            && new.len() <= 60
            && !new.starts_with(['.', '-'])
            && !new.contains(|c: char| c == '/' || c.is_control());
        if !fits || self.all.iter().any(|one| one.name == new) {
            return false;
        }
        // What waits to be sent first: without its file nothing sends it.
        let (from, to) = (kept_at(name), kept_at(new));
        if from.exists() && std::fs::rename(&from, &to).is_err() {
            return false;
        }
        if std::fs::rename(file(name), file(new)).is_err() {
            let _ = std::fs::rename(&to, &from);
            return false;
        }
        for one in self.all.iter_mut().filter(|one| one.name == name) {
            new.clone_into(&mut one.name);
        }
        true
    }
}

impl Drop for Clouds {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Where `rclone` is: on the machine, or among the person's own programs.
pub fn tool() -> Option<PathBuf> {
    let own = places::home().join(".local/bin").join(TOOL);
    match pack::has(TOOL) {
        true => Some(TOOL.into()),
        false => own.exists().then_some(own),
    }
}

/// Whether `path` is in a cloud.
pub fn holds(path: &Path) -> bool {
    path.starts_with(shown_at())
}

fn folder() -> PathBuf {
    let state = edel::places::person_state_dir().unwrap_or_else(places::home);
    state.join("files/clouds")
}

fn file(name: &str) -> PathBuf {
    folder().join(format!("{name}{END}"))
}

/// Where its files wait to be sent and lie to be read again. Not among what
/// may be thrown away, as what is not sent yet is nowhere else.
fn kept_at(name: &str) -> PathBuf {
    folder().join(name)
}

fn shown_at() -> PathBuf {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    run.unwrap_or_else(folder).join("edel-clouds")
}

/// Where the one that is open answers questions.
fn answers_at(name: &str) -> PathBuf {
    shown_at().join(format!(".{name}"))
}

/// Makes a folder nobody else can look into.
fn own_folder(at: &Path) -> Result<(), Trouble> {
    let mut make = std::fs::DirBuilder::new();
    let made = make.recursive(true).mode(0o700).create(at);
    made.map_err(|error| Trouble::Said(error.to_string()))
}

fn listed() -> Vec<Cloud> {
    let all = std::fs::read_dir(folder()).into_iter().flatten().flatten();
    let one = |one: std::fs::DirEntry| {
        let name = one.file_name().to_str()?.strip_suffix(END)?.to_owned();
        let sends = sending(&name);
        Some(Cloud {
            at: sends.is_some().then(|| shown_at().join(&name)),
            waiting: sends.unwrap_or_else(|| unsent(&kept_at(&name))),
            name,
        })
    };
    let mut all: Vec<_> = all.filter_map(one).collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

/// How many files an open one still has to send; None where it is closed.
fn sending(name: &str) -> Option<usize> {
    let mut line = UnixStream::connect(answers_at(name)).ok()?;
    let patience = Some(Duration::from_secs(3));
    line.set_read_timeout(patience).ok()?;
    line.write_all(b"POST /vfs/stats HTTP/1.0\r\nContent-Length: 0\r\n\r\n")
        .ok()?;
    let mut said = String::new();
    line.read_to_string(&mut said).ok()?;
    counted(&said)
}

fn counted(said: &str) -> Option<usize> {
    let of = |what: &str| {
        let (_, after) = said.split_once(&format!("\"{what}\":"))?;
        let number = after.split([',', '}', '\n']).next()?;
        number.trim().parse::<usize>().ok()
    };
    Some(of("uploadsInProgress")? + of("uploadsQueued")?)
}

/// How many files of a closed one were not sent: its notes say so.
fn unsent(kept: &Path) -> usize {
    let mut folders = vec![kept.join("vfsMeta")];
    let mut count = 0;
    while let Some(at) = folders.pop() {
        for one in std::fs::read_dir(at).into_iter().flatten().flatten() {
            match one.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(one.path()),
                Ok(kind) if kind.is_file() => {
                    let note = std::fs::read_to_string(one.path()).unwrap_or_default();
                    let note = note.replace(char::is_whitespace, "");
                    count += usize::from(note.contains("\"Dirty\":true"));
                }
                _ => {}
            }
        }
    }
    count
}

/// The key that locks all the files, made the first time.
fn key() -> Result<String, Trouble> {
    let no = |error: zbus::Error| {
        eprintln!("edel-files: the keyring: {error}");
        Trouble::NoKeyring
    };
    if let Some(key) = keyring::clouds_key().map_err(no)? {
        return Ok(key);
    }
    let mut bytes = [0; 32];
    let read = std::fs::File::open("/dev/urandom").and_then(|mut at| at.read_exact(&mut bytes));
    read.map_err(|error| Trouble::Said(error.to_string()))?;
    let key: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    keyring::keep_clouds_key(&key).map_err(no)?;
    Ok(key)
}

fn rclone(name: &str, key: &str) -> Result<Command, Trouble> {
    let mut tool = Command::new(tool().ok_or(Trouble::NoTool)?);
    // The person's own settings for it would change what is read here.
    for (own, _) in std::env::vars_os() {
        if own.to_string_lossy().starts_with("RCLONE_") {
            tool.env_remove(own);
        }
    }
    tool.env("RCLONE_CONFIG_PASS", key)
        .arg("--config")
        .arg(file(name))
        .arg("--ask-password=false");
    Ok(tool)
}

/// Runs it to its end and gives what it said to the person.
fn said(
    mut tool: Command,
    program: &Program,
    mut each: impl FnMut(&str),
) -> Result<String, Trouble> {
    tool.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = tool.spawn().map_err(|_| Trouble::NoTool)?;
    let err = child.stderr.take();
    if let Ok(mut program) = program.lock() {
        *program = Some(child);
    }
    let mut all = String::new();
    for line in err
        .into_iter()
        .flat_map(|err| BufReader::new(err).lines())
        .map_while(Result::ok)
    {
        each(&line);
        all += &line;
        all.push('\n');
    }
    let child = program.lock().ok().and_then(|mut program| program.take());
    let done = child.and_then(|mut child| child.wait().ok());
    match done.is_some_and(|done| done.success()) {
        true => Ok(all),
        false => Err(trouble(&all)),
    }
}

fn trouble(said: &str) -> Trouble {
    let has = |words: &[&str]| words.iter().any(|word| said.contains(word));
    if has(&[
        "empty token",
        "couldn't fetch token",
        "invalid_grant",
        "token expired",
        "decrypt",
        "didn't find section",
    ]) {
        return Trouble::SignIn;
    }
    if has(&["dial tcp", "no such host", "i/o timeout", "unreachable"]) {
        return Trouble::NoAnswer;
    }
    // The last thing it said, without the date and the word for how bad.
    let last = said.lines().rfind(|line| !line.trim().is_empty());
    let last = last.unwrap_or_default();
    let words = ["CRITICAL: ", "ERROR : ", "NOTICE: "];
    let rest = words.iter().find_map(|word| last.split_once(word));
    Trouble::Said(rest.map_or(last, |rest| rest.1).trim().to_owned())
}

/// The page to sign in at, in a line that names it.
fn page(line: &str) -> Option<(String, bool)> {
    let at = line.find("http://127.0.0.1:")?;
    let page = line[at..].split_whitespace().next()?;
    let own = page.contains("/auth?state=");
    own.then(|| (page.to_owned(), line.contains("Failed to open")))
}

fn add(
    name: &str,
    kind: Kind,
    own: Option<Key>,
    program: &Program,
    tell: &dyn Fn(News),
) -> Result<(), Trouble> {
    let lock = key()?;
    own_folder(&folder())?;
    let mut about = format!("[cloud]\ntype = {}\n", kind.word());
    if kind == Kind::Google {
        about += "scope = drive\n";
    }
    if let Some(key) = own {
        let plain = |words: &str| words.split_whitespace().collect::<String>();
        about += &format!("client_id = {}\n", plain(&key.id));
        about += &format!("client_secret = {}\n", plain(&key.secret));
    }
    let write = || {
        let mut new = std::fs::OpenOptions::new();
        let mut file = new
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(file(name))?;
        file.write_all(about.as_bytes())
    };
    write().map_err(|error| Trouble::Said(error.to_string()))?;
    let mut shut = rclone(name, &lock)?;
    shut.env_remove("RCLONE_CONFIG_PASS")
        .env("EDEL_KEY", &lock)
        .args(["config", "encryption", "set"])
        .args(["--password-command", "printenv EDEL_KEY"]);
    said(shut, program, |_| ())?;
    again(name, program, tell)
}

/// Lets the person sign in, in their browser.
fn again(name: &str, program: &Program, tell: &dyn Fn(News)) -> Result<(), Trouble> {
    let mut tool = rclone(name, &key()?)?;
    // Its other questions are answered as most people would.
    tool.args(["config", "reconnect", ONE, "--auto-confirm"]);
    let each = |line: &str| {
        if let Some((page, unopened)) = page(line) {
            tell(News::Page(page, unopened));
        }
    };
    said(tool, program, each).map(|_| ())
}

fn opened(name: &str, program: &Program) -> News {
    open(name, program).map_or_else(|why| News::Failed(why, true), News::In)
}

fn open(name: &str, program: &Program) -> Result<PathBuf, Trouble> {
    let at = shown_at().join(name);
    if sending(name).is_some() {
        return Ok(at);
    }
    // One whose program ended without a word is still in the way.
    let _ = close(&at, true);
    let _ = std::fs::remove_file(answers_at(name));
    own_folder(&shown_at())?;
    own_folder(&at)?;
    own_folder(&kept_at(name))?;
    let mut tool = rclone(name, &key()?)?;
    tool.args(["mount", ONE])
        .arg(&at)
        .args(["--daemon", "--vfs-cache-mode", "full"])
        .args(["--vfs-cache-max-size", "2G"])
        .args(["--vfs-cache-min-free-space", "1G"])
        .args(["--dir-perms", "0700", "--file-perms", "0600"])
        .arg("--cache-dir")
        .arg(kept_at(name))
        .args(["--rc", "--rc-no-auth", "--rc-addr"])
        .arg(format!("unix://{}", answers_at(name).display()));
    said(tool, program, |_| ())?;
    Ok(at)
}

fn leave(name: &str) -> Result<(), Trouble> {
    let (mut last, mut since) = (usize::MAX, Instant::now());
    loop {
        // A file just written is counted a moment later.
        thread::sleep(Duration::from_millis(500));
        match sending(name) {
            None | Some(0) => break,
            Some(n) if n != last => (last, since) = (n, Instant::now()),
            Some(n) if since.elapsed() > PATIENCE => return Err(Trouble::Waiting(n)),
            Some(_) => {}
        }
    }
    let at = shown_at().join(name);
    close(&at, false)?;
    let _ = std::fs::remove_dir(&at);
    match unsent(&kept_at(name)) {
        0 => Ok(()),
        n => Err(Trouble::Waiting(n)),
    }
}

/// Takes the folder away; its program ends with it.
fn close(at: &Path, lost: bool) -> Result<(), Trouble> {
    let mut tool = Command::new("fusermount3");
    let how = if lost { "-uzq" } else { "-u" };
    let done = tool.arg(how).arg(at).stderr(Stdio::null()).status();
    match done {
        Ok(done) if done.success() => Ok(()),
        Ok(_) => Err(Trouble::Busy),
        Err(error) => Err(Trouble::Said(error.to_string())),
    }
}

/// Takes the pass and what lay here of it away; the cloud keeps its files.
fn remove(name: &str) -> Result<(), Trouble> {
    let gone = |done: std::io::Result<()>| match done {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(Trouble::Said(error.to_string()))
        }
        _ => Ok(()),
    };
    gone(std::fs::remove_dir_all(kept_at(name)))?;
    gone(std::fs::remove_file(file(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_rclone_says_is_understood() {
        let line = "2026/12/27 21:27:37 ERROR : Failed to open browser automatically (exec: \
                    \"xdg-open\": not found) - please go to the following link: \
                    http://127.0.0.1:53682/auth?state=EpLXEcuna6";
        let there = "http://127.0.0.1:53682/auth?state=EpLXEcuna6";
        assert_eq!(page(line), Some((there.into(), true)));
        let other = "NOTICE: If your browser doesn't open automatically go to the following link: ";
        assert_eq!(
            page(&format!("{other}{there}")),
            Some((there.into(), false))
        );
        let redirect = "your Redirect URL is set to \"http://127.0.0.1:53682/\" in your config";
        assert_eq!(page(redirect), None);
        for (words, why) in [
            (
                "CRITICAL: failed: empty token found - please run",
                Trouble::SignIn,
            ),
            (
                "CRITICAL: Get: dial tcp: lookup x: no such host",
                Trouble::NoAnswer,
            ),
            (
                "one\n2026/12/27 21:27:46 CRITICAL: Quota is used up\n",
                Trouble::Said("Quota is used up".into()),
            ),
        ] {
            assert_eq!(trouble(words), why);
        }
        let stats =
            "HTTP/1.0 200 OK\r\n\r\n{\n\t\"uploadsInProgress\": 1,\n\t\"uploadsQueued\": 2\n}";
        assert_eq!(counted(stats), Some(3));
        assert_eq!(counted("HTTP/1.0 404"), None);
    }

    /// Needs `rclone` and an open keyring, and a stand-in for the browser's
    /// part: `ci/cloud-test.sh` has them.
    #[test]
    #[ignore]
    fn a_cloud_is_opened_filled_and_closed() {
        let program = Program::default();
        let pages = std::cell::RefCell::new(Vec::new());
        let tell = |news| {
            if let News::Page(page, _) = news {
                pages.borrow_mut().push(page);
            }
        };
        let name = "My “cloud” ä";
        add(name, Kind::Dropbox, None, &program, &tell).unwrap();
        assert_eq!(pages.borrow().len(), 1);
        let about = std::fs::read_to_string(file(name)).unwrap();
        assert!(about.contains("RCLONE_ENCRYPT_V0") && !about.contains("dropbox"));
        let one = || listed().into_iter().find(|one| one.name == name).unwrap();
        assert_eq!(one().at, None);
        let at = open(name, &program).unwrap();
        assert_eq!(one().at, Some(at.clone()));
        let sent = PathBuf::from(std::env::var_os("EDEL_TEST_STORE").unwrap());
        // Closing waits until all is sent.
        std::fs::write(at.join("Letter.txt"), "Dear Ann").unwrap();
        // It is told a moment after the file is let go.
        let mut looks = (0..20).map(|_| {
            thread::sleep(Duration::from_millis(50));
            one().waiting
        });
        assert!(looks.any(|waiting| waiting == 1));
        assert!(!sent.join("Letter.txt").exists());
        let held = std::fs::File::open(at.join("Letter.txt")).unwrap();
        assert_eq!(leave(name), Err(Trouble::Busy));
        assert!(sent.join("Letter.txt").exists());
        drop(held);
        // A program that ends in the middle loses nothing.
        std::fs::write(at.join("Second.txt"), "Dear Ann").unwrap();
        let quit = Command::new("pkill")
            .args(["-KILL", "-f", &format!("cache-dir {}", folder().display())])
            .status();
        assert!(quit.unwrap().success());
        thread::sleep(Duration::from_millis(300));
        let now = one();
        assert_eq!((now.at, now.waiting), (None, 1));
        open(name, &program).unwrap();
        leave(name).unwrap();
        assert!(sent.join("Second.txt").exists() && !at.exists());
        remove(name).unwrap();
        assert!(listed().is_empty() && sent.join("Letter.txt").exists());
    }

    #[test]
    fn what_was_not_sent_is_counted() {
        let made = std::env::temp_dir().join(format!("edel-unsent-{}", std::process::id()));
        let notes = made.join("vfsMeta/cloud/Holiday");
        std::fs::create_dir_all(&notes).unwrap();
        std::fs::write(notes.join("a.jpg"), "{\n\t\"Dirty\": true\n}").unwrap();
        std::fs::write(notes.join("b.jpg"), "{\n\t\"Dirty\": false\n}").unwrap();
        let count = unsent(&made);
        std::fs::remove_dir_all(&made).unwrap();
        assert_eq!(count, 1);
    }
}

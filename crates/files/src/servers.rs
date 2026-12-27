//! Folders on other computers: Windows shares, SSH, FTP and web folders.
//! GVfs, which every files app on Linux shares, speaks to them, and shows
//! each as a folder like any other; `gio mount` asks it to. A password only
//! ever goes to its input, and into the keyring where the person wants.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use edel::i18n::{tr, trf};

use crate::folder::Wake;
use crate::places::{escaped, unescaped};
use crate::{clouds, keyring};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Kind {
    #[default]
    Windows,
    Ssh,
    Ftp,
    /// WebDAV over https, as online storage offers it.
    Web,
    /// The same without any protection, for a box at home.
    WebPlain,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Windows => tr("Windows share"),
            Kind::Ssh => "SSH",
            Kind::Ftp => "FTP",
            Kind::Web | Kind::WebPlain => tr("Web folder"),
        }
    }
}

/// How GVfs writes the address and the folder of each kind.
const KINDS: [(Kind, &str, &str); 5] = [
    (Kind::Windows, "smb", "smb-share"),
    (Kind::Ssh, "sftp", "sftp"),
    (Kind::Ftp, "ftp", "ftp"),
    (Kind::Web, "davs", "dav"),
    (Kind::WebPlain, "dav", "dav"),
];

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Address {
    pub kind: Kind,
    pub host: String,
    pub port: Option<u16>,
    /// `WORK\ann` for an account of a company's domain.
    pub user: String,
    /// The folder, with no / around it. A Windows share is its first part.
    pub path: String,
}

impl Address {
    /// From what a person types or pastes: `sftp://ann@box/srv`, or
    /// `\\box\Family` as Windows writes it.
    pub fn read(words: &str) -> Option<Address> {
        let words = words.trim();
        let (kind, rest) = match words.strip_prefix(r"\\") {
            Some(rest) => (Kind::Windows, rest.replace('\\', "/")),
            None => {
                let (scheme, rest) = words.split_once("://")?;
                let scheme = scheme.to_ascii_lowercase();
                let kind = match &*scheme {
                    "ssh" => Kind::Ssh,
                    _ => KINDS.iter().find(|one| one.1 == scheme)?.0,
                };
                (kind, rest.to_owned())
            }
        };
        let text = |words: &str| unescaped(words).to_string_lossy().into_owned();
        let (on, path) = rest.split_once('/').unwrap_or((&rest, ""));
        let (user, at) = on.rsplit_once('@').unwrap_or(("", on));
        // A password in an address is left out: it would be kept and shown.
        let user = user.split(':').next().unwrap_or_default();
        let user = text(&user.replacen(';', "\\", 1));
        let mut one = Address {
            kind,
            user,
            path: text(path.trim_matches('/')),
            ..Address::default()
        };
        one.set_host(at).then_some(one)
    }

    /// `box`, `box:2222` or `[fe80::1]:22`; false where it cannot be one.
    pub fn set_host(&mut self, words: &str) -> bool {
        let words = words.trim();
        let (host, port) = match words.strip_prefix('[').and_then(|w| w.split_once(']')) {
            Some((host, port)) => (host, port.strip_prefix(':')),
            None if words.matches(':').count() > 1 => (words, None),
            None => match words.split_once(':') {
                Some((host, port)) => (host, Some(port)),
                None => (words, None),
            },
        };
        let port = match port.map(str::parse) {
            Some(Ok(port)) => Some(port),
            Some(Err(_)) => return false,
            None => None,
        };
        let odd = |c: char| c.is_whitespace() || c.is_control() || "/\\@?#%".contains(c);
        // One that begins so could be read as an option by a program.
        if host.is_empty() || host.starts_with('-') || host.contains(odd) {
            return false;
        }
        (self.host, self.port) = (host.to_owned(), port);
        true
    }

    /// The host and its port, as they are typed.
    pub fn host_text(&self) -> String {
        let host = match self.host.contains(':') {
            true => format!("[{}]", self.host),
            false => self.host.clone(),
        };
        match self.port {
            Some(port) => format!("{host}:{port}"),
            None => host,
        }
    }

    /// The whole address, without a password.
    pub fn text(&self) -> String {
        self.with_path(&self.path)
    }

    pub fn scheme(&self) -> &'static str {
        let one = KINDS.iter().find(|one| one.0 == self.kind);
        one.map_or("", |one| one.1)
    }

    fn with_path(&self, path: &str) -> String {
        let scheme = self.scheme();
        let user = match self.user.split_once('\\') {
            _ if self.user.is_empty() => String::new(),
            Some((domain, user)) => format!("{};{}@", escaped(domain), escaped(user)),
            None => format!("{}@", escaped(&self.user)),
        };
        let path: Vec<_> = path.split('/').map(escaped).collect();
        format!("{scheme}://{user}{}/{}", self.host_text(), path.join("/"))
    }

    /// What GVfs is asked for: the whole server, or one share of it.
    fn whole(&self) -> String {
        match self.kind {
            Kind::Windows => self.with_path(self.share()),
            Kind::Ssh | Kind::Ftp => self.with_path(""),
            Kind::Web | Kind::WebPlain => self.text(),
        }
    }

    fn whole_server(&self) -> String {
        self.with_path("").to_lowercase()
    }

    fn share(&self) -> &str {
        self.path.split('/').next().unwrap_or_default()
    }

    /// What the side list calls it.
    pub fn name(&self) -> String {
        match self.path.rsplit('/').next() {
            Some(last) if !last.is_empty() => trf(
                "{folder} on {server}",
                &[("folder", last), ("server", &self.host)],
            ),
            _ => self.host.clone(),
        }
    }

    /// From the name of the folder GVfs makes: `sftp:host=box,user=ann`.
    fn of_folder(name: &str) -> Option<Address> {
        let (kind, facts) = name.split_once(':')?;
        let fact = |key: &str| {
            let mut all = facts.split(',').filter_map(|one| one.split_once('='));
            let found = all.find(|one| one.0 == key);
            found.map(|one| unescaped(one.1).to_string_lossy().into_owned())
        };
        let kind = match KINDS.iter().find(|one| one.2 == kind)?.0 {
            Kind::Web if fact("ssl").as_deref() != Some("true") => Kind::WebPlain,
            kind => kind,
        };
        let user = fact("user").unwrap_or_default();
        let path = fact("share").or(fact("prefix")).unwrap_or_default();
        Some(Address {
            kind,
            host: fact("host").or(fact("server"))?,
            port: fact("port").and_then(|port| port.parse().ok()),
            user: match fact("domain") {
                Some(domain) => format!("{domain}\\{user}"),
                None => user,
            },
            path: path.trim_matches('/').to_owned(),
        })
    }

    /// Where this address leads in what GVfs has as `open`, if it is of it.
    fn within(&self, open: &Address) -> Option<String> {
        let user = |one: &Address| one.user.rsplit('\\').next().map(str::to_lowercase);
        let same = self.kind == open.kind
            && self.host.eq_ignore_ascii_case(&open.host)
            && self.port == open.port
            && (self.user.is_empty() || user(self) == user(open));
        if !same {
            return None;
        }
        // Windows does not tell apart small letters and capitals.
        let equal = |a: &str, b: &str| match self.kind {
            Kind::Windows => a.to_lowercase() == b.to_lowercase(),
            _ => a == b,
        };
        let mut mine = self.path.split('/').filter(|part| !part.is_empty());
        let mut its = open.path.split('/').filter(|part| !part.is_empty());
        its.all(|part| mine.next().is_some_and(|own| equal(own, part)))
            .then(|| mine.collect::<Vec<_>>().join("/"))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Server {
    pub address: Address,
    /// The person's own name for it, empty where they gave none.
    pub called: String,
    /// The top of what is connected, and the folder of the address in it.
    pub at: Option<(PathBuf, PathBuf)>,
}

impl Server {
    pub fn name(&self) -> String {
        match self.called.is_empty() {
            true => self.address.name(),
            false => self.called.clone(),
        }
    }
}

/// What the side list calls each; two of one name say of which kind they are.
pub fn names<'a>(all: impl Iterator<Item = &'a Server>) -> Vec<String> {
    let all: Vec<_> = all
        .map(|one| (one.name(), one.address.kind.name()))
        .collect();
    let twice = |name: &str| all.iter().filter(|one| one.0 == name).count() > 1;
    let name = |(name, kind): &(String, &str)| match twice(name) {
        true => format!("{name} ({kind})"),
        false => name.clone(),
    };
    all.iter().map(name).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    /// It wants a name and a password.
    WantsPassword,
    WrongPassword,
    NoComputer,
    NoAnswer,
    NoFolder,
    /// The programs for it are not on this computer.
    NoTool,
    /// Another key than the one this server had before.
    OtherKey,
    /// It was not known, and the person did not trust it.
    Stopped,
    Busy,
    /// The tool's own words.
    Said(String),
}

impl Trouble {
    pub fn words(&self) -> String {
        let words = match self {
            Trouble::WantsPassword => tr("It wants your name there and a password."),
            Trouble::WrongPassword => tr("That name or password is not right."),
            Trouble::NoComputer => tr("No computer of that name was found. Look at the spelling."),
            Trouble::NoAnswer => {
                tr("The server does not answer. Is it on, and on the same network?")
            }
            Trouble::NoFolder => tr("The server has no such folder."),
            Trouble::NoTool => tr("This computer cannot open such servers."),
            Trouble::OtherKey => tr(
                "This is not the server this computer knows by that name. It was set up anew, or \
                 somebody pretends to be it. Ask who looks after it.",
            ),
            Trouble::Stopped => tr("It was stopped."),
            Trouble::Busy => tr("A file there is still open in an app. Close it first."),
            Trouble::Said(words) => {
                return trf(
                    "The server could not be opened: {error}",
                    &[("error", words)],
                );
            }
        };
        words.into()
    }
}

pub enum News {
    All(Vec<Server>),
    /// The server is new here: what tells it apart from a false one.
    Unknown(String),
    /// The shared folders of a Windows computer, to choose from.
    Shares(Vec<String>),
    /// Open at this folder; false where the password could not be kept.
    In(Address, PathBuf, bool),
    Failed(Trouble),
    /// Nothing is connected to this address any more, or why it still is.
    Out(Address, Result<(), Trouble>),
}

/// A connection being made.
struct Going {
    /// The program at work, to be ended if the person stops.
    program: Arc<Mutex<Option<Child>>>,
    trust: Sender<bool>,
    /// News of an earlier one is not of this one.
    number: usize,
}

pub struct Servers {
    pub all: Vec<Server>,
    /// Those that are being disconnected.
    pub leaving: Vec<Address>,
    file: Option<PathBuf>,
    going: Option<Going>,
    count: usize,
    news: Receiver<(usize, News)>,
    say: Sender<(usize, News)>,
    wake: Wake,
}

impl Servers {
    /// Those known from earlier are kept in `file`, one address in a line.
    pub fn start(wake: Wake, file: Option<PathBuf>) -> Servers {
        let (say, news) = channel();
        let servers = Servers {
            all: Vec::new(),
            leaving: Vec::new(),
            file,
            going: None,
            count: 0,
            news,
            say,
            wake,
        };
        servers.look();
        servers
    }

    /// Without any network: those known, and where each connected one is.
    #[cfg(test)]
    pub fn made_up(all: &[(&str, Option<&Path>)]) -> Servers {
        let mut servers = Servers::start(Arc::new(|| ()), None);
        let one = |(address, at): &(&str, Option<&Path>)| Server {
            address: Address::read(address).unwrap(),
            called: String::new(),
            at: at.map(|at| (at.into(), at.into())),
        };
        servers.all = all.iter().map(one).collect();
        servers
    }

    #[cfg(test)]
    pub fn tell(&self, news: News) {
        let _ = self.say.send((0, news));
    }

    /// Reads again what is connected, which other apps may change too.
    pub fn look(&self) {
        if cfg!(test) {
            return;
        }
        let (file, say, wake) = (self.file.clone(), self.say.clone(), self.wake.clone());
        thread::spawn(move || {
            let kept = file.map_or(Vec::new(), |file| kept(&file));
            let _ = say.send((0, News::All(listed(kept, open_now()))));
            wake();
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
                News::Unknown(_) => {}
                News::Shares(_) | News::Failed(_) => self.going = None,
                News::In(address, ..) => {
                    self.going = None;
                    self.keep(address);
                    self.look();
                }
                News::Out(address, _) => {
                    self.leaving.retain(|one| one != address);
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

    /// Without a password, the one in the keyring is used if one is asked
    /// for; with `keep`, a right one goes there.
    pub fn connect(&mut self, address: Address, password: Option<String>, keep: bool) {
        self.stop();
        self.count += 1;
        let number = self.count;
        let program = Arc::new(Mutex::new(None));
        let (trust, trusted) = channel();
        self.going = Some(Going {
            program: program.clone(),
            trust,
            number,
        });
        let (say, wake) = (self.say.clone(), self.wake.clone());
        thread::spawn(move || {
            let tell = |news| {
                let _ = say.send((number, news));
                wake();
            };
            let trust = |mark: String| {
                tell(News::Unknown(mark));
                trusted.recv().unwrap_or(false)
            };
            let made = connect(&address, password.as_deref(), &program, trust);
            tell(match made {
                Ok(()) if address.kind == Kind::Windows && address.path.is_empty() => {
                    match shares(&address) {
                        all if all.is_empty() => News::Failed(Trouble::NoFolder),
                        all => News::Shares(all),
                    }
                }
                Ok(()) => match appears(&address) {
                    Ok(at) => {
                        let password = password.filter(|_| keep);
                        let kept = password.map(|word| keyring::keep(&address, &word));
                        if let Some(Err(error)) = &kept {
                            eprintln!("edel-files: the keyring: {error}");
                        }
                        News::In(address, at, !matches!(kept, Some(Err(_))))
                    }
                    Err(why) => News::Failed(why),
                },
                Err(why) => News::Failed(why),
            });
        });
    }

    /// The person's answer to [`News::Unknown`].
    pub fn trust(&self, yes: bool) {
        if let Some(going) = &self.going {
            let _ = going.trust.send(yes);
        }
    }

    pub fn stop(&mut self) {
        if let Some(going) = self.going.take() {
            end(&going.program);
        }
    }

    pub fn disconnect(&mut self, server: &Server) {
        let Some((top, _)) = server.at.clone() else {
            return;
        };
        let address = server.address.clone();
        if self.leaving.contains(&address) {
            return;
        }
        self.leaving.push(address.clone());
        let (say, wake) = (self.say.clone(), self.wake.clone());
        thread::spawn(move || {
            let _ = say.send((0, News::Out(address, disconnect(&top))));
            wake();
        });
    }

    /// The last one connected to stands at the end.
    fn keep(&self, address: &Address) {
        self.write(|all| {
            if !all.iter().any(|one| one.0 == *address) {
                all.push((address.clone(), String::new()));
            }
        });
    }

    /// Gives it a name of the person's own; an empty one takes it back.
    pub fn call(&mut self, address: &Address, called: &str) {
        let words: Vec<_> = called.split_whitespace().collect();
        let called = words.join(" ");
        self.write(|all| match all.iter_mut().find(|one| one.0 == *address) {
            Some(one) => one.1.clone_from(&called),
            None => all.push((address.clone(), called.clone())),
        });
        let known = self.all.iter_mut();
        for one in known.filter(|one| one.address == *address) {
            one.called.clone_from(&called);
        }
        self.look();
    }

    /// What the person called it, if they did.
    pub fn called(&self, address: &Address) -> &str {
        let one = self.all.iter().find(|one| one.address == *address);
        one.map_or("", |one| &one.called)
    }

    pub fn forget(&mut self, address: &Address) {
        self.write(|all| all.retain(|one| one.0 != *address));
        self.all
            .retain(|one| one.address != *address || one.at.is_some());
        let mut others = self.all.iter().map(|one| &one.address);
        if others.any(|one| one != address && one.whole_server() == address.whole_server()) {
            // Another folder of the same server wants the same password.
            return;
        }
        let address = address.clone();
        thread::spawn(move || {
            if let Err(error) = keyring::forget(&address) {
                eprintln!("edel-files: the keyring: {error}");
            }
        });
        self.look();
    }

    fn write(&self, change: impl FnOnce(&mut Vec<Kept>)) {
        let Some(file) = &self.file else { return };
        let mut all = kept(file);
        change(&mut all);
        let line = |(address, called): &Kept| match called.is_empty() {
            true => address.text() + "\n",
            false => format!("{} {called}\n", address.text()),
        };
        let text: String = all.iter().map(line).collect();
        let write = || -> std::io::Result<()> {
            if let Some(over) = file.parent() {
                std::fs::create_dir_all(over)?;
            }
            let new = file.with_extension("new");
            std::fs::write(&new, text)?;
            std::fs::rename(&new, file)
        };
        if let Err(error) = write() {
            eprintln!("edel-files: {}: {error}", file.display());
        }
    }
}

impl Drop for Servers {
    fn drop(&mut self) {
        self.stop();
    }
}

fn end(program: &Mutex<Option<Child>>) {
    if let Ok(mut program) = program.lock()
        && let Some(program) = program.as_mut()
    {
        let _ = program.kill();
    }
}

/// A server that is known, and the person's own name for it: a line each, as
/// GTK keeps its bookmarks. A space in an address is written as `%20`.
type Kept = (Address, String);

fn kept(file: &Path) -> Vec<Kept> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let one = |line: &str| {
        let (address, called) = line.split_once(' ').unwrap_or((line, ""));
        Some((Address::read(address)?, called.trim().to_owned()))
    };
    text.lines().filter_map(one).collect()
}

/// Where GVfs shows what it has open.
fn shown_at() -> impl Iterator<Item = PathBuf> {
    let run = std::env::var_os("XDG_RUNTIME_DIR").map(|run| PathBuf::from(run).join("gvfs"));
    [run, Some(crate::places::home().join(".gvfs"))]
        .into_iter()
        .flatten()
}

/// Whether `path` is on another computer: on a server or in a cloud.
pub fn holds(path: &Path) -> bool {
    clouds::holds(path) || shown_at().any(|at| path.starts_with(at))
}

/// What GVfs has open: the address and the folder of each.
fn open_now() -> Vec<(Address, PathBuf)> {
    let all = shown_at()
        .filter_map(|at| std::fs::read_dir(at).ok())
        .flatten();
    let one = |one: std::fs::DirEntry| {
        let address = Address::of_folder(one.file_name().to_str()?)?;
        Some((address, one.path()))
    };
    let mut all: Vec<_> = all.flatten().filter_map(one).collect();
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all
}

/// Those kept, then what another app connected.
fn listed(kept: Vec<Kept>, open: Vec<(Address, PathBuf)>) -> Vec<Server> {
    let of = |address: &Address| {
        let mut open = open.iter();
        open.find_map(|(one, top)| Some((top.clone(), top.join(address.within(one)?))))
    };
    let mut all: Vec<Server> = Vec::new();
    for (address, called) in kept {
        let at = of(&address).map(|(top, at)| match at == top {
            true => (top, first(&address, at)),
            false => (top, at),
        });
        all.push(Server {
            address,
            called,
            at,
        });
    }
    for (address, top) in &open {
        let known = |one: &Server| one.at.as_ref().is_some_and(|at| at.0 == *top);
        if !all.iter().any(known) {
            all.push(Server {
                at: Some((top.clone(), first(address, top.clone()))),
                address: address.clone(),
                called: String::new(),
            });
        }
    }
    all
}

/// Where a whole server begins: an account's own folder, where it has one.
fn first(address: &Address, top: PathBuf) -> PathBuf {
    let own = top.join("home").join(&address.user);
    let whole = matches!(address.kind, Kind::Ssh | Kind::Ftp);
    match whole && !address.user.is_empty() && own.is_dir() {
        true => own,
        false => top,
    }
}

/// The folder of what was just connected, which GVfs shows a moment later.
fn appears(address: &Address) -> Result<PathBuf, Trouble> {
    let mut why = Trouble::NoTool;
    for tried in 0..30 {
        let one = listed(vec![(address.clone(), String::new())], open_now())
            .into_iter()
            .next();
        if let Some((top, at)) = one.and_then(|one| one.at) {
            if at.is_dir() {
                return Ok(at);
            }
            // The kernel may remember for a moment that nothing was there.
            why = match top.is_dir() {
                true if tried > 15 => return Err(Trouble::NoFolder),
                true => Trouble::NoFolder,
                false => Trouble::NoAnswer,
            };
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err(why)
}

fn gio() -> Command {
    let mut gio = Command::new("gio");
    // Its questions are read here, so they must be the ones known here.
    gio.env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    gio
}

/// What `gio mount` waits for at the end of what it said.
#[derive(Debug, PartialEq)]
enum Wants {
    User,
    /// A Windows domain, for which its own guess is right.
    Domain,
    Password,
    /// A question with numbered answers.
    Choice,
}

fn wants(said: &str) -> Option<Wants> {
    let line = said.rsplit('\n').next()?;
    if !line.ends_with(": ") {
        return None;
    }
    match line.split([' ', ':']).next()? {
        "User" => Some(Wants::User),
        "Domain" => Some(Wants::Domain),
        "Password" => Some(Wants::Password),
        "Choice" => Some(Wants::Choice),
        _ => None,
    }
}

/// What tells a server apart, out of the question about it: SSH's key, or a
/// web server's certificate.
fn mark(said: &str) -> String {
    let certificate = |line: &str| Some(line.split_once("Fingerprint (")?.1.to_owned());
    if let Some(line) = said.lines().find_map(certificate) {
        return line.replacen("): ", " ", 1);
    }
    let mut words = said.split(|c: char| c.is_whitespace() || "\"'“”".contains(c));
    let mark = words.find(|word| word.contains("SHA256:"));
    mark.map_or(String::new(), |mark| mark.trim_end_matches('.').to_owned())
}

fn connect(
    address: &Address,
    password: Option<&str>,
    slot: &Mutex<Option<Child>>,
    trust: impl Fn(String) -> bool,
) -> Result<(), Trouble> {
    let program = gio().arg("mount").arg(address.whole()).spawn();
    let mut program = program.map_err(|_| Trouble::NoTool)?;
    let pipes = (
        program.stdin.take(),
        program.stdout.take(),
        program.stderr.take(),
    );
    let (Some(mut to), Some(mut from), Some(mut errors)) = pipes else {
        return Err(Trouble::NoTool);
    };
    if let Ok(mut slot) = slot.lock() {
        *slot = Some(program);
    }
    let mut stopped = None;
    let (mut said, mut bytes, mut given) = (String::new(), [0; 1024], false);
    while let Ok(n @ 1..) = from.read(&mut bytes) {
        said.push_str(&String::from_utf8_lossy(&bytes[..n]));
        let answer = match wants(&said) {
            None => continue,
            Some(Wants::User) if address.user.is_empty() => Err(Trouble::WantsPassword),
            Some(Wants::User) => Ok(address.user.clone()),
            Some(Wants::Domain) => Ok(String::new()),
            Some(Wants::Password) if given && password.is_some() => Err(Trouble::WrongPassword),
            Some(Wants::Password) if given => Err(Trouble::WantsPassword),
            Some(Wants::Password) => {
                given = true;
                let known = || keyring::find(address);
                password
                    .map(str::to_owned)
                    .or_else(known)
                    .ok_or(Trouble::WantsPassword)
            }
            Some(Wants::Choice) if trust(mark(&said)) => Ok("1".into()),
            Some(Wants::Choice) => Err(Trouble::Stopped),
        };
        said.clear();
        let sent = answer.map(|answer| to.write_all(format!("{answer}\n").as_bytes()));
        if let Err(why) = sent {
            stopped = Some(why);
            end(slot);
            break;
        }
    }
    let mut words = String::new();
    let _ = errors.read_to_string(&mut words);
    let program = slot.lock().ok().and_then(|mut slot| slot.take());
    let ended = program.and_then(|mut program| program.wait().ok());
    match stopped {
        Some(why) => Err(why),
        None if ended.is_some_and(|ended| ended.success()) => Ok(()),
        None => trouble(&words, given),
    }
}

/// What the tool says went wrong, in our words where they are known.
fn trouble(said: &str, given: bool) -> Result<(), Trouble> {
    // "gio: sftp://box/: the words", among warnings of the libraries.
    let said = said.lines().find_map(|line| line.strip_prefix("gio: "));
    let said = said.unwrap_or_default();
    let has = |all: &[&str]| all.iter().any(|one| said.contains(one));
    Err(if has(&["already mounted"]) {
        return Ok(());
    } else if has(&[
        "Hostname not known",
        "not resolve",
        "not known",
        "Error resolving",
        "No such host",
    ]) {
        Trouble::NoComputer
    } else if has(&[
        "refused",
        "imed out",
        "No route",
        "unreachable",
        "Host is down",
    ]) {
        Trouble::NoAnswer
    } else if has(&["No such file", "Not Found", "Invalid argument"]) {
        Trouble::NoFolder
    } else if has(&["Host key verification failed", "HOST IDENTIFICATION"]) {
        Trouble::OtherKey
    } else if has(&["ermission denied", "uthentication", "Login incorrect"]) {
        match given {
            true => Trouble::WrongPassword,
            false => Trouble::WantsPassword,
        }
    } else if has(&["not supported", "doesn’t implement mount"]) {
        Trouble::NoTool
    } else if has(&["busy"]) {
        Trouble::Busy
    } else {
        Trouble::Said(said.rsplit(": ").next().unwrap_or_default().to_owned())
    })
}

/// The shared folders of a computer, without those meant for printers and
/// its keepers.
fn shares(address: &Address) -> Vec<String> {
    let out = gio().arg("list").arg(address.whole()).output();
    let out = out.map_or(Vec::new(), |out| out.stdout);
    let all = String::from_utf8_lossy(&out);
    let all = all.lines().filter(|one| !one.ends_with('$'));
    all.map(str::to_owned).collect()
}

fn disconnect(top: &Path) -> Result<(), Trouble> {
    // With nothing to read, a question whether to go on all the same is a no.
    let mut gio = gio();
    gio.args(["mount", "-u"]).arg(top).stdin(Stdio::null());
    let out = gio.output().map_err(|_| Trouble::NoTool)?;
    if out.status.success() {
        return Ok(());
    }
    if String::from_utf8_lossy(&out.stdout).contains("busy") {
        return Err(Trouble::Busy);
    }
    trouble(&String::from_utf8_lossy(&out.stderr), true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_servers_of_one_name_are_told_apart() {
        let all = ["ftp://ann@box/", "dav://ann@box/", "sftp://ann@nas/srv"];
        let all = all.map(|one| Address::read(one).unwrap());
        let server = |address| Server {
            address,
            called: String::new(),
            at: None,
        };
        let mut all = all.map(server);
        assert_eq!(
            names(all.iter()),
            ["box (FTP)", "box (Web folder)", "srv on nas"]
        );
        all[0].called = "Garden photos".into();
        assert_eq!(names(all.iter()), ["Garden photos", "box", "srv on nas"]);
    }

    #[test]
    fn a_server_keeps_the_name_a_person_gave_it() {
        let file = std::env::temp_dir().join(format!("edel-files-names-{}", std::process::id()));
        // As an earlier version wrote it, without names.
        std::fs::write(&file, "sftp://ann@box/My%20films\n").unwrap();
        let mut servers = Servers::start(Arc::new(|| ()), Some(file.clone()));
        let films = Address::read("sftp://ann@box/My films").unwrap();
        let nas = Address::read("smb://nas/Family").unwrap();
        servers.call(&films, "  Film   night\n");
        servers.call(&nas, "Family");
        servers.keep(&films);
        let all = [(films.clone(), "Film night"), (nas.clone(), "Family")];
        assert_eq!(kept(&file), all.map(|one| (one.0, one.1.to_owned())));
        servers.call(&films, "");
        servers.forget(&nas);
        assert_eq!(kept(&file), [(films, String::new())]);
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn an_address_is_read_as_people_write_it() {
        let text = |words: &str| Address::read(words).map(|one| one.text());
        for (words, want) in [
            (
                "sftp://ann@box/srv/My films/",
                "sftp://ann@box/srv/My%20films",
            ),
            ("ssh://box:2222", "sftp://box:2222/"),
            (r"\\nas\Family\Photos", "smb://nas/Family/Photos"),
            ("SMB://WORK;ann@nas/Family", "smb://WORK;ann@nas/Family"),
            (
                "davs://cloud.example/dav/a%20b",
                "davs://cloud.example/dav/a%20b",
            ),
            ("sftp://[fe80::1]:22/", "sftp://[fe80::1]:22/"),
            // A password in it is neither used nor kept.
            ("ftp://ann:secret@box/", "ftp://ann@box/"),
        ] {
            assert_eq!(text(words).as_deref(), Some(want), "{words}");
        }
        for odd in [
            "/home/ann",
            "sftp://",
            "sftp://-oProxyCommand=x/",
            "http://a/",
            "smb://a b/",
        ] {
            assert_eq!(text(odd), None, "{odd}");
        }
    }

    #[test]
    fn what_gvfs_has_open_is_found_again() {
        let open = |name: &str| {
            (
                Address::of_folder(name).unwrap(),
                Path::new("/g").join(name),
            )
        };
        let names = [
            "smb-share:server=nas,share=family,user=ann",
            "sftp:host=box,port=2222,user=ann",
            "dav:host=cloud.example,ssl=true,user=ann,prefix=%2Fdav%2Fann",
        ];
        let kept = [
            "smb://nas/Family/Photos",
            "sftp://bob@box:2222/",
            "davs://cloud.example/dav/ann",
        ];
        let kept = kept.iter().filter_map(|one| Address::read(one));
        let kept = kept.map(|one| (one, String::new())).collect();
        let all = listed(kept, names.map(open).into());
        let at = |n: usize| all[n].at.as_ref().map(|at| at.1.clone());
        assert_eq!(at(0), Some(Path::new("/g").join(names[0]).join("Photos")));
        assert_eq!(at(1), None, "another person's");
        assert_eq!(at(2), Some(Path::new("/g").join(names[2])));
        // What another app connected comes last.
        assert_eq!(
            (all.len(), all[3].address.text()),
            (4, "sftp://ann@box:2222/".into())
        );
    }

    /// With `EDEL_TEST_SERVERS`, a line for each: address, a tab, password.
    /// It connects, reads, refuses a wrong password and disconnects.
    #[test]
    #[ignore = "needs a server"]
    fn a_real_server_opens_and_leaves() {
        let all = std::env::var("EDEL_TEST_SERVERS").unwrap();
        // Trusts whom it is asked about.
        let next = |servers: &mut Servers| {
            for _ in 0..300 {
                match servers.hear().pop() {
                    Some(News::Unknown(mark)) => {
                        assert!(mark.len() > 40, "{mark:?}");
                        servers.trust(true);
                    }
                    Some(news) => return news,
                    None => thread::sleep(Duration::from_millis(100)),
                }
            }
            panic!("no answer in 30 seconds");
        };
        let mut servers = Servers::start(Arc::new(|| ()), None);
        for line in all.lines() {
            let (address, password) = line.split_once('\t').unwrap();
            let address = Address::read(address).unwrap();
            keyring::forget(&address).unwrap();
            for (word, want) in [
                (None, Trouble::WantsPassword),
                (Some("wrong"), Trouble::WrongPassword),
            ] {
                if address.path.is_empty() && address.kind == Kind::Windows {
                    // GVfs keeps the list of shares open from before.
                    break;
                }
                servers.connect(address.clone(), word.map(str::to_owned), true);
                match next(&mut servers) {
                    News::Failed(why) => assert_eq!(why, want, "{line}"),
                    News::In(..) => panic!("{line}: open without its password"),
                    _ => panic!("{line}: something else"),
                }
            }
            servers.connect(address.clone(), Some(password.into()), true);
            let at = match next(&mut servers) {
                News::In(_, at, kept) => {
                    assert!(kept);
                    at
                }
                News::Shares(all) => {
                    println!("{line}: {all:?}");
                    assert!(!all.is_empty());
                    continue;
                }
                News::Failed(why) => panic!("{line}: {why:?}"),
                _ => panic!("{line}: something else"),
            };
            println!("{line}: {}", at.display());
            assert!(std::fs::read_dir(&at).unwrap().count() > 0);
            let all = listed(Vec::new(), open_now());
            let one = all
                .iter()
                .find(|one| at.starts_with(&one.at.as_ref().unwrap().0));
            servers.disconnect(one.unwrap());
            assert!(matches!(next(&mut servers), News::Out(_, Ok(()))));
            // Not by the path, which the kernel remembers for a second.
            assert!(!open_now().iter().any(|one| at.starts_with(&one.1)));
            // Again with the password in the keyring, then without it.
            servers.connect(address.clone(), None, false);
            assert!(matches!(next(&mut servers), News::In(..)));
            servers.disconnect(one.unwrap());
            assert!(matches!(next(&mut servers), News::Out(_, Ok(()))));
            keyring::forget(&address).unwrap();
            servers.connect(address.clone(), None, false);
            let news = next(&mut servers);
            assert!(matches!(news, News::Failed(Trouble::WantsPassword)));
        }
        for (address, want) in [
            ("sftp://no-such-computer.invalid/", Trouble::NoComputer),
            ("sftp://ann@localhost:9/", Trouble::NoAnswer),
            ("smb://localhost:9/Family", Trouble::NoAnswer),
        ] {
            servers.connect(Address::read(address).unwrap(), Some("x".into()), true);
            match next(&mut servers) {
                News::Failed(why) => assert_eq!(why, want, "{address}"),
                _ => panic!("{address}"),
            }
        }
    }

    #[test]
    fn the_questions_of_the_tool_are_known() {
        for (said, want) in [
            ("User [ann]: ", Some(Wants::User)),
            ("a line\nDomain [WORKGROUP]: ", Some(Wants::Domain)),
            ("Enter password for x\nPassword: ", Some(Wants::Password)),
            ("[1] Yes\n[2] No\nChoice: ", Some(Wants::Choice)),
            ("Authentication Required\n", None),
            ("Pass", None),
        ] {
            assert_eq!(wants(said), want, "{said}");
        }
        assert_eq!(
            mark("sent by “box” is “SHA256:abc+/1”. Go on?"),
            "SHA256:abc+/1"
        );
        let web = "\tIdentity: box\n\tFingerprint (SHA1): 3D 16\n\n[1] Yes\nChoice: ";
        assert_eq!(mark(web), "SHA1 3D 16");
        let said = "gio: sftp://box/: Something odd";
        assert_eq!(
            trouble(said, false),
            Err(Trouble::Said("Something odd".into()))
        );
    }
}

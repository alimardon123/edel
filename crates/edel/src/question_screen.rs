//! Asks the person a question no program can answer for them (M8.114), on
//! a screen of its own: a free terminal, the compositor and shell-ui there
//! as the login screen's user (`edel-compositor --ask`), and two pipes.
//! seatd takes the screen, the keyboard and the pointer from the desktop,
//! as at any switch of terminals, and gives them back after. `edel`
//! compares the number itself, and whatever is not that number is a no.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, chown};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use edel::places;
use edel::question::{Answer, DIGITS, END, Question, WRONG};

/// How long the question may take to show, on a slow stick with no
/// graphics driver.
const SHOWN_IN: Duration = Duration::from_secs(30);

/// How long the person may take over each number.
const ANSWER_IN: Duration = Duration::from_secs(120);

/// How many numbers may be typed.
const TRIES: usize = 3;

/// How long the screen may take to close before it is ended.
const CLOSES_IN: Duration = Duration::from_secs(3);

/// How long a switch of terminals may take.
const SWITCHES_IN: Duration = Duration::from_secs(5);

// linux/vt.h; libc names none of them.
const VT_OPENQRY: u32 = 0x5600;
const VT_GETSTATE: u32 = 0x5603;
pub(crate) const VT_ACTIVATE: u32 = 0x5606;
const VT_DISALLOCATE: u32 = 0x5608;

/// linux/vt.h's `vt_stat`.
#[repr(C)]
#[derive(Default)]
struct VtStat {
    active: libc::c_ushort,
    signal: libc::c_ushort,
    state: libc::c_ushort,
}

/// Why nobody said yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum No {
    /// Cancel, or the wrong number each time.
    Said,
    /// Nothing was typed in time, or the screen was left.
    Silent,
    /// The question never showed.
    NotShown,
}

/// Whether this system can show the question: the screen's service runs
/// and both programs are here.
pub fn can_ask() -> bool {
    Path::new(places::SEATD_SOCKET).exists()
        && [places::COMPOSITOR, places::SHELL_UI]
            .iter()
            .all(|program| Path::new(program).exists())
}

/// A number for one question.
pub fn number() -> Result<String> {
    let mut bytes = [0u8; 4];
    File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .context("could not read the random numbers from /dev/urandom")?;
    let number = u32::from_ne_bytes(bytes) % 10u32.pow(DIGITS as u32);
    Ok(format!("{number:0DIGITS$}"))
}

/// Shows `question` and waits for its number: `Ok(Ok(()))` when the person
/// typed it, and the desktop's screen is back either way. Nothing is
/// printed while the question has the screen, as the caller's terminal may
/// be one a program stopped reading.
pub fn ask(question: &Question) -> Result<Result<(), No>> {
    leave_the_caller();
    let account = Account::greeter()?;
    let _folder = Folder::new(&account)?;
    let terminal = Terminal::take()?;
    let mut child = start(&account, terminal.number)?;
    let answer = converse(&mut child, question);
    end(&mut child);
    drop(terminal);
    answer
}

/// Undoes what the program that started `edel` may have set for it and an
/// exec keeps: signals ignored, so that programs `edel` runs can be waited
/// for, timers and limits. Before the plan is made, so it is made whole.
pub fn start_clean() {
    // SAFETY: the default action installs no handler.
    unsafe { libc::signal(libc::SIGCHLD, libc::SIG_DFL) };
    let never = libc::itimerval {
        it_interval: libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        },
        it_value: libc::timeval {
            tv_sec: 0,
            tv_usec: 0,
        },
    };
    for timer in [libc::ITIMER_REAL, libc::ITIMER_VIRTUAL, libc::ITIMER_PROF] {
        // SAFETY: the timer is read from a value that outlives the call.
        unsafe { libc::setitimer(timer, &never, std::ptr::null_mut()) };
    }
    for limit in [
        libc::RLIMIT_CPU,
        libc::RLIMIT_FSIZE,
        libc::RLIMIT_DATA,
        libc::RLIMIT_AS,
        libc::RLIMIT_NPROC,
        libc::RLIMIT_MEMLOCK,
    ] {
        let none = libc::rlimit {
            rlim_cur: libc::RLIM_INFINITY,
            rlim_max: libc::RLIM_INFINITY,
        };
        // SAFETY: the limit is read from a value that outlives the call.
        unsafe { libc::setrlimit(limit, &none) };
    }
    let files = libc::rlimit {
        rlim_cur: 1024,
        rlim_max: 4096,
    };
    // SAFETY: as above; the others take numbers only.
    unsafe {
        libc::setrlimit(libc::RLIMIT_NOFILE, &files);
        libc::umask(0o022);
        libc::setpriority(libc::PRIO_PROCESS as _, 0, 0);
    }
}

/// Leaves behind what the program that started `edel` could reach it by
/// while it asks: the signals of a terminal, its folder, its control group.
fn leave_the_caller() {
    for signal in [
        libc::SIGHUP,
        libc::SIGINT,
        libc::SIGQUIT,
        libc::SIGTSTP,
        libc::SIGTTIN,
        libc::SIGTTOU,
        libc::SIGXCPU,
        libc::SIGXFSZ,
    ] {
        // SAFETY: ignoring a signal installs no handler.
        unsafe { libc::signal(signal, libc::SIG_IGN) };
    }
    let _ = fs::write("/proc/self/oom_score_adj", "0");
    let _ = fs::write("/sys/fs/cgroup/cgroup.procs", "0");
    let _ = std::env::set_current_dir("/");
}

/// The login screen's user, whom no person's program can touch.
struct Account {
    uid: u32,
    gid: u32,
    groups: Vec<libc::gid_t>,
}

impl Account {
    fn greeter() -> Result<Account> {
        Account::from(
            places::GREETER_USER,
            &fs::read_to_string("/etc/passwd")?,
            &fs::read_to_string("/etc/group")?,
        )
        .context("no account for the login screen")
    }

    fn from(name: &str, passwd: &str, group: &str) -> Option<Account> {
        let mut fields = passwd
            .lines()
            .map(|line| line.split(':').collect::<Vec<_>>())
            .find(|fields| fields.first() == Some(&name))?
            .into_iter()
            .skip(2);
        let (uid, gid) = (fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        let groups = group
            .lines()
            .filter_map(|line| {
                let fields: Vec<&str> = line.split(':').collect();
                let [_, _, id, members] = fields[..] else {
                    return None;
                };
                members
                    .split(',')
                    .any(|m| m == name)
                    .then(|| id.parse().ok())?
            })
            .chain([gid])
            .collect();
        (uid != 0).then_some(Account { uid, gid, groups })
    }
}

/// The question's own runtime folder and home, gone with it.
struct Folder;

impl Folder {
    fn new(account: &Account) -> Result<Folder> {
        let dir = Path::new(places::QUESTION_DIR);
        let _ = fs::remove_dir_all(dir);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dir)
            .and_then(|()| chown(dir, Some(account.uid), Some(account.gid)))
            .with_context(|| format!("could not make {}", dir.display()))?;
        Ok(Folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(places::QUESTION_DIR);
    }
}

/// The terminal the question stands on, and the one to go back to.
struct Terminal {
    front: File,
    number: u16,
    before: u16,
    /// Open for as long as the question stands, so nothing else is given it.
    own: Option<File>,
}

impl Terminal {
    fn take() -> Result<Terminal> {
        let front = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/tty0")
            .context("could not open the screen's terminal")?;
        let before = active(&front)?;
        let mut free: libc::c_int = -1;
        // SAFETY: the request writes one int, which outlives the call.
        let asked = unsafe { libc::ioctl(front.as_raw_fd(), VT_OPENQRY as _, &mut free) };
        let number = u16::try_from(free).ok().filter(|n| asked == 0 && *n > 0);
        let Some(number) = number else {
            bail!("no free terminal for the question");
        };
        let mut own = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY)
            .open(PathBuf::from(format!("/dev/tty{number}")))
            .context("could not open a terminal for the question")?;
        // Until the question is drawn the terminal stays black: no cursor,
        // and no key typed is shown.
        let _ = own.write_all(b"\x1b[2J\x1b[?25l");
        // SAFETY: both calls use a value that outlives them, and all zero
        // is a valid one to fill.
        unsafe {
            let mut mode: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(own.as_raw_fd(), &mut mode) == 0 {
                mode.c_lflag &= !libc::ECHO;
                libc::tcsetattr(own.as_raw_fd(), libc::TCSANOW, &mode);
            }
        }
        let terminal = Terminal {
            front,
            number,
            before,
            own: Some(own),
        };
        if !terminal.switch(number) {
            bail!("the screen did not change to the question's terminal");
        }
        Ok(terminal)
    }

    /// Switches to terminal `to`. The kernel drops a switch while a
    /// compositor still opens or closes, so this looks whether it took and
    /// asks again, and never waits in the kernel.
    fn switch(&self, to: u16) -> bool {
        let until = Instant::now() + SWITCHES_IN;
        loop {
            // SAFETY: the request takes a number.
            unsafe {
                libc::ioctl(
                    self.front.as_raw_fd(),
                    VT_ACTIVATE as _,
                    libc::c_ulong::from(to),
                )
            };
            for _ in 0..10 {
                if active(&self.front).ok() == Some(to) {
                    return true;
                }
                sleep(Duration::from_millis(20));
            }
            if Instant::now() > until {
                return false;
            }
        }
    }
}

/// Back to the desktop however the question ended, unless the person
/// already went to another terminal.
impl Drop for Terminal {
    fn drop(&mut self) {
        if active(&self.front).ok() == Some(self.number) {
            self.switch(self.before);
        }
        self.own = None;
        // SAFETY: the request takes a number.
        unsafe {
            libc::ioctl(
                self.front.as_raw_fd(),
                VT_DISALLOCATE as _,
                libc::c_ulong::from(self.number),
            )
        };
    }
}

fn active(front: &File) -> Result<u16> {
    let mut stat = VtStat::default();
    // SAFETY: the request fills the struct, which outlives the call.
    if unsafe { libc::ioctl(front.as_raw_fd(), VT_GETSTATE as _, &mut stat) } != 0 {
        return Err(io::Error::last_os_error()).context("could not read which terminal shows");
    }
    Ok(stat.active)
}

/// The compositor on terminal `number`, with shell-ui in it.
fn start(account: &Account, number: u16) -> Result<Child> {
    let log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(places::QUESTION_LOG)
        .with_context(|| format!("could not write {}", places::QUESTION_LOG))?;
    let mut command = Command::new(places::COMPOSITOR);
    command
        .args(["--ask", "--", places::SHELL_UI, "--ask"])
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")
        .env("HOME", places::QUESTION_DIR)
        .env("USER", places::GREETER_USER)
        .env("LOGNAME", places::GREETER_USER)
        .env("XDG_RUNTIME_DIR", places::QUESTION_DIR)
        .env("XDG_VTNR", number.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(log);
    let (uid, gid, groups) = (account.uid, account.gid, account.groups.clone());
    let edel = std::process::id() as libc::pid_t;
    // SAFETY: between fork and exec the closure only makes system calls,
    // on values made before the fork.
    unsafe {
        command.pre_exec(move || {
            // Every file the caller left open closes at the exec; Rust's
            // own pipe for a failed exec still works until then.
            let cloexec: libc::c_uint = 4;
            let all = libc::syscall(libc::SYS_close_range, 3u32, u32::MAX, cloexec);
            let done = all == 0
                && libc::setsid() != -1
                && libc::setgroups(groups.len() as _, groups.as_ptr()) == 0
                && libc::setresgid(gid, gid, gid) == 0
                && libc::setresuid(uid, uid, uid) == 0
                // After the change of user, which clears it.
                && libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) == 0;
            if !done {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != edel {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    command.spawn().context("could not start the question")
}

/// Hands over the question and listens until the number is typed or it is
/// a no.
fn converse(child: &mut Child, question: &Question) -> Result<Result<(), No>> {
    let (Some(mut to), Some(from)) = (child.stdin.take(), child.stdout.take()) else {
        bail!("no pipe to the question");
    };
    let (sender, answers) = channel();
    std::thread::spawn(move || {
        // No honest line is longer than this.
        for line in BufReader::new(from.take(4096)).lines() {
            let Some(answer) = line.ok().and_then(|l| Answer::from_line(&l)) else {
                break;
            };
            if sender.send(answer).is_err() {
                break;
            }
        }
    });
    let mut text = question.to_text()?.into_bytes();
    text.push(END);
    if to.write_all(&text).is_err() {
        return Ok(Err(No::NotShown));
    }
    Ok(listen(&answers, &question.number, || {
        let _ = to.write_all(WRONG.as_bytes());
        let _ = to.write_all(&[END]);
    }))
}

/// The answer to a question whose number is `number`; `wrong` tells the
/// screen of a wrong one.
fn listen(answers: &Receiver<Answer>, number: &str, mut wrong: impl FnMut()) -> Result<(), No> {
    if answers.recv_timeout(SHOWN_IN) != Ok(Answer::Shown) {
        return Err(No::NotShown);
    }
    for left in (0..TRIES).rev() {
        match answers.recv_timeout(ANSWER_IN) {
            Ok(Answer::Number(typed)) if typed == number => return Ok(()),
            Ok(Answer::Number(_)) if left > 0 => wrong(),
            Ok(_) => return Err(No::Said),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(No::Silent);
            }
        }
    }
    Err(No::Said)
}

/// Waits for the screen to close, its pipe being shut, and ends it and all
/// it started if it does not.
fn end(child: &mut Child) {
    let until = Instant::now() + CLOSES_IN;
    while Instant::now() < until {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    // Its own session is its own group, shell-ui in it.
    // SAFETY: the call takes numbers; the child is not yet reaped, or its
    // group is empty.
    unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(answers: &[Answer]) -> (Result<(), No>, usize) {
        let (sender, receiver) = channel();
        for answer in answers {
            sender.send(answer.clone()).unwrap();
        }
        drop(sender);
        let mut wrongs = 0;
        let said = listen(&receiver, "0042", || wrongs += 1);
        (said, wrongs)
    }

    fn typed(number: &str) -> Answer {
        Answer::Number(number.into())
    }

    #[test]
    fn only_the_number_after_the_question_showed_is_a_yes() {
        assert_eq!(told(&[Answer::Shown, typed("0042")]), (Ok(()), 0));
        assert_eq!(
            told(&[Answer::Shown, typed("1"), typed("2"), typed("0042")]),
            (Ok(()), 2)
        );
        assert_eq!(told(&[typed("0042")]).0, Err(No::NotShown));
        assert_eq!(told(&[]).0, Err(No::NotShown));
    }

    #[test]
    fn everything_else_is_a_no() {
        assert_eq!(told(&[Answer::Shown]).0, Err(No::Silent));
        assert_eq!(
            told(&[Answer::Shown, Answer::Cancel, typed("0042")]).0,
            Err(No::Said)
        );
        assert_eq!(
            told(&[Answer::Shown, Answer::Shown, typed("0042")]).0,
            Err(No::Said)
        );
        let wrong = typed("1234");
        assert_eq!(
            told(&[
                Answer::Shown,
                wrong.clone(),
                wrong.clone(),
                wrong,
                typed("0042")
            ]),
            (Err(No::Said), 2)
        );
    }

    #[test]
    fn a_number_has_all_its_digits() {
        for _ in 0..50 {
            let number = number().unwrap();
            assert_eq!(
                Answer::from_line(&Answer::Number(number.clone()).to_line()),
                Some(Answer::Number(number))
            );
        }
    }

    #[test]
    fn the_login_screens_user_comes_with_its_groups_and_is_never_root() {
        let group = "root:x:0:\nvideo:x:27:greetd,live\nseat:x:108:greetd\nlive:x:990:\n";
        let passwd = "root:x:0:0::/root:/bin/sh\ngreetd:x:104:107::/var/lib/greetd:/sbin/nologin\n";
        let account = Account::from("greetd", passwd, group).unwrap();
        assert_eq!((account.uid, account.gid), (104, 107));
        assert_eq!(account.groups, [27, 108, 107]);
        assert!(Account::from("root", passwd, group).is_none());
        assert!(Account::from("live", passwd, group).is_none());
    }
}

//! Ending processes safely. A pid can be given to a new process once the old
//! one has ended, so a signal sent by number could reach the wrong program.
//! Each process is therefore first held by a pidfd, which names the process
//! itself, then its start time is checked against the one the list showed,
//! and only then is the signal sent through the pidfd. A process that has
//! ended, or a number now used by another one, is skipped, not an error.

use std::fs;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::Path;

use crate::model::ProcessId;
use crate::processes::started;

/// How to end a process: `Ask` lets it clean up (SIGTERM), `Force` cannot be
/// refused (SIGKILL).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    Ask,
    Force,
}

/// What became of one process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The signal was sent.
    Sent,
    /// It has ended, or its number is now another process: nothing to do.
    Skipped,
    /// The kernel refused, usually because it belongs to someone else.
    Refused,
}

/// Sends the signal to each process that is still the one shown, and says
/// how many it reached. Pid 1 and the Task Manager's own process are never
/// signalled. A refusal does not stop the others; the error comes after them.
pub fn end(root: &Path, processes: &[ProcessId], how: How) -> Result<usize, String> {
    let me = std::process::id() as i32;
    let signal = match how {
        How::Ask => libc::SIGTERM,
        How::Force => libc::SIGKILL,
    };
    let mut reached = 0;
    let mut refused = false;
    for process in processes {
        if process.pid <= 1 || process.pid == me {
            continue;
        }
        match signal_one(root, process, signal) {
            Outcome::Sent => reached += 1,
            Outcome::Skipped => {}
            Outcome::Refused => refused = true,
        }
    }
    if refused {
        return Err(edel::i18n::tr(
            "Some processes belong to someone else, so they could not be ended.",
        )
        .to_string());
    }
    Ok(reached)
}

fn signal_one(root: &Path, process: &ProcessId, signal: libc::c_int) -> Outcome {
    // SAFETY: pidfd_open takes a pid and flags only; it reads no memory.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, process.pid, 0) };
    let Ok(raw) = i32::try_from(fd) else {
        return failure();
    };
    if raw < 0 {
        return failure();
    }
    // SAFETY: `raw` is a new pidfd that nothing else holds, so this is its only owner.
    let pidfd = unsafe { OwnedFd::from_raw_fd(raw) };

    let path = root.join("proc").join(process.pid.to_string()).join("stat");
    let Ok(stat) = fs::read_to_string(path) else {
        return Outcome::Skipped;
    };
    if started(&stat) != Some(process.started) {
        return Outcome::Skipped;
    }

    // SAFETY: the pidfd is live for the call; a null siginfo is the kernel's
    // own default, which is what kill(2) sends.
    let sent = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            pidfd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if sent == 0 { Outcome::Sent } else { failure() }
}

/// The outcome of the last system call that failed: gone or refused.
fn failure() -> Outcome {
    match std::io::Error::last_os_error().raw_os_error() {
        Some(libc::ESRCH) => Outcome::Skipped,
        _ => Outcome::Refused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;
    use std::process::{Child, Command};

    fn root() -> &'static Path {
        Path::new("/")
    }

    /// A `sleep` of our own and its identity as the list would show it.
    fn sleeper() -> (Child, ProcessId) {
        let child = Command::new("sleep")
            .arg("30")
            .spawn()
            .expect("sleep starts in a test");
        let pid = child.id() as i32;
        let stat = fs::read_to_string(format!("/proc/{pid}/stat"))
            .expect("the stat of the child in a test");
        let started = started(&stat).expect("the start time of the child in a test");
        (child, ProcessId { pid, started })
    }

    #[test]
    fn a_child_is_ended_by_ask() {
        let (mut child, id) = sleeper();
        assert_eq!(end(root(), &[id], How::Ask), Ok(1));
        let status = child.wait().expect("the child ends in a test");
        assert_eq!(status.signal(), Some(libc::SIGTERM));
    }

    #[test]
    fn a_child_is_ended_by_force() {
        let (mut child, id) = sleeper();
        assert_eq!(end(root(), &[id], How::Force), Ok(1));
        let status = child.wait().expect("the child ends in a test");
        assert_eq!(status.signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn a_number_with_another_start_time_is_left_alone() {
        let (mut child, id) = sleeper();
        let other = ProcessId {
            pid: id.pid,
            started: id.started + 1,
        };
        assert_eq!(end(root(), &[other], How::Force), Ok(0));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(
            child
                .try_wait()
                .expect("the child can be asked in a test")
                .is_none()
        );
        child.kill().expect("the test cleans up its child");
        child.wait().expect("the test cleans up its child");
    }

    #[test]
    fn a_process_that_has_gone_is_not_an_error() {
        // A pid far above any the kernel hands out here.
        let gone = ProcessId {
            pid: 0x3fff_ff00,
            started: 0,
        };
        assert_eq!(end(root(), &[gone], How::Ask), Ok(0));
    }

    #[test]
    fn pid_one_and_our_own_process_are_never_signalled() {
        let me = ProcessId {
            pid: std::process::id() as i32,
            started: 0,
        };
        let init = ProcessId { pid: 1, started: 0 };
        assert_eq!(end(root(), &[me, init], How::Force), Ok(0));
    }

    #[test]
    fn the_start_time_is_field_22_after_a_name_with_brackets() {
        let line = "42 (we (ird) name) S 1 42 42 0 -1 4194304 1 2 3 4 5 6 7 8 9 10 11 12 777 99";
        assert_eq!(started(line), Some(777));
        assert_eq!(started("42 (short"), None);
        assert_eq!(started(""), None);
    }
}

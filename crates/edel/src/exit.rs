//! Every exit status `edel` ends with (M8.91), so Settings, a script and an
//! agent tell apart what happened without reading words that are
//! translated (the M8.15 messages audit's row 44). The numbers of a
//! failure's cause are sysexits.h's, which other tools use for the same
//! causes. [`ALL`] is the guide's table of them.

use std::fmt;

/// Done.
pub const DONE: u8 = 0;
/// The command failed, or `edel settings diff` or `check` found something.
pub const FAILED: u8 = 1;
/// The command line was wrong; clap, which reads it, ends with this number.
pub const USAGE: u8 = 2;
/// A command that needs a yes got a no, or nobody could give one.
pub const NOT_CONFIRMED: u8 = 3;
/// The command refused because the person may not change the system
/// (sysexits.h's EX_NOPERM).
pub const REFUSED: u8 = 77;
/// A download failed, so the network or the server could not be reached
/// (sysexits.h's EX_UNAVAILABLE).
pub const OFFLINE: u8 = 69;
/// The password typed for doas, or the check of the privilege, was wrong, so
/// nothing changed and Settings asks again (sysexits.h's EX_NOUSER).
pub const WRONG_PASSWORD: u8 = 67;
/// The reader of `edel`'s output went away first, as `grep -q` or `head`
/// does once it has seen enough: what a shell reports for a program a
/// closed pipe stops (128 and SIGPIPE's 13).
pub const CLOSED_PIPE: u8 = 141;

/// Every status, in the order of its number, with what it means, as the
/// guide's commands page shows them.
pub const ALL: &[(u8, &str)] = &[
    (DONE, "Done, or nothing to do"),
    (
        FAILED,
        "Failed; the line on standard error says what, why and what to do. `edel settings diff` also ends so when apply would change something, and `edel settings check` when it finds a mistake",
    ),
    (
        USAGE,
        "The command line was wrong: an unknown command or option, or a value missing",
    ),
    (
        NOT_CONFIRMED,
        "The command needs a yes and got none, or there was no terminal to ask on; nothing was changed. Without a terminal, add `--yes` once you have read the plan",
    ),
    (
        WRONG_PASSWORD,
        "The password was wrong; nothing was changed",
    ),
    (
        OFFLINE,
        "A download failed: the network or the server could not be reached",
    ),
    (
        REFUSED,
        "Refused, and nothing was changed: most often only an administrator may do it; the line on standard error says why",
    ),
    (
        CLOSED_PIPE,
        "The program reading the output stopped reading, as `head` does",
    ),
];

/// Ends `edel` at once with `code`, for a command that has said all it has
/// to say; any other failure is an error `main` ends with.
pub fn now(code: u8) -> ! {
    std::process::exit(i32::from(code))
}

/// Ends `edel` quietly with [`CLOSED_PIPE`] when its output's reader has
/// gone, in place of the panic Rust's `println!` raises there ("failed
/// printing to stdout: Broken pipe"). A hook rather than SIGPIPE's default,
/// so a child that closes its stdin early still comes back as an error to
/// the command writing to it, never as `edel` killed halfway through.
pub fn quiet_on_closed_pipe() {
    let others = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let words = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied());
        if words.is_some_and(closed_pipe) {
            now(CLOSED_PIPE);
        }
        others(info);
    }));
}

/// Whether a panic's words are the print macros' for a reader gone away.
fn closed_pipe(words: &str) -> bool {
    words.starts_with("failed printing to std") && words.contains("Broken pipe")
}

/// A failure that ends `edel` with `code`; its words are `message`.
/// Used as an error or as an error's context, so `main` finds it anywhere
/// in the chain.
#[derive(Debug)]
pub struct Coded {
    pub code: u8,
    pub message: String,
}

impl Coded {
    /// A failure that ends `edel` with `code`, saying `message`.
    pub fn new(code: u8, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for Coded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Coded {}

/// The exit status for `err`: a [`Coded`] anywhere in its chain gives its
/// code, else [`FAILED`].
pub fn code_of(err: &anyhow::Error) -> u8 {
    err.downcast_ref::<Coded>().map_or(FAILED, |c| c.code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{Context, anyhow};

    /// Every status is in the guide's table once, in order, and the ones
    /// scripts already use keep their numbers.
    #[test]
    fn the_table_holds_every_status() {
        let numbers: Vec<u8> = ALL.iter().map(|(n, _)| *n).collect();
        assert_eq!(numbers, [0, 1, 2, 3, 67, 69, 77, 141]);
        let owner = include_str!("exit.rs");
        let named = owner
            .lines()
            .filter(|l| l.starts_with("pub const ") && l.contains(": u8 ="))
            .count();
        assert_eq!(named, ALL.len(), "a status is missing from exit::ALL");
    }

    #[test]
    fn a_coded_context_or_error_gives_its_code_and_others_give_one() {
        let offline = Err::<(), _>(std::io::Error::other("x"))
            .with_context(|| Coded::new(OFFLINE, "could not download"))
            .unwrap_err();
        assert_eq!(code_of(&offline), 69);
        assert_eq!(format!("{offline:#}"), "could not download: x");
        assert_eq!(code_of(&anyhow!("x")), 1);
        let refused = anyhow::Error::new(Coded::new(REFUSED, "no")).context("outer");
        assert_eq!(code_of(&refused), 77);
        assert_eq!(format!("{refused:#}"), "outer: no");
        let wrong = anyhow::Error::new(Coded::new(WRONG_PASSWORD, "wrong password for ci"));
        assert_eq!(code_of(&wrong), 67);
        assert_eq!(format!("{wrong:#}"), "wrong password for ci");
    }

    #[test]
    fn only_a_print_to_a_closed_pipe_ends_quietly() {
        assert!(closed_pipe(
            "failed printing to stdout: Broken pipe (os error 32)"
        ));
        assert!(closed_pipe(
            "failed printing to stderr: Broken pipe (os error 32)"
        ));
        assert!(!closed_pipe(
            "failed printing to stdout: No space left on device (os error 28)"
        ));
        assert!(!closed_pipe("called `Option::unwrap()` on a `None` value"));
    }
}

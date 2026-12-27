//! The rest of a command the person typed before, offered while they type
//! its beginning again. Pure but for reading the shell's own history once.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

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

    /// What is left to type of the newest command that begins with `typed`.
    pub fn rest(&self, typed: &str) -> Option<&str> {
        if typed.trim().is_empty() || typed.starts_with(' ') {
            return None;
        }
        let rests = self
            .0
            .iter()
            .rev()
            .filter_map(|line| line.strip_prefix(typed));
        rests.into_iter().find(|rest| !rest.is_empty())
    }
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
        assert_eq!(past.rest("git st"), Some("ash"));
        assert_eq!(past.rest("git sta"), Some("sh"));
        assert_eq!(past.rest("git stat"), Some("us"));
        assert_eq!(past.rest("g"), Some("it push"));
        assert_eq!(past.rest("ls"), None);
        assert_eq!(past.rest("cargo"), None);
    }

    #[test]
    fn nothing_is_offered_for_nothing_and_a_secret_is_not_kept() {
        let mut past = Past::default();
        for line in [" secret", "#1735257600", "", "bell\x07"] {
            past.add(line);
        }
        assert!(past.0.is_empty());
        past.add("ls -l");
        assert_eq!(past.rest(""), None);
        assert_eq!(past.rest(" ls"), None);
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
        assert_eq!(past.rest("echo 3999"), Some("9"));
        assert!(Past::read(&file).0.is_empty());
    }

    #[test]
    fn only_a_bare_key_takes_it() {
        assert!(takes(b"\x1b[C") && takes(b"\x1bOF"));
        assert!(!takes(b"\x1b[1;5C") && !takes(b"l\x1b[C") && !takes(b""));
    }
}

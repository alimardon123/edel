//! What lies on the clipboard, and how files are written there, the way
//! every file manager on Linux reads it; with the `file://` addresses that
//! takes.

use std::path::{Path, PathBuf};

/// A list of addresses, for any app.
pub const FILES: &str = "text/uri-list";
/// The same with `copy` or `cut` over it, which file managers look for.
pub const MARKED: &str = "x-special/gnome-copied-files";
pub const TEXT: &str = "text/plain;charset=utf-8";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Board {
    /// To be moved by the paste.
    pub cut: bool,
    pub paths: Vec<PathBuf>,
}

pub fn written(board: &Board, name: &str) -> String {
    let addresses = || {
        board
            .paths
            .iter()
            .map(|path| format!("file://{}", escaped(path)))
    };
    match name {
        MARKED => {
            let how = if board.cut { "cut" } else { "copy" };
            std::iter::once(how.to_string())
                .chain(addresses())
                .collect::<Vec<_>>()
                .join("\n")
        }
        FILES => addresses().map(|one| one + "\r\n").collect(),
        _ => {
            let paths = board
                .paths
                .iter()
                .map(|path| path.to_string_lossy().into_owned());
            paths.collect::<Vec<_>>().join("\n")
        }
    }
}

/// Reads both forms; only the files of this computer.
pub fn read(text: &str) -> Board {
    let files = text.lines().filter_map(|line| {
        let line = line.trim_end();
        let line = line
            .strip_prefix("file://localhost")
            .map_or(line.into(), |rest| format!("file://{rest}"));
        from_address(&line)
    });
    Board {
        cut: text
            .lines()
            .next()
            .is_some_and(|line| line.trim_end() == "cut"),
        paths: files.collect(),
    }
}

/// The path a `file://` address names.
pub fn from_address(address: &str) -> Option<PathBuf> {
    let path = unescaped(address.strip_prefix("file://")?);
    path.is_absolute().then_some(path)
}

/// A path as addresses and the Trash's notes write it, `%20` for a space.
pub fn unescaped(text: &str) -> PathBuf {
    use std::os::unix::ffi::OsStringExt;
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = bytes
            .get(at + 1..at + 3)
            .and_then(|p| std::str::from_utf8(p).ok());
        match (bytes[at], pair.and_then(|p| u8::from_str_radix(p, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    PathBuf::from(std::ffi::OsString::from_vec(out))
}

/// The other way round.
pub fn escaped(path: impl AsRef<Path>) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for byte in path.as_ref().as_os_str().as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_copied_reads_back_the_same() {
        use std::os::unix::ffi::OsStringExt;
        let odd = std::ffi::OsString::from_vec(b"/tmp/\xff %41\n.txt".to_vec());
        for cut in [false, true] {
            let board = Board {
                cut,
                paths: vec!["/home/me/My photos".into(), odd.clone().into()],
            };
            assert_eq!(read(&written(&board, MARKED)), board);
            assert_eq!(read(&written(&board, FILES)).paths, board.paths);
        }
        let others =
            "# from Files\r\nfile://localhost/tmp/a\r\nhttps://example.org/a\r\ntrash:///b\r\n";
        assert_eq!(read(others).paths, [PathBuf::from("/tmp/a")]);
    }
}

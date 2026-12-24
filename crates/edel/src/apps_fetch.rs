//! Where the first download of the default apps stands (M8.107): one line
//! in `places::APPS_STATE`, written by `edel boot default-apps` and read by
//! shell-ui, which tells the person. It is there only on a machine that
//! lacked an app at this start.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

/// What asks for the download now, as the launcher's entry of a default app
/// that is still to come (`places::APPS_TO_COME`, M8.108) and the notice's
/// button run it.
pub const NOW: [&str; 4] = ["edel", "boot", "default-apps", "--now"];

/// How far the default apps are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppsFetch {
    /// They wait, as the connection has limited data (M8.106).
    Wait,
    /// The person asked for them and the machine is not online (M8.108).
    Offline,
    /// The stick being tried has too little room for them (M8.108), so
    /// nothing is fetched.
    Full,
    /// They download: `done` of the `total` that were missing are there.
    Downloading { done: usize, total: usize },
    /// The last try failed; the next one comes by itself.
    Failed,
    /// Every one is there.
    Ready,
}

impl fmt::Display for AppsFetch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppsFetch::Wait => write!(f, "wait"),
            AppsFetch::Offline => write!(f, "offline"),
            AppsFetch::Full => write!(f, "full"),
            AppsFetch::Downloading { done, total } => write!(f, "downloading {done} {total}"),
            AppsFetch::Failed => write!(f, "failed"),
            AppsFetch::Ready => write!(f, "ready"),
        }
    }
}

/// The state a file's `text` says; none for anything else.
pub fn parse(text: &str) -> Option<AppsFetch> {
    let mut words = text.split_whitespace();
    let state = match words.next()? {
        "wait" => AppsFetch::Wait,
        "offline" => AppsFetch::Offline,
        "full" => AppsFetch::Full,
        "downloading" => AppsFetch::Downloading {
            done: words.next()?.parse().ok()?,
            total: words.next()?.parse().ok()?,
        },
        "failed" => AppsFetch::Failed,
        "ready" => AppsFetch::Ready,
        _ => return None,
    };
    words.next().is_none().then_some(state)
}

/// The state `path` holds; none when it is not there.
pub fn read(path: &Path) -> Option<AppsFetch> {
    parse(&fs::read_to_string(path).ok()?)
}

/// Writes `state` to `path` whole, or takes the file away for none.
pub fn write(path: &Path, state: Option<AppsFetch>) -> io::Result<()> {
    match state {
        Some(state) => crate::files::replace(path, format!("{state}\n").as_bytes()),
        None => match fs::remove_file(path) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_reads_back() {
        let dir = std::env::temp_dir().join(format!("edel-apps-fetch-{}", std::process::id()));
        let path = dir.join("apps-state");
        for state in [
            AppsFetch::Wait,
            AppsFetch::Offline,
            AppsFetch::Full,
            AppsFetch::Downloading { done: 1, total: 4 },
            AppsFetch::Failed,
            AppsFetch::Ready,
        ] {
            write(&path, Some(state)).unwrap();
            assert_eq!(read(&path), Some(state));
        }
        write(&path, None).unwrap();
        write(&path, None).unwrap();
        assert_eq!(read(&path), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn anything_else_is_no_state() {
        for text in [
            "",
            "soon",
            "downloading",
            "downloading 1",
            "downloading a b",
            "ready now",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}

//! Which apps open a file, and which one a person chose for its kind. The
//! kinds and the choice are the system's own, asked for with `gio`, the tool
//! that also opens a file: so every app sees the same choice.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use edel::apps::{self, App};

/// The most files asked about and opened at once.
pub const MOST: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct Opens {
    /// The kind as the system names it, `text/plain`; none where the files
    /// are of several kinds.
    pub kind: Option<String>,
    /// The app they open with now, by its id.
    pub usual: Option<String>,
    /// How many of `apps` say that they open this kind; they come first.
    pub fitting: usize,
    pub apps: Vec<App>,
}

fn ask(what: &[&str], path: Option<&Path>) -> Option<String> {
    let mut gio = Command::new("gio");
    gio.args(what).args(path).env("LC_ALL", "C");
    let said = gio.stdin(Stdio::null()).stderr(Stdio::null()).output();
    let said = said.ok().filter(|said| said.status.success())?;
    Some(String::from_utf8_lossy(&said.stdout).into_owned())
}

/// The kind of each file; empty where that could not be told.
pub fn kinds(paths: &[PathBuf]) -> Vec<String> {
    let mut gio = Command::new("gio");
    gio.args(["info", "-a", "standard::content-type"]);
    gio.args(paths).env("LC_ALL", "C");
    let said = gio.stdin(Stdio::null()).stderr(Stdio::null()).output();
    let said = said.map(|said| String::from_utf8_lossy(&said.stdout).into_owned());
    let said = said.unwrap_or_default();
    let lines = said.lines().filter_map(|line| {
        let kind = line.strip_prefix("  standard::content-type: ")?;
        Some(kind.to_owned())
    });
    // A name with a line's end in it could pretend to be one more.
    let all: Vec<String> = lines.collect();
    match all.len() == paths.len() {
        true => all,
        false => Vec::new(),
    }
}

pub fn of(paths: &[PathBuf]) -> Opens {
    let mut kinds: Vec<String> = Vec::new();
    for path in paths.iter().take(MOST) {
        let said = ask(&["info", "-a", "standard::content-type"], Some(path));
        // The last one, as a name with a line's end in it may hold another.
        let kind = said.as_deref().and_then(|said| {
            let mut lines = said.lines().rev();
            lines.find_map(|line| line.trim().strip_prefix("standard::content-type: "))
        });
        let kind = kind.unwrap_or("application/octet-stream").to_owned();
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let said = kinds.iter().map(|kind| {
        let said = ask(&["mime", kind], None).unwrap_or_default();
        read(&said)
    });
    let (mut usual, mut fit) = said.reduce(both).unwrap_or_default();
    let mut all = apps::read_all(&apps::dirs());
    let place = |app: &App| {
        let at = fit.iter().position(|id| *id == app.id);
        at.unwrap_or(fit.len())
    };
    // Stable, so the others stay in the order of their names.
    all.sort_by_key(|app| (usual.as_ref() != Some(&app.id), place(app)));
    usual = usual.filter(|id| all.iter().any(|app| app.id == *id));
    fit.retain(|id| all.iter().any(|app| app.id == *id));
    let kind = kinds.pop().filter(|_| kinds.is_empty());
    Opens {
        kind,
        usual,
        fitting: fit.len(),
        apps: all,
    }
}

type Said = (Option<String>, Vec<String>);

/// What fits both kinds.
fn both(one: Said, other: Said) -> Said {
    let usual = one.0.filter(|id| other.0.as_ref() == Some(id));
    let mut fit = one.1;
    fit.retain(|id| other.1.contains(id));
    (usual, fit)
}

/// `gio mime KIND`: the usual app after a colon, then the others, one on a
/// line that starts with a tab.
fn read(said: &str) -> Said {
    let id = |words: &str| Some(words.trim().strip_suffix(".desktop")?.to_owned());
    let first = said.lines().next().unwrap_or_default();
    let usual = first.rsplit_once(": ").and_then(|(_, words)| id(words));
    let mut fit: Vec<String> = usual.iter().cloned().collect();
    for one in said.lines().filter(|line| line.starts_with('\t')) {
        if let Some(one) = id(one).filter(|one| !fit.contains(one)) {
            fit.push(one);
        }
    }
    (usual, fit)
}

/// Every file of this kind opens with the app from now on.
pub fn always(kind: &str, app: &str) -> bool {
    ask(&["mime", kind, &format!("{app}.desktop")], None).is_some()
}

/// What starts the app with the files; its own file says how.
pub fn start(app: &str, paths: &[PathBuf]) -> Option<Command> {
    let file = format!("{app}.desktop");
    let mut all = apps::dirs().into_iter().map(|dir| dir.join(&file));
    let mut gio = Command::new("gio");
    gio.arg("launch").arg(all.find(|one| one.is_file())?);
    gio.args(paths.iter().take(MOST));
    Some(gio)
}

/// Opens a web page in the person's browser.
pub fn page(address: &str) {
    let mut gio = Command::new("gio");
    let started = gio.args(["open", address]).stdin(Stdio::null()).spawn();
    match started {
        Ok(mut gio) => {
            std::thread::spawn(move || gio.wait());
        }
        Err(error) => eprintln!("edel-files: gio: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_words_are_read() {
        let said = "Default application for 'text/plain': org.gnome.TextEditor.desktop\n\
            Registered applications:\n\torg.gnome.TextEditor.desktop\n\tfoot.desktop\n\
            Recommended applications:\n\torg.gnome.TextEditor.desktop\n";
        let (usual, fit) = read(said);
        assert_eq!(usual.as_deref(), Some("org.gnome.TextEditor"));
        assert_eq!(fit, ["org.gnome.TextEditor", "foot"]);
        assert_eq!(read("No default applications for 'a/b'\n"), (None, vec![]));
        let other = (Some("foot".into()), vec!["foot".into()]);
        assert_eq!(both(read(said), other), (None, vec!["foot".into()]));
    }
}

//! The places at the side: the person's own folders, what they pinned, the
//! disks, and the room left.

use std::path::{Path, PathBuf};

use edel::i18n::tr;
use edel::person_files;

pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_else(|| "/".into())
}

/// A place at the side: its icon, its name and where it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub icon: &'static str,
    pub name: String,
    pub path: PathBuf,
}

fn config() -> PathBuf {
    let set = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    set.filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".config"))
}

fn data() -> PathBuf {
    if cfg!(test) {
        // A test's Trash is never the one of whoever runs it.
        return std::env::temp_dir().join(format!("edel-files-data-{}", std::process::id()));
    }
    let set = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    set.filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/share"))
}

/// The home's Trash, and the folder in it that holds the files.
pub fn trash_folder() -> PathBuf {
    data().join("Trash")
}

pub fn trash() -> PathBuf {
    trash_folder().join("files")
}

/// Home and the folders every home has, where they are there.
pub fn own() -> Vec<Place> {
    let home = home();
    let text = std::fs::read_to_string(config().join("user-dirs.dirs")).unwrap_or_default();
    let mut places = vec![Place {
        icon: "home",
        name: tr("Home").into(),
        path: home.clone(),
    }];
    for (key, plain, name, icon) in [
        ("DESKTOP", "Desktop", tr("Desktop"), "page-displays"),
        ("DOCUMENTS", "Documents", tr("Documents"), "document"),
        ("DOWNLOAD", "Downloads", tr("Downloads"), "download"),
        ("PICTURES", "Pictures", tr("Pictures"), "picture"),
        ("MUSIC", "Music", tr("Music"), "music"),
        ("VIDEOS", "Videos", tr("Videos"), "video"),
    ] {
        let path = named(&text, key, &home).unwrap_or_else(|| home.join(plain));
        if path != home && path.is_dir() {
            let name = name.into();
            places.push(Place { icon, name, path });
        }
    }
    places
}

/// The folder `user-dirs.dirs` gives for `key`.
fn named(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let start = format!("XDG_{key}_DIR=");
    let line = text
        .lines()
        .find_map(|line| line.trim().strip_prefix(&start))?;
    let value = line.trim_matches('"');
    match value.strip_prefix("$HOME") {
        Some(rest) => Some(home.join(rest.trim_start_matches('/'))),
        None => Some(PathBuf::from(value)).filter(|p| p.is_absolute()),
    }
}

/// The folders the person pinned, which Files keeps in GTK's own list.
pub fn pinned() -> Vec<Place> {
    let text = std::fs::read_to_string(pins()).unwrap_or_default();
    text.lines()
        .filter_map(pin)
        .filter(|p| p.path.is_dir())
        .collect()
}

fn pins() -> PathBuf {
    // A test's pins are never those of whoever runs it.
    let over = if cfg!(test) { data() } else { config() };
    over.join("gtk-3.0/bookmarks")
}

/// The folder whose files lie on the desktop.
pub fn desktop() -> Option<PathBuf> {
    // A test's links are never on the desktop of whoever runs it.
    let path = if cfg!(test) {
        data().join("Desktop")
    } else {
        let file = config().join("user-dirs.dirs");
        let text = std::fs::read_to_string(file).unwrap_or_default();
        named(&text, "DESKTOP", &home()).unwrap_or_else(|| home().join("Desktop"))
    };
    (path != home() && path.is_dir()).then_some(path)
}

/// The link to `path` in the folder `over`.
pub fn link_to(path: &Path, over: &Path) -> Option<PathBuf> {
    let mut all = std::fs::read_dir(over)
        .ok()?
        .flatten()
        .map(|one| one.path());
    all.find(|one| std::fs::read_link(one).is_ok_and(|to| to == path))
}

/// Pins the folder at the end, or takes it out. Lines of other apps, a
/// server's say, stay as they are.
pub fn pin_or_not(path: &Path, on: bool) -> std::io::Result<()> {
    let file = std::fs::canonicalize(pins()).unwrap_or_else(|_| pins());
    let text = match std::fs::read_to_string(&file) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        text => text?,
    };
    let of = |line: &&str| pin(line).is_none_or(|one| one.path != path);
    let mut lines: Vec<&str> = text.lines().filter(of).collect();
    let new = format!("file://{}", escaped(path));
    if on {
        lines.push(&new);
    }
    let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
    if let Some(over) = file.parent() {
        std::fs::create_dir_all(over)?;
    }
    let half = file.with_extension("new");
    std::fs::write(&half, text)?;
    std::fs::rename(&half, &file)
}

fn pin(line: &str) -> Option<Place> {
    let (place, name) = line.split_once(' ').unwrap_or((line, ""));
    let path = from_address(place)?;
    let own = path.file_name()?.to_string_lossy().into_owned();
    let name = if name.is_empty() {
        own
    } else {
        name.to_string()
    };
    Some(Place {
        icon: "folder",
        name,
        path,
    })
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

/// USB disks and others the system mounted for the person.
pub fn disks() -> Vec<Place> {
    let ours = |at: &PathBuf| ["/media", "/run/media"].iter().any(|b| at.starts_with(b));
    let all = mounted(|_| true).into_iter().filter(ours);
    all.map(|path| Place {
        icon: "disk",
        name: path
            .file_name()
            .map_or(String::new(), |name| name.to_string_lossy().into_owned()),
        path,
    })
    .collect()
}

/// The top of every real disk. A network's is left out, as one that does not
/// answer would hold up whoever looks.
pub fn tops() -> Vec<PathBuf> {
    mounted(|from| from.starts_with("/dev/"))
}

fn mounted(wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let text = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let all = text.lines().filter_map(|line| {
        let mut parts = line.split(' ');
        let (from, at) = (parts.next()?, parts.next()?);
        // The list writes a space as an octal number, and three others.
        let mut at = at.to_owned();
        for (code, letter) in [
            ("\\040", " "),
            ("\\011", "\t"),
            ("\\012", "\n"),
            ("\\134", "\\"),
        ] {
            at = at.replace(code, letter);
        }
        wanted(from).then(|| at.into())
    });
    all.collect()
}

/// The files used last and when, newest first: those apps wrote down as
/// opened, in the list they share, and those changed in the person's own
/// folders. Nothing of ours writes down what is opened.
pub fn recent() -> Vec<(PathBuf, i64)> {
    let text = std::fs::read_to_string(data().join("recently-used.xbel")).unwrap_or_default();
    let mut all = opened(&text);
    all.retain(|(path, _)| path.exists());
    let mut folders: Vec<PathBuf> = own().into_iter().skip(1).map(|one| one.path).collect();
    folders.extend(pinned().into_iter().map(|one| one.path));
    folders.retain(|at| !crate::servers::holds(at));
    let files = person_files::read(&folders, person_files::MOST);
    for one in person_files::recent(&files, MOST) {
        let since = one.changed.duration_since(std::time::UNIX_EPOCH);
        all.push((
            one.path.clone(),
            since.map_or(0, |since| since.as_secs() as i64),
        ));
    }
    newest(all)
}

/// The most files used last.
const MOST: usize = 200;

/// Each file once, with the last time it was used.
fn newest(mut all: Vec<(PathBuf, i64)>) -> Vec<(PathBuf, i64)> {
    all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut seen = std::collections::HashSet::new();
    all.retain(|(path, _)| seen.insert(path.clone()));
    all.truncate(MOST);
    all
}

/// What the list of all apps says was opened.
fn opened(text: &str) -> Vec<(PathBuf, i64)> {
    let each = text.split("<bookmark ").skip(1).filter_map(|one| {
        let of = |key: &str| one.split_once(key)?.1.split('"').next();
        let when = of("visited=\"").or_else(|| of("modified=\""))?;
        let when: jiff::Timestamp = when.parse().ok()?;
        let address = of("href=\"")?.replace("&amp;", "&").replace("&apos;", "'");
        Some((from_address(&address)?, when.as_second()))
    });
    each.collect()
}

/// The free and the whole room of the disk `path` is on.
pub fn room(path: &Path) -> Option<(u64, u64)> {
    let of = rustix::fs::statvfs(path).ok()?;
    let whole = of.f_blocks * of.f_frsize;
    (whole > 0).then_some((of.f_bavail * of.f_frsize, whole))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinned_folder_keeps_its_name_and_its_spaces() {
        let place = pin("file:///srv/My%20garden").unwrap();
        assert_eq!(place.path, Path::new("/srv/My garden"));
        assert_eq!(place.name, "My garden");
        assert_eq!(pin("file:///srv/a The garden").unwrap().name, "The garden");
        assert_eq!(pin("sftp://box/srv"), None);
        // A half-written escape is only its letters.
        assert_eq!(from_address("file:///a%2").unwrap(), Path::new("/a%2"));
    }

    #[test]
    fn a_file_opened_and_changed_is_there_once_with_the_later_time() {
        let text = "<bookmark href=\"file:///a/b%20c&amp;d\" added=\"2026-12-01T10:00:00Z\" \
            visited=\"2026-12-02T10:00:00.5Z\"><info/></bookmark>\n\
            <bookmark href=\"sftp://box/x\" visited=\"2026-12-02T10:00:00Z\"/>";
        let all = opened(text);
        let (path, when) = (PathBuf::from("/a/b c&d"), 1_796_205_600);
        assert_eq!(all, [(path.clone(), when)]);
        let both = vec![
            (path.clone(), when),
            ("/e".into(), when + 1),
            (path.clone(), when + 2),
        ];
        assert_eq!(newest(both), [(path, when + 2), ("/e".into(), when + 1)]);
    }

    #[test]
    fn pinning_leaves_the_other_lines_alone() {
        let (file, folder) = (pins(), data().join("My garden"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "sftp://box/srv Box\n").unwrap();
        // Twice is once.
        pin_or_not(&folder, true).unwrap();
        pin_or_not(&folder, true).unwrap();
        let all: Vec<_> = pinned().into_iter().map(|one| one.path).collect();
        assert_eq!(all, std::slice::from_ref(&folder));
        pin_or_not(&folder, false).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "sftp://box/srv Box\n"
        );
    }

    #[test]
    fn the_folders_of_a_home_in_another_language_are_found() {
        let text = "XDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_VIDEOS_DIR=\"/big/Videos\"\n";
        let of = |key| named(text, key, Path::new("/home/ann"));
        assert_eq!(of("MUSIC").unwrap(), Path::new("/home/ann/Musik"));
        assert_eq!(of("VIDEOS").unwrap(), Path::new("/big/Videos"));
        assert_eq!(of("DESKTOP"), None);
    }
}

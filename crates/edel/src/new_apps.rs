//! The apps a person installed lately and has not opened yet (M8.110d),
//! which the app menu marks. Nothing is recorded for it: Flatpak makes an
//! app's folder when it is installed and keeps it through updates, and an
//! app's own folder in the home folder appears when it is first opened.
//!
//! Only Flatpak apps: a website made an app and a terminal's tool are added
//! by hand by the person who knows them. The system's default apps are
//! never new, or a first start would mark them all.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::apps::{DefaultApps, data_dirs};
use crate::places;

/// How long an app stays new when nobody opens it.
const NEW_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// The ids of the new apps on this machine.
pub fn read() -> Vec<String> {
    let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) else {
        return Vec::new();
    };
    let list = places::found_shared(places::DEFAULT_APPS_LIST);
    let defaults = DefaultApps::read(&std::fs::read_to_string(list).unwrap_or_default());
    // An installation's apps lie beside the `exports/share` its apps' files
    // are read from.
    let installations: Vec<PathBuf> = data_dirs()
        .iter()
        .filter(|dir| dir.ends_with("exports/share"))
        .filter_map(|dir| Some(dir.parent()?.parent()?.join("app")))
        .collect();
    let used = Path::new(&home).join(".var/app");
    let mut out = new_in(&installations, &used, SystemTime::now());
    out.retain(|id| !defaults.remotes().any(|(default, _)| default == id));
    out
}

/// Whether the desktop file `file` is the app `id`'s: named as it is, or one
/// of several, as LibreOffice's Writer is `org.libreoffice.LibreOffice.writer`.
pub fn is_of(id: &str, file: &str) -> bool {
    file.strip_prefix(id)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

/// The apps in `installations` installed less than [`NEW_FOR`] before
/// `now` that have no folder in `used`.
fn new_in(installations: &[PathBuf], used: &Path, now: SystemTime) -> Vec<String> {
    let mut out = Vec::new();
    for dir in installations {
        for app in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let made = app.metadata().and_then(|m| m.created().or(m.modified()));
            let new = made.is_ok_and(|made| now.duration_since(made).is_ok_and(|t| t < NEW_FOR));
            let id = app.file_name().to_string_lossy().into_owned();
            if new && !used.join(&id).exists() && !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_files_are_named_after_it() {
        assert!(is_of("org.kde.krita", "org.kde.krita"));
        assert!(is_of("org.kde.krita", "org.kde.krita.sketch"));
        assert!(!is_of("org.kde.krita", "org.kde.kritarunner"));
    }

    #[test]
    fn an_app_is_new_for_a_week_or_until_it_is_opened() {
        let root = std::env::temp_dir().join(format!("edel-new-apps-{}", std::process::id()));
        let (apps, used) = (root.join("app"), root.join("used"));
        for dir in [apps.join("org.kde.krita"), apps.join("org.gimp.GIMP")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        std::fs::create_dir_all(used.join("org.gimp.GIMP")).unwrap();
        let dirs = [root.join("gone"), apps.clone(), apps];
        let soon = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(new_in(&dirs, &used, soon), ["org.kde.krita"]);
        assert!(new_in(&dirs, &used, soon + NEW_FOR).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}

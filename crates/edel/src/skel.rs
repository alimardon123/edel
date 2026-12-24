//! A person's own copies of the files a new home starts with. An add-on's
//! `/etc/skel` files show in `/etc` as links into the add-on (M7.2a), and
//! `adduser` copies links as links, so a new person's `foot.ini`, made for
//! their own settings, was a link to a file nobody can write (found on
//! 2026-12-24). The desktop puts that right as it starts, as the person and
//! never as root, so it reaches people added before too, and a link in
//! their home can lead it nowhere they could not write themselves.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::files;

/// Replaces each link in `home` that is one of the add-ons' `skel` files
/// under `etc` (`places::ADDON_ETC_DIR`) with a copy, and gives how many it
/// replaced. A file or a link of the person's own is left alone.
pub fn own_copies(etc: &Path, home: &Path) -> io::Result<usize> {
    let mut copied = 0;
    for addon in fs::read_dir(etc).into_iter().flatten().flatten() {
        let skel = addon.path().join("skel");
        for file in files_under(&skel) {
            let Ok(within) = file.strip_prefix(&skel) else {
                continue;
            };
            let at = home.join(within);
            if fs::read_link(&at).is_ok_and(|target| target == file) {
                let text = fs::read(&file)?;
                files::replace(&at, &text)?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

/// Every file under `dir`, at any depth; none where there is no `dir`.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => found.extend(files_under(&entry.path())),
            Ok(kind) if kind.is_file() => found.push(entry.path()),
            _ => {}
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// An add-on's two `skel` files and an empty home, in a folder.
    fn made(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("edel-skel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let skel = root.join("etc/desktop/skel");
        fs::create_dir_all(skel.join(".config/foot")).unwrap();
        fs::write(skel.join(".config/foot/foot.ini"), "include=ours\n").unwrap();
        fs::write(skel.join(".profile"), "umask 022\n").unwrap();
        let home = root.join("home");
        fs::create_dir_all(home.join(".config/foot")).unwrap();
        (root.join("etc"), skel, home)
    }

    #[test]
    fn a_new_persons_links_become_files_of_their_own() {
        let (etc, skel, home) = made("new");
        for name in [".config/foot/foot.ini", ".profile"] {
            symlink(skel.join(name), home.join(name)).unwrap();
        }
        assert_eq!(own_copies(&etc, &home).unwrap(), 2);
        let ini = home.join(".config/foot/foot.ini");
        assert!(fs::symlink_metadata(&ini).unwrap().is_file());
        assert_eq!(fs::read_to_string(&ini).unwrap(), "include=ours\n");
        fs::write(&ini, "include=ours\ntitle=mine\n").unwrap();
        // The next login changes nothing more, nor does it touch the add-on.
        assert_eq!(own_copies(&etc, &home).unwrap(), 0);
        assert_eq!(
            fs::read_to_string(&ini).unwrap(),
            "include=ours\ntitle=mine\n"
        );
        assert_eq!(
            fs::read_to_string(skel.join(".config/foot/foot.ini")).unwrap(),
            "include=ours\n"
        );
        fs::remove_dir_all(etc.parent().unwrap()).unwrap();
    }

    #[test]
    fn what_a_person_made_themselves_stays() {
        let (etc, _, home) = made("old");
        let ini = home.join(".config/foot/foot.ini");
        fs::write(home.join("dotfiles.ini"), "title=mine\n").unwrap();
        symlink(home.join("dotfiles.ini"), &ini).unwrap();
        fs::write(home.join(".profile"), "umask 077\n").unwrap();
        assert_eq!(own_copies(&etc, &home).unwrap(), 0);
        assert_eq!(
            fs::read_link(&ini).unwrap(),
            home.join("dotfiles.ini"),
            "their own link"
        );
        assert_eq!(
            fs::read_to_string(home.join(".profile")).unwrap(),
            "umask 077\n"
        );
        // A home without the files, or a machine without add-ons, is fine.
        fs::remove_file(home.join(".profile")).unwrap();
        assert_eq!(own_copies(&etc, &home).unwrap(), 0);
        assert!(!home.join(".profile").exists());
        assert_eq!(own_copies(Path::new("/nowhere"), &home).unwrap(), 0);
        fs::remove_dir_all(etc.parent().unwrap()).unwrap();
    }
}

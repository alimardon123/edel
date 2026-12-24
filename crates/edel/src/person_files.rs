//! A person's files by name and by age (M8.110d), for the app menu's Recent
//! and its search. There is no index and no record of what was opened: the
//! folders are read when the menu opens, off the thread that draws, and
//! forgotten when it closes. Plain data, tested without a display.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::apps;

/// The most files and folders read in all: the folders nearest the top come
/// first, so what lies deepest is left out of a very large collection.
pub const MOST: usize = 20_000;
/// How many folders deep a file may lie in the folders given.
const DEEP: usize = 6;

#[derive(Debug, Clone, PartialEq)]
pub struct File {
    pub path: PathBuf,
    pub folder: bool,
    pub changed: SystemTime,
}

impl File {
    /// Its name as it is shown.
    pub fn name(&self) -> String {
        let name = self.path.file_name().unwrap_or(self.path.as_os_str());
        name.to_string_lossy().into_owned()
    }

    /// The name of the folder it lies in.
    pub fn place(&self) -> String {
        let folder = self.path.parent().and_then(Path::file_name);
        folder.map_or_else(String::new, |f| f.to_string_lossy().into_owned())
    }
}

/// What `folders` and the folders in them hold, at most `most`, the nearest
/// first. Hidden files, links and what lies in a program's source (a folder
/// with a `.git`) are left out, as nobody looks for those here.
pub fn read(folders: &[PathBuf], most: usize) -> Vec<File> {
    let mut out: Vec<File> = Vec::new();
    let mut next: VecDeque<(PathBuf, usize)> = VecDeque::new();
    for folder in folders {
        // One inside another is read with it.
        let inside = |other: &PathBuf| other != folder && folder.starts_with(other);
        if !folders.iter().any(inside) && !next.iter().any(|(f, _)| f == folder) {
            next.push_back((folder.clone(), 1));
        }
    }
    while let Some((dir, deep)) = next.pop_front() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if out.len() == most {
                return out;
            }
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            // Of a link itself, so it is neither a file nor a folder.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let path = entry.path();
            if meta.is_dir() {
                if deep < DEEP && !path.join(".git").exists() {
                    next.push_back((path.clone(), deep + 1));
                }
            } else if !meta.is_file() {
                continue;
            }
            out.push(File {
                folder: meta.is_dir(),
                changed: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                path,
            });
        }
    }
    out
}

/// The files last changed, the newest first. A folder is not among them: it
/// changes with the files in it, which are.
pub fn recent(files: &[File], most: usize) -> Vec<&File> {
    let mut out: Vec<&File> = files.iter().filter(|f| !f.folder).collect();
    let newest = |a: &&File, b: &&File| b.changed.cmp(&a.changed).then(a.path.cmp(&b.path));
    if out.len() > most {
        out.select_nth_unstable_by(most, newest);
        out.truncate(most);
    }
    out.sort_by(newest);
    out
}

/// The files whose names match `query` as an app's would and how well
/// ([`apps::rank`]), best first, the newer before the older where they match
/// alike.
pub fn search<'a>(files: &'a [File], query: &str, most: usize) -> Vec<(u8, &'a File)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(u8, &File)> = files
        .iter()
        .filter_map(|file| Some((apps::rank(&file.name().to_lowercase(), [], &query)?, file)))
        .collect();
    out.sort_by(|(a, x), (b, y)| a.cmp(b).then(y.changed.cmp(&x.changed)));
    out.truncate(most);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn tree() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("edel-files-{}-{n}", std::process::id()));
        for (i, path) in [
            "Documents/Budget 2027.ods",
            "Documents/House/budget old.ods",
            "Documents/House/Letter.odt",
            "Documents/.hidden",
            "Documents/code/.git/config",
            "Documents/code/budget.rs",
            "Pictures/Lake.jpg",
        ]
        .into_iter()
        .enumerate()
        {
            let path = root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let file = std::fs::File::create(&path).unwrap();
            let age = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * (i as u64 + 1));
            file.set_modified(age).unwrap();
        }
        std::os::unix::fs::symlink(&root, root.join("Documents/loop")).unwrap();
        root
    }

    fn names(files: Vec<&File>) -> Vec<String> {
        files.into_iter().map(File::name).collect()
    }

    fn found(files: Vec<(u8, &File)>) -> Vec<String> {
        names(files.into_iter().map(|(_, file)| file).collect())
    }

    #[test]
    fn the_newest_files_come_first_and_folders_are_not_among_them() {
        let root = tree();
        let folders = ["Documents", "Documents/House", "Pictures", "Gone"].map(|f| root.join(f));
        let files = read(&folders, MOST);
        assert_eq!(
            names(recent(&files, 3)),
            ["Lake.jpg", "Letter.odt", "budget old.ods"]
        );
        // House, inside Documents, is read once; the source's files are not.
        assert_eq!(recent(&files, 99).len(), 4);
        assert_eq!(recent(&files, 1)[0].place(), "Pictures");
        assert_eq!(read(&folders, 2).len(), 2);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_name_is_found_by_its_start_before_its_middle_and_new_before_old() {
        let root = tree();
        let files = read(&[root.join("Documents")], MOST);
        assert_eq!(
            found(search(&files, "BUDG", 9)),
            ["budget old.ods", "Budget 2027.ods"]
        );
        assert_eq!(found(search(&files, "old", 9)), ["budget old.ods"]);
        assert_eq!(found(search(&files, "house", 9)), ["House"]);
        assert!(search(&files, " ", 9).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}

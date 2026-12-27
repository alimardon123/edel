//! How each folder is shown. A folder a person changed keeps its own view,
//! icon size and order; every other folder has the usual one. Kept in one
//! plain file among the person's state, never in the folders themselves.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::folder::By;

/// The icons' sizes a person steps through, and the first of them.
pub const SIZES: [u32; 6] = [32, 48, 64, 96, 128, 192];
const FIRST: u32 = 64;
/// The icons' sizes in a list, small as many files want it, and the first.
pub const ROWS: [u32; 4] = [16, 22, 32, 48];
const FIRST_ROW: u32 = 22;
/// The most folders remembered; the ones changed longest ago go first.
const MOST: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    Grid,
    List,
    /// Names alone, in columns beside each other.
    Compact,
    /// Names alone, each folder beside the one it is in.
    Columns,
}

/// How a folder is shown.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shown {
    pub view: View,
    pub icon: u32,
    /// The icons in a list and among names alone, and so the lines' height.
    pub row: u32,
    pub sort: By,
    /// From the last to the first.
    pub down: bool,
    /// A folder says how much is in it, which takes a moment to add up.
    pub weigh: bool,
}

impl Default for Shown {
    fn default() -> Shown {
        Shown {
            view: View::Grid,
            icon: FIRST,
            row: FIRST_ROW,
            sort: By::Name,
            down: false,
            weigh: false,
        }
    }
}

impl Shown {
    /// The icons `by` steps bigger; 0 is back to the first size.
    pub fn zoom(&mut self, by: i32) {
        let (sizes, first, now) = match self.view {
            View::Grid => (&SIZES[..], FIRST, &mut self.icon),
            View::List | View::Compact | View::Columns => (&ROWS[..], FIRST_ROW, &mut self.row),
        };
        let at = sizes.iter().position(|size| *size >= *now);
        let at = at.unwrap_or(sizes.len() - 1);
        let to = at.saturating_add_signed(by as isize).min(sizes.len() - 1);
        *now = if by == 0 { first } else { sizes[to] };
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Folder {
    path: PathBuf,
    #[serde(flatten)]
    shown: Shown,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    usual: Shown,
    /// The one changed last is the last.
    folder: Vec<Folder>,
}

pub struct Views {
    /// None keeps nothing beyond this window.
    file: Option<PathBuf>,
    kept: Kept,
}

impl Views {
    pub fn read(file: Option<PathBuf>) -> Views {
        let mut views = Views {
            file,
            kept: Kept::default(),
        };
        views.again();
        views
    }

    /// Another window may have changed one. A file that cannot be read is
    /// as none: a view is never worth an error.
    fn again(&mut self) {
        let text = self
            .file
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok());
        if let Some(mut kept) = text.and_then(|text| toml::from_str::<Kept>(&text).ok()) {
            let sizes = kept.folder.iter_mut().map(|one| &mut one.shown);
            for shown in sizes.chain([&mut kept.usual]) {
                shown.icon = shown.icon.clamp(SIZES[0], SIZES[SIZES.len() - 1]);
                shown.row = shown.row.clamp(ROWS[0], ROWS[ROWS.len() - 1]);
            }
            self.kept = kept;
        }
    }

    pub fn of(&self, path: &Path) -> Shown {
        let own = self.kept.folder.iter().find(|one| one.path == path);
        own.map_or(self.kept.usual, |one| one.shown)
    }

    pub fn has_own(&self, path: &Path) -> bool {
        self.kept.folder.iter().any(|one| one.path == path)
    }

    /// This folder is shown so from now on; as the usual, it has no view of
    /// its own any more.
    pub fn set(&mut self, path: &Path, shown: Shown) {
        self.again();
        self.kept.folder.retain(|one| one.path != path);
        if shown != self.kept.usual {
            let path = path.to_path_buf();
            self.kept.folder.push(Folder { path, shown });
            let over = self.kept.folder.len().saturating_sub(MOST);
            self.kept.folder.drain(..over);
        }
        self.write();
    }

    /// Every folder is shown so, the ones with a view of their own too.
    pub fn set_all(&mut self, shown: Shown) {
        self.kept = Kept {
            usual: shown,
            folder: Vec::new(),
        };
        self.write();
    }

    /// This folder is shown as the usual again.
    pub fn reset(&mut self, path: &Path) -> Shown {
        self.set(path, self.kept.usual);
        self.kept.usual
    }

    /// Whole or not at all: beside the file first, then in its place.
    fn write(&self) {
        let Some(file) = &self.file else { return };
        let write = || -> std::io::Result<()> {
            let text = toml::to_string(&self.kept).map_err(std::io::Error::other)?;
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let new = file.with_extension(format!("{}.new", std::process::id()));
            std::fs::write(&new, text)?;
            std::fs::rename(&new, file)
        };
        if let Err(error) = write() {
            eprintln!("edel-files: the views could not be kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: Shown = Shown {
        view: View::List,
        icon: 48,
        row: 32,
        sort: By::Changed,
        down: true,
        weigh: true,
    };

    #[test]
    fn a_folder_keeps_its_own_view_and_the_others_the_usual() {
        let place = std::env::temp_dir().join(format!("edel-files-views-{}", std::process::id()));
        let file = place.join("folders.toml");
        let mut views = Views::read(Some(file.clone()));
        let (photos, notes) = (
            Path::new("/home/ann/Photos \"2026\""),
            Path::new("/home/ann/Notes"),
        );
        views.set(photos, LIST);
        let mut again = Views::read(Some(file.clone()));
        assert_eq!(
            (again.of(photos), again.of(notes)),
            (LIST, Shown::default())
        );
        // Another window's change is not lost.
        again.set(notes, LIST);
        views.set(Path::new("/srv"), LIST);
        assert!(Views::read(Some(file.clone())).has_own(notes));
        // As the usual one is no view of its own.
        views.set(notes, Shown::default());
        assert!(!views.has_own(notes));
        views.set_all(LIST);
        assert_eq!((views.of(notes), views.has_own(photos)), (LIST, false));
        // A broken file is as none.
        std::fs::write(&file, "usual = 3").unwrap();
        assert_eq!(Views::read(Some(file)).of(photos), Shown::default());
        std::fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn icons_grow_and_shrink_within_their_sizes() {
        let mut shown = Shown::default();
        (0..9).for_each(|_| shown.zoom(1));
        assert_eq!(shown.icon, 192);
        (0..9).for_each(|_| shown.zoom(-1));
        assert_eq!(shown.icon, 32);
        shown.zoom(0);
        assert_eq!(shown.icon, FIRST);
        // A list has sizes of its own.
        shown.view = View::List;
        (0..9).for_each(|_| shown.zoom(1));
        assert_eq!((shown.icon, shown.row), (FIRST, 48));
        (0..9).for_each(|_| shown.zoom(-1));
        assert_eq!(shown.row, 16);
        shown.zoom(0);
        assert_eq!(shown.row, FIRST_ROW);
    }
}

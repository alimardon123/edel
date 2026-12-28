//! The searches a person kept for the side list, and whether they use tags,
//! in one plain file among their state.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::seek::Want;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Search {
    pub name: String,
    /// Where it looks from; none is everything a person has.
    pub folder: Option<PathBuf>,
    pub want: Want,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Lists {
    tagged: bool,
    search: Vec<Search>,
}

#[derive(Default)]
pub struct Kept {
    /// None keeps nothing beyond this window.
    file: Option<PathBuf>,
    lists: Lists,
}

impl Kept {
    pub fn read(file: Option<PathBuf>) -> Kept {
        let mut kept = Kept {
            file,
            lists: Lists::default(),
        };
        if let Err(error) = kept.again() {
            eprintln!("edel-files: the kept searches could not be read: {error}");
        }
        kept
    }

    /// Another window may have changed it.
    pub fn again(&mut self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let text = match std::fs::read_to_string(file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            text => text?,
        };
        self.lists = toml::from_str(&text).map_err(std::io::Error::other)?;
        Ok(())
    }

    /// Whether a tag was ever put on a file here.
    pub fn tagged(&self) -> bool {
        self.lists.tagged
    }

    pub fn searches(&self) -> &[Search] {
        &self.lists.search
    }

    /// The one that looks for the same in the same place.
    pub fn find(&self, folder: Option<&PathBuf>, want: &Want) -> Option<usize> {
        let same = |one: &Search| one.folder.as_ref() == folder && one.want == *want;
        self.lists.search.iter().position(same)
    }

    pub fn use_tags(&mut self) {
        if !self.lists.tagged {
            self.change(|lists| lists.tagged = true);
        }
    }

    pub fn add(&mut self, search: Search) {
        self.change(|lists| lists.search.push(search));
    }

    pub fn remove(&mut self, search: &Search) {
        self.change(|lists| lists.search.retain(|one| one != search));
    }

    pub fn call(&mut self, search: &Search, name: &str) {
        self.change(|lists| {
            if let Some(one) = lists.search.iter_mut().find(|one| *one == search) {
                one.name = name.to_owned();
            }
        });
    }

    /// Whole or not at all; a file that cannot be read is left alone, as a
    /// person's searches are in it.
    fn change(&mut self, what: impl FnOnce(&mut Lists)) {
        let read = self.again();
        what(&mut self.lists);
        let Some(file) = &self.file else { return };
        let write = || -> std::io::Result<()> {
            read?;
            let text = toml::to_string(&self.lists).map_err(std::io::Error::other)?;
            if let Some(folder) = file.parent() {
                std::fs::create_dir_all(folder)?;
            }
            let new = file.with_extension(format!("{}.new", std::process::id()));
            std::fs::write(&new, text)?;
            std::fs::rename(&new, file)
        };
        if let Err(error) = write() {
            eprintln!("edel-files: the searches could not be kept: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seek::{Age, Group};

    #[test]
    fn searches_are_kept_named_and_taken_away() {
        let place = std::env::temp_dir().join(format!("edel-files-kept-{}", std::process::id()));
        let file = place.join("side.toml");
        let mut kept = Kept::read(Some(file.clone()));
        let search = Search {
            name: "Invoices".into(),
            folder: Some("/home/ann/Work".into()),
            want: Want {
                words: "invoice".into(),
                group: Some(Group::Documents),
                age: Some(Age::Year),
                ..Want::default()
            },
        };
        kept.add(search.clone());
        kept.use_tags();
        let mut other = Kept::read(Some(file.clone()));
        assert!(other.tagged());
        assert_eq!(other.searches(), std::slice::from_ref(&search));
        assert_eq!(other.find(search.folder.as_ref(), &search.want), Some(0));
        assert_eq!(other.find(None, &search.want), None);
        other.call(&search, "This year's");
        kept.again().unwrap();
        assert_eq!(kept.searches()[0].name, "This year's");
        kept.remove(&kept.searches()[0].clone());
        assert!(Kept::read(Some(file.clone())).searches().is_empty());
        // A file that is broken is not written over.
        std::fs::write(&file, "search = 3").unwrap();
        kept.add(search);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "search = 3");
        std::fs::remove_dir_all(place).unwrap();
    }
}

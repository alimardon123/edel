//! Colour tags. A tag lies on the file itself, in the list of names all
//! Linux desktops share (`user.xdg.tags`), so it goes along when the file
//! is copied or moved and nothing has to be kept in step with it. Names
//! other apps wrote there are not ours and stay.

use std::path::Path;
use std::sync::OnceLock;

use edel::tokens::{Colour, Scheme, accent_named, accent_title};
use rustix::fs::{XattrFlags, getxattr, removexattr, setxattr};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};

const LIST: &str = "user.xdg.tags";
/// More than a person's names take.
const MOST: usize = 4096;

/// Named as the accents of the same colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tag {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
    Graphite,
}

impl Tag {
    pub const ALL: [Tag; 7] = [
        Tag::Red,
        Tag::Orange,
        Tag::Yellow,
        Tag::Green,
        Tag::Blue,
        Tag::Purple,
        Tag::Graphite,
    ];

    /// As the file's list has it, the same in every language.
    fn name(self) -> &'static str {
        match self {
            Tag::Red => "Red",
            Tag::Orange => "Orange",
            Tag::Yellow => "Yellow",
            Tag::Green => "Green",
            Tag::Blue => "Blue",
            Tag::Purple => "Purple",
            Tag::Graphite => "Graphite",
        }
    }

    pub fn words(self) -> &'static str {
        accent_title(&self.name().to_lowercase()).unwrap_or(self.name())
    }

    /// The brighter shade in both looks, as a dot is no text to be read.
    pub fn colour(self) -> Colour {
        static ALL: OnceLock<Vec<Colour>> = OnceLock::new();
        let read = || {
            let of = |tag: Tag| accent_named(&tag.name().to_lowercase(), Scheme::Dark);
            let all = Tag::ALL.into_iter();
            all.map(|tag| of(tag).expect("the tokens name every accent"))
                .collect()
        };
        ALL.get_or_init(read)[self as usize]
    }
}

/// The tags of one file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tags(u8);

impl Tags {
    pub fn has(self, tag: Tag) -> bool {
        self.0 & Tags::one(tag).0 != 0
    }

    pub fn one(tag: Tag) -> Tags {
        Tags(1 << tag as u8)
    }

    /// Those both have.
    pub fn both(self, other: Tags) -> Tags {
        Tags(self.0 & other.0)
    }

    pub fn any(self) -> bool {
        self.0 != 0
    }

    pub fn each(self) -> impl Iterator<Item = Tag> {
        Tag::ALL.into_iter().filter(move |tag| self.has(*tag))
    }

    pub fn of(path: &Path) -> Tags {
        let Ok(list) = list(path) else {
            return Tags::default();
        };
        let mut out = 0;
        for name in names(&list) {
            for tag in Tag::ALL.into_iter().filter(|tag| is(name, *tag)) {
                out |= Tags::one(tag).0;
            }
        }
        Tags(out)
    }
}

fn is(name: &[u8], tag: Tag) -> bool {
    name.trim_ascii()
        .eq_ignore_ascii_case(tag.name().as_bytes())
}

fn names(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    let names = list.split(|byte| *byte == b',');
    names.filter(|name| !name.trim_ascii().is_empty())
}

/// The list as it is; empty where there is none.
fn list(path: &Path) -> Result<Vec<u8>, Errno> {
    let mut some = [0; MOST];
    match getxattr(path, LIST, &mut some[..]) {
        Ok(length) => Ok(some[..length].to_vec()),
        Err(Errno::NODATA) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// Puts the tag on the file, or takes it off.
pub fn put(path: &Path, tag: Tag, on: bool) -> Result<(), Errno> {
    let was = list(path)?;
    let mut now: Vec<&[u8]> = names(&was).filter(|name| !is(name, tag)).collect();
    if on {
        now.push(tag.name().as_bytes());
    }
    let now = now.join(&b',');
    if now.is_empty() {
        return match removexattr(path, LIST) {
            Err(Errno::NODATA) => Ok(()),
            done => done,
        };
    }
    setxattr(path, LIST, &now, XattrFlags::empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_is_put_and_taken_and_other_apps_names_stay() {
        let at = std::env::temp_dir().join(format!("edel-files-tags-{}", std::process::id()));
        std::fs::write(&at, "x").unwrap();
        if setxattr(&at, LIST, b"Holiday,red", XattrFlags::empty()).is_err() {
            // This disk keeps no such lists.
            std::fs::remove_file(&at).unwrap();
            return;
        }
        assert_eq!(Tags::of(&at).each().collect::<Vec<_>>(), [Tag::Red]);
        put(&at, Tag::Blue, true).unwrap();
        put(&at, Tag::Blue, true).unwrap();
        assert_eq!(list(&at).unwrap(), b"Holiday,red,Blue");
        put(&at, Tag::Red, false).unwrap();
        assert!(Tags::of(&at).has(Tag::Blue) && !Tags::of(&at).has(Tag::Red));
        setxattr(&at, LIST, b"Blue", XattrFlags::empty()).unwrap();
        put(&at, Tag::Blue, false).unwrap();
        assert_eq!(getxattr(&at, LIST, &mut [0; 9][..]), Err(Errno::NODATA));
        put(&at, Tag::Blue, false).unwrap();
        std::fs::remove_file(&at).unwrap();
    }

    #[test]
    fn every_tag_has_a_colour_and_a_word() {
        let mut all: Vec<_> = Tag::ALL.iter().map(|tag| tag.words()).collect();
        Tag::ALL.iter().for_each(|tag| {
            tag.colour();
        });
        all.dedup();
        assert_eq!(all.len(), 7);
    }
}

//! Which parts the home page shows: keys of the settings file, chosen in the
//! page's own menus.

use std::path::PathBuf;
use std::sync::Once;

use edel::settings::{self, FILES_HOME_DISKS, FILES_HOME_FOLDERS, FILES_HOME_RECENT};
use edel::{places, saving};

/// A part of the page, in the page's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Recent,
    Folders,
    Disks,
}

pub const PARTS: [Part; 3] = [Part::Recent, Part::Folders, Part::Disks];

impl Part {
    fn key(self) -> &'static str {
        match self {
            Part::Recent => FILES_HOME_RECENT,
            Part::Folders => FILES_HOME_FOLDERS,
            Part::Disks => FILES_HOME_DISKS,
        }
    }
}

/// Whether each of [`PARTS`] is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Front([bool; 3]);

impl Front {
    /// As the settings files say now, one on its way there included.
    pub fn read() -> Front {
        let person = own_file().and_then(|path| saving::read(&path));
        Front::of(machine().as_deref(), person.as_deref())
    }

    fn of(machine: Option<&str>, person: Option<&str>) -> Front {
        Front(PARTS.map(|part| settings::flag(part.key(), machine, person).unwrap_or(true)))
    }

    pub fn shows(&self, part: Part) -> bool {
        self.0[part as usize]
    }

    /// Shows or hides `part` from now on, in every window.
    pub fn turn(&mut self, part: Part) -> Result<(), String> {
        let on = !self.shows(part);
        self.0[part as usize] = on;
        let Some(path) = own_file() else {
            return Ok(());
        };
        static THREAD: Once = Once::new();
        THREAD.call_once(|| saving::start(|_, why| eprintln!("edel-files: {why:#}")));
        // What applies with no choice of the person's needs no key.
        let without = Front::of(machine().as_deref(), None).shows(part);
        let edit = (on != without).then(|| on.to_string());
        saving::save(&path, vec![(part.key().into(), edit)]).map_err(|why| format!("{why:#}"))
    }
}

/// The person's settings file; none for the tests, which must not change
/// the choices of whoever runs them.
fn own_file() -> Option<PathBuf> {
    match cfg!(test) {
        true => None,
        false => places::person_settings(),
    }
}

fn machine() -> Option<String> {
    std::fs::read_to_string(places::machine_settings()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_shows_until_somebody_says_no() {
        assert_eq!(Front::of(None, None), Front([true; 3]));
        let machine = "format = 1\n[files]\nhome_recent = false\nhome_disks = false\n";
        let person = "format = 1\n[files]\nhome_disks = true\n";
        let front = Front::of(Some(machine), Some(person));
        assert_eq!(front, Front([false, true, true]));
    }
}

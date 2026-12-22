//! What an update over the network leaves for the guard on a machine with
//! no screen (roadmap M8.96): the note [`places::NETWORK_UPDATE`], and what
//! it says as an update that took the machine's network away goes back.
//!
//! `edel update` writes the note ([`State::Trying`]) only for a release it
//! downloaded, on a machine with no screen and a network of its own, so an
//! update from a stick or a file, a machine a person sits at and one with
//! no way out are never sent back for want of a network. The new slot's
//! guard waits for a network before it confirms the slot; while it waits
//! the note says [`State::NoNetwork`], so a machine switched off meanwhile
//! still tells why. The slot confirmed, the note goes. Without a network
//! the slot falls back as for any missing health file, and the old slot,
//! confirmed at once, looks for its own: it finds one, and the update was
//! at fault ([`State::Undone`]); it finds none either, and the network was
//! down ([`State::Outage`]), so the release may come again, once.
//!
//! Every doubt keeps the running slot: no note, one that cannot be read or
//! written, another slot's or another version's all mean no network is
//! asked for.

use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::path::Path;

use edel::i18n::trf;
use edel::places;

use crate::boot::TRIES;
use crate::grubenv::{Env, Slot};

const FORMAT: i64 = 1;

/// How far the update has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Installed, its slot not proved yet.
    Trying,
    /// Its slot is healthy but for a network.
    NoNetwork,
    /// Gone back from: the version before has a network.
    Undone,
    /// Gone back from: the version before has no network either.
    Outage,
}

const STATES: [(State, &str); 4] = [
    (State::Trying, "trying"),
    (State::NoNetwork, "no-network"),
    (State::Undone, "undone"),
    (State::Outage, "outage"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub slot: Slot,
    pub version: String,
    pub state: State,
    /// The release was gone back from in an outage before, so a second
    /// time is the last: a network that is always slow would otherwise
    /// have it installed and undone for ever.
    pub again: bool,
}

impl Note {
    /// The note of `version`, just written to `slot`; `before` is the note
    /// the install found.
    pub fn new(slot: Slot, version: &str, before: Option<&Note>) -> Note {
        Note {
            slot,
            version: version.to_string(),
            state: State::Trying,
            again: before.is_some_and(|b| b.state == State::Outage && b.version == version),
        }
    }

    /// The note in `text`; none when it is not one this release knows.
    fn parse(text: &str) -> Option<Note> {
        let table = text.parse::<toml::Table>().ok()?;
        if table.get("format")?.as_integer()? != FORMAT {
            return None;
        }
        let word = |key: &str| table.get(key).and_then(|v| v.as_str());
        let (slot, state) = (word("slot")?, word("state")?);
        Some(Note {
            slot: [Slot::A, Slot::B]
                .into_iter()
                .find(|s| s.to_string() == slot)?,
            version: word("version")?.to_string(),
            state: STATES.iter().find(|(_, name)| *name == state)?.0,
            again: table.get("again").and_then(|v| v.as_bool()) == Some(true),
        })
    }

    fn to_text(&self) -> String {
        let state = STATES
            .iter()
            .find(|(s, _)| *s == self.state)
            .map_or("", |(_, name)| name);
        format!(
            "# An update over the network on a machine with no screen (M8.96)\nformat = {FORMAT}\nslot = \"{}\"\nversion = {}\nstate = \"{state}\"\nagain = {}\n",
            self.slot,
            toml::Value::from(self.version.as_str()),
            self.again
        )
    }

    /// The machine's note.
    pub fn read() -> Option<Note> {
        Note::parse(&fs::read_to_string(places::NETWORK_UPDATE).ok()?)
    }

    /// Writes the note, flushed to the disk: the machine may restart next.
    pub fn write(&self) -> io::Result<()> {
        edel::files::replace(Path::new(places::NETWORK_UPDATE), self.to_text().as_bytes())
    }

    /// Whether the running slot `running` of `version` is the one the note
    /// asks a network of.
    pub fn asks(&self, running: Slot, version: &str) -> bool {
        matches!(self.state, State::Trying | State::NoNetwork)
            && self.slot == running
            && self.version == version
    }

    /// Whether the old slot `running` has yet to say whose fault it was.
    pub fn awaits_verdict(&self, running: Slot) -> bool {
        self.state == State::NoNetwork && self.slot == running.other()
    }

    /// Whose fault it was, `network` being whether the old slot `running`
    /// has one, and `env` as `update`'s confirmation left it; none when the
    /// note's slot was not gone back from. A slot with no try counted was
    /// already judged an outage, before a crash kept that from the note.
    pub fn verdict(&self, env: &Env, running: Slot, network: bool) -> Option<State> {
        if !self.awaits_verdict(running)
            || env.ok(self.slot)
            || env.order().first() != Some(&running)
        {
            return None;
        }
        Some(if env.tries(self.slot) == 0 {
            State::Outage
        } else if network || self.again {
            State::Undone
        } else {
            State::Outage
        })
    }

    /// What `edel status` and the console say of an update gone back from.
    pub fn line(&self) -> Option<String> {
        let args = [("version", self.version.as_str())];
        match self.state {
            State::Undone => Some(trf(
                "the update to {version} was undone: this machine had no network after it; if the network was down then, edel update installs it again",
                &args,
            )),
            State::Outage => Some(trf(
                "the update to {version} was undone: the network was down, on the version before it too; edel update, or the next automatic update, installs it again",
                &args,
            )),
            State::Trying | State::NoNetwork => None,
        }
    }
}

/// Whether an update leaves a note: it was `downloaded`, nobody sits at
/// the machine (`screen`), which has a `network` now, and its data
/// `opens_alone`, as an encrypted machine that restarts waits for its
/// passphrase.
pub fn asked_for(downloaded: bool, screen: bool, network: bool, opens_alone: bool) -> bool {
    downloaded && !screen && network && opens_alone
}

/// Takes the note away, so that a power cut does not bring it back.
pub fn remove() -> io::Result<()> {
    let path = Path::new(places::NETWORK_UPDATE);
    match fs::remove_file(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
        Ok(()) => match path.parent() {
            Some(dir) => File::open(dir)?.sync_all(),
            None => Ok(()),
        },
    }
}

/// Whether the machine has a version to go back to from `running`: GRUB
/// starts `running` first, and the other slot works and has a try left.
/// After `edel rollback` the other slot comes first already, so `running`
/// is not to be judged any more.
pub fn has_way_back(env: &Env, running: Slot) -> bool {
    let other = running.other();
    env.order().first() == Some(&running) && env.ok(other) && env.tries(other) < TRIES
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(state: State) -> Note {
        Note {
            state,
            ..Note::new(Slot::B, "2027.1.2", None)
        }
    }

    fn env(text: &str) -> Env {
        Env::parse(text).unwrap()
    }

    #[test]
    fn the_note_reads_back_and_anything_odd_is_no_note() {
        for (state, _) in STATES {
            let note = note(state);
            assert_eq!(Note::parse(&note.to_text()), Some(note));
        }
        let text = note(State::Trying).to_text();
        assert!(Note::parse(&(text.clone() + "later = 1\n")).is_some());
        for (from, to) in [
            ("format = 1", "format = 2"),
            ("\"B\"", "\"C\""),
            ("trying", "sideways"),
            ("version", "release"),
        ] {
            assert_eq!(Note::parse(&text.replace(from, to)), None, "{to}");
        }
        assert_eq!(Note::parse(""), None);
    }

    #[test]
    fn only_a_download_onto_a_machine_with_no_screen_leaves_a_note() {
        assert!(asked_for(true, false, true, true));
        assert!(!asked_for(false, false, true, true), "from a file");
        assert!(!asked_for(true, true, true, true), "a screen");
        assert!(!asked_for(true, false, false, true), "offline before");
        assert!(!asked_for(true, false, true, false), "a passphrase");
    }

    #[test]
    fn only_the_slot_and_version_just_installed_are_asked_for_a_network() {
        for state in [State::Trying, State::NoNetwork] {
            assert!(note(state).asks(Slot::B, "2027.1.2"));
            assert!(!note(state).asks(Slot::A, "2027.1.2"));
            assert!(!note(state).asks(Slot::B, "2027.1.3"));
        }
        assert!(!note(State::Undone).asks(Slot::B, "2027.1.2"));
        assert!(!note(State::Outage).asks(Slot::B, "2027.1.2"));
    }

    #[test]
    fn a_slot_is_left_only_for_one_that_works() {
        let back = |text: &str| has_way_back(&env(text), Slot::B);
        assert!(back("ORDER=B A\nA_OK=1\nA_TRY=0\nB_OK=1\nB_TRY=1\n"));
        assert!(!back("ORDER=B A\nA_OK=0\nA_TRY=0\nB_OK=1\nB_TRY=1\n"));
        assert!(!back("ORDER=B A\nA_OK=1\nA_TRY=3\nB_OK=1\nB_TRY=3\n"));
        // edel rollback chose slot A meanwhile.
        assert!(!back("ORDER=A B\nA_OK=1\nA_TRY=0\nB_OK=1\nB_TRY=1\n"));
    }

    #[test]
    fn the_old_slots_network_says_whose_fault_it_was() {
        let left = env("ORDER=A B\nA_OK=1\nA_TRY=0\nB_OK=0\nB_TRY=3\n");
        let waited = note(State::NoNetwork);
        assert_eq!(waited.verdict(&left, Slot::A, true), Some(State::Undone));
        assert_eq!(waited.verdict(&left, Slot::A, false), Some(State::Outage));
        // The second outage in a row is the last try.
        let outage = note(State::Outage);
        let mut second = Note::new(Slot::B, "2027.1.2", Some(&outage));
        assert!(second.again);
        assert!(!Note::new(Slot::B, "2027.1.3", Some(&outage)).again);
        assert!(!Note::new(Slot::B, "2027.1.2", Some(&note(State::Undone))).again);
        second.state = State::NoNetwork;
        assert_eq!(second.verdict(&left, Slot::A, false), Some(State::Undone));
        // A crash after GRUB's block was written, before the note was.
        let cut = env("ORDER=A B\nA_OK=1\nA_TRY=0\nB_OK=0\nB_TRY=0\n");
        assert_eq!(waited.verdict(&cut, Slot::A, true), Some(State::Outage));
        // It failed in another way, before it asked for a network.
        assert_eq!(note(State::Trying).verdict(&left, Slot::A, true), None);
        // Rolled back by hand, or installed again: slot B still works.
        let ok = env("ORDER=A B\nA_OK=1\nA_TRY=0\nB_OK=1\nB_TRY=1\n");
        assert_eq!(waited.verdict(&ok, Slot::A, false), None);
        // The new slot itself never judges.
        assert_eq!(waited.verdict(&left, Slot::B, true), None);
    }

    #[test]
    fn only_an_update_gone_back_from_is_told() {
        assert_eq!(note(State::Trying).line(), None);
        assert_eq!(note(State::NoNetwork).line(), None);
        assert!(
            note(State::Undone)
                .line()
                .unwrap()
                .starts_with("the update to 2027.1.2 was undone: this machine had no network")
        );
        assert!(note(State::Outage).line().unwrap().contains("was down"));
    }
}

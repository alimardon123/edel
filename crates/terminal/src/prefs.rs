//! What a person chose in the terminal's settings: the `[terminal]` keys of
//! the settings file, read as every part reads its own and saved away from
//! the drawing. A choice that is the release's own takes its key out again.

#![allow(dead_code)] // until the window uses it

use std::path::PathBuf;
use std::sync::Once;

use edel::settings::{
    self, TERMINAL_COLOURED_PROMPT, TERMINAL_COLOURS, TERMINAL_COPY_ON_SELECT, TERMINAL_CURSOR,
    TERMINAL_SEE_THROUGH, TERMINAL_TEXT_SIZE,
};
use edel::{places, saving};

/// The terminal's choices.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    /// The text's size in logical pixels; None is the token's.
    pub text_size: Option<u32>,
    /// The colours, one of the key's own names.
    pub colours: String,
    /// The cursor's shape, one of the key's own names.
    pub cursor: String,
    /// Whether the prompt is the coloured bar with the folder, branch and time.
    pub coloured_prompt: bool,
    /// Whether the background lets a little of what is behind it through.
    pub see_through: bool,
    /// Whether selecting text copies it at once.
    pub copy_on_select: bool,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs {
            text_size: None,
            colours: "desktop".into(),
            cursor: "block".into(),
            coloured_prompt: true,
            see_through: false,
            copy_on_select: false,
        }
    }
}

impl Prefs {
    /// The choices in the settings files now, one on its way there included.
    pub fn read() -> Prefs {
        let person = own_file().and_then(|path| saving::read(&path));
        Prefs::of(machine().as_deref(), person.as_deref())
    }

    /// The choices these files' texts hold, the person's over the machine's.
    fn of(machine: Option<&str>, person: Option<&str>) -> Prefs {
        let own = Prefs::default();
        let flag = |key, own| settings::flag(key, machine, person).unwrap_or(own);
        let one_of = |key: &str, own: String| {
            let names = settings::choices(key);
            settings::chosen(key, machine, person)
                .filter(|value| names.contains(&value.as_str()))
                .unwrap_or(own)
        };
        let text_size = settings::chosen(TERMINAL_TEXT_SIZE, machine, person)
            .and_then(|text| text.parse::<i64>().ok())
            .filter(|size| {
                settings::whole_range(TERMINAL_TEXT_SIZE)
                    .is_some_and(|(least, most)| (least..=most).contains(size))
            })
            .and_then(|size| u32::try_from(size).ok());
        Prefs {
            text_size,
            colours: one_of(TERMINAL_COLOURS, own.colours),
            cursor: one_of(TERMINAL_CURSOR, own.cursor),
            coloured_prompt: flag(TERMINAL_COLOURED_PROMPT, own.coloured_prompt),
            see_through: flag(TERMINAL_SEE_THROUGH, own.see_through),
            copy_on_select: flag(TERMINAL_COPY_ON_SELECT, own.copy_on_select),
        }
    }

    /// Saves what differs from `before` in the person's file. `failed` is
    /// told, later and on another thread, when the disk would not take it.
    pub fn save(
        &self,
        before: &Prefs,
        failed: impl Fn(String) + Send + 'static,
    ) -> Result<(), String> {
        let edits = self.edits(before, &Prefs::of(machine().as_deref(), None));
        let Some(path) = own_file() else {
            return Ok(());
        };
        static THREAD: Once = Once::new();
        THREAD.call_once(|| saving::start(move |_, why| failed(format!("{why:#}"))));
        saving::save(&path, edits).map_err(|why| format!("{why:#}"))
    }

    /// The keys to write, or to take out where `without`, what applies with
    /// no choice of the person's, says the same. A size of none takes its
    /// key out, so the machine's value applies again.
    fn edits(&self, before: &Prefs, without: &Prefs) -> saving::Edits {
        let flag = |now: bool, without: bool| (now != without).then(|| now.to_string());
        let mut edits = saving::Edits::new();
        if self.text_size != before.text_size {
            let size = self.text_size.map(|size| size.to_string());
            edits.push((TERMINAL_TEXT_SIZE.into(), size));
        }
        if self.colours != before.colours {
            let colours = (self.colours != without.colours).then(|| self.colours.clone());
            edits.push((TERMINAL_COLOURS.into(), colours));
        }
        if self.cursor != before.cursor {
            let cursor = (self.cursor != without.cursor).then(|| self.cursor.clone());
            edits.push((TERMINAL_CURSOR.into(), cursor));
        }
        if self.coloured_prompt != before.coloured_prompt {
            let prompt = flag(self.coloured_prompt, without.coloured_prompt);
            edits.push((TERMINAL_COLOURED_PROMPT.into(), prompt));
        }
        if self.see_through != before.see_through {
            let see = flag(self.see_through, without.see_through);
            edits.push((TERMINAL_SEE_THROUGH.into(), see));
        }
        if self.copy_on_select != before.copy_on_select {
            let copy = flag(self.copy_on_select, without.copy_on_select);
            edits.push((TERMINAL_COPY_ON_SELECT.into(), copy));
        }
        edits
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

/// The machine's settings file.
fn machine() -> Option<String> {
    std::fs::read_to_string(places::machine_settings()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_persons_choices_stand_over_the_machines_and_odd_ones_are_left() {
        assert_eq!(Prefs::of(None, None), Prefs::default());
        let machine = "format = 1\n[terminal]\ntext_size = 12\ncursor = \"bar\"\n";
        let person = "format = 1\n[terminal]\ncolours = \"nord\"\nsee_through = true\n";
        let prefs = Prefs::of(Some(machine), Some(person));
        assert_eq!(prefs.text_size, Some(12));
        assert_eq!(prefs.cursor, "bar");
        assert_eq!(prefs.colours, "nord");
        assert!(prefs.see_through && prefs.coloured_prompt && !prefs.copy_on_select);
        // A person's choice wins over the machine's, for the same key.
        let over = "format = 1\n[terminal]\ntext_size = 20\n";
        assert_eq!(Prefs::of(Some(machine), Some(over)).text_size, Some(20));
        // Odd values fall back to the release's own.
        let odd = "format = 1\n[terminal]\ncolours = \"neon\"\ncursor = \"wiggle\"\n\
                   coloured_prompt = \"yes\"\n";
        assert_eq!(Prefs::of(None, Some(odd)), Prefs::default());
    }

    #[test]
    fn the_text_size_takes_its_range_and_outside_is_the_tokens() {
        let size = |text: &str| Prefs::of(None, Some(text)).text_size;
        assert_eq!(size("format = 1\n[terminal]\ntext_size = 8\n"), Some(8));
        assert_eq!(size("format = 1\n[terminal]\ntext_size = 32\n"), Some(32));
        assert_eq!(size("format = 1\n[terminal]\ntext_size = 7\n"), None);
        assert_eq!(size("format = 1\n[terminal]\ntext_size = 33\n"), None);
        assert_eq!(size("format = 1\n[terminal]\ntext_size = 12.5\n"), None);
    }

    #[test]
    fn a_choice_writes_its_key_alone_and_the_releases_own_takes_it_out() {
        let own = Prefs::default();
        let nord = Prefs {
            colours: "nord".into(),
            ..own.clone()
        };
        let written = [("terminal.colours".to_string(), Some("nord".into()))];
        assert_eq!(nord.edits(&own, &own), written);
        let taken = [("terminal.colours".to_string(), None)];
        assert_eq!(own.edits(&nord, &own), taken);
        // A size is written as a number, and none takes the key out.
        let sized = Prefs {
            text_size: Some(14),
            ..own.clone()
        };
        let size = [("terminal.text_size".to_string(), Some("14".into()))];
        assert_eq!(sized.edits(&own, &own), size);
        let cleared = [("terminal.text_size".to_string(), None)];
        assert_eq!(own.edits(&sized, &own), cleared);
        // Off, where the machine says on, is a choice to write.
        let off = Prefs {
            coloured_prompt: false,
            ..own.clone()
        };
        let prompt = [("terminal.coloured_prompt".to_string(), Some("false".into()))];
        assert_eq!(off.edits(&own, &own), prompt);
    }
}

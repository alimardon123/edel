//! The line a file's name is typed in on the desktop (M8.51): its text, the
//! caret and what is selected, with the keys every text field has. Plain
//! data, tested without a display; `desktop_files_card.rs` draws it.

use smithay_client_toolkit::seat::keyboard::Keysym;

/// A line of text being typed. `caret` and `anchor` are places in `text` in
/// bytes, always between two characters; what lies between them is selected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameField {
    pub text: String,
    pub caret: usize,
    pub anchor: usize,
}

/// What a key did to the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typed {
    /// Nothing the line knows.
    Nothing,
    Changed,
    /// Return: the name is taken.
    Done,
    /// Escape: the name stays as it was.
    Dropped,
}

impl NameField {
    /// The line with `name`, selected up to its ending, so typing replaces
    /// the name and keeps what kind of file it is. A folder's name, or one
    /// without an ending, is selected whole.
    pub fn new(name: &str, folder: bool) -> NameField {
        let stem = match name.rfind('.') {
            Some(dot) if dot > 0 && !folder => dot,
            _ => name.len(),
        };
        NameField {
            text: name.to_string(),
            caret: stem,
            anchor: 0,
        }
    }

    /// The selected part, from its start to its end.
    pub fn chosen(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    fn before(&self, at: usize) -> usize {
        self.text[..at]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn after(&self, at: usize) -> usize {
        self.text[at..]
            .chars()
            .next()
            .map_or(at, |c| at + c.len_utf8())
    }

    /// Puts `new` where the selected part is, the caret after it.
    fn put(&mut self, new: &str) {
        let (from, to) = self.chosen();
        self.text.replace_range(from..to, new);
        self.caret = from + new.len();
        self.anchor = self.caret;
    }

    fn go(&mut self, to: usize, keep: bool) {
        self.caret = to;
        if !keep {
            self.anchor = to;
        }
    }

    /// A key on the line, with the text it types. A slash is not taken, as
    /// no file's name has one.
    pub fn key(&mut self, sym: Keysym, typed: Option<&str>, shift: bool, ctrl: bool) -> Typed {
        let (from, to) = self.chosen();
        match sym {
            Keysym::Return | Keysym::KP_Enter => return Typed::Done,
            Keysym::Escape => return Typed::Dropped,
            Keysym::Left if from != to && !shift => self.go(from, false),
            Keysym::Right if from != to && !shift => self.go(to, false),
            Keysym::Left => self.go(self.before(self.caret), shift),
            Keysym::Right => self.go(self.after(self.caret), shift),
            Keysym::Home | Keysym::Up => self.go(0, shift),
            Keysym::End | Keysym::Down => self.go(self.text.len(), shift),
            Keysym::BackSpace => {
                if from == to {
                    self.anchor = self.before(self.caret);
                }
                self.put("");
            }
            Keysym::Delete => {
                if from == to {
                    self.anchor = self.after(self.caret);
                }
                self.put("");
            }
            Keysym::a | Keysym::A if ctrl => {
                self.anchor = 0;
                self.caret = self.text.len();
            }
            _ => {
                let new: String = typed
                    .unwrap_or_default()
                    .chars()
                    .filter(|c| !c.is_control() && *c != '/')
                    .collect();
                if ctrl || new.is_empty() {
                    return Typed::Nothing;
                }
                self.put(&new);
            }
        }
        Typed::Changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(field: &mut NameField, sym: Keysym) -> Typed {
        field.key(sym, None, false, false)
    }

    #[test]
    fn a_new_line_selects_the_name_and_leaves_the_ending() {
        let field = NameField::new("Letter.final.odt", false);
        assert_eq!(field.chosen(), (0, 12));
        assert_eq!(NameField::new("Work 2.0", true).chosen(), (0, 8));
        assert_eq!(NameField::new(".profile", false).chosen(), (0, 8));
    }

    #[test]
    fn typing_replaces_what_is_selected_and_keeps_the_ending() {
        let mut field = NameField::new("New document.txt", false);
        for c in ["Ö", "l"] {
            assert_eq!(field.key(Keysym::x, Some(c), false, false), Typed::Changed);
        }
        assert_eq!(field.text, "Öl.txt");
        press(&mut field, Keysym::BackSpace);
        press(&mut field, Keysym::BackSpace);
        press(&mut field, Keysym::BackSpace);
        assert_eq!(field.text, ".txt", "nothing is left to take away");
    }

    #[test]
    fn a_slash_and_a_shortcut_type_nothing() {
        let mut field = NameField::new("a", true);
        assert_eq!(
            field.key(Keysym::slash, Some("/"), false, false),
            Typed::Nothing
        );
        assert_eq!(
            field.key(Keysym::v, Some("\u{16}"), false, true),
            Typed::Nothing
        );
        assert_eq!(field.text, "a");
    }

    #[test]
    fn the_keys_move_and_select_by_whole_characters() {
        let mut field = NameField::new("Öl", true);
        press(&mut field, Keysym::Home);
        field.key(Keysym::Right, None, true, false);
        assert_eq!(field.chosen(), (0, 2), "Ö is two bytes");
        press(&mut field, Keysym::Delete);
        assert_eq!(field.text, "l");
        press(&mut field, Keysym::Delete);
        assert_eq!(field.text, "");
        assert_eq!(press(&mut field, Keysym::Delete), Typed::Changed);
        assert_eq!(press(&mut field, Keysym::Return), Typed::Done);
        assert_eq!(press(&mut field, Keysym::Escape), Typed::Dropped);
    }
}

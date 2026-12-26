//! A question on a screen of its own (M8.114): what `edel` hands the
//! program that draws it, and what comes back. Only the two pipes between
//! them carry it, so nothing is kept in a file and no other program sees
//! the number.
//!
//! To the screen, each message ends with a zero byte: first the
//! [`Question`] as TOML, then [`WRONG`] for every wrong number; the end of
//! the pipe ends the screen. From the screen, one line for each [`Answer`].

use serde::{Deserialize, Serialize};

/// Ends each message to the screen.
pub const END: u8 = 0;

/// Says that the number typed was not the one shown.
pub const WRONG: &str = "wrong";

/// The keys of a number.
pub const DIGITS: usize = 4;

/// Everything the screen shows, in the person's words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    pub title: String,
    /// What is lost, and what to do for a person who asked for nothing.
    pub warning: String,
    /// The button that goes ahead.
    pub go: String,
    /// What the person types to go ahead, new for each question.
    pub number: String,
    /// What it is about, a name and its words a row.
    pub facts: Vec<(String, String)>,
}

impl Question {
    pub fn to_text(&self) -> Result<String, toml::ser::Error> {
        toml::to_string(self)
    }

    pub fn from_text(text: &str) -> Result<Question, toml::de::Error> {
        toml::from_str(text)
    }
}

/// What the screen says back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The question is in front of the person.
    Shown,
    /// The digits typed, which `edel` itself compares.
    Number(String),
    Cancel,
}

impl Answer {
    pub fn to_line(&self) -> String {
        match self {
            Answer::Shown => "shown".to_string(),
            Answer::Number(digits) => format!("number {digits}"),
            Answer::Cancel => "cancel".to_string(),
        }
    }

    /// The answer in `line`; None for anything else, which is no answer.
    pub fn from_line(line: &str) -> Option<Answer> {
        match line {
            "shown" => Some(Answer::Shown),
            "cancel" => Some(Answer::Cancel),
            _ => {
                let digits = line.strip_prefix("number ")?;
                (digits.len() == DIGITS && digits.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| Answer::Number(digits.to_string()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_survives_the_pipe_whatever_a_disk_is_called() {
        let question = Question {
            title: "Erase?".into(),
            warning: "Everything is lost".into(),
            go: "Erase".into(),
            number: "0042".into(),
            facts: vec![("Disk".into(), "A \"disk\"\n[facts] = \\ \u{1b}[2J".into())],
        };
        let text = question.to_text().unwrap();
        assert!(!text.as_bytes().contains(&END));
        assert_eq!(Question::from_text(&text).unwrap(), question);
    }

    #[test]
    fn only_a_whole_answer_is_one() {
        for answer in [Answer::Shown, Answer::Cancel, Answer::Number("0042".into())] {
            assert_eq!(Answer::from_line(&answer.to_line()), Some(answer));
        }
        for line in [
            "",
            "yes",
            "number",
            "number 42",
            "number 00421",
            "number 4 2 ",
            "Shown",
        ] {
            assert_eq!(Answer::from_line(line), None, "{line}");
        }
    }
}

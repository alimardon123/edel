//! The facts of your files' history that more than one part names (roadmap
//! M8.82, M8.83, ADR-010): a point's name and the time it stands for, the
//! share of the data partition the space rule keeps free, and the words
//! for an install that keeps no history. `edel backup` takes and lets go of
//! points; Settings' Backup page reads the same names and the same words
//! from here, so the two never disagree.

use crate::i18n::tr;

/// The share of the data partition that must stay free: below it the space
/// rule lets points go. Every message that names the share reads it from
/// here (M8.82).
pub const FREE_SHARE_PERCENT: u64 = 10;

/// A point's name: its UTC time, the same length however it is written.
pub const NAME_FORMAT: &str = "%Y-%m-%dT%H%M%SZ";

/// The length of a point's name, as [`NAME_FORMAT`] writes it.
pub const POINT_LEN: usize = 18;

/// The point named for the UTC time `second`, as [`NAME_FORMAT`] writes it.
pub fn point_name(second: i64) -> String {
    jiff::Timestamp::from_second(second)
        .map(|at| at.strftime(NAME_FORMAT).to_string())
        .unwrap_or_default()
}

/// The UTC time, in seconds, a point's name stands for; `None` for any name
/// that is not exactly a point's (a folder of the history's own, such as
/// `lost+found`, is never touched).
pub fn point_time(name: &str) -> Option<i64> {
    let b = name.as_bytes();
    let shaped = b.len() == POINT_LEN
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            17 => *c == b'Z',
            _ => c.is_ascii_digit(),
        });
    if !shaped {
        return None;
    }
    let num = |from: usize, to: usize| name.get(from..to)?.parse::<i32>().ok();
    let time = jiff::civil::DateTime::new(
        num(0, 4)?.try_into().ok()?,
        num(5, 7)?.try_into().ok()?,
        num(8, 10)?.try_into().ok()?,
        num(11, 13)?.try_into().ok()?,
        num(13, 15)?.try_into().ok()?,
        num(15, 17)?.try_into().ok()?,
        0,
    )
    .ok()?;
    let second = time
        .to_zoned(jiff::tz::TimeZone::UTC)
        .ok()?
        .timestamp()
        .as_second();
    // Only the one spelling counts: a date the calendar does not have fails
    // here too.
    (point_name(second) == name).then_some(second)
}

/// The words `edel backup` says on an ext4 install, where nothing keeps
/// history.
pub fn not_protected() -> String {
    tr("this machine keeps no history of your files: that needs Protect your files, which is chosen when Edel OS is installed (edel install --protect-files)").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-20 10:15:00 UTC, the example of the spec.
    const NOW: i64 = 1_797_761_700;

    #[test]
    fn names_round_trip() {
        let name = point_name(NOW);
        assert_eq!(name.len(), 18);
        assert_eq!(point_time(&name), Some(NOW));
        assert_eq!(point_time("2026-12-20T101500Z"), Some(NOW));
        assert_eq!(point_time("2026-12-20T10:15:00Z"), None);
        assert_eq!(point_time("lost+found"), None);
        assert_eq!(point_time("2026-13-20T101500Z"), None);
        assert_eq!(point_time("2026-12-20T101500X"), None);
    }

    #[test]
    fn an_almost_point_is_not_a_point() {
        assert_eq!(point_time("2026-02-30T000000Z"), None);
        assert_eq!(point_time("lost+found"), None);
    }

    #[test]
    fn says_on_ext4_that_it_keeps_no_history() {
        let text = not_protected();
        assert!(text.contains("Protect your files"));
        assert!(text.contains("--protect-files"));
    }

    #[test]
    fn a_point_name_is_18_characters_in_utc() {
        assert_eq!(point_name(NOW), "2026-12-20T101500Z");
    }
}

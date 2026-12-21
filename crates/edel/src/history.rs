//! The facts of your files' history that more than one part names (roadmap
//! M8.82, M8.83, ADR-010): a point's name and the time it stands for, the
//! share of the data partition the space rule keeps free, and the words
//! for an install that keeps no history. `edel backup` takes and lets go of
//! points; Settings' Backup page reads the same names and the same words
//! from here, so the two never disagree.

use std::path::{Path, PathBuf};

use crate::i18n::{tr, trf};
use crate::places;

/// Why the last send to a backup disk failed, which decides what Settings
/// and `edel backup list` say (M8.84, review fix 15). The pin file keeps its
/// word, `pulled`, `full`, `damaged` or `other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The disk was taken out while sending: nothing was lost.
    Pulled,
    /// The disk has no room for the point.
    Full,
    /// A file of this machine's could not be read (a damaged disk under it).
    Damaged,
    /// Anything else: btrfs said why.
    Other,
}

impl Failure {
    /// The word the pin file keeps for this failure.
    pub fn word(self) -> &'static str {
        match self {
            Failure::Pulled => "pulled",
            Failure::Full => "full",
            Failure::Damaged => "damaged",
            Failure::Other => "other",
        }
    }

    /// What the failure means, as `edel backup send` says it and Settings'
    /// Backup page shows it: the sentence of each kind, with `point` named
    /// when one is known, and `other`, what btrfs said, for the rest.
    pub fn sentence(self, point: Option<&str>, other: &str) -> String {
        match (self, point) {
            (Failure::Pulled, _) => tr(
                "the backup disk was taken out while sending; nothing was lost, and the backup goes on when it is plugged back in",
            )
            .to_string(),
            (Failure::Full, _) => tr("the backup disk is full").to_string(),
            (Failure::Damaged, Some(point)) => trf(
                "a file in {point} could not be read, as the disk under it is damaged; backups go on once it is restored or deleted",
                &[("point", point)],
            ),
            (Failure::Damaged, None) => tr(
                "a file could not be read, as the disk under it is damaged; backups go on once it is restored or deleted",
            )
            .to_string(),
            (Failure::Other, _) => other.to_string(),
        }
    }

    /// The failure a pin file's word names; none for any other word.
    pub fn from_word(word: &str) -> Option<Failure> {
        match word {
            "pulled" => Some(Failure::Pulled),
            "full" => Some(Failure::Full),
            "damaged" => Some(Failure::Damaged),
            "other" => Some(Failure::Other),
            _ => None,
        }
    }
}

/// The pin file of the backup disk `uuid`: the point it was sent last, and
/// its last failure after that (M8.84). Readable by everyone (0644).
pub fn pin_path(uuid: &str) -> PathBuf {
    Path::new(places::HISTORY_PINS).join(uuid)
}

/// The pin file's text: the point sent last, then, after a failure, the
/// failure as `failed TIME KIND SENTENCE` (review fixes 15 and 18). An empty
/// point writes no point line: a pin that only failed.
pub fn pin_text(point: &str, failure: Option<(&str, Failure, &str)>) -> String {
    let mut text = if point.is_empty() {
        String::new()
    } else {
        format!("{point}\n")
    };
    if let Some((time, kind, why)) = failure {
        text.push_str(&format!(
            "failed {time} {} {}\n",
            kind.word(),
            why.replace('\n', " ")
        ));
    }
    text
}

/// The point the pin file's first line names, none when there is none.
pub fn pin_point(text: &str) -> Option<String> {
    let first = text.lines().next()?.trim();
    (!first.is_empty() && !first.starts_with("failed ")).then(|| first.to_string())
}

/// The failure a pin file's `failed` line holds: its time, its kind and the
/// sentence. A line with no kind word is an older one and reads as `other`.
pub fn pin_failure(text: &str) -> Option<(String, Failure, String)> {
    let line = text
        .lines()
        .map(str::trim)
        .find_map(|line| line.strip_prefix("failed "))?;
    let (time, rest) = line.split_once(' ')?;
    let (word, why) = rest.split_once(' ').unwrap_or((rest, ""));
    Some(match Failure::from_word(word) {
        Some(kind) => (time.to_string(), kind, why.to_string()),
        None => (time.to_string(), Failure::Other, rest.to_string()),
    })
}

/// The line `edel backup list` ends with, and Settings drops from its notes:
/// the last point sent, and the last failure when there was one after it.
pub fn status_line(pin: Option<&str>) -> String {
    let sent = pin.and_then(pin_point);
    let head = match &sent {
        Some(point) => trf("backup disk: last sent {point}", &[("point", point)]),
        None => tr("backup disk: nothing sent yet").to_string(),
    };
    match pin.and_then(pin_failure) {
        None => head,
        Some((time, _, why)) => trf(
            "{head}; the last send failed at {time}: {why}",
            &[("head", &head), ("time", &time), ("why", &why)],
        ),
    }
}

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

/// Whether the data partition mounted at `mount` is btrfs in `mounts`
/// (`/proc/mounts`), as Protect your files makes it (ADR-013): only such an install keeps history,
/// uses a backup disk and is restored from one.
pub fn is_protected(mounts: &str, mount: &Path) -> bool {
    mounts.lines().any(|line| {
        let mut fields = line.split_whitespace().skip(1);
        fields.next().map(Path::new) == Some(mount) && fields.next() == Some("btrfs")
    })
}

/// The words `edel backup` says on an ext4 install, where nothing keeps
/// history.
pub fn not_protected() -> String {
    tr("this machine keeps no history of your files: that needs Protect your files, which is chosen when Edel OS is installed (edel install --protect-files)").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_btrfs_data_is_protected() {
        let data = Path::new("/data");
        let mounts = "/dev/a / ext4 ro 0 0\n/dev/b /data btrfs rw 0 0\n";
        assert!(is_protected(mounts, data) && !is_protected(mounts, Path::new("/")));
        assert!(!is_protected("/dev/b /data ext4 rw 0 0\n", data));
    }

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

    #[test]
    fn a_pin_file_keeps_its_point_and_its_failure_on_its_own_lines() {
        let text = pin_text("2026-12-20T101500Z", None);
        assert_eq!(text, "2026-12-20T101500Z\n");
        assert_eq!(pin_point(&text).as_deref(), Some("2026-12-20T101500Z"));
        assert_eq!(pin_failure(&text), None);
        let failed = pin_text(
            "2026-12-20T101500Z",
            Some((
                "2026-12-20T111500Z",
                Failure::Full,
                "the backup disk is full",
            )),
        );
        assert_eq!(
            failed,
            "2026-12-20T101500Z\nfailed 2026-12-20T111500Z full the backup disk is full\n"
        );
        assert_eq!(pin_point(&failed).as_deref(), Some("2026-12-20T101500Z"));
        assert_eq!(
            pin_failure(&failed),
            Some((
                "2026-12-20T111500Z".to_string(),
                Failure::Full,
                "the backup disk is full".to_string()
            ))
        );
        // A pin that only failed names no point sent.
        let only = pin_text("", Some(("2026-12-20T111500Z", Failure::Other, "x")));
        assert_eq!(pin_point(&only), None);
    }

    #[test]
    fn an_old_failure_line_with_no_kind_reads_as_other() {
        let old = "2026-12-20T101500Z\nfailed 2026-12-20T111500Z the disk was full\n";
        assert_eq!(
            pin_failure(old),
            Some((
                "2026-12-20T111500Z".to_string(),
                Failure::Other,
                "the disk was full".to_string()
            ))
        );
        let pulled = "failed 2026-12-20T111500Z pulled the backup disk was taken out\n";
        assert_eq!(
            pin_failure(pulled).map(|(_, kind, _)| kind),
            Some(Failure::Pulled)
        );
    }

    #[test]
    fn the_status_line_names_the_last_send_and_any_later_failure() {
        assert_eq!(status_line(None), "backup disk: nothing sent yet");
        assert_eq!(
            status_line(Some("2026-12-20T101500Z\n")),
            "backup disk: last sent 2026-12-20T101500Z"
        );
        assert_eq!(
            status_line(Some(
                "2026-12-20T101500Z\nfailed 2026-12-20T111500Z full the backup disk is full\n"
            )),
            "backup disk: last sent 2026-12-20T101500Z; the last send failed at 2026-12-20T111500Z: the backup disk is full"
        );
        assert_eq!(
            status_line(Some("\nfailed 2026-12-20T111500Z other x\n")),
            "backup disk: nothing sent yet; the last send failed at 2026-12-20T111500Z: x"
        );
    }
}

//! Whether an update made this machine clearly slower (M8.87). Each start
//! `edel-boot-ok` confirms is kept in [`places::STARTS`]: the version, the
//! seconds to the confirmed slot, the memory in use then, and, once its
//! session is over, the compositor's frame p99 of that session. The last
//! [`KEEP`] starts of the running version and of the version before are
//! kept, nothing older, so the file stays a few hundred bytes; new
//! processors, memory or graphics start it again, as a new machine has no
//! past to compare with.
//!
//! [`verdict`] compares the median of [`NEEDED`] or more starts of the
//! running version with the version before's, each measure on its own, and
//! names one only past both [`SHARE`] and its floor, so runner-like noise
//! and small differences never reach a person (the Clearly slower row of
//! the roadmap's defaults, Alimardon's rule of 2026-12-19: the person
//! decides). Nothing here acts on the answer: shell-ui tells it once for
//! the version, `edel status` and Settings' Updates page show [`line`],
//! and the person may undo the update or keep it. Nothing runs in the
//! background and nothing is sent anywhere (ADR-009).
//!
//! The file is written by root only and read leniently: a line or a start
//! that does not parse is left out, never an error.

use std::fmt::Write as _;

use crate::places;

/// The file's format.
pub const FORMAT: i64 = 1;
/// The starts kept of each version.
pub const KEEP: usize = 5;
/// The starts of each version a comparison needs.
pub const NEEDED: usize = 3;
/// How much slower a measure must be, as a share of the version before's,
/// to count; and each measure's floor, which it must also pass.
pub const SHARE: f64 = 0.25;
pub const START_FLOOR_S: f64 = 2.0;
pub const MEMORY_FLOOR_MIB: f64 = 100.0;
pub const FRAME_FLOOR_MS: f64 = 2.0;

/// One confirmed start.
#[derive(Debug, Clone, PartialEq)]
pub struct Start {
    pub version: String,
    /// When it started, in seconds since 1970, to tell which session's
    /// frames belong to it.
    pub at: i64,
    pub seconds: f64,
    pub memory_mib: f64,
    /// The compositor's render p99 over its session, once it is over.
    pub frame_p99_ms: Option<f64>,
}

/// The starts kept on this machine.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct History {
    /// What the machine is (see `hardware`); a change starts it again.
    pub hardware: String,
    /// Oldest first.
    pub starts: Vec<Start>,
}

/// What can get slower.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Measure {
    Start,
    Memory,
    Frames,
}

/// One measure that got clearly slower: the version before's median and
/// the running version's.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub measure: Measure,
    pub before: f64,
    pub now: f64,
}

/// The running version, the version before, and what got clearly slower.
#[derive(Debug, Clone, PartialEq)]
pub struct Slower {
    pub version: String,
    pub before: String,
    pub items: Vec<Item>,
}

/// Reads the file's text, leniently: an unknown format, a broken file or
/// a start missing a number gives what could be read, never an error.
pub fn parse(text: &str) -> History {
    let Ok(table) = text.parse::<toml::Table>() else {
        return History::default();
    };
    if table.get("format").and_then(|v| v.as_integer()) != Some(FORMAT) {
        return History::default();
    }
    let number = |t: &toml::Table, key: &str| match t.get(key) {
        Some(toml::Value::Float(f)) => Some(*f),
        Some(toml::Value::Integer(i)) => Some(*i as f64),
        _ => None,
    };
    let starts = table
        .get("start")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| {
                    let t = v.as_table()?;
                    Some(Start {
                        version: t.get("version")?.as_str()?.to_string(),
                        at: t.get("at").and_then(|v| v.as_integer()).unwrap_or(0),
                        seconds: number(t, "seconds")?,
                        memory_mib: number(t, "memory_mib")?,
                        frame_p99_ms: number(t, "frame_p99_ms"),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    History {
        hardware: table
            .get("hardware")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string(),
        starts,
    }
}

/// The file's text for `history`.
pub fn to_text(history: &History) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "# The last starts of this machine (M8.87), written by edel-boot-ok"
    );
    let _ = writeln!(out, "format = {FORMAT}");
    let _ = writeln!(
        out,
        "hardware = {}",
        toml::Value::from(history.hardware.as_str())
    );
    for s in &history.starts {
        let _ = writeln!(out, "\n[[start]]");
        let _ = writeln!(out, "version = {}", toml::Value::from(s.version.as_str()));
        let _ = writeln!(out, "at = {}", s.at);
        let _ = writeln!(out, "seconds = {:.2}", s.seconds);
        let _ = writeln!(out, "memory_mib = {:.0}", s.memory_mib);
        if let Some(p99) = s.frame_p99_ms {
            let _ = writeln!(out, "frame_p99_ms = {p99:.2}");
        }
    }
    out
}

/// `history` with `start` added on the machine `hardware`: started again
/// when the hardware changed, the frames of the last start's session
/// (`frames`, its p99 and when its log was last written) given to that
/// start, and only the last [`KEEP`] starts of the running version and of
/// the one before kept.
pub fn record(
    mut history: History,
    hardware: &str,
    frames: Option<(f64, i64)>,
    start: Start,
) -> History {
    if history.hardware != hardware {
        history = History {
            hardware: hardware.to_string(),
            starts: Vec::new(),
        };
    }
    if let (Some((p99, written)), Some(last)) = (frames, history.starts.last_mut()) {
        if last.frame_p99_ms.is_none() && written >= last.at {
            last.frame_p99_ms = Some(p99);
        }
    }
    history.starts.push(start);
    let version = history
        .starts
        .last()
        .map(|s| s.version.clone())
        .unwrap_or_default();
    let before = version_before(&history.starts, &version);
    let mut kept: Vec<Start> = Vec::new();
    for name in [Some(version), before].into_iter().flatten() {
        let mut of: Vec<Start> = history
            .starts
            .iter()
            .filter(|s| s.version == name)
            .cloned()
            .collect();
        let drop = of.len().saturating_sub(KEEP);
        kept.extend(of.drain(drop..));
    }
    kept.sort_by_key(|s| s.at);
    history.starts = kept;
    history
}

/// The newest version started before `version`'s first kept start.
fn version_before(starts: &[Start], version: &str) -> Option<String> {
    starts
        .iter()
        .rev()
        .find(|s| s.version != version)
        .map(|s| s.version.clone())
}

/// What got clearly slower in the running version `version` against the
/// version before, on this machine; None while either has fewer than
/// [`NEEDED`] starts, or when nothing passes both the share and its floor.
pub fn verdict(history: &History, version: &str) -> Option<Slower> {
    let before = version_before(&history.starts, version)?;
    let of = |name: &str| -> Vec<&Start> {
        history
            .starts
            .iter()
            .filter(|s| s.version == name)
            .collect()
    };
    let (now, then) = (of(version), of(&before));
    let mut items = Vec::new();
    let measures: [(Measure, Value, f64); 3] = [
        (Measure::Start, |s| Some(s.seconds), START_FLOOR_S),
        (Measure::Memory, |s| Some(s.memory_mib), MEMORY_FLOOR_MIB),
        (Measure::Frames, |s| s.frame_p99_ms, FRAME_FLOOR_MS),
    ];
    for (measure, value, floor) in measures {
        let (Some(b), Some(n)) = (median(&then, value), median(&now, value)) else {
            continue;
        };
        if n - b >= floor && n >= b * (1.0 + SHARE) {
            items.push(Item {
                measure,
                before: b,
                now: n,
            });
        }
    }
    (!items.is_empty()).then(|| Slower {
        version: version.to_string(),
        before,
        items,
    })
}

/// How a measure is read from a start.
type Value = fn(&Start) -> Option<f64>;

/// The median of `value` over `starts`, None below [`NEEDED`] values.
fn median(starts: &[&Start], value: Value) -> Option<f64> {
    let mut v: Vec<f64> = starts.iter().filter_map(|s| value(s)).collect();
    if v.len() < NEEDED {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let mid = v.len() / 2;
    Some(if v.len() % 2 == 1 {
        v[mid]
    } else {
        (v[mid - 1] + v[mid]) / 2.0
    })
}

/// What got slower, in one line, for `edel status`, Settings and the
/// notification: "starting takes 9.1 s instead of 6.0 s, 1,250 MiB of
/// memory in use at start instead of 900 MiB" (MESSAGES.md: numbers, then
/// what they mean, in the notification).
pub fn line(slower: &Slower) -> String {
    slower
        .items
        .iter()
        .map(|i| match i.measure {
            Measure::Start => format!("starting takes {:.1} s instead of {:.1} s", i.now, i.before),
            Measure::Memory => format!(
                "{:.0} MiB of memory in use at start instead of {:.0} MiB",
                i.now, i.before
            ),
            Measure::Frames => format!(
                "the slowest frames take {:.1} ms instead of {:.1} ms",
                i.now, i.before
            ),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What got slower in the running version, read from [`places::STARTS`]
/// and the running os-release; None when nothing did or either is
/// missing.
pub fn now() -> Option<Slower> {
    let text = std::fs::read_to_string(places::STARTS).ok()?;
    let os_release = std::fs::read_to_string("/usr/lib/os-release").ok()?;
    let version = crate::version::os_release_value(&os_release, "VERSION_ID")?;
    verdict(&parse(&text), &version)
}

/// What this machine is, for [`History::hardware`]: its processor's model
/// and count, its memory in GiB and its graphics drivers, read from
/// `/proc` and `/sys`, so new processors, memory or graphics start the
/// history again.
#[cfg(feature = "os")]
pub fn hardware() -> String {
    let cpuinfo = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let model = cpuinfo
        .lines()
        .find_map(|l| l.strip_prefix("model name").and_then(|r| r.split_once(':')))
        .map(|(_, m)| m.trim().to_string())
        .unwrap_or_default();
    let cpus = cpuinfo
        .lines()
        .filter(|l| l.starts_with("processor"))
        .count();
    let meminfo = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let gib = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|r| r.split_whitespace().next()?.parse::<f64>().ok())
        .map(|kib| (kib / 1_048_576.0).round() as u64)
        .unwrap_or(0);
    let mut drivers: Vec<String> = std::fs::read_dir("/sys/class/drm")
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| std::fs::read_link(e.path().join("device/driver")).ok())
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    drivers.sort();
    drivers.dedup();
    format!("{model} x{cpus}, {gib} GiB, {}", drivers.join(" "))
}

/// Keeps this start (`edel boot started SECONDS MEMORY_MIB`, run by
/// `edel-boot-ok` as root once the slot is confirmed) in
/// [`places::STARTS`], with the frames of the last session that ran:
/// the newest frame line of the people's session logs, given to the
/// start before if that log was written after it began.
#[cfg(feature = "os")]
pub fn started(seconds: f64, memory_mib: f64) -> anyhow::Result<()> {
    use anyhow::Context as _;
    use std::path::Path;
    use std::time::UNIX_EPOCH;

    let os_release = std::fs::read_to_string("/usr/lib/os-release").unwrap_or_default();
    let version = crate::version::os_release_value(&os_release, "VERSION_ID")
        .context("the running system's os-release names no VERSION_ID")?;
    let now = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let mut frames: Option<(f64, i64)> = None;
    for person in crate::session_log::people(Path::new(places::HOMES), true) {
        let path = person.dir.join(places::SESSION_LOG);
        let written = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let Some(log) = crate::session_log::read_log(&person, places::SESSION_LOG) else {
            continue;
        };
        let p99 = log
            .lines()
            .rev()
            .find_map(crate::session_log::frame_summary)
            .map(|(_, _, p99, _)| p99);
        if let Some(p99) = p99 {
            if frames.is_none_or(|(_, w)| written > w) {
                frames = Some((p99, written));
            }
        }
    }
    let text = std::fs::read_to_string(places::STARTS).unwrap_or_default();
    let history = record(
        parse(&text),
        &hardware(),
        frames,
        Start {
            version,
            at: now,
            seconds,
            memory_mib,
            frame_p99_ms: None,
        },
    );
    crate::files::replace(Path::new(places::STARTS), to_text(&history).as_bytes())
        .with_context(|| format!("could not write {}", places::STARTS))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(version: &str, at: i64, seconds: f64, memory: f64, frames: Option<f64>) -> Start {
        Start {
            version: version.into(),
            at,
            seconds,
            memory_mib: memory,
            frame_p99_ms: frames,
        }
    }

    fn history(starts: Vec<Start>) -> History {
        History {
            hardware: "cpu".into(),
            starts,
        }
    }

    #[test]
    fn finds_slower_only_past_both_the_share_and_the_floor() {
        let mut s = Vec::new();
        for i in 0..3 {
            s.push(start("1", i, 6.0, 900.0, Some(4.0)));
        }
        // 1.9 s slower (past the share, under the floor), 150 MiB more
        // (past the floor, under the share), frames 3 ms slower and 75
        // percent more: only the frames count.
        for i in 3..6 {
            s.push(start("2", i, 7.9, 1050.0, Some(7.0)));
        }
        let v = verdict(&history(s.clone()), "2").expect("the frames got slower");
        assert_eq!(v.before, "1");
        assert_eq!(v.items.len(), 1);
        assert_eq!(v.items[0].measure, Measure::Frames);
        // Past both: 9.1 s against 6.0.
        for x in s.iter_mut().filter(|x| x.version == "2") {
            x.seconds = 9.1;
        }
        let v = verdict(&history(s), "2").expect("the start got slower");
        assert_eq!(v.items[0].measure, Measure::Start);
        assert_eq!(
            line(&v),
            "starting takes 9.1 s instead of 6.0 s, the slowest frames take 7.0 ms instead of 4.0 ms"
        );
    }

    #[test]
    fn needs_three_starts_of_each_version() {
        let mut s = vec![
            start("1", 0, 6.0, 900.0, None),
            start("1", 1, 6.0, 900.0, None),
        ];
        s.extend((2..5).map(|i| start("2", i, 20.0, 900.0, None)));
        assert_eq!(verdict(&history(s.clone()), "2"), None);
        s.insert(0, start("1", -1, 6.0, 900.0, None));
        assert!(verdict(&history(s), "2").is_some());
    }

    #[test]
    fn starts_again_on_new_hardware_and_keeps_two_versions_of_five() {
        let mut h = History::default();
        for i in 0..7 {
            h = record(h, "cpu", None, start("1", i, 6.0, 900.0, None));
        }
        assert_eq!(h.starts.len(), KEEP);
        h = record(h, "cpu", None, start("2", 10, 6.0, 900.0, None));
        h = record(h, "cpu", None, start("3", 11, 6.0, 900.0, None));
        let versions: Vec<_> = h.starts.iter().map(|s| s.version.as_str()).collect();
        assert_eq!(versions, ["2", "3"]);
        let h = record(h, "other cpu", None, start("3", 12, 6.0, 900.0, None));
        assert_eq!(h.hardware, "other cpu");
        assert_eq!(h.starts.len(), 1);
    }

    #[test]
    fn gives_a_session_s_frames_to_the_start_it_ran_in() {
        let h = record(
            History::default(),
            "cpu",
            None,
            start("1", 100, 6.0, 900.0, None),
        );
        // A log last written before that start is an older session's.
        let h = record(h, "cpu", Some((5.0, 99)), start("1", 200, 6.0, 900.0, None));
        assert_eq!(h.starts[0].frame_p99_ms, None);
        let h = record(
            h,
            "cpu",
            Some((5.0, 250)),
            start("1", 300, 6.0, 900.0, None),
        );
        assert_eq!(h.starts[1].frame_p99_ms, Some(5.0));
        assert_eq!(h.starts[2].frame_p99_ms, None);
    }

    #[test]
    fn reads_back_what_it_writes_and_ignores_what_it_cannot_read() {
        let h = history(vec![
            start("2026.12.1", 5, 6.25, 901.0, Some(4.5)),
            start("2026.12.2", 6, 7.0, 950.0, None),
        ]);
        assert_eq!(parse(&to_text(&h)), h);
        assert_eq!(parse("format = 2\n"), History::default());
        assert_eq!(parse("not toml ["), History::default());
        let broken = "format = 1\nhardware = \"cpu\"\n[[start]]\nversion = \"1\"\n";
        assert!(parse(broken).starts.is_empty());
    }
}

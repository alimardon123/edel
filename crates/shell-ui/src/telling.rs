//! What shell-ui tells a person by itself (M5.9e), as notifications in its
//! own list: that the last update did not start and the machine went back
//! (once for each person, for each record), that a newer release is out
//! (once for each version), and that an add-on serves this computer's
//! hardware (once for each set of packs, M7.11), and that this version gets
//! fixes only until a day, sixty days before that day and again once it has
//! passed (once for each version, M8.44), that an update made this
//! machine clearly slower (once for each version, M8.87), and that the
//! default apps wait for a connection with limited data while the mark
//! `places::APPS_STATE` says so (M8.106), and how that download goes (M8.107). Apps never send
//! these; the ids are ones the server never hands out, so a press on them
//! stays inside shell-ui and no app is told (`notify_card.rs`).
//!
//! This file is plain data and tested without a display: the eight
//! notices, the texts of the record, of the update check's output
//! (`edel update --check`, read leniently) and of the fixes' day, the
//! stamps that remember what a person has seen, and the timing of the
//! check.

use std::fs;
use std::io;
use std::path::Path;

use edel::apps_fetch::AppsFetch;
use edel::damaged::Damaged;
use edel::hardware::Pack;
use edel::i18n::{tr, trf};
use edel::places;
use edel::version::{fixes_until, is_date, os_release_value};

use crate::notify::{Notification, Urgency};

/// The id of the notice that the last update went back, of the notice
/// that a newer release is out, of the notice that a hardware pack
/// serves this computer, of the notice that this version gets fixes
/// only until a day, and of the notice that an update made this machine
/// slower, and of the notice of the default apps: ids the server
/// never hands out.
pub const FALLBACK_ID: u32 = u32::MAX;
pub const UPDATE_ID: u32 = u32::MAX - 1;
pub const HARDWARE_ID: u32 = u32::MAX - 2;
pub const FIXES_ID: u32 = u32::MAX - 3;
pub const SLOWER_ID: u32 = u32::MAX - 4;
/// An AI agent left changes in its copy of a folder (M8.89).
pub const AGENT_ID: u32 = u32::MAX - 5;

/// The damage check found files of this person's damaged (M8.85).
pub const DAMAGED_ID: u32 = u32::MAX - 6;

/// The default apps wait for a connection with limited data (M8.106), or
/// how their download goes (M8.107): one notice whose words change.
pub const APPS_ID: u32 = u32::MAX - 7;
/// A copy to the desktop under way, or a file that could not be changed
/// (M8.51).
pub const FILES_ID: u32 = u32::MAX - 8;
/// The action that stops the copy.
pub const STOP_ACTION: &str = "stop-copy";
/// The action that downloads the default apps now, over the limited
/// connection.
pub const APPS_ACTION: &str = "apps-now";
/// The action that opens Settings' network page.
pub const NETWORK_ACTION: &str = "network";

/// How many days before the day it gets fixes until a version is told.
const FIXES_WARN_DAYS: i64 = 60;

/// The action that opens Settings' Backup page.
pub const BACKUP_ACTION: &str = "backup";

/// What the notices say they come from.
pub const APP: &str = "Edel OS";

/// The first update check comes this long after shell-ui starts, then one
/// every `CHECK_EVERY_SECS`.
pub const FIRST_CHECK_SECS: u64 = 600;
pub const CHECK_EVERY_SECS: u64 = 6 * 3600;

/// The stamps in the person's state folder: the record's date last shown,
/// the version last announced, the hardware packs last named, the version
/// whose fixes day was last told, and the version whose slowdown was last
/// told.
pub const FALLBACK_SEEN: &str = "fallback-seen";
pub const UPDATE_SEEN: &str = "update-seen";
pub const HARDWARE_SEEN: &str = "hardware-seen";
pub const FIXES_SEEN: &str = "fixes-seen";
pub const SLOWER_SEEN: &str = "slower-seen";
/// The damaged files last told, a line of the record each (M8.85).
pub const DAMAGED_SEEN: &str = "damaged-seen";

/// Whether `id` is one of the notices shell-ui makes itself.
pub fn is_ours(id: u32) -> bool {
    id == FALLBACK_ID
        || id == UPDATE_ID
        || id == HARDWARE_ID
        || id == FIXES_ID
        || id == SLOWER_ID
        || id == AGENT_ID
        || id == DAMAGED_ID
        || id == APPS_ID
        || id == FILES_ID
}

/// The notice that the default apps wait for a connection with limited
/// data, such as a phone's hotspot (M8.106). Its button downloads them now
/// (`APPS_ACTION`); a press on the body opens Settings' network page, and
/// Wait only goes.
pub fn apps_wait() -> Notification {
    Notification {
        id: APPS_ID,
        app: APP.to_string(),
        icon: "status-new".to_string(),
        summary: tr("Download your apps on this connection?").to_string(),
        body: tr("The browser and other apps need several hundred megabytes, and this network has limited data.").to_string(),
        actions: vec![
            ("default".to_string(), String::new()),
            (APPS_ACTION.to_string(), tr("Download now").to_string()),
            ("later".to_string(), tr("Wait").to_string()),
        ],
        timeout: -1,
        urgency: Urgency::Normal,
    }
}

/// The notice for where the default apps' first download stands (M8.107).
/// A press on a failure, or where the machine is not online, opens Settings' network page.
pub fn apps(state: AppsFetch) -> Notification {
    let (icon, summary, body) = match state {
        AppsFetch::Wait => return apps_wait(),
        AppsFetch::Downloading { done, total } => (
            "status-new",
            tr("Your apps are downloading"),
            trf(
                "{done} of {total} ready so far. You can use the computer meanwhile.",
                &[("done", &done.to_string()), ("total", &total.to_string())],
            ),
        ),
        AppsFetch::Offline => (
            "status-new",
            tr("Your apps wait for the internet"),
            tr("Connect this computer and they download by themselves.").to_string(),
        ),
        AppsFetch::Full => (
            "status-problem",
            tr("This stick is too small for the browser"),
            tr("Firefox needs about 2 GB of free room. Use a stick of 8 GB or more, or install Edel OS on a computer.")
                .to_string(),
        ),
        AppsFetch::Failed => (
            "status-problem",
            tr("Your apps could not be downloaded"),
            tr("Edel OS tries again by itself in a few minutes. Check that this computer is online.")
                .to_string(),
        ),
        AppsFetch::Ready => (
            "status-new",
            tr("Your apps are ready"),
            tr("Find them in the launcher.").to_string(),
        ),
    };
    let actions = if matches!(state, AppsFetch::Failed | AppsFetch::Offline) {
        vec![
            ("default".to_string(), String::new()),
            (NETWORK_ACTION.to_string(), tr("Open Network").to_string()),
        ]
    } else {
        Vec::new()
    };
    Notification {
        id: APPS_ID,
        app: APP.to_string(),
        icon: icon.to_string(),
        summary: summary.to_string(),
        body,
        actions,
        timeout: -1,
        urgency: Urgency::Normal,
    }
}

/// The notice of a copy of `count` files that is `part` per cent done.
pub fn copying(count: usize, part: u32) -> Notification {
    let summary = match count {
        1 => tr("Copying a file").to_string(),
        _ => trf("Copying {count} files", &[("count", &count.to_string())]),
    };
    Notification {
        id: FILES_ID,
        app: APP.to_string(),
        icon: "status-new".to_string(),
        summary,
        body: trf("{part}% is done.", &[("part", &part.to_string())]),
        actions: vec![(STOP_ACTION.to_string(), tr("Stop").to_string())],
        timeout: -1,
        urgency: Urgency::Normal,
    }
}

/// The notice of a file that could not be opened or changed.
pub fn file_trouble(summary: String, body: String) -> Notification {
    Notification {
        id: FILES_ID,
        app: APP.to_string(),
        icon: "status-problem".to_string(),
        summary,
        body,
        actions: Vec::new(),
        timeout: -1,
        urgency: Urgency::Normal,
    }
}

/// How a new state of the default apps' download is told (pure).
#[derive(Debug, PartialEq, Eq)]
pub enum Tell {
    Nothing,
    /// A banner, and the notice at the top of the list.
    Banner,
    /// Only the words of the notice change, if it is still listed.
    Words,
    /// The notice goes: it is no longer so.
    Away,
}

/// How to tell `now` after `last`, `failed` saying that a failure was told
/// already. The person sees a banner for the question, the start, the
/// first failure and the end; the count, and the tries after a failure,
/// only change the words. Apps that were there before the person looked
/// are no news.
pub fn tell_apps(last: Option<AppsFetch>, now: Option<AppsFetch>, failed: bool) -> Tell {
    use AppsFetch::*;
    match (last, now) {
        (last, now) if last == now => Tell::Nothing,
        (None, Some(Ready)) | (Some(Ready), None) => Tell::Nothing,
        (_, None) => Tell::Away,
        (_, Some(Wait | Offline | Full | Ready)) => Tell::Banner,
        (Some(Downloading { .. }), Some(Downloading { .. })) => Tell::Words,
        (_, Some(Downloading { .. } | Failed)) if failed => Tell::Words,
        (_, Some(Downloading { .. } | Failed)) => Tell::Banner,
    }
}

/// The record's `date` value, as the stamp holds it; empty when the
/// record has none.
pub fn seen_key(record: &str) -> String {
    date(record).unwrap_or_default()
}

fn date(record: &str) -> Option<String> {
    let table: toml::Table = record.parse().ok()?;
    match table.get("date")? {
        toml::Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// The notice that the last update did not start, from the record
/// `edel::places::LAST_FALLBACK` holds; none when the record does not
/// parse or has no `date`.
pub fn fallback(record: &str) -> Option<Notification> {
    date(record)?;
    if let Some(names) = addons(record) {
        return Some(Notification {
            id: FALLBACK_ID,
            app: APP.to_string(),
            icon: "status-problem".to_string(),
            summary: trf("Add-on {names} did not start", &[("names", &names)]),
            body: tr("Edel OS started without it, so everything works as it did. It is not tried again until you turn it off and on in Add-ons.").to_string(),
            actions: vec![
                ("default".to_string(), String::new()),
                ("addons".to_string(), tr("Open Add-ons").to_string()),
                ("later".to_string(), tr("Later").to_string()),
            ],
            timeout: -1,
            urgency: Urgency::Normal,
        });
    }
    Some(Notification {
        id: FALLBACK_ID,
        app: APP.to_string(),
        icon: "status-problem".to_string(),
        summary: tr("The last update did not start").to_string(),
        body: tr("Edel OS went back to the version before it, so everything works as it did and nothing was lost. The next update tries again; open Updates to send a report if it keeps happening.").to_string(),
        actions: open_updates(),
        timeout: -1,
        urgency: Urgency::Normal,
    })
}

/// The add-ons a record names as not started (M7.2b), joined by commas;
/// none for a record of a slot's fallback.
fn addons(record: &str) -> Option<String> {
    let table: toml::Table = record.parse().ok()?;
    let names: Vec<&str> = table
        .get("addons")?
        .as_array()?
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

/// The notice that a newer release is out, from `edel update --check`'s
/// output: the version (the text after `available: ` up to its first
/// space) and the notice. None unless a line says `newer: yes`.
pub fn update(lines: &str) -> Option<(String, Notification)> {
    if !lines.lines().any(|line| line.trim() == "newer: yes") {
        return None;
    }
    let version = lines
        .lines()
        .find_map(|line| line.strip_prefix("available: "))?
        .split(' ')
        .next()?
        .to_string();
    if version.is_empty() {
        return None;
    }
    let n = Notification {
        id: UPDATE_ID,
        app: APP.to_string(),
        icon: "status-new".to_string(),
        summary: trf("Edel OS {version} is ready", &[("version", &version)]),
        body: tr("Open Updates to install it; your apps and files stay as they are.").to_string(),
        actions: open_updates(),
        timeout: -1,
        urgency: Urgency::Normal,
    };
    Some((version, n))
}

/// The notice that an update made this machine clearly slower (M8.87),
/// from `edel::slower::now`: the version that got slower, what got slower
/// in numbers, and the version before, which is one restart away. Its
/// buttons open Settings' Updates page (Undo the update, where Go back
/// undoes it with the administrator's password) or only go (Keep it).
pub fn slower(s: &edel::slower::Slower) -> Notification {
    Notification {
        id: SLOWER_ID,
        app: APP.to_string(),
        icon: "status-problem".to_string(),
        summary: tr("This update made Edel OS slower here").to_string(),
        body: trf(
            "Since {before}, {what}. The version before is one restart away; keeping this one is fine too.",
            &[("before", &s.before), ("what", &edel::slower::line(s))],
        ),
        actions: vec![
            ("default".to_string(), String::new()),
            ("updates".to_string(), tr("Undo the update").to_string()),
            ("later".to_string(), tr("Keep it").to_string()),
        ],
        timeout: -1,
        urgency: Urgency::Normal,
    }
}

/// The notice that files of this person's are damaged (M8.85), from
/// `edel::damaged::of`, and the stamp that says which were told; none while
/// `told`, the stamp, has them all. It names a file only when it is one, and
/// its button opens Settings' Backup page, which names them all.
pub fn damaged(files: &[Damaged], told: Option<&str>) -> Option<(String, Notification)> {
    let lines: Vec<String> = files.iter().map(Damaged::line).collect();
    let told: Vec<&str> = told.unwrap_or_default().lines().collect();
    if lines.iter().all(|line| told.contains(&line.as_str())) {
        return None;
    }
    let summary = match files {
        [one] => trf("{name} is damaged", &[("name", &one.name())]),
        _ => trf(
            "{count} of your files are damaged",
            &[("count", &files.len().to_string())],
        ),
    };
    let n = Notification {
        id: DAMAGED_ID,
        app: APP.to_string(),
        icon: "status-problem".to_string(),
        summary,
        body: tr("The disk changed what it holds. Backup says how to get it back.").to_string(),
        actions: vec![
            ("default".to_string(), String::new()),
            (BACKUP_ACTION.to_string(), tr("Open Backup").to_string()),
            ("later".to_string(), tr("Later").to_string()),
        ],
        timeout: -1,
        urgency: Urgency::Normal,
    };
    Some((lines.join("\n"), n))
}

/// The notice that this version gets fixes only until a day (M8.44), from
/// os-release: `SUPPORT_END` is the day (`edel::version::fixes_until`) and
/// `VERSION_ID` the version. Only an image that names an `EDEL_CHANNEL`
/// is told, so another distribution's os-release says nothing. Told from
/// `FIXES_WARN_DAYS` before the day, through the day ("gets fixes until"),
/// and once the day has passed ("no longer gets fixes"); a version already
/// told (`shown`, the stamp) is not told again. `today` is `YYYY-MM-DD`.
pub fn fixes_notice(os_release: &str, today: &str, shown: Option<&str>) -> Option<Notification> {
    os_release_value(os_release, "EDEL_CHANNEL").filter(|channel| !channel.is_empty())?;
    let day = fixes_until(os_release)?;
    let version = os_release_value(os_release, "VERSION_ID").filter(|v| !v.is_empty())?;
    if shown == Some(version.as_str()) {
        return None;
    }
    let today_days = day_number(today)?;
    let day_days = day_number(&day)?;
    if today_days < day_days - FIXES_WARN_DAYS {
        return None;
    }
    let summary = if today_days <= day_days {
        trf(
            "Edel OS {version} gets fixes until {day}",
            &[("version", &version), ("day", &day)],
        )
    } else {
        trf(
            "Edel OS {version} no longer gets fixes",
            &[("version", &version)],
        )
    };
    Some(Notification {
        id: FIXES_ID,
        app: APP.to_string(),
        icon: "status-new".to_string(),
        summary,
        body: tr(
            "Move to the newest version to keep getting fixes. Your apps, files and settings stay.",
        )
        .to_string(),
        actions: open_updates(),
        timeout: -1,
        urgency: Urgency::Normal,
    })
}

/// A `YYYY-MM-DD` day as a count of days since 1970-01-01; None when the
/// text is no date.
fn day_number(text: &str) -> Option<i64> {
    if !is_date(text) {
        return None;
    }
    let mut parts = text.split('-').map(|p| p.parse::<i64>().ok());
    let y = parts.next()??;
    let m = parts.next()??;
    let d = parts.next()??;
    Some(days_from_civil(y, m, d))
}

/// Days from 1970-01-01 to the civil date `y`-`m`-`d` (Howard Hinnant's
/// `days_from_civil`), for day arithmetic without a date crate.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The notice that an add-on serves this computer's hardware and is not
/// chosen (M7.11), from the packs file; none when there are none. The key
/// is the packs' names, so the same packs are not named twice (the stamp
/// keeps it). Its buttons open Add-ons, as an add-on's fallback notice does.
pub fn hardware(packs: &[Pack]) -> Option<(String, Notification)> {
    if packs.is_empty() {
        return None;
    }
    let names: Vec<&str> = packs.iter().map(|p| p.name.as_str()).collect();
    let (summary, body) = match packs {
        [one] => (
            tr("An add-on serves this computer's hardware").to_string(),
            trf(
                "{summary}. Add it in Settings, Add-ons; it starts at the next restart.",
                &[("summary", &one.summary)],
            ),
        ),
        _ => (
            trf(
                "{count} add-ons serve this computer's hardware",
                &[("count", &packs.len().to_string())],
            ),
            trf(
                "{names}. Add them in Settings, Add-ons; they start at the next restart.",
                &[("names", &names.join(", "))],
            ),
        ),
    };
    let n = Notification {
        id: HARDWARE_ID,
        app: APP.to_string(),
        icon: "status-new".to_string(),
        summary,
        body,
        actions: vec![
            ("default".to_string(), String::new()),
            ("addons".to_string(), tr("Open Add-ons").to_string()),
            ("later".to_string(), tr("Later").to_string()),
        ],
        timeout: -1,
        urgency: Urgency::Normal,
    };
    Some((names.join(","), n))
}

/// What a press on either notice does: a press on its body (the
/// `default` action, which shows no button) and on Open Updates both
/// open Settings' Updates page, and Later only goes.
fn open_updates() -> Vec<(String, String)> {
    vec![
        ("default".to_string(), String::new()),
        ("updates".to_string(), tr("Open Updates").to_string()),
        ("later".to_string(), tr("Later").to_string()),
    ]
}

/// The stamp `name` in the person's state folder, trimmed; none when
/// there is no folder or no stamp.
pub fn read_stamp(name: &str) -> Option<String> {
    read_stamp_in(&places::person_state_dir()?, name)
}

/// Writes the stamp `name` in the person's state folder; nothing when
/// there is no such folder.
pub fn write_stamp(name: &str, value: &str) -> io::Result<()> {
    match places::person_state_dir() {
        Some(dir) => write_stamp_in(&dir, name, value),
        None => Ok(()),
    }
}

/// [`read_stamp`] in `dir`.
pub fn read_stamp_in(dir: &Path, name: &str) -> Option<String> {
    fs::read_to_string(dir.join(name))
        .ok()
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

/// [`write_stamp`] in `dir`, which is made when missing, through
/// `edel::files::replace`, so a stamp is never half written.
pub fn write_stamp_in(dir: &Path, name: &str, value: &str) -> io::Result<()> {
    edel::files::replace(&dir.join(name), format!("{value}\n").as_bytes())
}

/// The action of the agent notice that opens the agent's page in Settings,
/// followed by its app id (M8.89).
pub const AGENT_ACTION: &str = "app:";

/// How many changes `edel app changes`'s output lists: its `changed`,
/// `added` and `removed` lines (M8.89).
pub fn agent_changes(out: &str) -> usize {
    out.lines()
        .filter(|l| {
            ["changed ", "added ", "removed "]
                .iter()
                .any(|w| l.starts_with(w))
        })
        .count()
}

/// The notice that the agent `app` (its id), called `name`, left `count`
/// changes in its own copy of its folder, which reach the folder only when
/// the person accepts them (M8.89). None for no changes.
pub fn agent(app: &str, name: &str, count: usize) -> Option<Notification> {
    if count == 0 {
        return None;
    }
    let body = if count == 1 {
        tr("One file changed in its copy of your folder. It reaches your folder only if you accept it.").to_string()
    } else {
        trf(
            "{count} files changed in its copy of your folder. They reach your folder only if you accept them.",
            &[("count", &count.to_string())],
        )
    };
    Some(Notification {
        id: AGENT_ID,
        app: APP.to_string(),
        icon: "folder".to_string(),
        summary: trf("{name} has changes for you to look at", &[("name", name)]),
        body,
        actions: vec![
            ("default".to_string(), String::new()),
            (
                format!("{AGENT_ACTION}{app}"),
                tr("Show the changes").to_string(),
            ),
        ],
        timeout: -1,
        urgency: Urgency::Normal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECORD: &str = "format = 1\nfrom = \"B\"\nto = \"A\"\ndate = 2026-10-10T00:00:00Z\n";

    #[test]
    fn a_record_gives_the_fallback_notice_and_its_date_is_the_seen_key() {
        let n = fallback(RECORD).expect("a record with a date gives a notice");
        assert_eq!(n.id, FALLBACK_ID);
        assert!(is_ours(n.id));
        assert_eq!(n.app, APP);
        assert_eq!(n.summary, "The last update did not start");
        assert_eq!(seen_key(RECORD), "2026-10-10T00:00:00Z");
        assert!(n.has_default());
        let buttons: Vec<&str> = n.buttons().map(|(key, _)| key.as_str()).collect();
        assert_eq!(buttons, ["updates", "later"]);
    }

    #[test]
    fn an_add_on_that_did_not_start_gives_its_own_notice() {
        let record = "format = 1\naddons = [\"ci-hang\"]\ndate = 2026-10-17T10:00:00Z\n";
        let n = fallback(record).expect("a record with a date gives a notice");
        assert_eq!(n.summary, "Add-on ci-hang did not start");
        let buttons: Vec<&str> = n.buttons().map(|(key, _)| key.as_str()).collect();
        assert_eq!(buttons, ["addons", "later"]);
    }

    #[test]
    fn a_broken_record_or_one_without_a_date_gives_nothing() {
        assert!(fallback("format = 1\ndate = [").is_none());
        assert!(fallback("format = 1\nfrom = \"B\"\n").is_none());
        assert!(fallback("").is_none());
    }

    #[test]
    fn an_update_names_its_version_when_a_newer_one_is_out() {
        let lines = "running: 2026.10.1\navailable: 2026.10.5 (newer)\nnewer: yes\n";
        let (version, n) = update(lines).expect("a newer release gives a notice");
        assert_eq!(version, "2026.10.5");
        assert_eq!(n.id, UPDATE_ID);
        assert_eq!(n.summary, "Edel OS 2026.10.5 is ready");
        assert_eq!(n.icon, "status-new");
    }

    #[test]
    fn no_notice_when_the_release_is_not_newer() {
        let lines = "running: 2026.10.5\navailable: 2026.10.5 (not newer)\nnewer: no\n";
        assert!(update(lines).is_none());
        assert!(update("").is_none());
        assert!(update("running: 1\n").is_none());
    }

    fn pack(name: &str, summary: &str) -> Pack {
        Pack {
            name: name.into(),
            summary: summary.into(),
        }
    }

    #[test]
    fn one_hardware_pack_gives_a_notice_with_the_add_ons_button() {
        let packs = [pack("graphics-nvidia", "NVIDIA graphics")];
        let (key, n) = hardware(&packs).expect("a pack gives a notice");
        assert_eq!(key, "graphics-nvidia");
        assert_eq!(n.id, HARDWARE_ID);
        assert!(is_ours(n.id));
        assert_eq!(n.summary, "An add-on serves this computer's hardware");
        assert_eq!(
            n.body,
            "NVIDIA graphics. Add it in Settings, Add-ons; it starts at the next restart."
        );
        assert!(n.has_default());
        let buttons: Vec<&str> = n.buttons().map(|(key, _)| key.as_str()).collect();
        assert_eq!(buttons, ["addons", "later"]);
    }

    #[test]
    fn more_hardware_packs_are_named_together_and_keyed_by_their_names() {
        let packs = [pack("graphics-nvidia", "NVIDIA"), pack("ci-hang", "Hangs")];
        let (key, n) = hardware(&packs).expect("packs give a notice");
        assert_eq!(key, "graphics-nvidia,ci-hang");
        assert_eq!(n.summary, "2 add-ons serve this computer's hardware");
        assert_eq!(
            n.body,
            "graphics-nvidia, ci-hang. Add them in Settings, Add-ons; they start at the next restart."
        );
    }

    #[test]
    fn no_pack_gives_no_notice() {
        assert!(hardware(&[]).is_none());
    }

    #[test]
    fn stamps_round_trip_in_a_folder() {
        let dir = std::env::temp_dir().join(format!("edel-telling-{}", std::process::id()));
        assert_eq!(read_stamp_in(&dir, FALLBACK_SEEN), None);
        write_stamp_in(&dir, FALLBACK_SEEN, "2026-10-10T00:00:00Z").expect("write");
        assert_eq!(
            read_stamp_in(&dir, FALLBACK_SEEN).as_deref(),
            Some("2026-10-10T00:00:00Z")
        );
        write_stamp_in(&dir, FALLBACK_SEEN, "2026-10-11T00:00:00Z").expect("write again");
        assert_eq!(
            read_stamp_in(&dir, FALLBACK_SEEN).as_deref(),
            Some("2026-10-11T00:00:00Z")
        );
        assert!(!dir.join("fallback-seen.new").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    const FIXES: &str =
        "NAME=\"Edel OS\"\nVERSION_ID=2026.10.1\nEDEL_CHANNEL=stable\nSUPPORT_END=2026-12-31\n";

    #[test]
    fn days_are_counted_from_the_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11017);
        // 2026-11-01 is 60 days before 2026-12-31 (October and November
        // are 31 and 30 days).
        assert_eq!(
            day_number("2026-12-31").unwrap() - day_number("2026-11-01").unwrap(),
            60
        );
        assert!(day_number("2026-13-01").is_none());
        assert_eq!(day_number("soon"), None);
    }

    #[test]
    fn sixty_one_days_before_the_day_nothing_is_said() {
        assert!(fixes_notice(FIXES, "2026-10-31", None).is_none());
    }

    #[test]
    fn sixty_days_before_the_day_it_is_said_until_the_day() {
        let n = fixes_notice(FIXES, "2026-11-01", None).expect("60 days before gives a notice");
        assert_eq!(n.id, FIXES_ID);
        assert!(is_ours(n.id));
        assert_eq!(n.summary, "Edel OS 2026.10.1 gets fixes until 2026-12-31");
        assert_eq!(
            n.body,
            "Move to the newest version to keep getting fixes. Your apps, files and settings stay."
        );
        let buttons: Vec<&str> = n.buttons().map(|(key, _)| key.as_str()).collect();
        assert_eq!(buttons, ["updates", "later"]);
        assert!(
            fixes_notice(FIXES, "2026-12-31", None)
                .unwrap()
                .summary
                .contains("gets fixes until")
        );
    }

    #[test]
    fn the_day_after_it_is_said_that_fixes_are_over() {
        let n = fixes_notice(FIXES, "2027-01-01", None).expect("the day after gives a notice");
        assert_eq!(n.summary, "Edel OS 2026.10.1 no longer gets fixes");
    }

    #[test]
    fn a_version_already_told_is_not_told_again() {
        assert!(fixes_notice(FIXES, "2026-12-01", Some("2026.10.1")).is_none());
    }

    #[test]
    fn a_version_told_before_is_told_for_the_new_one() {
        let n =
            fixes_notice(FIXES, "2026-12-01", Some("2026.9.1")).expect("an older version was told");
        assert_eq!(n.summary, "Edel OS 2026.10.1 gets fixes until 2026-12-31");
    }

    #[test]
    fn the_damaged_notice_is_told_once_for_each_new_file() {
        let file = |name: &str| Damaged {
            path: Path::new("/home/ali").join(name),
            size: 5,
            mtime: (1, 0),
            ctime: (1, 0),
        };
        assert!(damaged(&[], None).is_none());
        let (told, n) = damaged(&[file("a b.jpg")], None).unwrap();
        assert_eq!(n.summary, "a b.jpg is damaged");
        assert!(is_ours(n.id));
        assert!(n.buttons().any(|(key, _)| key == BACKUP_ACTION));
        assert!(damaged(&[file("a b.jpg")], Some(&told)).is_none());
        let two = [file("a b.jpg"), file("c")];
        let (told, n) = damaged(&two, Some(&told)).unwrap();
        assert_eq!(n.summary, "2 of your files are damaged");
        assert!(damaged(&two[1..], Some(&told)).is_none(), "one healed");
    }

    #[test]
    fn the_slower_notice_names_what_got_slower_and_offers_undo() {
        let s = edel::slower::Slower {
            version: "2".into(),
            before: "1".into(),
            items: vec![edel::slower::Item {
                measure: edel::slower::Measure::Start,
                before: 6.0,
                now: 9.1,
            }],
        };
        let n = slower(&s);
        assert_eq!(n.id, SLOWER_ID);
        assert!(is_ours(n.id));
        assert!(
            n.body
                .contains("Since 1, starting takes 9.1 s instead of 6.0 s.")
        );
        let keys: Vec<&str> = n.actions.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["default", "updates", "later"]);
    }

    #[test]
    fn the_apps_notice_offers_to_download_now_and_is_ours() {
        let n = apps_wait();
        assert_eq!(n.id, APPS_ID);
        assert!(is_ours(n.id));
        let keys: Vec<&str> = n.actions.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["default", APPS_ACTION, "later"]);
    }

    #[test]
    fn the_apps_download_is_told_once_and_its_end_too() {
        use AppsFetch::*;
        let at = |done| Some(Downloading { done, total: 4 });
        // the usual way: a question, the start, the count, the end
        assert_eq!(tell_apps(None, Some(Wait), false), Tell::Banner);
        assert_eq!(tell_apps(None, Some(Offline), false), Tell::Banner);
        assert_eq!(tell_apps(Some(Offline), at(0), false), Tell::Banner);
        assert_eq!(tell_apps(None, Some(Full), false), Tell::Banner);
        assert_eq!(tell_apps(Some(Full), Some(Full), false), Tell::Nothing);
        assert_eq!(tell_apps(Some(Wait), Some(Wait), false), Tell::Nothing);
        assert_eq!(tell_apps(Some(Wait), at(0), false), Tell::Banner);
        assert_eq!(tell_apps(at(0), at(1), false), Tell::Words);
        assert_eq!(tell_apps(at(3), Some(Ready), false), Tell::Banner);
        // a failure is said once, its new tries quietly, the end again
        assert_eq!(tell_apps(at(1), Some(Failed), false), Tell::Banner);
        assert_eq!(tell_apps(Some(Failed), at(0), true), Tell::Words);
        assert_eq!(tell_apps(at(0), Some(Failed), true), Tell::Words);
        assert_eq!(tell_apps(at(0), Some(Ready), true), Tell::Banner);
        // another network, and apps that were there before anyone looked
        assert_eq!(tell_apps(Some(Wait), None, false), Tell::Away);
        assert_eq!(tell_apps(None, Some(Ready), false), Tell::Nothing);
        assert_eq!(tell_apps(None, None, false), Tell::Nothing);
    }

    #[test]
    fn the_apps_notice_changes_its_words_and_not_its_id() {
        let n = apps(AppsFetch::Downloading { done: 1, total: 4 });
        assert_eq!(n.id, APPS_ID);
        assert!(n.body.starts_with("1 of 4 ready so far."), "{}", n.body);
        assert!(n.actions.is_empty());
        assert_eq!(apps(AppsFetch::Wait), apps_wait());
        assert_eq!(apps(AppsFetch::Failed).icon, "status-problem");
        assert_eq!(apps(AppsFetch::Ready).id, APPS_ID);
    }

    #[test]
    fn the_fixes_notice_is_one_of_ours() {
        assert!(is_ours(FIXES_ID));
        assert!(is_ours(SLOWER_ID));
        assert!(is_ours(APPS_ID));
        assert!(is_ours(FILES_ID));
        assert!(!is_ours(FILES_ID - 1));
    }

    #[test]
    fn no_channel_means_nothing_is_said() {
        let other = "VERSION_ID=\"24.04\"\nSUPPORT_END=2026-12-31\n";
        assert!(fixes_notice(other, "2026-12-01", None).is_none());
    }

    #[test]
    fn no_support_end_means_nothing_is_said() {
        let text = "VERSION_ID=2026.10.1\nEDEL_CHANNEL=stable\n";
        assert!(fixes_notice(text, "2026-12-01", None).is_none());
    }
    #[test]
    fn an_agent_with_changes_is_told_once_with_its_page() {
        let out = "changed Projects/a\nadded Projects/b\nyou changed Projects/c meanwhile, so it stays as it is\n";
        assert_eq!(agent_changes(out), 2);
        assert_eq!(agent_changes("Newelle changed nothing in ~/Projects\n"), 0);
        assert!(agent("io.github.qwersyk.Newelle", "Newelle", 0).is_none());
        let n = agent("io.github.qwersyk.Newelle", "Newelle", 2).unwrap();
        assert_eq!(n.id, AGENT_ID);
        assert!(is_ours(n.id));
        assert!(n.summary.contains("Newelle"));
        assert!(n.body.starts_with("2 files"));
        assert!(
            n.actions
                .iter()
                .any(|(k, _)| k == "app:io.github.qwersyk.Newelle")
        );
    }

    #[test]
    fn a_long_copy_says_how_far_it_is_and_can_be_stopped() {
        let one = copying(1, 40);
        assert_eq!(
            (one.summary.as_str(), one.body.as_str()),
            ("Copying a file", "40% is done.")
        );
        assert_eq!(one.actions[0].0, STOP_ACTION);
        assert_eq!(copying(3, 0).summary, "Copying 3 files");
        assert_eq!(copying(3, 0).id, one.id, "one notice, brought up to date");
    }
}

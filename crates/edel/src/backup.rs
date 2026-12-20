//! `edel backup` (roadmap M8.82, ADR-013): the history of your files on a
//! protected install (Protect your files, btrfs, [`crate::datafs`]). A point
//! is one read-only snapshot of the homes, named by its UTC time and kept
//! by a calendar: the newest always, the oldest of each hour for a day,
//! each day for 30 days, each week for 26 weeks. While less than a tenth of
//! the data partition is free, the oldest points the backup disks no longer
//! need go first (the space rule). A point is taken at each start, by the
//! hourly job and before an apply, and `edel backup restore` copies a file
//! back beside the current one, never over it. On an ext4 install, where
//! nothing keeps history, every command says so and does nothing.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

use edel::i18n::{tr, trf};
use edel::places;
use edel::users;

use crate::datafs;
use crate::update::{self, Lock};

/// The share of the data partition that must stay free: below it the space
/// rule lets points go. Every message that names the share reads it from
/// here (M8.82).
pub const FREE_SHARE_PERCENT: u64 = 10;

const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;
/// How far back each rule of the calendar reaches.
const HOURLY_FOR: i64 = DAY;
const DAILY_FOR: i64 = 30 * DAY;
const WEEKLY_FOR: i64 = 26 * 7 * DAY;
/// A point's name: its UTC time, the same length however it is written.
pub const NAME_FORMAT: &str = "%Y-%m-%dT%H%M%SZ";
const POINT_LEN: usize = 18;
/// The lengths of a `--from` that names whole fields of a point's time.
const FIELD_ENDS: [usize; 6] = [4, 7, 10, 13, 15, 18];
/// The folder inside the history where a forget works on a copy of a point.
const FORGET_DIR: &str = ".forget";
/// The lock the history's writers take, as `update::Lock` names it; M8.84's
/// sends take it too.
pub const LOCK: &str = "backup";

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

/// The points among `names` with their times, oldest first.
fn timed(names: &[String]) -> Vec<(i64, &String)> {
    let mut timed: Vec<(i64, &String)> = names
        .iter()
        .filter_map(|name| point_time(name).map(|t| (t, name)))
        .collect();
    timed.sort();
    timed
}

/// The points the calendar keeps out of `points`, with `pinned` (those a
/// backup disk was sent) and `taken` (the point just taken) always kept,
/// and the newest. Of the rest, the oldest point in each UTC hour under a
/// day old, each UTC day under 30 days and each week under 26 weeks: the
/// oldest wins each bucket, so the choice does not move as time passes. A
/// point later than `now` counts as this hour's (M8.82).
pub fn kept(points: &[String], now: i64, pinned: &[String], taken: &str) -> BTreeSet<String> {
    let mut all: Vec<String> = points.to_vec();
    if point_time(taken).is_some() && !all.iter().any(|p| p == taken) {
        all.push(taken.to_string());
    }
    let all = timed(&all);
    let mut keep = BTreeSet::new();
    if let Some((_, newest)) = all.last() {
        keep.insert((*newest).clone());
    }
    keep.insert(taken.to_string());
    for (_, name) in &all {
        if pinned.contains(name) {
            keep.insert((*name).clone());
        }
    }
    let mut oldest: BTreeMap<(u8, i64), &String> = BTreeMap::new();
    for &(at, name) in &all {
        let age = now - at;
        // A point from the future counts as this hour's, as the clock may
        // be behind the point.
        let at = at.min(now);
        if age < HOURLY_FOR {
            oldest.entry((0, at.div_euclid(HOUR))).or_insert(name);
        }
        if age < DAILY_FOR {
            oldest.entry((1, at.div_euclid(DAY))).or_insert(name);
        }
        if age < WEEKLY_FOR {
            oldest
                .entry((2, (at.div_euclid(DAY) + 3).div_euclid(7)))
                .or_insert(name);
        }
    }
    keep.extend(oldest.values().map(|name| (*name).clone()));
    keep
}

/// Whether `free` bytes of `total` are less than the share the space rule
/// keeps free. A disk whose size cannot be read is never short.
pub fn short_of_space(free: u64, total: u64) -> bool {
    total > 0 && u128::from(free) * 100 < u128::from(total) * u128::from(FREE_SHARE_PERCENT)
}

/// The oldest point that no backup disk is sent: the first the space rule
/// lets go. The newest may be one of them (M8.82, review fix 1).
pub fn next_to_free(points: &[String], pinned: &[String]) -> Option<String> {
    timed(points)
        .into_iter()
        .map(|(_, name)| name)
        .find(|name| !pinned.contains(name))
        .cloned()
}

/// Lets go of points while the disk is short: each `next_to_free` is
/// deleted with `delete`, then taken out of `points`, and the space is read
/// again. The first failed delete stops the rule and is returned; a disk
/// with nothing left to let go stops it too, short. Returns the points let
/// go, in order.
pub fn make_room(
    points: &mut Vec<String>,
    pinned: &[String],
    mut space: impl FnMut() -> (u64, u64),
    mut delete: impl FnMut(&str) -> Result<()>,
) -> (Vec<String>, Option<anyhow::Error>) {
    let mut gone = Vec::new();
    loop {
        let (free, total) = space();
        if !short_of_space(free, total) {
            break;
        }
        let Some(name) = next_to_free(points, pinned) else {
            break;
        };
        if let Err(err) = delete(&name) {
            return (gone, Some(err));
        }
        points.retain(|p| p != &name);
        gone.push(name);
    }
    (gone, None)
}

/// The name a file comes back under beside `name` when it is `taken`: the
/// stem gets ` (restored POINT)`, before the extension, and ` 2`, ` 3` before
/// the closing bracket while the names are taken (M8.82, review fix 17).
pub fn beside(name: &str, point: &str, taken: impl Fn(&str) -> bool) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let mut n = 1;
    loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!(" {n}")
        };
        let restored = trf(
            "{name} (restored {point}{suffix})",
            &[("name", stem), ("point", point), ("suffix", &suffix)],
        );
        let full = format!("{restored}{ext}");
        if !taken(&full) {
            return full;
        }
        n += 1;
    }
}

/// The path inside the homes that `path` names, as `ali/a/b` for
/// `/home/ali/a/b`; `None` for anything else: the homes' folder itself, a
/// person's own folder, a path outside `/home`, or one with a `.` or `..`.
pub fn in_homes(path: &Path) -> Option<PathBuf> {
    let text = path.to_str()?;
    if text.split('/').any(|part| part == "." || part == "..") {
        return None;
    }
    let mut parts = path.components();
    if parts.next()? != Component::RootDir || parts.next()? != Component::Normal("home".as_ref()) {
        return None;
    }
    let mut rel = PathBuf::new();
    for part in parts {
        match part {
            Component::Normal(name) => rel.push(name),
            _ => return None,
        }
    }
    (rel.components().count() >= 2).then_some(rel)
}

/// The point `from` names: the one of that exact name, else the newest
/// whose name starts with `from`, when `from` is whole fields of a point's
/// time (a day, an hour, ...), as the help says.
pub fn chosen_point(points: &[String], from: &str) -> Option<String> {
    if points.iter().any(|p| p == from) {
        return Some(from.to_string());
    }
    if !FIELD_ENDS.contains(&from.len()) {
        return None;
    }
    points.iter().filter(|p| p.starts_with(from)).max().cloned()
}

/// The file or folder `rel` (inside the homes) as it is in the point at
/// `point`, never following its last part: `None` when the point does not
/// hold it. A link before the last part is refused, as a path through it
/// would leave the point; a folder the caller cannot read is refused too.
pub fn inside_point(point: &Path, rel: &Path) -> Result<Option<PathBuf>> {
    let name = point
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shown = Path::new(places::HOMES).join(rel);
    let parts: Vec<_> = rel.components().collect();
    let mut at = point.to_path_buf();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) => {
                if !last && meta.file_type().is_symlink() {
                    bail!(
                        "{}",
                        trf(
                            "{path} goes through a link in the point {point}; use the folder the link points to instead",
                            &[("path", &shown.display().to_string()), ("point", &name)]
                        )
                    );
                }
                if !last && !meta.is_dir() {
                    return Ok(None);
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(err) if err.kind() == io::ErrorKind::PermissionDenied => {
                bail!(
                    "{}",
                    trf(
                        "you cannot read {path} in the point {point}: permission denied; each person restores only their own files",
                        &[("path", &shown.display().to_string()), ("point", &name)]
                    )
                );
            }
            Err(err) => {
                return Err(err).with_context(|| {
                    trf(
                        "could not look at {path} in the point {point}",
                        &[("path", &shown.display().to_string()), ("point", &name)],
                    )
                });
            }
        }
    }
    Ok(Some(at))
}

/// The words `edel backup` says on an ext4 install, where nothing keeps
/// history.
pub fn not_protected() -> String {
    tr("this machine keeps no history of your files: that needs Protect your files, which is chosen when Edel OS is installed (edel install --protect-files)").to_string()
}

fn protected() -> bool {
    datafs::is_protected(Path::new(places::DATA_MOUNT))
}

fn is_root() -> bool {
    users::current() == Some(0)
}

/// The history's points, oldest first (their names sort as their times do).
fn points() -> Result<Vec<String>> {
    let entries = match fs::read_dir(places::HISTORY) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => {
            return Err(err).with_context(|| format!("cannot read {}", places::HISTORY));
        }
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| point_time(name).is_some())
        .collect();
    names.sort();
    Ok(names)
}

/// The points the backup disks were sent last: the first line of each file
/// in [`places::HISTORY_PINS`]. None when there are none.
fn pinned() -> Vec<String> {
    let Ok(entries) = fs::read_dir(places::HISTORY_PINS) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .filter_map(|text| text.lines().next().map(|line| line.trim().to_string()))
        .filter(|line| !line.is_empty())
        .collect()
}

/// Forgets that drop a point's copy of a path leave their work in
/// `HISTORY/.forget`; a copy whose point still exists is deleted, one whose
/// point is gone is put back as the point (M8.82, review fix 9).
fn finish_forgets() -> Result<()> {
    let dir = Path::new(places::HISTORY).join(FORGET_DIR);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let copy = entry.path();
        let point = Path::new(places::HISTORY).join(&name);
        if !point.exists() {
            read_only_snapshot(&copy, &point)
                .with_context(|| format!("cannot put {name} back in the history"))?;
        }
        datafs::delete_subvolume(&copy)?;
    }
    Ok(())
}

/// A read-only snapshot of `from` at `to`: how a point is made, and how a
/// forget puts one back (a read-only subvolume cannot be renamed).
fn read_only_snapshot(from: &Path, to: &Path) -> Result<()> {
    update::run(
        Command::new("btrfs")
            .args(["-q", "subvolume", "snapshot", "-r"])
            .arg(from)
            .arg(to),
    )
}

/// The sync of the data partition after a delete, so the space comes back
/// before the space rule reads it again (M8.82, review fix 15).
fn sync_volume() -> Result<()> {
    update::run(
        Command::new("btrfs")
            .args(["-q", "subvolume", "sync"])
            .arg(places::DATA_MOUNT),
    )?;
    update::run(
        Command::new("btrfs")
            .args(["-q", "filesystem", "sync"])
            .arg(places::DATA_MOUNT),
    )
}

/// What one take did: the point it took, the points kept and the points
/// the calendar let go.
pub struct Taken {
    pub point: String,
    pub kept: usize,
    pub let_go: usize,
}

fn say(text: &str) {
    println!("edel backup: {text}");
}

fn warn(text: &str) {
    eprintln!("warning: edel backup: {text}");
}

/// Takes a point of the homes now, the caller holding [`LOCK`]. `room`
/// runs the space rule before it; an apply does not (review fix 16). `None`
/// when a point was taken this second already.
fn take(room: bool) -> Result<Option<Taken>> {
    let now = jiff::Timestamp::now().as_second();
    let name = point_name(now);
    let history = Path::new(places::HISTORY);
    fs::create_dir_all(history).with_context(|| format!("cannot make {}", places::HISTORY))?;
    fs::set_permissions(history, fs::Permissions::from_mode(0o755))?;
    finish_forgets()?;
    let pinned = pinned();
    let mut points = points()?;
    if points.contains(&name) || history.join(&name).exists() {
        return Ok(None);
    }
    if room {
        let failing = RefCell::new(String::new());
        let (gone, err) = make_room(
            &mut points,
            &pinned,
            || datafs::space(Path::new(places::DATA_MOUNT)),
            |point| {
                *failing.borrow_mut() = point.to_string();
                datafs::delete_subvolume(&history.join(point))?;
                sync_volume()
            },
        );
        if !gone.is_empty() {
            let (free, _) = datafs::space(Path::new(places::DATA_MOUNT));
            say(&trf(
                "let go of the {count} oldest points of the history, as less than {share} percent of the data partition was free; {free} MiB free now",
                &[
                    ("count", &gone.len().to_string()),
                    ("share", &FREE_SHARE_PERCENT.to_string()),
                    ("free", &(free >> 20).to_string()),
                ],
            ));
        }
        if let Some(err) = err {
            warn(&trf(
                "could not let go of the point {point}: {why}; the space rule stops here",
                &[("point", &failing.borrow()), ("why", &format!("{err:#}"))],
            ));
        }
        let (free, total) = datafs::space(Path::new(places::DATA_MOUNT));
        if short_of_space(free, total) {
            warn(&trf(
                "less than {share} percent of the data partition is free and the history holds only the points a backup disk needs; delete files to make room",
                &[("share", &FREE_SHARE_PERCENT.to_string())],
            ));
        }
    }
    let target = history.join(&name);
    let homes = Path::new(places::DATA_MOUNT).join(datafs::HOMES_SUBVOLUME);
    if let Err(err) = read_only_snapshot(&homes, &target) {
        if points.is_empty() {
            warn("the history is empty until the next point");
        }
        return Err(err).context(tr("could not take a point of the homes' history"));
    }
    points.push(name.clone());
    points.sort();
    let keep = kept(&points, now, &pinned, &name);
    let mut let_go = 0;
    for point in points.iter().filter(|p| !keep.contains(*p)) {
        match datafs::delete_subvolume(&history.join(point)) {
            Ok(()) => let_go += 1,
            Err(err) => warn(&trf(
                "could not let go of the point {point}: {why}",
                &[("point", point), ("why", &format!("{err:#}"))],
            )),
        }
    }
    if let Err(err) = write_left_out() {
        warn(&trf(
            "could not write {path}: {why}; edel backup list may name old subvolumes",
            &[
                ("path", places::HISTORY_LEFT_OUT),
                ("why", &format!("{err:#}")),
            ],
        ));
    }
    Ok(Some(Taken {
        point: name,
        kept: keep.len(),
        let_go,
    }))
}

/// The subvolumes inside the homes, as `/home/...` paths, by the user id of
/// the person they are in, for the record a point leaves out.
fn left_out_by_user() -> Result<BTreeMap<u32, Vec<String>>> {
    let people = users::read(None);
    let mount = Path::new(places::DATA_MOUNT);
    let homes = mount.join(datafs::HOMES_SUBVOLUME);
    let mut by_user: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for sub in datafs::subvolumes_in(mount, &homes)? {
        let Ok(rest) = sub.strip_prefix(&homes) else {
            continue;
        };
        let Some(Component::Normal(owner)) = rest.components().next() else {
            continue;
        };
        let Some(person) = people.iter().find(|p| p.name.as_str() == owner) else {
            continue;
        };
        by_user
            .entry(person.uid)
            .or_default()
            .push(Path::new(places::HOMES).join(rest).display().to_string());
    }
    Ok(by_user)
}

/// Rewrites [`places::HISTORY_LEFT_OUT`]: one file per user id, owned by
/// that user and read-only to them, the old ones removed (review fix 3).
fn write_left_out() -> Result<()> {
    let dir = Path::new(places::HISTORY_LEFT_OUT);
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(dir)?.flatten() {
        let _ = fs::remove_file(entry.path());
    }
    for (uid, lines) in left_out_by_user()? {
        let path = dir.join(uid.to_string());
        let mut text = lines.join("\n");
        text.push('\n');
        edel::files::replace(&path, text.as_bytes())?;
        chown(&path, Some(uid), None)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
    }
    Ok(())
}

/// The lines of the left-out record the caller may read: root reads all,
/// a person their own user id's file, and only paths under their own home.
fn left_out_for(me: Option<u32>) -> Vec<String> {
    let Some(uid) = me else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(places::HISTORY_LEFT_OUT) else {
        return Vec::new();
    };
    let own_home = users::read(Some(uid))
        .into_iter()
        .find(|p| p.uid == uid)
        .map(|p| format!("{}/", p.home));
    entries
        .flatten()
        .filter(|entry| uid == 0 || entry.file_name().to_string_lossy() == uid.to_string())
        .filter_map(|entry| fs::read_to_string(entry.path()).ok())
        .flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>())
        .filter(|line| uid == 0 || own_home.as_ref().is_some_and(|h| line.starts_with(h)))
        .collect()
}

/// `edel backup now`: takes a point now, after letting go by the space rule
/// while the disk is nearly full and by the calendar after it. Root only;
/// the start, the hourly job and edel settings apply run it.
pub fn now() -> Result<()> {
    if !is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup now"),
        ));
    }
    if !protected() {
        println!("{}", not_protected());
        return Ok(());
    }
    let Some(_lock) = Lock::try_take(LOCK, "edel backup now")? else {
        say(&trf(
            "{holder}; this point is left to it",
            &[("holder", &update::holder_of(LOCK))],
        ));
        return Ok(());
    };
    match take(true)? {
        Some(taken) => say(&trf(
            "took the point {point} of the homes' history; {kept} points kept, {gone} let go by the calendar",
            &[
                ("point", &taken.point),
                ("kept", &taken.kept.to_string()),
                ("gone", &taken.let_go.to_string()),
            ],
        )),
        None => say(&trf(
            "a point was taken this second already, {point}; nothing to do",
            &[("point", &point_name(jiff::Timestamp::now().as_second()))],
        )),
    }
    Ok(())
}

/// Starts `edel backup now` in a process of its own, so the start goes on
/// while the subvolumes are synced (M8.82). Called after the data partition
/// is mounted and its homes are ready, unless a factory reset erased it.
pub fn at_start() {
    if !protected() {
        return;
    }
    let started = std::env::current_exe().and_then(|exe| {
        Command::new(exe)
            .args(["backup", "now"])
            .stdin(Stdio::null())
            .process_group(0)
            .spawn()
    });
    if let Err(err) = started {
        eprintln!(
            "warning: edel-data: {}",
            trf(
                "could not start taking a point of your files' history: {why}",
                &[("why", &err.to_string())]
            )
        );
    }
}

/// Takes a point before an apply changes the machine, as root on a protected
/// install. A held lock or a failure is a warning: the apply goes on.
pub fn before_apply() {
    if !is_root() || !protected() {
        return;
    }
    let warn = |why: &str| {
        eprintln!(
            "warning: edel settings: {}",
            trf(
                "could not take a point of your files' history before applying: {why}; the settings are applied all the same",
                &[("why", why)]
            )
        );
    };
    let lock = match Lock::try_take(LOCK, "edel settings") {
        Ok(Some(lock)) => lock,
        Ok(None) => return warn(&update::holder_of(LOCK)),
        Err(err) => return warn(&format!("{err:#}")),
    };
    let result = take(false);
    drop(lock);
    if let Err(err) = result {
        warn(&format!("{err:#}"));
    }
}

/// `edel backup list`: the points, newest first, and the subvolumes in the
/// caller's own home that the history leaves out.
pub fn list() -> Result<()> {
    if !protected() {
        println!("{}", not_protected());
        return Ok(());
    }
    let points = points()?;
    if points.is_empty() {
        println!(
            "{}",
            tr("no point of your files' history yet; the next start or the hourly job takes one")
        );
    }
    for point in points.iter().rev() {
        println!("{point}");
    }
    for line in left_out_for(users::current()) {
        println!(
            "{}",
            trf(
                "{path} is not in the history: it is a subvolume of its own, which a point leaves out",
                &[("path", &line)]
            )
        );
    }
    Ok(())
}

/// `edel backup restore PATH --from POINT`: copies PATH as it was in the
/// point back beside it, never over anything, as the person who runs it.
pub fn restore(path: &str, from: &str) -> Result<()> {
    if is_root() {
        bail!(
            "{}",
            tr(
                "edel backup restore copies as the person who runs it, so the copy is theirs; run it as that person, without doas"
            )
        );
    }
    if !protected() {
        bail!("{}", not_protected());
    }
    // A path such as notes.txt is the current folder's (lexically, so a
    // link in it is never followed).
    let live = &std::env::current_dir()
        .map(|here| here.join(path))
        .unwrap_or_else(|_| PathBuf::from(path));
    let Some(rel) = in_homes(live) else {
        bail!(
            "{}",
            trf(
                "{path} is not in a home under /home; the history keeps only the homes",
                &[("path", path)]
            )
        );
    };
    let points = points()?;
    let Some(point) = chosen_point(&points, from) else {
        bail!(
            "{}",
            trf(
                "{time} is no point of the history; edel backup list shows them",
                &[("time", from)]
            )
        );
    };
    let own =
        users::current().and_then(|uid| users::read(Some(uid)).into_iter().find(|p| p.uid == uid));
    let mine = own
        .as_ref()
        .and_then(|p| Path::new(&p.home).file_name().map(|n| n.to_os_string()));
    if mine.is_none() || rel.iter().next().map(|n| n.to_os_string()) != mine {
        bail!(
            "{}",
            trf(
                "you cannot read {path} in the point {point}: permission denied; each person restores only their own files",
                &[("path", path), ("point", &point)]
            )
        );
    }
    let snapshot = Path::new(places::HISTORY).join(&point);
    let Some(src) = inside_point(&snapshot, &rel)? else {
        bail!(
            "{}",
            trf(
                "{path} is not in the point {point}; another point may hold it, edel backup list shows them",
                &[("path", path), ("point", &point)]
            )
        );
    };
    let Some(name) = live.file_name().map(|n| n.to_string_lossy().into_owned()) else {
        bail!(
            "{}",
            trf("{path} has no name to restore", &[("path", path)])
        );
    };
    let parent = live.parent().unwrap_or(Path::new("/")).to_path_buf();
    if !parent.is_dir() {
        bail!(
            "{}",
            trf(
                "the folder {parent} is gone too; restore it first, then {name}",
                &[("parent", &parent.display().to_string()), ("name", &name)]
            )
        );
    }
    let taken = |n: &str| fs::symlink_metadata(parent.join(n)).is_ok();
    let as_name = if taken(&name) {
        beside(&name, &point, taken)
    } else {
        name.clone()
    };
    let dest = parent.join(&as_name);
    update::run(Command::new("cp").arg("-a").arg(&src).arg(&dest))?;
    println!(
        "{}",
        trf(
            "{path} as it was at {point} is back beside it, as {name}",
            &[("path", path), ("point", &point), ("name", &as_name)]
        )
    );
    Ok(())
}

/// Takes `name` out of the point `point`, which holds it at `target` (the
/// copy of the path in the point is removed, then the point is replaced),
/// without a read-write window on the point itself (review fix 9).
fn forget_in(point: &Path, name: &str, rel: &Path) -> Result<()> {
    let dir = Path::new(places::HISTORY).join(FORGET_DIR);
    fs::create_dir_all(&dir)?;
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
    let copy = dir.join(name);
    update::run(
        Command::new("btrfs")
            .args(["-q", "subvolume", "snapshot"])
            .arg(point)
            .arg(&copy),
    )?;
    let target = copy.join(rel);
    let meta = fs::symlink_metadata(&target)?;
    if meta.is_dir() {
        fs::remove_dir_all(&target)?;
    } else {
        fs::remove_file(&target)?;
    }
    // The point is made again from the copy, read-only from its first
    // moment, so it is never writable where its owner can reach it.
    datafs::delete_subvolume(point)?;
    read_only_snapshot(&copy, point)?;
    datafs::delete_subvolume(&copy)?;
    Ok(())
}

/// Deletes the backup disks' pins of `point`, so the next send is full.
fn drop_pins(point: &str) {
    let Ok(entries) = fs::read_dir(places::HISTORY_PINS) else {
        return;
    };
    for entry in entries.flatten() {
        let first = fs::read_to_string(entry.path())
            .ok()
            .and_then(|text| text.lines().next().map(|l| l.trim().to_string()));
        if first.as_deref() == Some(point) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// `edel backup forget PATH`: takes a file or folder out of every point,
/// once it is deleted from the home, so no point keeps it (root only).
pub fn forget(path: &str) -> Result<()> {
    if !is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup forget"),
        ));
    }
    if !protected() {
        bail!("{}", not_protected());
    }
    let live = Path::new(path);
    let Some(rel) = in_homes(live) else {
        bail!(
            "{}",
            trf(
                "{path} is not in a home under /home; the history keeps only the homes",
                &[("path", path)]
            )
        );
    };
    if fs::symlink_metadata(live).is_ok() {
        bail!(
            "{}",
            trf(
                "{path} is still in the home; delete it first, then forget it, so no new point keeps it",
                &[("path", path)]
            )
        );
    }
    let Some(lock) = Lock::try_take(LOCK, "edel backup forget")? else {
        bail!(
            "{}",
            trf(
                "{holder}; try again when it is done",
                &[("holder", &update::holder_of(LOCK))]
            )
        );
    };
    let history = Path::new(places::HISTORY);
    let mut holding = 0;
    let mut failed = Vec::new();
    for name in points()? {
        let point = history.join(&name);
        match inside_point(&point, &rel) {
            Ok(None) => continue,
            Ok(Some(_)) => holding += 1,
            Err(err) => {
                holding += 1;
                failed.push(format!("{err:#}"));
                continue;
            }
        }
        match forget_in(&point, &name, &rel) {
            Ok(()) => drop_pins(&name),
            Err(err) => failed.push(format!("{name}: {err:#}")),
        }
    }
    drop(lock);
    if !failed.is_empty() {
        bail!(
            "{}",
            trf(
                "{count} points still hold {path}: {why}; run edel backup forget again",
                &[
                    ("count", &failed.len().to_string()),
                    ("path", path),
                    ("why", &failed.join("; ")),
                ]
            )
        );
    }
    if holding == 0 {
        println!(
            "{}",
            trf(
                "no point held {path}; nothing was changed",
                &[("path", path)]
            )
        );
        return Ok(());
    }
    println!(
        "{}",
        trf(
            "{path} is out of the history for good: taken out of {count} points",
            &[("path", path), ("count", &holding.to_string())]
        )
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The points of `from` to `to` (seconds), one each `step` seconds.
    fn points_every(from: i64, to: i64, step: i64) -> Vec<String> {
        (from..=to).step_by(step as usize).map(point_name).collect()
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
    fn calendar_keeps_hours_days_and_weeks() {
        let now = NOW;
        let all = points_every(now - 200 * DAY, now, HOUR);
        let keep = kept(&all, now, &[], all.last().unwrap());
        let age = |name: &String| now - point_time(name).unwrap();
        let count = |from: i64, to: i64| {
            keep.iter()
                .filter(|name| (from..to).contains(&age(name)))
                .count()
        };
        // One point an hour under a day old: 24, or 25 across midnight.
        assert!((24..=25).contains(&count(0, DAY)), "{}", count(0, DAY));
        // One point a day for 30 days after the first day.
        assert!(
            (29..=32).contains(&count(DAY, DAILY_FOR)),
            "{}",
            count(DAY, DAILY_FOR)
        );
        // Nothing older than 26 weeks, the newest always.
        assert_eq!(count(WEEKLY_FOR, i64::MAX), 0);
        assert!(keep.contains(all.last().unwrap()));
    }

    #[test]
    fn calendar_is_idempotent_and_keeps_only_what_it_can_name() {
        // Taking a point each hour for 60 days and letting the calendar go
        // each time: the points held are what the calendar keeps at the
        // last hour, and it keeps them again when asked again. Points the
        // calendar let go are gone for good, as a delete is.
        let start = NOW - 60 * DAY;
        let mut held: Vec<String> = Vec::new();
        for hour in 0..(60 * 24) {
            let now = start + hour * HOUR;
            let name = point_name(now);
            held.push(name.clone());
            let keep = kept(&held, now, &[], &name);
            held.retain(|p| keep.contains(p));
        }
        let now = start + 60 * 24 * HOUR;
        let newest = held.iter().max().unwrap().clone();
        let again = kept(&held, now - HOUR, &[], &newest);
        assert_eq!(again.iter().cloned().collect::<Vec<_>>(), {
            let mut v = held.clone();
            v.sort();
            v
        });
        // The newest point of the last hour is always there, and a week
        // back the calendar still keeps about one point a week.
        assert_eq!(newest, point_name(now - HOUR));
        let weeks = held
            .iter()
            .filter(|p| (now - point_time(p).unwrap()) >= 30 * DAY)
            .count();
        assert!((3..=6).contains(&weeks), "{weeks}");
    }

    #[test]
    fn a_pinned_point_survives_the_calendar_and_the_space_rule() {
        let now = NOW;
        let old = point_name(now - 300 * DAY);
        let all = vec![old.clone(), point_name(now - DAY), point_name(now)];
        let pinned = vec![old.clone()];
        assert!(kept(&all, now, &pinned, &all[2]).contains(&old));
        assert_eq!(
            next_to_free(&all, &pinned).as_deref(),
            Some(all[1].as_str())
        );
        let mut points = all.clone();
        let (gone, err) = make_room(&mut points, &pinned, || (0, 100), |_| Ok(()));
        assert!(err.is_none());
        assert!(!gone.contains(&old));
        assert!(points.contains(&old));
    }

    #[test]
    fn a_point_from_the_future_is_kept_with_the_one_just_taken() {
        let now = NOW;
        let taken = point_name(now);
        let future = point_name(now + 1_800);
        let all = vec![taken.clone(), future.clone()];
        let keep = kept(&all, now, &[], &taken);
        assert!(keep.contains(&future));
        assert!(keep.contains(&taken));
    }

    #[test]
    fn make_room_lets_go_the_oldest_unpinned_then_the_newest_while_short() {
        let names: Vec<String> = (1..=5).map(|n| point_name(NOW + n * HOUR)).collect();
        let pinned = vec![names[1].clone()];
        // Free space starts at nothing and grows by 3 percent a delete.
        let free = std::cell::Cell::new(0u64);
        let deleted = RefCell::new(Vec::new());
        let mut points = names.clone();
        let (gone, err) = make_room(
            &mut points,
            &pinned,
            || (free.get(), 100),
            |name| {
                deleted.borrow_mut().push(name.to_string());
                free.set(free.get() + 3);
                Ok(())
            },
        );
        assert!(err.is_none());
        assert_eq!(
            gone,
            vec![
                names[0].clone(),
                names[2].clone(),
                names[3].clone(),
                names[4].clone()
            ]
        );
        assert_eq!(points, vec![names[1].clone()]);
        assert_eq!(deleted.borrow().len(), 4);
    }

    #[test]
    fn make_room_stops_short_when_only_pinned_points_are_left() {
        let names: Vec<String> = (1..=2).map(|n| point_name(NOW + n * HOUR)).collect();
        let pinned = names.clone();
        let mut points = names.clone();
        let (gone, err) = make_room(&mut points, &pinned, || (0, 100), |_| Ok(()));
        assert!(err.is_none());
        assert!(gone.is_empty());
        assert_eq!(points, names);
        assert!(short_of_space(0, 100));
    }

    #[test]
    fn a_failing_delete_stops_the_space_rule_with_its_error() {
        let names: Vec<String> = (1..=3).map(|n| point_name(NOW + n * HOUR)).collect();
        let mut points = names.clone();
        let (gone, err) = make_room(
            &mut points,
            &[],
            || (0, 100),
            |_| Err(anyhow::anyhow!("busy")),
        );
        assert!(gone.is_empty());
        assert_eq!(err.unwrap().to_string(), "busy");
        assert_eq!(points, names);
    }

    #[test]
    fn an_unknown_size_is_never_short() {
        assert!(!short_of_space(0, 0));
        assert!(!short_of_space(10, 100));
        assert!(short_of_space(9, 100));
        let mut points = vec![point_name(NOW)];
        let (gone, err) = make_room(&mut points, &[], || (0, 0), |_| Ok(()));
        assert!(gone.is_empty() && err.is_none());
    }

    #[test]
    fn beside_names_a_restored_file_before_its_extension() {
        let point = "2026-12-20T101500Z";
        let free = |_: &str| false;
        assert_eq!(
            beside("notes.txt", point, free),
            "notes (restored 2026-12-20T101500Z).txt"
        );
        assert_eq!(
            beside("Photos", point, free),
            "Photos (restored 2026-12-20T101500Z)"
        );
        assert_eq!(
            beside(".bashrc", point, free),
            ".bashrc (restored 2026-12-20T101500Z)"
        );
        let taken = |n: &str| n == "notes (restored 2026-12-20T101500Z).txt";
        assert_eq!(
            beside("notes.txt", point, taken),
            "notes (restored 2026-12-20T101500Z 2).txt"
        );
    }

    #[test]
    fn in_homes_takes_only_paths_inside_a_home() {
        let rel = |p: &str| in_homes(Path::new(p));
        assert_eq!(rel("/home/ali/a/b"), Some(PathBuf::from("ali/a/b")));
        assert_eq!(
            rel("/home/ali/notes.txt"),
            Some(PathBuf::from("ali/notes.txt"))
        );
        assert_eq!(rel("/home"), None);
        assert_eq!(rel("/home/ali"), None);
        assert_eq!(rel("/etc/ali/x"), None);
        assert_eq!(rel("/home/ali/../bob/x"), None);
        assert_eq!(rel("/home/ali/./x"), None);
        assert_eq!(rel("home/ali/x"), None);
    }

    #[test]
    fn chosen_point_takes_exact_names_or_whole_fields() {
        let points: Vec<String> = [
            "2026-12-19T235900Z",
            "2026-12-20T091500Z",
            "2026-12-20T101500Z",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            chosen_point(&points, "2026-12-20T091500Z").as_deref(),
            Some("2026-12-20T091500Z")
        );
        assert_eq!(
            chosen_point(&points, "2026-12-20").as_deref(),
            Some("2026-12-20T101500Z")
        );
        assert_eq!(
            chosen_point(&points, "2026-12-20T09").as_deref(),
            Some("2026-12-20T091500Z")
        );
        // Half a field is no whole field: no point starts with it.
        assert_eq!(chosen_point(&points, "2026-12-2"), None);
        assert_eq!(chosen_point(&points, "2026-12-21"), None);
    }

    #[test]
    fn inside_point_follows_no_link_in_its_last_part() {
        let root = std::env::temp_dir().join(format!("edel-backup-inside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let point = root.join("point");
        fs::create_dir_all(point.join("ali/dir")).unwrap();
        fs::write(point.join("ali/notes.txt"), "x").unwrap();
        std::os::unix::fs::symlink(point.join("ali/dir"), point.join("ali/link")).unwrap();
        std::os::unix::fs::symlink("/etc", point.join("ali/out")).unwrap();
        assert_eq!(
            inside_point(&point, Path::new("ali/notes.txt")).unwrap(),
            Some(point.join("ali/notes.txt"))
        );
        assert_eq!(
            inside_point(&point, Path::new("ali/missing")).unwrap(),
            None
        );
        assert_eq!(
            inside_point(&point, Path::new("ali/out")).unwrap(),
            Some(point.join("ali/out"))
        );
        assert!(inside_point(&point, Path::new("ali/link/x")).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn says_on_ext4_that_it_keeps_no_history() {
        let text = not_protected();
        assert!(text.contains("Protect your files"));
        assert!(text.contains("--protect-files"));
    }
}

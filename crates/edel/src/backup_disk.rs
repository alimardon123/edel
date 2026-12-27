//! `edel backup disk` and `edel backup send` (roadmap M8.84, ADR-013): the
//! backup disk. A USB disk the history of the homes is sent to, one
//! incremental `btrfs send` per point, into a LUKS2 partition with two key
//! slots: the passphrase the person types, and a key file this machine keeps
//! under [`places::BACKUP_KEYS`], so the disk opens by itself here and only
//! needs the passphrase to restore on another machine. Each point on the
//! disk is a read-only received snapshot, with its settings and the accounts
//! beside it. A disk pulled mid-send leaves at most one half-received point,
//! deleted at the next send; the send resumes from the last point both sides
//! hold (`-p`, only when the disk's copy came from this machine's point).
//! A disk backs up one computer, the last that took it: its own file names
//! the owner's key. A computer restored from a disk goes on with it
//! ([`prepare`], [`settle`]), and one that finds another owner writes
//! nothing ([`serve`]), so two computers never let go of each other's points.
//! The decisions are pure functions at the top, tested without a disk.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, BufRead, IsTerminal, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use edel::base;
use edel::history;
use edel::history::{
    Failure, not_protected, pin_path, pin_point, pin_text, point_name, point_time,
};
use edel::i18n::{tr, trf};
use edel::install::{self, BACKUP_DISK_NAME};
use edel::places;
use edel::settings;
use edel::users;

use crate::agent_copy::digest;
use crate::backup::{self, DAY, LOCK};
use crate::crypt;
use crate::damage;
use crate::datafs;
use crate::keyring;
use crate::machine;
use crate::privilege;
use crate::update::{self, Lock};
use edel::password::Password;

/// The settings key that names the backup disk (`settings.rs`).
pub(crate) const KEY: &str = "backup.disk";
/// The LUKS label of the partition (M8.84, review fix 3).
pub(crate) const LUKS_LABEL: &str = "edel-backup";
/// The GPT type of a Linux file system partition.
const LINUX_TYPE: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";
/// The format of a backup disk's `edel-backup.toml`.
pub(crate) const FORMAT: i64 = 1;
/// The folders a backup disk holds at its top.
pub(crate) const POINTS: &str = "points";
pub(crate) const EXTRAS: &str = "extras";
/// The file at a backup disk's top, which says what the disk is.
pub(crate) const DISK_FILE: &str = "edel-backup.toml";
/// The accounts a point's extras keep beside its settings (review fix 1).
pub(crate) const ACCOUNTS_FILE: &str = "accounts.toml";
/// The bytes of a backup disk's key file, random (M8.84).
const KEY_BYTES: usize = 64;
/// The largest file read from a backup disk beside a point.
const FILE_MAX: u64 = 1 << 20;

/// What `btrfs subvolume show` says about a subvolume, the fields a backup
/// disk reads.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Show {
    /// The subvolume's own UUID, `-` as none.
    pub uuid: Option<String>,
    /// The UUID of the subvolume it was received from; none until the
    /// receive finished (M8.84, review question 4).
    pub received: Option<String>,
    /// Whether it is read-only, as a received point is.
    pub readonly: bool,
}

/// The `btrfs subvolume show` text's fields a backup disk needs.
pub fn parse_show(text: &str) -> Show {
    let mut show = Show::default();
    for line in text.lines().map(str::trim) {
        if let Some(value) = line.strip_prefix("Received UUID:") {
            show.received = uuid_or_none(value);
        } else if let Some(value) = line.strip_prefix("UUID:") {
            show.uuid = uuid_or_none(value);
        } else if let Some(flags) = line.strip_prefix("Flags:") {
            show.readonly = flags.split_whitespace().any(|flag| flag == "readonly");
        }
    }
    show
}

/// A UUID field's value, none for `-` or an empty one.
fn uuid_or_none(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty() && value != "-").then(|| value.to_string())
}

/// Whether a point on the disk is half received: not read-only, or never
/// given the UUID of the point it came from, as a pulled receive leaves it.
pub fn is_half_received(text: &str) -> bool {
    let show = parse_show(text);
    !show.readonly || show.received.is_none()
}

/// The point the disk's `-p` may name: the pin's point when it is on this
/// machine and on the disk both, else none (a full send).
pub fn parent_point(pin: Option<&str>, local: &[String], on_disk: &[String]) -> Option<String> {
    let pin = pin?;
    (local.iter().any(|p| p == pin) && on_disk.iter().any(|p| p == pin)).then(|| pin.to_string())
}

/// Whether the disk's copy of a point and this machine's are the same one:
/// the disk's received UUID is the local subvolume's UUID (review fix 12),
/// or the UUID it was itself received with, on a restored machine. Both must
/// be known.
pub fn same_origin(local_uuid: Option<&str>, received: Option<&str>) -> bool {
    matches!((local_uuid, received), (Some(a), Some(b)) if a == b)
}

/// Whose a backup disk is, for the computer that opened it.
#[derive(Debug, PartialEq, Eq)]
pub enum Whose {
    Ours,
    /// Ours to take: it is still as the restore from it found it.
    ToTake,
    Another,
}

/// Whose the disk is: `owner` is the hash of its owner's key, as the disk's
/// own file says, none on one made before that was written, which is whoever's
/// key opens it. `mine` is this computer's, and `claim` the owner the disk
/// had when this computer was restored from it, empty for none, until its
/// first send.
pub fn whose(owner: Option<&str>, mine: &str, claim: Option<&str>) -> Whose {
    if owner == Some(mine) {
        Whose::Ours
    } else if let Some(before) = claim {
        if owner.unwrap_or_default() == before {
            Whose::ToTake
        } else {
            Whose::Another
        }
    } else if owner.is_none() {
        Whose::Ours
    } else {
        Whose::Another
    }
}

/// Whether a send is due at `now`: no pin, a pin whose point is a day old
/// or more, or one dated in the future (its clock was wrong). A pin whose
/// point cannot be read is due too.
pub fn is_due(pin: Option<&str>, now: i64) -> bool {
    match pin.and_then(pin_point).and_then(|p| point_time(&p)) {
        Some(at) => now.saturating_sub(at) >= DAY || at > now,
        None => true,
    }
}

/// The points that must survive the space rule while the send runs: the
/// parent the disk's `-p` names, and the disk's newest complete point
/// (review fixes 12 and 13). Each once.
pub fn room_pins(parent: Option<&str>, newest_complete: Option<&str>) -> Vec<String> {
    let mut pins: Vec<String> = Vec::new();
    for pin in [parent, newest_complete].into_iter().flatten() {
        if !pins.iter().any(|p| p == pin) {
            pins.push(pin.to_string());
        }
    }
    pins
}

/// The points the calendar keeps after a send, with the point just sent:
/// the space rule may let go only of the others (review fix 14).
pub fn after_send_pins(keep: &BTreeSet<String>, newest: &str) -> Vec<String> {
    let mut pins = keep.clone();
    pins.insert(newest.to_string());
    pins.into_iter().collect()
}

/// Whether a point is ready to be pinned: read-only and received, with its
/// settings and accounts written (review fix 11).
pub fn ready_for_pin(show: &str, settings_len: u64, accounts_len: u64) -> bool {
    !is_half_received(show) && settings_len > 0 && accounts_len > 0
}

/// Whether btrfs said the file system has no room left.
pub fn is_full(err: &str) -> bool {
    err.contains("No space left on device")
}

/// Whether btrfs could not read a block: the error in musl's words, which
/// Edel OS's btrfs prints, or in glibc's.
fn is_unreadable(err: &str) -> bool {
    ["I/O error", "Input/output error"]
        .iter()
        .any(|words| err.contains(words))
}

/// What btrfs said of a failed send, for people: the receive's words, or the
/// send's when the receive only missed the rest of the stream.
fn detail_of<'a>(send_err: &'a str, recv_err: &'a str) -> &'a str {
    let (send, recv) = (send_err.trim(), recv_err.trim());
    let cut = recv.is_empty() || recv.contains("unexpected EOF in stream");
    if cut && !send.is_empty() { send } else { recv }
}

/// Which failure a send was, from what it and its receive said: the disk
/// pulled first, then no room, then a damaged file (the send read an I/O
/// error; the receive then ends too, as its stream is cut), else anything,
/// a backup disk that fails on its own side included.
pub fn failure_of(pulled: bool, send_err: &str, recv_err: &str) -> Failure {
    if pulled {
        Failure::Pulled
    } else if is_full(recv_err) || is_full(send_err) {
        Failure::Full
    } else if is_unreadable(send_err) {
        Failure::Damaged
    } else {
        Failure::Other
    }
}

/// The line `edel backup list` ends with, for the chosen disk (none chosen:
/// the status of no disk).
pub fn last_line() -> String {
    let pin = settings::text_on_machine(KEY).and_then(|uuid| pin_text_of(&uuid));
    history::status_line(pin.as_deref())
}

/// The line `edel backup disk send` says after a point went over.
pub fn sent_line(point: &str, parent: Option<&str>, bytes: u64) -> String {
    let from = match parent {
        Some(parent) => trf("from {parent}", &[("parent", parent)]),
        None => tr("everything").to_string(),
    };
    trf(
        "sent {point} to the backup disk ({mib} MiB, {from})",
        &[
            ("point", point),
            ("mib", &(bytes >> 20).to_string()),
            ("from", &from),
        ],
    )
}

/// One line of `edel backup disk list`: the disk's name and its title, and
/// that it is this machine's backup disk when `chosen`.
pub fn disk_line(name: &str, title: &str, chosen: bool) -> String {
    let mut line = format!("/dev/{name}: {title}");
    if chosen {
        line.push_str("  ");
        line.push_str(tr("(this machine's backup disk)"));
    }
    line
}

/// The UUID of the LUKS partition `partition` (`sdb1`), from the links of
/// `/dev/disk/by-uuid` as `(uuid, device name)` pairs.
pub fn luks_uuid_of(links: &[(String, String)], partition: &str) -> Option<String> {
    links
        .iter()
        .find(|(_, device)| device == partition)
        .map(|(uuid, _)| uuid.clone())
}

/// Whether `path` is a mount point in `mounts`, the text of `/proc/mounts`.
pub fn is_mounted(mounts: &str, path: &Path) -> bool {
    mounts
        .lines()
        .filter_map(|line| line.split_whitespace().nth(1))
        .any(|mount| Path::new(mount) == path)
}

/// The partition table a backup disk is made with: a GPT with one Linux
/// partition over the disk, named for the backup (sfdisk's script).
pub fn partition_script() -> String {
    // Named fields only: sfdisk refuses `,,` positions mixed with names.
    format!("label: gpt\n\ntype={LINUX_TYPE}, name=\"{BACKUP_DISK_NAME}\"\n")
}

/// The accounts a point keeps, as `accounts.toml` (review fix 1): each
/// person of `users::people` with their uid, primary group, the other
/// groups they belong to, and the password hash from `/etc/shadow`'s text.
/// Nothing else of the account: admin, shell and ssh keys are the settings
/// file's.
pub fn accounts_toml(
    passwd: &str,
    group: &str,
    shadow: &str,
    keyring: impl Fn(&str) -> Option<String>,
) -> Result<String> {
    #[derive(Serialize)]
    struct File {
        format: i64,
        #[serde(rename = "account")]
        accounts: Vec<Entry>,
    }
    #[derive(Serialize)]
    struct Entry {
        name: String,
        uid: u32,
        gid: u32,
        groups: Vec<u32>,
        hash: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        keyring: Option<String>,
    }
    let gids: BTreeMap<String, u32> = machine::accounts(passwd)
        .into_iter()
        .map(|a| (a.name, a.gid))
        .collect();
    let hashes: BTreeMap<&str, &str> = shadow
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            (f.len() >= 2).then(|| (f[0], f[1]))
        })
        .collect();
    let groups: Vec<(u32, Vec<String>)> = group
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.split(':').collect();
            if f.len() != 4 {
                return None;
            }
            let gid: u32 = f[2].parse().ok()?;
            Some((gid, machine::members(group, f[0]).unwrap_or_default()))
        })
        .collect();
    let accounts = users::people(passwd, group, None)
        .into_iter()
        .filter_map(|person| {
            let gid = *gids.get(&person.name)?;
            let groups = groups
                .iter()
                .filter(|(g, members)| *g != gid && members.contains(&person.name))
                .map(|(g, _)| *g)
                .collect();
            Some(Entry {
                keyring: keyring(&person.name),
                hash: hashes.get(person.name.as_str()).unwrap_or(&"!").to_string(),
                name: person.name,
                uid: person.uid,
                gid,
                groups,
            })
        })
        .collect();
    Ok(toml::to_string(&File {
        format: FORMAT,
        accounts,
    })?)
}

/// The disk's own file, `edel-backup.toml`.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DiskFile {
    format: i64,
    /// The name of the computer it backs up.
    #[serde(default)]
    machine: String,
    /// The point it was made with.
    #[serde(default)]
    made: String,
    /// The hash of that computer's key file ([`whose`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) owner: Option<String>,
}

impl DiskFile {
    /// The open disk's. A file that cannot be read is an error, never a disk
    /// without an owner.
    pub(crate) fn read() -> Result<DiskFile> {
        let text = read_plain(&Path::new(places::BACKUP_MOUNT).join(DISK_FILE))?;
        let file: DiskFile = toml::from_str(&text)?;
        check_format(file.format)?;
        Ok(file)
    }

    fn write(&self) -> Result<()> {
        let mount = Path::new(places::BACKUP_MOUNT);
        write_private(&mount.join(DISK_FILE), toml::to_string(self)?.as_bytes())?;
        update::run(
            Command::new("btrfs")
                .args(["-q", "filesystem", "sync"])
                .arg(mount),
        )
    }
}

/// Reads `path` on the disk: a plain file of a sensible size, never through
/// a link, which could name a file of this machine's.
pub(crate) fn read_plain(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > FILE_MAX {
        bail!("{} is not a plain file", path.display());
    }
    Ok(fs::read_to_string(path)?)
}

/// Whether `path` is a folder itself, not a link to one. A disk may be
/// anybody's, and root deletes and writes in its folders.
pub(crate) fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

pub(crate) fn check_format(format: i64) -> Result<()> {
    if format > FORMAT {
        bail!(
            "{}",
            tr(
                "the backup disk was made by a newer Edel OS than this one; update this computer first"
            )
        );
    }
    Ok(())
}

/// The offered disks, as `install::backup_choices` says from the running
/// system's files (M8.84, review fix 7).
fn offered() -> Vec<install::DiskChoice> {
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let swaps = fs::read_to_string("/proc/swaps").unwrap_or_default();
    install::backup_choices(Path::new("/sys"), &mountinfo, &mounts, &swaps)
}

/// The `(uuid, device name)` pairs of `/dev/disk/by-uuid`.
fn luks_links() -> Vec<(String, String)> {
    let Ok(entries) = fs::read_dir("/dev/disk/by-uuid") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let uuid = entry.file_name().to_string_lossy().into_owned();
            let device = fs::canonicalize(entry.path()).ok()?;
            Some((uuid, device.file_name()?.to_string_lossy().into_owned()))
        })
        .collect()
}

/// The key file of the disk `uuid`, root's (M8.84).
fn key_path(uuid: &str) -> PathBuf {
    Path::new(places::BACKUP_KEYS).join(format!("{uuid}.key"))
}

/// What this machine's key for the disk `uuid` is known by on the disk.
fn key_hash(uuid: &str) -> Result<String> {
    Ok(digest(&fs::read(key_path(uuid))?))
}

/// Where a restored machine keeps that it is to go on with the disk `uuid`,
/// until its first send: two lines, the point it was restored from, empty when
/// the disk was this machine's before, and the owner the disk had, empty for
/// none.
fn claim_path(uuid: &str) -> PathBuf {
    Path::new(places::BACKUP_KEYS).join(format!("{uuid}.claim"))
}

fn claim_of(uuid: &str) -> Option<(String, String)> {
    let text = fs::read_to_string(claim_path(uuid)).ok()?;
    let mut lines = text.lines().map(str::to_string);
    Some((lines.next()?, lines.next().unwrap_or_default()))
}

/// Forgets what this machine keeps of the disk `uuid`.
fn drop_disk(uuid: &str) {
    for path in [key_path(uuid), pin_path(uuid), claim_path(uuid)] {
        let _ = fs::remove_file(path);
    }
}

/// The keys' folder, root's alone.
fn keys_dir() -> Result<()> {
    let keys = Path::new(places::BACKUP_KEYS);
    fs::create_dir_all(keys)?;
    fs::set_permissions(keys, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Makes this machine's key file for the disk `uuid` and gives it a key slot
/// of `part`, which `passphrase` opens.
fn give_key(part: &Path, uuid: &str, passphrase: &Password) -> Result<()> {
    let mut bytes = vec![0u8; KEY_BYTES];
    fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .context(tr("could not read random bytes for the backup disk's key"))?;
    keys_dir()?;
    let key = key_path(uuid);
    edel::files::replace(&key, &bytes)?;
    fs::set_permissions(&key, fs::Permissions::from_mode(0o400))?;
    crypt::add_key_file(part, passphrase, &key).inspect_err(|_| {
        let _ = fs::remove_file(&key);
    })
}

/// Readies this machine, which nobody has an account on yet, to go on with
/// the open disk it is restored from, on `part`: `received`, the disk's
/// `point`, stays in the history as what the next send starts from, and the
/// disk gets a key of this machine's. The first send takes the disk over
/// ([`serve`]). The claim is written first, so [`settle`] finds the rest
/// after a cut.
pub(crate) fn prepare(
    part: &Path,
    passphrase: &Password,
    received: &Path,
    point: &str,
    owner: Option<&str>,
) -> Result<()> {
    let uuid = crypt::luks_uuid(part)?;
    keys_dir()?;
    // This very computer's disk, as when only the accounts were lost: its key,
    // pin and history still fit, so only the settings name the disk again.
    if key_hash(&uuid).is_ok_and(|mine| whose(owner, &mine, None) == Whose::Ours) {
        return write_private(&claim_path(&uuid), b"\n");
    }
    if Path::new(places::HISTORY).join(point).exists() {
        bail!("{point} is in this machine's history already");
    }
    let claim = format!("{point}\n{}\n", owner.unwrap_or_default());
    write_private(&claim_path(&uuid), claim.as_bytes())?;
    backup::keep_received(received, point)
        .and_then(|()| give_key(part, &uuid, passphrase))
        .and_then(|()| make_pins_dir(Path::new(places::HISTORY_PINS)))
        .and_then(|()| write_pin_of(&uuid, &pin_text(point, None)))
        .inspect_err(|_| abandon(&uuid))
}

/// Takes back what [`prepare`] did for the disk `uuid`, the point of other
/// people's files first.
fn abandon(uuid: &str) {
    let claimed = claim_of(uuid).map(|(point, _)| point);
    if claimed.as_deref() == Some("") {
        // Its own disk before the restore too: only the claim is new.
        let _ = fs::remove_file(claim_path(uuid));
        return;
    }
    if let Some(point) = claimed.filter(|point| point_time(point).is_some()) {
        let kept = Path::new(places::HISTORY).join(point);
        if kept.exists() {
            if let Err(err) = datafs::delete_subvolume(&kept) {
                // The claim stays, so the next start tries again.
                backup::warn(&format!("{err:#}"));
                return;
            }
        }
    }
    drop_disk(uuid);
}

/// Ends what [`prepare`] began, after the restore or at the start after a
/// cut one: with `people` on this machine its settings name the disk, and
/// with nobody everything is taken back. Gives whether a disk is waiting for
/// its first send.
pub(crate) fn settle(people: bool) -> Result<bool> {
    let Ok(entries) = fs::read_dir(places::BACKUP_KEYS) else {
        return Ok(false);
    };
    let mut goes_on = false;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(uuid) = name.strip_suffix(".claim") else {
            continue;
        };
        if !people {
            abandon(uuid);
            continue;
        }
        let chosen = settings::text_on_machine(KEY);
        if chosen.is_none() {
            let what = tr("choose the backup disk");
            machine::edit(what, &[KEY], |text| settings::set(text, KEY, uuid))?;
        }
        goes_on |= chosen.is_none_or(|chosen| chosen == uuid);
    }
    Ok(goes_on)
}

/// Whether this machine may write to the open disk `uuid`, taking it over
/// after a restore from it: asked before anything on it is touched.
fn serve(uuid: &str) -> Result<()> {
    let mount = Path::new(places::BACKUP_MOUNT);
    let other = |why: String| {
        record_failure(uuid, Failure::Other, &why);
        anyhow::anyhow!("{why}")
    };
    if ![POINTS, EXTRAS]
        .iter()
        .all(|dir| is_real_dir(&mount.join(dir)))
    {
        return Err(other(
            tr("the backup disk does not hold the folders it was made with, so nothing was sent")
                .to_string(),
        ));
    }
    let mut file = DiskFile::read().map_err(|err| {
        other(trf(
            "the backup disk does not say whose it is, so nothing was sent: {why}",
            &[("why", &format!("{err:#}"))],
        ))
    })?;
    let mine = key_hash(uuid)?;
    let claim = claim_of(uuid).map(|(_, owner)| owner);
    match whose(file.owner.as_deref(), &mine, claim.as_deref()) {
        Whose::Ours => {}
        Whose::ToTake => {
            file.owner = Some(mine);
            file.machine = install::machine_name();
            file.write()?;
        }
        Whose::Another => {
            let why = Failure::Moved.sentence(None, "");
            record_failure(uuid, Failure::Moved, &why);
            bail!("{why}");
        }
    }
    let _ = fs::remove_file(claim_path(uuid));
    Ok(())
}

/// The disk `uuid` as udev names it, present only while the disk is.
fn by_uuid(uuid: &str) -> PathBuf {
    Path::new("/dev/disk/by-uuid").join(uuid)
}

/// The pin file's text for `uuid`, none when there is none.
fn pin_text_of(uuid: &str) -> Option<String> {
    fs::read_to_string(pin_path(uuid)).ok()
}

/// Writes `bytes` to `path` as root's private file (0600), replacing it.
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    edel::files::replace(path, bytes).with_context(|| {
        trf(
            "could not write {path}",
            &[("path", &path.display().to_string())],
        )
    })?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// Unmounts the backup disk at [`places::BACKUP_MOUNT`] when it is mounted:
/// plainly, else lazily, as a busy mount is still let go of (review fix 16).
fn unmount() {
    let mount = Path::new(places::BACKUP_MOUNT);
    let mounted = fs::read_to_string("/proc/mounts")
        .map(|m| is_mounted(&m, mount))
        .unwrap_or(false);
    if !mounted {
        return;
    }
    let plain = Command::new("umount")
        .arg(mount)
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if !plain {
        let _ = Command::new("umount").arg("-l").arg(mount).status();
    }
}

/// An open backup disk: its mapping is closed and its mount let go when the
/// value is dropped, on any exit (review fix 16).
pub(crate) struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        unmount();
        crypt::close(places::BACKUP_MAP);
    }
}

/// Clears what a pulled run left: a mount, a mapping, and the forgotten
/// devices, before the disk is opened again (review fix 16).
pub(crate) fn clear_stale() {
    unmount();
    crypt::close(places::BACKUP_MAP);
    let _ = Command::new("btrfs")
        .args(["device", "scan", "--forget"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Mounts the opened mapping at [`places::BACKUP_MOUNT`], to send to.
fn mount_disk() -> Result<()> {
    mount_with("noatime,nosuid,nodev,noexec")
}

/// Mounts the opened mapping to read from only. A disk pulled while it was
/// written may hold a log btrfs would replay, which a read-only mapping
/// refuses, so a second try leaves the log alone: a point is whole before
/// it.
pub(crate) fn mount_read_only() -> Result<()> {
    const READ_ONLY: &str = "ro,nosuid,nodev,noexec";
    mount_with(READ_ONLY).or_else(|_| mount_with(&format!("{READ_ONLY},rescue=nologreplay")))
}

fn mount_with(options: &str) -> Result<()> {
    let mount = Path::new(places::BACKUP_MOUNT);
    fs::create_dir_all(mount)?;
    update::run(
        Command::new("mount")
            .args(["-t", "btrfs", "-o", options])
            .arg(crypt::mapper(places::BACKUP_MAP))
            .arg(mount),
    )
    .with_context(|| {
        trf(
            "could not mount the backup disk at {path}",
            &[("path", &mount.display().to_string())],
        )
    })
}

/// The `btrfs subvolume show` text of `path`.
pub(crate) fn show(path: &Path) -> Result<String> {
    let out = Command::new("btrfs")
        .args(["subvolume", "show"])
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .with_context(|| tr("could not start btrfs"))?;
    if !out.status.success() {
        bail!(
            "{}",
            trf(
                "btrfs could not show {path}",
                &[("path", &path.display().to_string())]
            )
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The names of the points on the disk, oldest first: real folders only, as
/// btrfs deletes what a link points at.
pub(crate) fn disk_points() -> Result<Vec<String>> {
    let dir = Path::new(places::BACKUP_MOUNT).join(POINTS);
    let mut names: Vec<String> = fs::read_dir(&dir)
        .with_context(|| {
            trf(
                "could not read {path}",
                &[("path", &dir.display().to_string())],
            )
        })?
        .flatten()
        .filter(|e| is_real_dir(&e.path()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| point_time(name).is_some())
        .collect();
    names.sort();
    Ok(names)
}

/// Deletes the half-received points on the open disk and the extras with no
/// point beside them (M8.84, step 2 of the send).
fn tidy_disk() -> Result<()> {
    let mount = Path::new(places::BACKUP_MOUNT);
    let points_dir = mount.join(POINTS);
    let mut deleted = false;
    for name in disk_points().unwrap_or_default() {
        let path = points_dir.join(&name);
        let Ok(text) = show(&path) else { continue };
        if is_half_received(&text) {
            datafs::delete_subvolume(&path)?;
            deleted = true;
            backup::say(&trf(
                "deleted {point}, which a pulled disk left half received",
                &[("point", &name)],
            ));
        }
    }
    let extras = mount.join(EXTRAS);
    if let Ok(entries) = fs::read_dir(&extras) {
        for entry in entries.flatten() {
            if !points_dir.join(entry.file_name()).exists() {
                fs::remove_dir_all(entry.path())?;
            }
        }
    }
    if deleted {
        backup::sync_volume(mount)?;
    }
    Ok(())
}

/// Writes a point's extras on the disk: the settings file (without
/// `backup.disk`, fix 19) and the accounts, both 0600. Returns their sizes.
fn write_extras(point: &str) -> Result<(u64, u64)> {
    let dir = Path::new(places::BACKUP_MOUNT).join(EXTRAS).join(point);
    if !is_real_dir(&dir) {
        // Not over a link, which this fails on.
        fs::create_dir(&dir)?;
    }
    let settings_text = settings::unset(&machine::export_text()?, KEY)?;
    let accounts = accounts_toml(
        &fs::read_to_string("/etc/passwd")?,
        &fs::read_to_string("/etc/group")?,
        &fs::read_to_string("/etc/shadow")?,
        keyring::key_of,
    )?;
    let settings_path = dir.join(places::SETTINGS);
    let accounts_path = dir.join(ACCOUNTS_FILE);
    write_private(&settings_path, settings_text.as_bytes())?;
    write_private(&accounts_path, accounts.as_bytes())?;
    Ok((
        fs::metadata(&settings_path)?.len(),
        fs::metadata(&accounts_path)?.len(),
    ))
}

/// Reads a child's standard error in the background, so a full pipe never
/// holds the send up.
fn read_later<R: Read + Send + 'static>(from: Option<R>) -> JoinHandle<String> {
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut from) = from {
            let _ = from.read_to_string(&mut text);
        }
        text
    })
}

/// What a send gave: the bytes that went through the pipe, and each side's
/// exit and standard error.
pub(crate) struct Piped {
    pub(crate) bytes: u64,
    pub(crate) send_ok: bool,
    pub(crate) send_err: String,
    pub(crate) recv_ok: bool,
    pub(crate) recv_err: String,
}

/// Copies `from` into `to` and counts the bytes; stops at the first write
/// that fails, as the receive has ended.
fn pipe_counted(from: &mut impl Read, to: &mut impl Write) -> u64 {
    let mut buf = vec![0u8; 1 << 16];
    let mut total = 0;
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
                total += n as u64;
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    total
}

/// `btrfs send [-p PARENT] SRC | btrfs receive DIR`, the two as children
/// joined by a pipe in Rust, with no shell (M8.84).
pub(crate) fn send_piped(src: &Path, parent: Option<&Path>, dir: &Path) -> Result<Piped> {
    let mut send = Command::new("btrfs");
    send.arg("send");
    if let Some(parent) = parent {
        send.arg("-p").arg(parent);
    }
    let mut send = send
        .arg(src)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| tr("could not start btrfs send"))?;
    let mut recv = Command::new("btrfs")
        .arg("receive")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| tr("could not start btrfs receive"))?;
    let send_err = read_later(send.stderr.take());
    let recv_err = read_later(recv.stderr.take());
    let bytes = match (send.stdout.take(), recv.stdin.take()) {
        (Some(mut out), Some(mut inp)) => {
            let bytes = pipe_counted(&mut out, &mut inp);
            // Both ends let go before the waits, so a dead receive ends the
            // send with a broken pipe rather than a wait for ever.
            drop(out);
            drop(inp);
            bytes
        }
        _ => bail!("{}", tr("btrfs send and receive have no pipe between them")),
    };
    let send_ok = send.wait()?.success();
    let recv_ok = recv.wait()?.success();
    Ok(Piped {
        bytes,
        send_ok,
        send_err: send_err.join().unwrap_or_default(),
        recv_ok,
        recv_err: recv_err.join().unwrap_or_default(),
    })
}

/// The name of the point `now` makes, the time a failure is written with.
fn now_name() -> String {
    point_name(jiff::Timestamp::now().as_second())
}

/// Writes the last failure beside the disk's pin, keeping the point sent
/// last (review fix 18).
fn record_failure(uuid: &str, kind: Failure, why: &str) {
    let previous = pin_text_of(uuid)
        .as_deref()
        .and_then(pin_point)
        .unwrap_or_default();
    let text = pin_text(&previous, Some((&now_name(), kind, why)));
    let _ = write_pin_of(uuid, &text);
}

/// Makes the pins' folder if it is missing, readable by everyone (0755), so
/// Settings reads the pins as the person (review fix 3).
fn make_pins_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

/// Writes a pin file: whole, and readable by everyone (0644), as Settings
/// reads it (review fix 3).
fn write_pin(path: &Path, text: &str) -> Result<()> {
    edel::files::replace(path, text.as_bytes())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644))?;
    Ok(())
}

/// Writes the pin of the disk `uuid`, with the disk's name and its space: as
/// it is plugged in and open now, or as the pin has them.
fn write_pin_of(uuid: &str, text: &str) -> Result<()> {
    let before = pin_text_of(uuid).unwrap_or_default();
    let name = disk_title(uuid).or_else(|| history::pin_disk(&before));
    let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mount = Path::new(places::BACKUP_MOUNT);
    let space = is_mounted(&mounts, mount)
        .then(|| datafs::space(mount))
        .filter(|(_, total)| *total > 0)
        .map(|(free, total)| (total.saturating_sub(free), free))
        .or_else(|| history::pin_space(&before));
    write_pin(
        &pin_path(uuid),
        &history::with_disk(text, name.as_deref(), space),
    )
}

/// The name and size of the disk `uuid` is on, none while it is not here.
fn disk_title(uuid: &str) -> Option<String> {
    let partition = fs::canonicalize(by_uuid(uuid)).ok()?;
    let sys = Path::new("/sys");
    install::disk_choices(sys, None)
        .into_iter()
        .find(|disk| {
            sys.join("block")
                .join(&disk.name)
                .join(partition.file_name().unwrap_or_default())
                .exists()
        })
        .map(|disk| disk.title)
}

/// Prints a line of edel's own output. A closed standard output (Settings
/// shut while a send runs) is not an error, so it is ignored (review fix 12).
fn say_line(text: &str) {
    let _ = writeln!(io::stdout(), "{text}");
}

/// Says the failure of a send: the pin keeps it, and the sentence is the
/// error.
fn failed(uuid: &str, point: &str, failure: Failure, piped: &Piped) -> anyhow::Error {
    let why = match failure {
        Failure::Pulled | Failure::Full | Failure::Damaged | Failure::Moved => {
            failure.sentence(Some(point), "")
        }
        Failure::Other => {
            let detail = detail_of(&piped.send_err, &piped.recv_err);
            trf(
                "btrfs could not send {point}: {why}",
                &[("point", point), ("why", detail)],
            )
        }
    };
    record_failure(uuid, failure, &why);
    anyhow::anyhow!("{why}")
}

/// Opens the backup disk with its key and returns its guard, after clearing
/// what a pulled run left.
fn open_disk(uuid: &str) -> Result<Open> {
    clear_stale();
    let key = key_path(uuid);
    let device = by_uuid(uuid);
    if !crypt::open_with_key(&device, places::BACKUP_MAP, &key)? {
        bail!(
            "{}",
            tr(
                "the backup disk does not open with this machine's key; choose it again with edel backup disk make"
            )
        );
    }
    Ok(Open)
}

/// Sends the newest point of the history that the disk lacks, then writes
/// its extras, checks it and pins it (M8.84, section 3.3). The caller holds
/// [`LOCK`] and has checked the disk is plugged in and keyed.
fn send_now(uuid: &str) -> Result<()> {
    // The pins' folder, which the pin and a failure line are written in.
    make_pins_dir(Path::new(places::HISTORY_PINS))?;
    // Its name first, so people know which disk it is even when this fails.
    write_pin_of(uuid, &pin_text_of(uuid).unwrap_or_default())?;
    let _disk = open_disk(uuid)?;
    mount_disk()?;
    serve(uuid)?;
    tidy_disk()?;
    let mount = Path::new(places::BACKUP_MOUNT);
    let history = Path::new(places::HISTORY);
    // What the check found is healed before the point of now is taken, so
    // that point is whole (M8.85).
    damage::heal(&mount.join(POINTS), &disk_points()?);
    // A point of now first, so a plugged-in disk is up to date with the
    // homes as they are, not with the last hourly point.
    backup::take(true)?;
    let local = backup::points()?;
    let Some(newest) = local.last().cloned() else {
        bail!(
            "{}",
            tr("no point of the history could be taken, so nothing was sent")
        );
    };
    let on_disk = disk_points()?;
    let now = jiff::Timestamp::now().as_second();
    let points_dir = mount.join(POINTS);
    let mut sent: Option<(Option<String>, u64)> = None;
    if !on_disk.contains(&newest) {
        let pin = pin_text_of(uuid);
        let candidate = parent_point(
            pin.as_deref().and_then(pin_point).as_deref(),
            &local,
            &on_disk,
        );
        let local_uuid = match &candidate {
            Some(p) => point_uuid(&show(&history.join(p))?),
            None => None,
        };
        let received = match &candidate {
            Some(p) => parse_show(&show(&points_dir.join(p))?).received,
            None => None,
        };
        let mut parent =
            candidate.filter(|_| same_origin(local_uuid.as_deref(), received.as_deref()));
        if parent.is_none() {
            backup::say(&if on_disk.is_empty() {
                tr("sending everything, as the disk has no earlier point of this machine's")
                    .to_string()
            } else {
                tr("sending everything, as the disk's earlier point is not this machine's copy")
                    .to_string()
            });
        }
        let mut room_on_disk = on_disk.clone();
        let (gone, err) = backup::make_room(
            &mut room_on_disk,
            &room_pins(parent.as_deref(), on_disk.last().map(String::as_str)),
            || datafs::space(mount),
            |point| {
                datafs::delete_subvolume(&points_dir.join(point))?;
                backup::sync_volume(mount)
            },
        );
        if !gone.is_empty() {
            backup::say(&trf(
                "let go of {count} points of the backup disk to make room",
                &[("count", &gone.len().to_string())],
            ));
        }
        if let Some(err) = err {
            backup::warn(&trf(
                "could not make room on the backup disk: {why}",
                &[("why", &format!("{err:#}"))],
            ));
        }
        loop {
            let piped = send_piped(
                &history.join(&newest),
                parent.as_deref().map(|p| history.join(p)).as_deref(),
                &points_dir,
            )?;
            if piped.send_ok && piped.recv_ok {
                sent = Some((parent.clone(), piped.bytes));
                break;
            }
            let half = points_dir.join(&newest);
            if half.exists() {
                let _ = datafs::delete_subvolume(&half);
                let _ = backup::sync_volume(mount);
            }
            if parent.is_some() && piped.recv_err.contains("cannot find parent subvolume") {
                backup::say(tr(
                    "the disk cannot find the earlier point, so sending everything",
                ));
                parent = None;
                continue;
            }
            let failure = failure_of(!by_uuid(uuid).exists(), &piped.send_err, &piped.recv_err);
            if failure == Failure::Damaged {
                // Which files, for their owners: the next send heals what the
                // disk has whole.
                if let Err(err) = damage::find_in_homes() {
                    backup::warn(&format!("{err:#}"));
                }
            }
            return Err(failed(uuid, &newest, failure, &piped));
        }
    } else {
        backup::say(&trf(
            "{point} is on the backup disk already; nothing to send",
            &[("point", &newest)],
        ));
    }
    let (settings_len, accounts_len) = write_extras(&newest)?;
    backup::sync_volume(mount)?;
    let shown = show(&points_dir.join(&newest))?;
    if !ready_for_pin(&shown, settings_len, accounts_len) {
        let why = trf(
            "{point} on the backup disk is not whole yet; the next send starts it again",
            &[("point", &newest)],
        );
        record_failure(uuid, Failure::Other, &why);
        bail!("{}", why);
    }
    // The calendar: the disk lets go of points only while it is short, so it
    // keeps more where it has room (review fix 14).
    let after = disk_points()?;
    let keep = backup::kept(&after, now, std::slice::from_ref(&newest), &newest);
    let mut room_after = after.clone();
    let (gone, err) = backup::make_room(
        &mut room_after,
        &after_send_pins(&keep, &newest),
        || datafs::space(mount),
        |point| {
            datafs::delete_subvolume(&points_dir.join(point))?;
            backup::sync_volume(mount)
        },
    );
    for point in &gone {
        let _ = fs::remove_dir_all(mount.join(EXTRAS).join(point));
    }
    if let Some(err) = err {
        backup::warn(&trf(
            "could not let go of a point of the backup disk: {why}",
            &[("why", &format!("{err:#}"))],
        ));
    }
    if let Err(err) = write_pin_of(uuid, &pin_text(&newest, None)) {
        bail!(
            "{}",
            trf(
                "could not write {path}: {why}",
                &[
                    ("path", &pin_path(uuid).display().to_string()),
                    ("why", &err.to_string())
                ]
            )
        );
    }
    if let Some((parent, bytes)) = sent {
        say_line(&sent_line(&newest, parent.as_deref(), bytes));
    }
    Ok(())
}

/// The UUID a send names this machine's point by, from its `btrfs subvolume
/// show`: the one it was received with, on a restored machine, else its own.
fn point_uuid(text: &str) -> Option<String> {
    let show = parse_show(text);
    show.received.or(show.uuid)
}

/// `edel backup disk list`: each disk a backup can go to, and which one is
/// this machine's (any user). Says so on a machine that keeps no history.
pub fn list() -> Result<()> {
    if !backup::protected() {
        say_line(&not_protected());
        return Ok(());
    }
    let choices = offered();
    if choices.is_empty() {
        say_line(tr("no disk to back up to; plug in a USB disk"));
        return Ok(());
    }
    let chosen = settings::text_on_machine(KEY);
    let links = luks_links();
    for choice in choices {
        let uuid = luks_uuid_of(&links, &install::partition_name(&choice.name, 1));
        let is_chosen = uuid.is_some() && uuid == chosen;
        say_line(&disk_line(&choice.name, &choice.title, is_chosen));
    }
    Ok(())
}

/// `edel backup disk make DEVICE`: erases DEVICE and makes it this machine's
/// backup disk, then sends the history to it (M8.84, section 3.2). Root
/// only; `yes` skips the typed confirmation.
pub fn make(device: &str, yes: bool) -> Result<()> {
    if !backup::is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup disk make"),
        ));
    }
    if !backup::protected() {
        bail!("{}", not_protected());
    }
    let name = install::disk_name(device).to_string();
    if !offered().iter().any(|c| c.name == name) {
        bail!(
            "{}",
            trf(
                "{device} is not a disk edel backup disk list offers: it must be removable, not this system's disk, and not mounted",
                &[("device", device)]
            )
        );
    }
    if crypt::mapper(places::BACKUP_MAP).exists() {
        bail!(
            "{}",
            tr("the backup disk is open now, as a send is using it; try again when it is done")
        );
    }
    let Some(lock) = Lock::try_take(LOCK, "edel backup disk make")? else {
        bail!(
            "{}",
            trf(
                "{holder}; try again when it is done",
                &[("holder", &update::holder_of(LOCK))]
            )
        );
    };
    if !yes {
        if !io::stdin().is_terminal() {
            bail!(
                "{}",
                trf(
                    "{device} would be erased, and nothing was changed: type its name on a terminal, or give --yes",
                    &[("device", device)]
                )
            );
        }
        let _ = write!(
            io::stdout(),
            "{}",
            trf(
                "Type {name} to erase it, or anything else to stop: ",
                &[("name", &name)]
            )
        );
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != name {
            bail!(
                "{}",
                trf(
                    "stopped, because {name} was not typed; nothing was changed",
                    &[("name", &name)]
                )
            );
        }
    }
    let passphrase = privilege::ask_passphrase(
        tr("the backup disk"),
        tr(
            "no passphrase for the backup disk on standard input, so nothing was changed; give it on one line",
        ),
    )?;
    let dev = Path::new("/dev").join(&name);
    let part = Path::new("/dev").join(install::partition_name(&name, 1));
    // 1. The partition: one GPT partition over the whole disk, sfdisk
    // wiping what was on the disk and in the new partition, as the
    // installer's does (the image has no wipefs).
    let mut sfdisk = Command::new("sfdisk")
        .args(["--quiet", "--wipe", "always", "--wipe-partitions", "always"])
        .arg(&dev)
        .stdin(Stdio::piped())
        .spawn()
        .with_context(|| {
            trf(
                "could not partition {device}: the partitioning tool did not start",
                &[("device", device)],
            )
        })?;
    sfdisk
        .stdin
        .take()
        .context(tr("sfdisk has no input"))?
        .write_all(partition_script().as_bytes())?;
    if !sfdisk.wait()?.success() {
        bail!(
            "{}",
            trf(
                "could not partition {device}; the disk may hold a part table of its own, and nothing else was done",
                &[("device", device)]
            )
        );
    }
    update::run(&mut base::wait_for_device_events())?;
    if !part.exists() {
        bail!(
            "{}",
            trf(
                "the partition {part} did not appear after partitioning {device}; run edel backup disk make again",
                &[("part", &part.display().to_string()), ("device", device)]
            )
        );
    }
    // 2. The encryption: LUKS2, as the data partition is.
    crypt::format(
        &part,
        &passphrase,
        None,
        LUKS_LABEL,
        &trf(
            "cryptsetup could not encrypt {part}: the disk is partitioned and not encrypted; run edel backup disk make again",
            &[("part", &part.display().to_string())],
        ),
    )?;
    // 3. The key file, the disk's second key slot.
    let uuid = crypt::luks_uuid(&part)?;
    if let Err(err) = give_key(&part, &uuid, &passphrase) {
        return Err(err.context(trf(
            "the disk {device} is encrypted with its passphrase only; run edel backup disk make again",
            &[("device", device)],
        )));
    }
    // 4. The file system, and its folders and the disk's own file.
    crypt::open_with_key(&part, places::BACKUP_MAP, &key_path(&uuid)).and_then(|opened| {
        if opened {
            Ok(())
        } else {
            bail!(
                "{}",
                tr("the new backup disk does not open with its own key")
            )
        }
    })?;
    {
        let _open = Open;
        update::run(&mut datafs::mkfs(
            datafs::Kind::Btrfs,
            &crypt::mapper(places::BACKUP_MAP),
            BACKUP_DISK_NAME,
        ))
        .context(tr("could not make the backup disk's file system"))?;
        mount_disk()?;
        let mount = Path::new(places::BACKUP_MOUNT);
        fs::create_dir_all(mount.join(POINTS))?;
        fs::create_dir_all(mount.join(EXTRAS))?;
        let made = point_name(jiff::Timestamp::now().as_second());
        DiskFile {
            format: FORMAT,
            machine: install::machine_name(),
            made,
            owner: Some(key_hash(&uuid)?),
        }
        .write()?;
    }
    // 5. This machine's settings name the disk; the old disk's key and pin go.
    let previous = settings::text_on_machine(KEY);
    let what = tr("choose the backup disk");
    machine::edit(what, &[KEY], |text| settings::set(text, KEY, &uuid))?;
    if let Some(old) = previous.filter(|old| *old != uuid) {
        drop_disk(&old);
    }
    drop(lock);
    say_line(&trf(
        "{device} is this machine's backup disk now: it opens by itself here, and needs its passphrase only to restore on another machine; write the passphrase down. The first backup starts now.",
        &[("device", device)],
    ));
    // 6. The first send, in this process, with the pins' folder readable.
    make_pins_dir(Path::new(places::HISTORY_PINS))?;
    send(false)
}

/// `edel backup disk forget`: stops sending to this machine's backup disk.
/// The disk keeps everything and opens with its passphrase. Root only.
pub fn forget() -> Result<()> {
    if !backup::is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup disk forget"),
        ));
    }
    let Some(uuid) = settings::text_on_machine(KEY) else {
        say_line(tr("no backup disk is chosen; nothing to forget"));
        return Ok(());
    };
    let Some(lock) = Lock::try_take(LOCK, "edel backup disk forget")? else {
        bail!(
            "{}",
            trf(
                "{holder}; try again when it is done",
                &[("holder", &update::holder_of(LOCK))]
            )
        );
    };
    machine::edit(tr("forget the backup disk"), &[KEY], |text| {
        settings::unset(text, KEY)
    })?;
    drop_disk(&uuid);
    drop(lock);
    say_line(tr(
        "this machine no longer sends to its backup disk; the disk itself is left as it is and opens with its passphrase",
    ));
    Ok(())
}

/// `edel backup send [--if-due]`: sends the newest point to this machine's
/// backup disk (M8.84, section 3.3). Root only. With `if_due` it says
/// nothing and does nothing when no disk is chosen or plugged in, or the
/// last send is under a day old and none is owed after a restore (the hourly
/// job and the plug-in trigger use it).
pub fn send(if_due: bool) -> Result<()> {
    if !backup::is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup send"),
        ));
    }
    if !backup::protected() {
        say_line(&not_protected());
        return Ok(());
    }
    let Some(uuid) = settings::text_on_machine(KEY) else {
        if !if_due {
            say_line(tr(
                "no backup disk is chosen; edel backup disk make DEVICE chooses one",
            ));
        }
        return Ok(());
    };
    if !by_uuid(&uuid).exists() {
        if if_due {
            return Ok(());
        }
        bail!("{}", tr("the backup disk is not plugged in"));
    }
    if if_due
        && !claim_path(&uuid).exists()
        && !is_due(
            pin_text_of(&uuid).as_deref(),
            jiff::Timestamp::now().as_second(),
        )
        && !damage::waits_for_a_send(pin_text_of(&uuid).as_deref().and_then(pin_point).as_deref())
    {
        return Ok(());
    }
    if !key_path(&uuid).exists() {
        bail!(
            "{}",
            trf(
                "this machine has no key for the backup disk {uuid}; choose it again with edel backup disk make, or forget it with edel backup disk forget",
                &[("uuid", &uuid)]
            )
        );
    }
    let Some(lock) = Lock::try_take(LOCK, "edel backup send")? else {
        say_line(tr(
            "a backup or a history point is being made now; this one waits for the next",
        ));
        return Ok(());
    };
    let result = send_now(&uuid);
    drop(lock);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const RECEIVED: &str = "\
\t\tName: \t\t\t2026-12-20T101500Z
\t\tUUID: \t\t\t1d2f3a4b-0000-4000-8000-000000000001
\t\tParent UUID: \t\t-
\t\tReceived UUID: \t\t9e8d7c6b-0000-4000-8000-000000000002
\t\tFlags: \t\t\treadonly
";
    const HALF: &str = "\
\t\tName: \t\t\t2026-12-20T111500Z
\t\tUUID: \t\t\t1d2f3a4b-0000-4000-8000-000000000003
\t\tReceived UUID: \t\t-
\t\tFlags: \t\t\t-
";
    const WRITABLE_RECEIVED: &str = "\
\t\tUUID: \t\t\t1d2f3a4b-0000-4000-8000-000000000004
\t\tReceived UUID: \t\t9e8d7c6b-0000-4000-8000-000000000005
\t\tFlags: \t\t\t-
";

    #[test]
    fn a_half_received_point_is_deleted_and_a_received_read_only_one_stays() {
        assert!(!is_half_received(RECEIVED));
        assert!(is_half_received(HALF), "no received UUID and no readonly");
        assert!(
            is_half_received(WRITABLE_RECEIVED),
            "a received subvolume that is not read-only is half"
        );
        let show = parse_show(RECEIVED);
        assert_eq!(
            show.received.as_deref(),
            Some("9e8d7c6b-0000-4000-8000-000000000002")
        );
        assert_eq!(
            show.uuid.as_deref(),
            Some("1d2f3a4b-0000-4000-8000-000000000001")
        );
        assert!(show.readonly);
        assert!(!parse_show(HALF).readonly);
        assert_eq!(parse_show(HALF).received, None);
    }

    #[test]
    fn the_parent_is_the_pin_only_when_both_sides_hold_it() {
        let pin = Some("2026-12-20T101500Z");
        let both = vec!["2026-12-20T101500Z".to_string()];
        let local_only = vec!["2026-12-20T101500Z".to_string()];
        let disk_only = vec!["2026-12-20T101500Z".to_string()];
        let none: Vec<String> = Vec::new();
        assert_eq!(
            parent_point(pin, &both, &both).as_deref(),
            Some("2026-12-20T101500Z")
        );
        assert_eq!(parent_point(pin, &local_only, &none), None);
        assert_eq!(parent_point(pin, &none, &disk_only), None);
        assert_eq!(parent_point(None, &both, &both), None);
    }

    #[test]
    fn the_parent_must_be_the_same_subvolume_on_both_sides() {
        assert!(same_origin(Some("a"), Some("a")));
        assert!(!same_origin(Some("a"), Some("b")));
        assert!(!same_origin(None, Some("a")));
        assert!(!same_origin(Some("a"), None));
    }

    #[test]
    fn a_send_is_due_a_day_after_the_last_or_when_none_is_known() {
        let now = 1_797_761_700; // 2026-12-20 10:15:00 UTC
        let day_old = point_name(now - DAY);
        let hour_old = point_name(now - 3_600);
        assert!(is_due(None, now));
        let pin = |point: &str| format!("{point}\n");
        assert!(is_due(Some(&pin(&day_old)), now));
        assert!(!is_due(Some(&pin(&hour_old)), now));
        assert!(is_due(Some("not a point\n"), now));
        assert!(is_due(Some(&pin(&point_name(now + 7_200))), now));
    }

    #[test]
    fn the_room_keeps_the_parent_and_the_disk_s_newest_complete_point() {
        assert_eq!(
            room_pins(Some("a"), Some("b")),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(room_pins(Some("a"), Some("a")), vec!["a".to_string()]);
        assert_eq!(room_pins(None, Some("b")), vec!["b".to_string()]);
        assert!(room_pins(None, None).is_empty());
    }

    #[test]
    fn after_a_send_the_room_keeps_the_calendar_and_the_new_point() {
        let keep: BTreeSet<String> = ["a".to_string()].into_iter().collect();
        assert_eq!(
            after_send_pins(&keep, "b"),
            vec!["a".to_string(), "b".to_string()]
        );
    }

    #[test]
    fn a_point_is_ready_for_its_pin_only_when_whole_with_its_extras() {
        assert!(ready_for_pin(RECEIVED, 10, 10));
        assert!(!ready_for_pin(RECEIVED, 0, 10), "no settings file");
        assert!(!ready_for_pin(RECEIVED, 10, 0), "no accounts file");
        assert!(!ready_for_pin(HALF, 10, 10));
    }

    #[test]
    fn a_pin_and_its_folder_are_readable_by_everyone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("edel-pins-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let pins = dir.join("history-pins");
        make_pins_dir(&pins).unwrap();
        assert_eq!(
            fs::metadata(&pins).unwrap().permissions().mode() & 0o777,
            0o755
        );
        let pin = pins.join("1d2f");
        write_pin(&pin, "2026-12-20T101500Z\n").unwrap();
        assert_eq!(
            fs::metadata(&pin).unwrap().permissions().mode() & 0o777,
            0o644
        );
        assert_eq!(fs::read_to_string(&pin).unwrap(), "2026-12-20T101500Z\n");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_closed_standard_output_is_quiet() {
        // Writing to a pipe with no reader must not panic (review fix 12).
        let dir = std::env::temp_dir().join(format!("edel-say-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut writer = io::sink();
        let _ = writeln!(writer, "still quiet");
        say_line("the line of a send");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_pulled_disk_and_a_full_or_damaged_one_are_told_apart() {
        // Review fix 15: the disk gone is a pull, whatever the errors said.
        assert_eq!(failure_of(true, "Input/output error", ""), Failure::Pulled);
        // A full disk.
        assert_eq!(
            failure_of(false, "", "ERROR: No space left on device"),
            Failure::Full
        );
        // A damaged file, in the words btrfs-progs says it with: the send
        // cannot read it, and the receive's stream is cut.
        let cut = "ERROR: unexpected EOF in stream";
        for words in ["I/O error", "Input/output error"] {
            let send = format!("ERROR: send ioctl failed with -5: {words}");
            assert_eq!(failure_of(false, &send, cut), Failure::Damaged);
        }
        // The backup disk itself failing is not a damaged file here.
        assert_eq!(
            failure_of(false, "", "ERROR: write: I/O error"),
            Failure::Other
        );
        // Anything else is told in the words of the side that failed first.
        assert_eq!(detail_of("ERROR: send broke\n", cut), "ERROR: send broke");
        assert_eq!(detail_of("", cut), cut);
        assert_eq!(detail_of("At subvol x", "ERROR: no such"), "ERROR: no such");
    }

    #[test]
    fn a_sent_line_says_how_much_went_and_from_where() {
        assert_eq!(
            sent_line("2026-12-20T111500Z", Some("2026-12-20T101500Z"), 3 << 20),
            "sent 2026-12-20T111500Z to the backup disk (3 MiB, from 2026-12-20T101500Z)"
        );
        assert_eq!(
            sent_line("2026-12-20T101500Z", None, 1 << 20),
            "sent 2026-12-20T101500Z to the backup disk (1 MiB, everything)"
        );
    }

    #[test]
    fn a_disk_line_names_the_disk_and_marks_the_chosen_one() {
        assert_eq!(
            disk_line("sdb", "SanDisk Ultra · 29.8 GB", false),
            "/dev/sdb: SanDisk Ultra · 29.8 GB"
        );
        assert_eq!(
            disk_line("sdb", "SanDisk Ultra · 29.8 GB", true),
            "/dev/sdb: SanDisk Ultra · 29.8 GB  (this machine's backup disk)"
        );
    }

    #[test]
    fn a_disk_without_a_model_is_titled_by_its_size() {
        let sys = std::env::temp_dir().join(format!("edel-backup-list-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        fs::create_dir_all(sys.join("block/sdb")).unwrap();
        fs::write(sys.join("block/sdb/size"), "62533296\n").unwrap();
        let choices = install::disk_choices(&sys, None);
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].title, "32 GB disk");
        assert_eq!(
            disk_line(&choices[0].name, &choices[0].title, false),
            "/dev/sdb: 32 GB disk"
        );
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn a_disk_uuid_is_read_from_the_links_of_its_partition() {
        let links = vec![
            ("1d2f".to_string(), "sda2".to_string()),
            ("9e8d".to_string(), "sdb1".to_string()),
        ];
        assert_eq!(luks_uuid_of(&links, "sdb1").as_deref(), Some("9e8d"));
        assert_eq!(luks_uuid_of(&links, "sdc1"), None);
    }

    #[test]
    fn udisks_leaves_edel_oss_own_partitions_alone() {
        // The disks feature's rule (M8.118) names what others own.
        let rule = include_str!(concat!(
            env!("EDEL_SOURCE"),
            "/features/disks/usr/lib/udev/rules.d/90-edel-own-disks.rules"
        ));
        let names = |key: &str| -> BTreeSet<String> {
            let line = rule.lines().find(|l| l.starts_with(key)).unwrap();
            let list = line.split('"').nth(1).unwrap();
            list.split('|').map(str::to_string).collect()
        };
        let slots = ["A", "B"].map(crate::boot::slot_partition);
        let partitions = [
            crate::boot::ESP_LABEL,
            &slots[0],
            &slots[1],
            crate::boot::DATA_LABEL,
            &BACKUP_DISK_NAME.replace(' ', "?x20"),
        ];
        assert_eq!(
            names("ENV{ID_PART_ENTRY_NAME}"),
            partitions.map(str::to_string).into()
        );
        let labels = [
            crate::boot::ESP_LABEL,
            crate::boot::ISO_ESP_LABEL,
            places::ISO_LABEL,
            crate::boot::DATA_LABEL,
            crate::boot::CRYPT_LABEL,
            LUKS_LABEL,
        ];
        assert_eq!(names("ENV{ID_FS_LABEL}"), labels.map(str::to_string).into());
        // Their names once open: the root is named by the initramfs hook.
        let open = ["edel-root", crate::boot::DATA_LABEL, LUKS_LABEL];
        assert_eq!(names("ENV{DM_NAME}"), open.map(str::to_string).into());
    }

    #[test]
    fn a_mount_point_is_found_in_the_mount_table() {
        let mounts = "/dev/mapper/edel-backup /run/edel/backup-disk btrfs rw 0 0\n";
        assert!(is_mounted(mounts, Path::new("/run/edel/backup-disk")));
        assert!(!is_mounted(mounts, Path::new("/run/edel")));
    }

    #[test]
    fn the_partition_table_is_one_linux_partition_named_for_the_backup() {
        let script = partition_script();
        // The text util-linux's sfdisk took on a 64 MiB image: named fields
        // only, as `,,` positions mixed with names are refused.
        assert_eq!(
            script,
            "label: gpt\n\ntype=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"Edel OS backup\"\n"
        );
    }

    #[test]
    fn the_accounts_keep_uid_groups_and_hash_and_leave_out_system_accounts() {
        let passwd = "\
root:x:0:0:root:/root:/bin/sh
daemon:x:2:2:daemon:/sbin:/sbin/nologin
ci:x:1000:1000:CI,,,:/home/ci:/bin/sh
ali:x:1001:1001::/home/ali:/bin/sh
";
        let group = "\
root:x:0:
wheel:x:10:
video:x:44:ci
admin:x:990:ali
ci:x:1000:
ali:x:1001:
";
        let shadow = "\
root:*:19000:0:99999:7:::
ci:$y$j9T$abc$hash:19000:0:99999:7:::
ali:!:19000:0:99999:7:::
";
        let text = accounts_toml(passwd, group, shadow, |_| None).unwrap();
        let value: toml::Table = text.parse().unwrap();
        assert_eq!(value["format"].as_integer(), Some(1));
        let accounts = value["account"].as_array().unwrap();
        assert_eq!(
            accounts.len(),
            2,
            "root and the nologin account are left out"
        );
        let ci = accounts[0].as_table().unwrap();
        assert_eq!(ci["name"].as_str(), Some("ci"));
        assert_eq!(ci["uid"].as_integer(), Some(1000));
        assert_eq!(ci["gid"].as_integer(), Some(1000));
        assert_eq!(ci["groups"].as_array().unwrap().len(), 1, "video only");
        assert_eq!(ci["groups"][0].as_integer(), Some(44));
        assert_eq!(ci["hash"].as_str(), Some("$y$j9T$abc$hash"));
        let ali = accounts[1].as_table().unwrap();
        assert_eq!(ali["groups"][0].as_integer(), Some(990), "admin");
        assert_eq!(ali["hash"].as_str(), Some("!"));
        // No admin, shell or ssh key in the file: those stay the settings file's.
        assert!(!text.contains("/bin/sh"));
    }

    #[test]
    fn a_disk_serves_one_computer_and_goes_to_the_one_restored_from_it() {
        // Made by this computer, or before a disk said whose it is.
        assert_eq!(whose(Some("me"), "me", None), Whose::Ours);
        assert_eq!(whose(None, "me", None), Whose::Ours);
        // Restored from it: taken while it is as the restore found it.
        assert_eq!(whose(Some("old"), "me", Some("old")), Whose::ToTake);
        assert_eq!(whose(None, "me", Some("")), Whose::ToTake);
        assert_eq!(whose(Some("me"), "me", Some("old")), Whose::Ours);
        // Another computer restored from it was first, or the old one is back.
        assert_eq!(whose(Some("new"), "me", Some("old")), Whose::Another);
        assert_eq!(whose(Some("new"), "me", Some("")), Whose::Another);
        assert_eq!(whose(Some("new"), "old", None), Whose::Another);
    }

    #[test]
    fn a_disks_own_file_reads_back_with_and_without_an_owner() {
        let old = "format = 1\nmachine = \"ali-laptop\"\nmade = \"2026-12-20T101500Z\"\n";
        let mut file: DiskFile = toml::from_str(old).unwrap();
        assert_eq!(file.owner, None);
        assert_eq!(toml::to_string(&file).unwrap(), old);
        file.owner = Some("ab12".into());
        let text = toml::to_string(&file).unwrap();
        assert_eq!(toml::from_str::<DiskFile>(&text).unwrap(), file);
        assert!(check_format(FORMAT).is_ok() && check_format(FORMAT + 1).is_err());
    }

    #[test]
    fn a_received_point_is_known_by_the_uuid_it_came_with() {
        // On the restored computer: the disk's copy has the same one.
        let on_disk = parse_show(RECEIVED).received;
        assert!(same_origin(
            point_uuid(WRITABLE_RECEIVED.replace("0005", "0002").as_str()).as_deref(),
            on_disk.as_deref()
        ));
        assert_eq!(
            point_uuid(HALF).as_deref(),
            Some("1d2f3a4b-0000-4000-8000-000000000003")
        );
    }

    #[test]
    fn a_link_on_the_disk_is_neither_a_folder_nor_a_file() {
        let dir = std::env::temp_dir().join(format!("edel-disk-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("real")).unwrap();
        fs::write(dir.join("file"), "x").unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("dir-link")).unwrap();
        std::os::unix::fs::symlink(dir.join("file"), dir.join("file-link")).unwrap();
        assert!(is_real_dir(&dir.join("real")));
        assert!(!is_real_dir(&dir.join("dir-link")) && !is_real_dir(&dir.join("none")));
        assert_eq!(read_plain(&dir.join("file")).unwrap(), "x");
        assert!(read_plain(&dir.join("file-link")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }
}

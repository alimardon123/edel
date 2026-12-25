//! `edel backup restore-machine DEVICE` (roadmap M8.84, part c, ADR-013): a
//! computer nobody has an account on, from its backup disk: everyone's
//! homes, their accounts with the same ids and passwords, and the settings.
//! The disk may be anybody's, so nothing on it is trusted, and its points are
//! only read. It goes on as this computer's backup disk: the point restored
//! stays in the history here and the disk gets a key of this computer's
//! before anyone has an account (`backup_disk::prepare`), so that a cut never
//! leaves a restored computer whose only way back to its disk erases it. The
//! first send, after the restart, takes the disk over.
//!
//! Everything is received beside the homes and checked before the first
//! change. Then, in this order, so a cut at any step leaves a computer that
//! can be used or restored again: the homes are swapped in one step; the
//! settings are staged on the data partition; `/etc/group`, `/etc/shadow`
//! and last `/etc/passwd` are written whole, and from then on people have
//! accounts; the staged settings become the machine's. The next start
//! finishes a cut before that last step ([`at_start`]) and applies them. A
//! restart shows the new homes, as `/home` is still bound to the old ones.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use serde::Deserialize;

use edel::history::{Failure, not_protected};
use edel::i18n::{tr, trf};
use edel::install;
use edel::places;
use edel::settings;
use edel::users::{ADMIN_GID, ADMIN_GROUP, FIRST_UID, GROUP, NOBODY, PASSWD};

use crate::backup::{self, LOCK};
use crate::backup_disk::{
    self, ACCOUNTS_FILE, DiskFile, EXTRAS, Open, POINTS, check_format, is_real_dir, read_plain,
};
use crate::crypt;
use crate::datafs;
use crate::keyring;
use crate::machine;
use crate::privilege;
use crate::update::{self, Lock};

const SHADOW: &str = "/etc/shadow";
/// What stays free for the accounts and the settings, written after the
/// homes are swapped.
const ROOM_TO_FINISH: u64 = 64 << 20;

/// One account of the disk's `accounts.toml`, as `accounts_toml` writes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Restored {
    pub name: String,
    pub uid: u32,
    pub gid: u32,
    #[serde(default)]
    pub groups: Vec<u32>,
    pub hash: String,
    /// The key their keyring opens with, none before their first login.
    #[serde(default)]
    pub keyring: Option<String>,
}

/// The accounts in `text`, the disk's `accounts.toml`, checked against each
/// other and against this machine's `passwd` and `group`: each a person's
/// name, uid and gid, none twice, none taken here, and a hash that is one
/// field of `/etc/shadow`.
pub fn check_accounts(text: &str, passwd: &str, group: &str) -> Result<Vec<Restored>> {
    #[derive(Deserialize)]
    struct File {
        format: i64,
        #[serde(default, rename = "account")]
        accounts: Vec<Restored>,
    }
    let file: File = toml::from_str(text)
        .map_err(|_| anyhow!("{}", tr("the accounts on the backup disk cannot be read")))?;
    check_format(file.format)?;
    if file.accounts.is_empty() {
        bail!("{}", tr("the backup disk holds nobody's account"));
    }
    let person = FIRST_UID..NOBODY;
    let groups: Vec<(&str, Option<u32>)> = group
        .lines()
        .map(|line| {
            let mut fields = line.split(':');
            let name = fields.next().unwrap_or_default();
            (name, fields.nth(1).and_then(|gid| gid.parse().ok()))
        })
        .collect();
    let here = machine::accounts(passwd);
    let (mut names, mut uids, mut gids) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for account in &file.accounts {
        install::user_answer(&account.name).map_err(|why| anyhow!("{why}"))?;
        let taken = here.iter().any(|a| a.name == account.name)
            || groups
                .iter()
                .any(|(name, gid)| (*name == account.name) != (*gid == Some(account.gid)));
        let sound = person.contains(&account.uid)
            && person.contains(&account.gid)
            && !account
                .hash
                .contains(|c: char| c == ':' || c.is_whitespace() || c.is_control());
        let once =
            names.insert(&account.name) && uids.insert(account.uid) && gids.insert(account.gid);
        if taken || !sound || !once {
            bail!(
                "{}",
                trf(
                    "{name}'s account on the backup disk cannot be made on this computer, so nothing was restored",
                    &[("name", &account.name)]
                )
            );
        }
    }
    Ok(file.accounts)
}

/// The account files with `accounts` in them.
#[derive(Debug, PartialEq, Eq)]
pub struct Texts {
    pub passwd: String,
    pub group: String,
    pub shadow: String,
}

/// This machine's `passwd`, `group` and `shadow` with `accounts` added, each
/// with its own group and the login shell `shell`; a line of the same name,
/// left by a cut, is replaced. Of the other groups only `admin`, whose id is
/// ours, comes from the disk, as a system group's number may differ between
/// releases; everyone gets the seat, as `edel settings apply` gives it. A
/// person with no password gets `*`: no password, and their ssh keys work.
pub fn account_texts(
    accounts: &[Restored],
    passwd: &str,
    group: &str,
    shadow: &str,
    shell: &str,
) -> Texts {
    let names: BTreeSet<&str> = accounts.iter().map(|a| a.name.as_str()).collect();
    let others = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|line| !names.contains(line.split(':').next().unwrap_or_default()))
            .map(String::from)
            .collect()
    };
    let mut groups = others(group);
    if !groups
        .iter()
        .any(|line| line.starts_with(&format!("{ADMIN_GROUP}:")))
    {
        groups.push(format!("{ADMIN_GROUP}:x:{ADMIN_GID}:"));
    }
    for line in &mut groups {
        let fields: Vec<&str> = line.split(':').collect();
        let [name, password, gid, members] = fields[..] else {
            continue;
        };
        let mut members: Vec<&str> = members.split(',').filter(|m| !m.is_empty()).collect();
        for account in accounts {
            let belongs = name == machine::SEAT_GROUP
                || (name == ADMIN_GROUP && account.groups.contains(&ADMIN_GID));
            if belongs && !members.contains(&account.name.as_str()) {
                members.push(&account.name);
            }
        }
        *line = format!("{name}:{password}:{gid}:{}", members.join(","));
    }
    let (mut people, mut hashes) = (others(passwd), others(shadow));
    for Restored {
        name,
        uid,
        gid,
        hash,
        ..
    } in accounts
    {
        groups.push(format!("{name}:x:{gid}:"));
        people.push(format!(
            "{name}:x:{uid}:{gid}::{}/{name}:{shell}",
            places::HOMES
        ));
        let hash = if hash.starts_with('$') { hash } else { "*" };
        hashes.push(format!("{name}:{hash}::0:99999:7:::"));
    }
    let whole = |lines: Vec<String>| lines.join("\n") + "\n";
    Texts {
        passwd: whole(people),
        group: whole(groups),
        shadow: whole(hashes),
    }
}

/// The disk's settings text for this machine: `[users]` keeps only `names`,
/// so the next start makes nobody the accounts do not hold and gives nobody
/// root's keys, no backup disk is named, and no `[install]` table is left
/// to erase a disk at a start (M8.114). The names taken out come with it.
pub fn settings_for(text: &str, names: &BTreeSet<&str>) -> Result<(String, Vec<String>)> {
    let mut doc: toml_edit::DocumentMut = text.parse()?;
    if let Some((table, key)) = backup_disk::KEY.split_once('.')
        && let Some(table) = doc.get_mut(table).and_then(|t| t.as_table_like_mut())
    {
        table.remove(key);
    }
    doc.remove("install");
    let mut out = Vec::new();
    if let Some(users) = doc
        .get_mut("users")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        out = users
            .iter()
            .map(|(name, _)| name.to_string())
            .filter(|name| !names.contains(name.as_str()))
            .collect();
        for name in &out {
            users.remove(name);
        }
    }
    Ok((doc.to_string(), out))
}

/// The partition `device` names, for a whole disk its first: `sdb` and
/// `sdb1` are both `sdb1`. `is_disk` says whether a name is a whole disk;
/// none for a name that is no device's.
pub fn partition_of(device: &str, is_disk: impl Fn(&str) -> bool) -> Option<String> {
    let name = install::disk_name(device);
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        None
    } else if is_disk(name) {
        Some(install::partition_name(name, 1))
    } else {
        Some(name.to_string())
    }
}

/// This machine's account files now.
fn account_files() -> Result<(String, String, String)> {
    let read = |path: &str| {
        fs::read_to_string(path).with_context(|| trf("could not read {path}", &[("path", path)]))
    };
    Ok((read(PASSWD)?, read(GROUP)?, read(SHADOW)?))
}

fn nobody_yet(passwd: &str) -> Result<()> {
    if edel::stick_rights::has_person(passwd) {
        bail!(
            "{}",
            tr(
                "this computer has people with accounts already, so nothing was restored; edel backup restore brings back a file or a folder"
            )
        );
    }
    Ok(())
}

/// Deletes what an earlier restore left beside the homes: a received point,
/// or the homes the swap took out. Homes `/home` still shows stay until the
/// next start: btrfs lets go of a deleted subvolume only once nothing uses
/// it, so waiting for that would never end. Gives whether anything went; the
/// space comes back later ([`backup::sync_volume`] waits for it).
fn clean() -> Result<bool> {
    let dir = Path::new(places::HOMES_RESTORE);
    if !dir.exists() {
        return Ok(false);
    }
    let data = Path::new(places::DATA_MOUNT);
    // Each subvolume has a device number of its own, which a bind mount keeps.
    let shown = fs::metadata(places::HOMES)?.dev();
    let kept = fs::read_dir(dir)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .find(|path| fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.dev() == shown));
    let mut gone = false;
    for sub in datafs::subvolumes_in(data, dir)? {
        if kept.as_ref().is_none_or(|kept| !sub.starts_with(kept)) {
            datafs::delete_subvolume(&sub)?;
            gone = true;
        }
    }
    if kept.is_none() {
        fs::remove_dir_all(dir)?;
    }
    Ok(gone)
}

/// Makes the staged settings the machine's when people have accounts, else
/// drops them, as the restore was cut before anyone had one.
fn finish_settings() -> Result<()> {
    let staged = Path::new(places::RESTORED_SETTINGS);
    if !staged.exists() {
        return Ok(());
    }
    if edel::stick_rights::has_person(&account_files()?.0) {
        settings::copy_file(staged, &places::machine_settings())?;
    }
    fs::remove_file(staged)?;
    Ok(())
}

/// Goes on with the disk of a restore, or drops it when nobody has an account.
fn settle() -> Result<bool> {
    backup_disk::settle(edel::stick_rights::has_person(&account_files()?.0))
}

/// The start's part, before the settings are applied: finishes a restore
/// that was cut, and lets go of the homes it took out. Failures are
/// warnings, as the start goes on.
pub fn at_start() {
    for (done, what) in [
        (finish_settings(), "the restored settings"),
        (clean().map(drop), "the homes from before the restore"),
        (settle().map(drop), "going on with the backup disk"),
    ] {
        if let Err(err) = done {
            eprintln!("warning: edel-data: could not finish {what}: {err:#}");
        }
    }
}

/// The newest whole point on the open disk that has accounts, with them;
/// an older one than the newest is said.
fn whole_point(passwd: &str, group: &str) -> Result<(String, Vec<Restored>)> {
    let mount = Path::new(places::BACKUP_MOUNT);
    let mut why = None;
    for point in backup_disk::disk_points()?.into_iter().rev() {
        let path = mount.join(POINTS).join(&point);
        let whole =
            backup_disk::show(&path).is_ok_and(|text| !backup_disk::is_half_received(&text));
        let extras = mount.join(EXTRAS).join(&point);
        let accounts = if !whole || !is_real_dir(&extras) {
            Err(anyhow!(
                "{}",
                trf(
                    "{point} on the backup disk is not whole",
                    &[("point", &point)]
                )
            ))
        } else {
            read_plain(&extras.join(ACCOUNTS_FILE))
                .and_then(|text| check_accounts(&text, passwd, group))
        };
        match accounts {
            Ok(accounts) => return Ok((point, accounts)),
            Err(err) => {
                backup::warn(&trf(
                    "{point} cannot be restored: {why}",
                    &[("point", &point), ("why", &format!("{err:#}"))],
                ));
                why.get_or_insert(err);
            }
        }
    }
    Err(why.unwrap_or_else(|| {
        anyhow!(
            "{}",
            tr("the backup disk holds no point of anyone's files, so nothing was restored")
        )
    }))
}

/// Receives `point` beside the homes and makes a writable copy of it, whose
/// path is given back. `part` is the disk's partition, gone when it was
/// taken out. `ready` gets the received point before it goes.
fn receive(point: &str, part: &Path, ready: impl FnOnce(&Path)) -> Result<PathBuf> {
    let dir = Path::new(places::HOMES_RESTORE);
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let from = Path::new(places::BACKUP_MOUNT).join(POINTS).join(point);
    let piped = backup_disk::send_piped(&from, None, dir)?;
    if !piped.send_ok || !piped.recv_ok {
        let said = format!("{} {}", piped.send_err.trim(), piped.recv_err.trim());
        let why = match backup_disk::failure_of(!part.exists(), &piped.send_err, &piped.recv_err) {
            Failure::Pulled => tr("the backup disk was taken out").to_string(),
            Failure::Full => tr("this computer's disk is too small for them").to_string(),
            Failure::Damaged => tr("the backup disk is damaged").to_string(),
            Failure::Moved | Failure::Other => said.trim().to_string(),
        };
        bail!(
            "{}",
            trf(
                "could not bring the files of {point} back, so nothing was restored: {why}",
                &[("point", point), ("why", &why)]
            )
        );
    }
    // The first name is taken when the homes of a cut restore are kept.
    let homes = [datafs::HOMES_SUBVOLUME, "home-again"]
        .map(|name| dir.join(name))
        .into_iter()
        .find(|path| !path.exists())
        .context("both names for the restored homes are taken")?;
    update::run(
        Command::new("btrfs")
            .args(["-q", "subvolume", "snapshot"])
            .arg(dir.join(point))
            .arg(&homes),
    )?;
    ready(&dir.join(point));
    datafs::delete_subvolume(&dir.join(point))?;
    Ok(homes)
}

/// Checks `name`'s home in `homes`: a folder of `uid`'s own, never a link,
/// which the next start would follow as root. A missing one is made.
fn check_home(homes: &Path, name: &str, uid: u32, gid: u32) -> Result<()> {
    let home = homes.join(name);
    match fs::symlink_metadata(&home) {
        Ok(meta) if meta.is_dir() && meta.uid() == uid => {}
        Ok(_) => bail!(
            "{}",
            trf(
                "{name}'s home on the backup disk is not a folder of their own, so nothing was restored",
                &[("name", name)]
            )
        ),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(&home)?;
            std::os::unix::fs::chown(&home, Some(uid), Some(gid))?;
        }
        Err(err) => return Err(err.into()),
    }
    fs::set_permissions(&home, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Swaps the folders or subvolumes `a` and `b` in one step.
fn exchange(a: &Path, b: &Path) -> io::Result<()> {
    let path = |p: &Path| std::ffi::CString::new(p.as_os_str().as_encoded_bytes());
    let (a, b) = (path(a)?, path(b)?);
    // SAFETY: both paths are nul-terminated and live across the call. The
    // call by number, as musl has the function only since 1.2.6.
    let done = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            a.as_ptr(),
            libc::AT_FDCWD,
            b.as_ptr(),
            libc::RENAME_EXCHANGE,
        )
    };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Stages the disk's settings for the accounts `names`: root's alone on the
/// data partition until people have accounts. What cannot be read is a
/// warning, as the files and the accounts matter more.
fn stage_settings(text: Result<String>, names: &BTreeSet<&str>) -> bool {
    let staged = Path::new(places::RESTORED_SETTINGS);
    let done = text.and_then(|text| {
        let (text, dropped) = settings_for(&text, names)?;
        backup_disk::write_private(staged, text.as_bytes())?;
        for problem in settings::read_on_machine(staged)?.problems {
            backup::warn(&problem.to_string());
        }
        if !dropped.is_empty() {
            backup::say(&trf(
                "the settings of {names} are left out, as the backup disk has no account of theirs",
                &[("names", &dropped.join(", "))],
            ));
        }
        Ok(())
    });
    if let Err(err) = &done {
        let _ = fs::remove_file(staged);
        backup::warn(&trf(
            "the settings on the backup disk could not be read, so only files and accounts are restored: {why}",
            &[("why", &format!("{err:#}"))],
        ));
    }
    done.is_ok()
}

/// `edel backup restore-machine DEVICE`, as this module says. Root, or the
/// account live while nobody has an account.
pub fn restore_machine(device: &str) -> Result<()> {
    if !backup::is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup restore-machine"),
        ));
    }
    if !backup::protected() {
        bail!("{}", not_protected());
    }
    let (passwd, group, _) = account_files()?;
    nobody_yet(&passwd)?;
    let part = partition_of(device, |name| Path::new("/sys/block").join(name).exists())
        .map(|name| Path::new("/dev").join(name))
        .filter(|part| crypt::is_luks(part).unwrap_or(false));
    let Some(part) = part else {
        bail!(
            "{}",
            trf(
                "{device} is not a backup disk: edel backup disk make makes one",
                &[("device", device)]
            )
        );
    };
    let Some(_lock) = Lock::try_take(LOCK, "edel backup restore-machine")? else {
        bail!(
            "{}",
            trf(
                "{holder}; try again when it is done",
                &[("holder", &update::holder_of(LOCK))]
            )
        );
    };
    let passphrase = privilege::ask_known_passphrase(
        tr("the backup disk"),
        tr(
            "no passphrase for the backup disk on standard input, so nothing was restored; give it on one line",
        ),
    )?;
    backup_disk::clear_stale();
    if !crypt::open_read_only(&part, places::BACKUP_MAP, &passphrase)? {
        bail!(
            "{}",
            tr("that passphrase does not open the backup disk; nothing was restored")
        );
    }
    let _disk = Open;
    backup_disk::mount_read_only()?;
    let mount = Path::new(places::BACKUP_MOUNT);
    let disk = DiskFile::read().with_context(|| {
        trf(
            "{device} is not a backup disk: edel backup disk make makes one",
            &[("device", device)],
        )
    })?;
    let (point, accounts) = whole_point(&passwd, &group)?;
    let settings_text = read_plain(&mount.join(EXTRAS).join(&point).join(places::SETTINGS));

    // What a restore cut in this start left, the disk's side too.
    settle()?;
    if clean()? {
        backup::sync_volume(Path::new(places::DATA_MOUNT))?;
    }
    backup::say(&trf(
        "bringing back everyone's files as of {point}",
        &[("point", &point)],
    ));
    let ready = |received: &Path| {
        let owner = disk.owner.as_deref();
        if let Err(err) = backup_disk::prepare(&part, &passphrase, received, &point, owner) {
            backup::warn(&format!("{err:#}"));
        }
    };
    let restored = receive(&point, &part, ready)
        .and_then(|homes| finish(&homes, accounts, &extras_accounts(&point)?, settings_text));
    let (count, with_settings) = match restored {
        Ok(done) => done,
        Err(err) => {
            // Nothing was swapped, or the swap is done and the command runs
            // again: either way what is beside the homes may go.
            for left in [clean().err(), settle().err()].into_iter().flatten() {
                backup::warn(&format!("{left:#}"));
            }
            return Err(err);
        }
    };
    let goes_on = settle().unwrap_or_else(|err| {
        backup::warn(&format!("{err:#}"));
        false
    });
    if with_settings {
        // As an import does: the chosen add-ons this version lacks.
        if let Err(err) = crate::addons::fetch_chosen() {
            backup::warn(&format!("{err:#}"));
        }
    }
    backup::say(&trf(
        "brought back {count} accounts and their files as of {point}; restart the computer to use them",
        &[("count", &count.to_string()), ("point", &point)],
    ));
    backup::say(if goes_on {
        tr(
            "after the restart this disk goes on as this computer's backup disk; a computer that used it before no longer can, so give that one another disk",
        )
    } else {
        tr(
            "this computer has no backup disk yet: choose another disk for it, as choosing this one erases what it holds",
        )
    });
    Ok(())
}

/// The accounts' text beside `point`, read again for the check under the
/// settings' lock.
fn extras_accounts(point: &str) -> Result<String> {
    read_plain(
        &Path::new(places::BACKUP_MOUNT)
            .join(EXTRAS)
            .join(point)
            .join(ACCOUNTS_FILE),
    )
}

/// The changes, once `homes` holds the restored homes: see the module's
/// order. Gives how many accounts were made and whether the settings came.
fn finish(
    homes: &Path,
    accounts: Vec<Restored>,
    accounts_text: &str,
    settings_text: Result<String>,
) -> Result<(usize, bool)> {
    let data = Path::new(places::DATA_MOUNT);
    // The console or the Welcome may have made a person meanwhile; from
    // here on neither can.
    let _settings = Lock::take("settings", "edel backup restore-machine")?;
    let (passwd, group, shadow) = account_files()?;
    nobody_yet(&passwd)?;
    if check_accounts(accounts_text, &passwd, &group)? != accounts {
        bail!("{}", tr("the backup disk changed while it was read"));
    }
    for account in &accounts {
        check_home(homes, &account.name, account.uid, account.gid)?;
    }
    // The live session logs in again after a cut, so it keeps a home.
    if let Some(live) = machine::accounts(&passwd)
        .iter()
        .find(|a| a.name == places::LIVE_USER)
    {
        check_home(homes, &live.name, places::LIVE_UID, live.gid)?;
    }
    backup::sync_volume(data)?;
    if datafs::space(data).0 < ROOM_TO_FINISH {
        bail!(
            "{}",
            tr(
                "this computer's disk has too little room left for the files on the backup disk, so nothing was restored"
            )
        );
    }
    let names: BTreeSet<&str> = accounts.iter().map(|a| a.name.as_str()).collect();
    let texts = account_texts(
        &accounts,
        &passwd,
        &group,
        &shadow,
        machine::default_shell(),
    );
    let with_settings = stage_settings(settings_text, &names);
    // Before anyone can log in, as a first login makes a key when there is
    // none, and that one would not open the passwords their apps saved.
    for account in &accounts {
        if let Some(key) = &account.keyring
            && let Err(err) = keyring::put_back(&account.name, key)
        {
            backup::warn(&trf(
                "the passwords {name}'s apps saved do not open on this computer: {why}",
                &[("name", &account.name), ("why", &format!("{err:#}"))],
            ));
        }
    }
    exchange(homes, &data.join(datafs::HOMES_SUBVOLUME))
        .context(tr("could not put the restored homes in place"))?;
    backup::sync_volume(data)?;
    for (path, text) in [
        (GROUP, &texts.group),
        (SHADOW, &texts.shadow),
        (PASSWD, &texts.passwd),
    ] {
        edel::files::replace(Path::new(path), text.as_bytes())
            .with_context(|| trf("could not write {path}", &[("path", path)]))?;
    }
    finish_settings()?;
    Ok((accounts.len(), with_settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE_PASSWD: &str =
        "root:x:0:0:root:/root:/bin/sh\nlive:x:990:65533::/home/live:/bin/bash\n";
    const HERE_GROUP: &str = "root:x:0:root\nseat:x:103:live,greetd\n";
    const HERE_SHADOW: &str = "root:*::0:::::\nlive:*:20000:0:99999:7:::\n";

    fn disk(name: &str, uid: u32, gid: u32, hash: &str) -> String {
        format!(
            "[[account]]\nname = \"{name}\"\nuid = {uid}\ngid = {gid}\ngroups = [990, 27]\nhash = \"{hash}\"\n"
        )
    }

    fn checked(accounts: &[String]) -> Result<Vec<Restored>> {
        let text = format!("format = 1\n{}", accounts.concat());
        check_accounts(&text, HERE_PASSWD, HERE_GROUP)
    }

    #[test]
    fn what_the_backup_writes_is_what_the_restore_reads() {
        let passwd = "ali:x:1000:1000::/home/ali:/bin/sh\nmia:x:1007:1007::/home/mia:/bin/sh\n";
        let group = "ali:x:1000:\nmia:x:1007:\nadmin:x:990:ali\n";
        let text = backup_disk::accounts_toml(
            passwd,
            group,
            "ali:$6$a$b:1::::::\nmia:!:1::::::\n",
            |name| (name == "ali").then(|| "ab".repeat(32)),
        )
        .unwrap();
        let read = check_accounts(&text, HERE_PASSWD, HERE_GROUP).unwrap();
        assert_eq!(read.len(), 2);
        assert_eq!((read[0].uid, read[0].hash.as_str()), (1000, "$6$a$b"));
        assert_eq!((read[1].uid, read[1].hash.as_str()), (1007, "!"));
        assert_eq!(read[0].groups, [990]);
        // The key ali's saved passwords open with comes along, only theirs.
        assert_eq!(read[0].keyring, Some("ab".repeat(32)));
        assert_eq!(read[1].keyring, None);
    }

    #[test]
    fn an_account_that_is_no_person_s_or_clashes_is_refused() {
        assert!(checked(&[disk("ali", 1000, 1000, "$6$a$b")]).is_ok());
        for bad in [
            disk("root", 1000, 1000, "*"),
            disk("live", 1000, 1000, "*"),
            disk("../etc", 1000, 1000, "*"),
            disk("ali", 0, 1000, "*"),
            disk("ali", 999, 1000, "*"),
            disk("ali", 65534, 1000, "*"),
            disk("ali", 1000, 0, "*"),
            disk("ali", 1000, 1000, "*:0"),
            disk("ali", 1000, 1000, "a\\nroot::"),
            // A group of the image's by that name, with another id.
            disk("seat", 1000, 1000, "*"),
        ] {
            assert!(checked(std::slice::from_ref(&bad)).is_err(), "{bad}");
        }
        let ali = disk("ali", 1000, 1000, "*");
        for second in [
            disk("ali", 1001, 1001, "*"),
            disk("mia", 1000, 1001, "*"),
            disk("mia", 1001, 1000, "*"),
        ] {
            assert!(checked(&[ali.clone(), second]).is_err());
        }
        assert!(checked(&[]).is_err());
        let newer = format!("format = 2\n{ali}");
        let why = check_accounts(&newer, HERE_PASSWD, HERE_GROUP).unwrap_err();
        assert!(why.to_string().contains("newer Edel OS"));
    }

    #[test]
    fn a_group_a_cut_left_does_not_stop_a_second_run() {
        let text = format!("format = 1\n{}", disk("ali", 1000, 1000, "*"));
        let left = format!("{HERE_GROUP}ali:x:1000:\n");
        assert!(check_accounts(&text, HERE_PASSWD, &left).is_ok());
        let other = format!("{HERE_GROUP}ali:x:1005:\n");
        assert!(check_accounts(&text, HERE_PASSWD, &other).is_err());
    }

    #[test]
    fn the_account_files_get_everyone_with_their_ids_and_the_administrator() {
        let mut accounts = checked(&[
            disk("ali", 1000, 1000, "$6$a$b"),
            disk("mia", 1007, 1007, "!"),
        ])
        .unwrap();
        accounts[1].groups.clear();
        let texts = account_texts(&accounts, HERE_PASSWD, HERE_GROUP, HERE_SHADOW, "/bin/bash");
        assert_eq!(
            texts.passwd,
            format!(
                "{HERE_PASSWD}ali:x:1000:1000::/home/ali:/bin/bash\nmia:x:1007:1007::/home/mia:/bin/bash\n"
            )
        );
        assert_eq!(
            texts.group,
            "root:x:0:root\nseat:x:103:live,greetd,ali,mia\nadmin:x:990:ali\nali:x:1000:\nmia:x:1007:\n"
        );
        assert_eq!(
            texts.shadow,
            format!("{HERE_SHADOW}ali:$6$a$b::0:99999:7:::\nmia:*::0:99999:7:::\n")
        );
        // A second run over the group and shadow a cut left changes nothing.
        let again = account_texts(
            &accounts,
            HERE_PASSWD,
            &texts.group,
            &texts.shadow,
            "/bin/bash",
        );
        assert_eq!(again, texts);
    }

    #[test]
    fn the_settings_keep_only_the_people_restored() {
        let text = "format = 2\n\n[users.root]\nssh_keys = [\"k\"]\n\n[users.ali]\nadmin = true\n\n[region]\ntimezone = \"Asia/Tashkent\"\n\n[backup]\ndisk = \"another\"\n\n[install]\ndisk = \"auto\"\n";
        let (kept, out) = settings_for(text, &BTreeSet::from(["ali"])).unwrap();
        assert_eq!(out, ["root"]);
        assert!(!kept.contains("root") && !kept.contains("ssh_keys"));
        assert!(!kept.contains("another"), "the disk names itself: {kept}");
        assert!(!kept.contains("install"), "no install at a start: {kept}");
        assert!(kept.contains("[users.ali]") && kept.contains("Asia/Tashkent"));
    }

    #[test]
    fn a_disk_and_its_partition_name_the_same_place() {
        let disks = |name: &str| ["sdb", "nvme0n1"].contains(&name);
        let of = |device| partition_of(device, disks);
        assert_eq!(of("/dev/sdb").as_deref(), Some("sdb1"));
        assert_eq!(of("sdb1").as_deref(), Some("sdb1"));
        assert_eq!(of("/dev/nvme0n1").as_deref(), Some("nvme0n1p1"));
        assert_eq!(of("/dev/disk/by-id/x"), None);
        assert_eq!(of("../sdb"), None);
    }
}

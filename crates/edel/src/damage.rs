//! `edel backup check` (roadmap M8.85, ADR-013): finds the files the disk
//! changed without a word, and heals them from the backup disk.
//!
//! The check asks btrfs first (`btrfs scrub`), which reads everything and
//! heals its own metadata. Only when damage is left are the files read, once,
//! to name the damaged ones; the kernel's log names them too, but drops
//! lines when there are many. What is found goes to the record
//! (`edel::damaged`), never to the log, as a file's name is its owner's.
//!
//! The healing is the backup send's ([`heal`]), as that is when the disk is
//! here: a copy of the same version of the file is made whole beside it, and
//! only then takes its place in one step, so a cut never leaves it half
//! changed.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown};
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

use edel::battery_care;
use edel::damaged::{self, Damaged, FORMAT, State};
use edel::history::{point_name, point_time};
use edel::i18n::{tr, trf};
use edel::places;
use edel::users;

use crate::backup;
use crate::datafs;
use crate::update::{self, Lock};

/// The check's own lock: it takes hours, and an hourly point never waits.
const LOCK: &str = "backup-check";
/// A check is due this long after the last one ended.
const EVERY: i64 = 30 * 24 * 3600;
/// The hourly job's check reads at most this many MiB a second, so the disk
/// stays the person's; by hand it goes as fast as the disk.
const GENTLE_MIB: u64 = 50;
/// How often a gentle check looks whether the machine is still on mains.
const LOOK: Duration = Duration::from_secs(5);
/// What is compared and found damaged at once: btrfs checks 4 KiB blocks.
const BLOCK: usize = 4096;
/// What is read at once.
const PIECE: usize = 1 << 20;

/// Whether the hourly job's check runs now.
pub fn is_due(state: &State, now: i64) -> bool {
    state.under_way() || point_time(&state.finished).is_none_or(|at| now - at >= EVERY)
}

/// Whether the machine is on mains power, as one with no battery always is.
fn on_mains(supplies: &Path) -> bool {
    battery_care::batteries(supplies).is_empty() || battery_care::plugged_in(supplies)
}

/// The kernel's power supplies.
fn supplies() -> &'static Path {
    Path::new(battery_care::POWER_SUPPLY)
}

/// What `btrfs scrub status -R` says: whether the scrub went to its end, the
/// places that did not heal, and those that did.
pub fn parse_status(text: &str) -> (bool, u64, u64) {
    let value = |name: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix(':'))
            .map(str::trim)
    };
    let count = |name: &str| value(name).and_then(|v| v.parse().ok()).unwrap_or(0);
    (
        value("Status") == Some("finished"),
        count("uncorrectable_errors"),
        count("corrected_errors"),
    )
}

fn now_name() -> String {
    point_name(jiff::Timestamp::now().as_second())
}

/// Writes the state, readable by everyone.
fn write_state(state: &State) -> Result<()> {
    let dir = Path::new(places::CHECKS);
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    let path = State::path();
    edel::files::replace(&path, toml::to_string(state)?.as_bytes())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644))?;
    Ok(())
}

/// Where a check that reads the files got to: root's alone, as it names one.
fn place_path() -> PathBuf {
    Path::new(places::CHECKS).join("reading")
}

/// Writes each person's damaged files where only they read them.
fn write_lists(found: &BTreeMap<u32, Vec<Damaged>>) -> Result<()> {
    let first = damaged::list_path(0);
    let dir = first.parent().unwrap_or(Path::new(places::CHECKS));
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
    for entry in fs::read_dir(dir)?.flatten() {
        let _ = fs::remove_file(entry.path());
    }
    for (uid, files) in found.iter().filter(|(_, files)| !files.is_empty()) {
        write_list(*uid, files)?;
    }
    Ok(())
}

fn write_list(uid: u32, files: &[Damaged]) -> Result<()> {
    let path = damaged::list_path(uid);
    if files.is_empty() {
        let _ = fs::remove_file(&path);
        return Ok(());
    }
    let text: String = files.iter().map(|file| file.line() + "\n").collect();
    // `replace` makes a file only its owner reads, root until the chown.
    edel::files::replace(&path, text.as_bytes())?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400))?;
    chown(&path, Some(uid), None)?;
    Ok(())
}

/// Every file named now, by its owner.
fn lists() -> BTreeMap<u32, Vec<Damaged>> {
    let first = damaged::list_path(0);
    first
        .parent()
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_string_lossy().parse().ok())
        .map(|uid| (uid, damaged::of(uid)))
        .collect()
}

/// Whether the check found files after the backup disk's last point, `sent`,
/// so its next send is worth making now: it may hold them.
pub fn waits_for_a_send(sent: Option<&str>) -> bool {
    let found = point_time(&State::read().finished);
    found > sent.and_then(point_time)
        && lists()
            .iter()
            .any(|(uid, files)| *uid != 0 && !files.is_empty())
}

/// Opens the regular file `rel` under the folder `root`, never through a
/// link or onto another mount, as root reads folders that are other people's.
fn open_beneath(root: &Path, rel: &Path, flags: i32) -> io::Result<File> {
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(root)?;
    let rel = CString::new(rel.as_os_str().as_encoded_bytes())?;
    // SAFETY: open_how is plain numbers, for which zero is a value.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (flags | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC) as u64;
    how.resolve = libc::RESOLVE_BENEATH | libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_XDEV;
    // SAFETY: the path is nul-terminated, and it and `how` live across the
    // call; a descriptor it returns is ours alone.
    let file = unsafe {
        let fd = libc::syscall(
            libc::SYS_openat2,
            root.as_raw_fd(),
            rel.as_ptr(),
            &how,
            std::mem::size_of::<libc::open_how>(),
        );
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_fd(fd as i32)
    };
    if !file.metadata()?.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    Ok(file)
}

/// Memory a direct read takes: it must start at a block's edge.
struct Aligned {
    memory: Vec<u8>,
    from: usize,
}

impl Aligned {
    fn new() -> Aligned {
        let memory = vec![0; PIECE + BLOCK];
        let from = memory.as_ptr().align_offset(BLOCK);
        Aligned { memory, from }
    }

    fn get(&mut self) -> &mut [u8] {
        &mut self.memory[self.from..self.from + PIECE]
    }
}

fn is_io_error(err: &io::Error) -> bool {
    err.raw_os_error() == Some(libc::EIO)
}

/// Whether the file under `root` at `rel` has a block the disk no longer
/// gives. Read past the page cache, which may hold what the disk lost.
/// `pause` runs after each piece with its bytes, and false stops the read
/// (`None`).
fn has_damage(
    root: &Path,
    rel: &Path,
    buffer: &mut Aligned,
    pause: &mut impl FnMut(usize) -> bool,
) -> io::Result<Option<bool>> {
    let mut file = match open_beneath(root, rel, libc::O_RDONLY | libc::O_DIRECT) {
        Err(err) if err.raw_os_error() == Some(libc::EINVAL) => {
            let file = open_beneath(root, rel, libc::O_RDONLY)?;
            forget_pages(&file);
            file
        }
        opened => opened?,
    };
    loop {
        match file.read(buffer.get()) {
            Ok(0) => return Ok(Some(false)),
            Ok(read) => {
                if !pause(read) {
                    return Ok(None);
                }
            }
            Err(err) if is_io_error(&err) => return Ok(Some(true)),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
}

/// Drops the file's cached pages, so the next read comes from the disk.
fn forget_pages(file: &File) {
    // SAFETY: only advice about an open descriptor.
    unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
}

/// The regular files under `top`, each folder's in name order, so a check
/// that was stopped goes on where it was; `skip` leaves folders out.
fn files_in(
    top: &Path,
    skip: &[PathBuf],
    after: &Path,
    each: &mut impl FnMut(&Path) -> bool,
) -> bool {
    let Ok(entries) = fs::read_dir(top) else {
        return true;
    };
    let mut entries: Vec<(PathBuf, fs::FileType)> = entries
        .flatten()
        .filter_map(|entry| Some((entry.path(), entry.file_type().ok()?)))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (path, kind) in entries {
        if kind.is_dir() {
            // A folder wholly before the place is done; one on the way to it
            // is gone through again.
            let done = path.as_path() < after && !after.starts_with(&path);
            if !done && !skip.contains(&path) && !files_in(&path, skip, after, each) {
                return false;
            }
        } else if kind.is_file() && path.as_path() > after && !each(&path) {
            return false;
        }
    }
    true
}

/// The path people know the file under /data by: a home's is /home/..., and
/// whose it is, 0 for a file in the home of nobody here.
fn known_as(path: &Path, people: &[users::Person]) -> (PathBuf, u32) {
    let homes = Path::new(places::DATA_MOUNT).join(datafs::HOMES_SUBVOLUME);
    let Ok(rest) = path.strip_prefix(&homes) else {
        return (path.to_path_buf(), 0);
    };
    let uid = match rest.components().next() {
        Some(Component::Normal(name)) => people
            .iter()
            .find(|person| person.name.as_str() == name)
            .map_or(0, |person| person.uid),
        _ => 0,
    };
    (Path::new(places::HOMES).join(rest), uid)
}

/// Reads the files under `top` and names the damaged ones. With `gentle` it
/// keeps to the slow speed and stops on battery, saving where it was; `None`
/// is a stop. `resume` goes on from the place saved.
fn read_files(
    top: &Path,
    gentle: bool,
    resume: bool,
) -> Result<Option<BTreeMap<u32, Vec<Damaged>>>> {
    let mount = Path::new(places::DATA_MOUNT);
    let people = users::read(None);
    let skip = [
        PathBuf::from(places::HISTORY),
        PathBuf::from(places::HOMES_RESTORE),
    ];
    let saved = if resume {
        fs::read_to_string(place_path()).unwrap_or_default()
    } else {
        String::new()
    };
    // The first line is the file the check got to, the rest what it found.
    let mut saved = saved.lines().filter_map(Damaged::parse);
    let after = saved.next().map(|at| at.path).unwrap_or_default();
    let mut found: Vec<Damaged> = saved.collect();
    let mut last = after.clone();
    let mut buffer = Aligned::new();
    let (began, mut read, mut looked) = (Instant::now(), 0u64, Instant::now());
    let save = |last: &Path, found: &[Damaged]| {
        let at = Damaged {
            path: last.to_path_buf(),
            size: 0,
            mtime: (0, 0),
            ctime: (0, 0),
        };
        let text: String = std::iter::once(&at)
            .chain(found)
            .map(|file| file.line() + "\n")
            .collect();
        let _ = edel::files::replace(&place_path(), text.as_bytes());
        let _ = fs::set_permissions(place_path(), fs::Permissions::from_mode(0o600));
    };
    let ended = files_in(top, &skip, &after, &mut |path| {
        let Ok(rel) = path.strip_prefix(mount) else {
            return true;
        };
        let mut pause = |bytes: usize| {
            if !gentle {
                return true;
            }
            read += bytes as u64;
            let wanted = Duration::from_millis(read * 1000 / (GENTLE_MIB << 20));
            std::thread::sleep(wanted.saturating_sub(began.elapsed()));
            if looked.elapsed() < LOOK {
                return true;
            }
            looked = Instant::now();
            save(&last, &found);
            on_mains(supplies())
        };
        match has_damage(mount, rel, &mut buffer, &mut pause) {
            Ok(None) => return false,
            Ok(Some(true)) => {
                if let Ok(meta) = fs::symlink_metadata(path) {
                    found.push(Damaged::of(path, &meta));
                }
            }
            // Gone or replaced meanwhile, or not to be opened: not damage.
            Ok(Some(false)) | Err(_) => {}
        }
        last = path.to_path_buf();
        true
    });
    if !ended {
        save(&last, &found);
        return Ok(None);
    }
    let _ = fs::remove_file(place_path());
    let mut by_owner: BTreeMap<u32, Vec<Damaged>> = BTreeMap::new();
    for mut file in found {
        let (path, uid) = known_as(&file.path, &people);
        file.path = path;
        by_owner.entry(uid).or_default().push(file);
    }
    Ok(Some(by_owner))
}

/// `btrfs scrub VERB` on the data partition, with nothing on its output, as
/// only its status counts.
fn scrub(verb: &str) -> Command {
    let mut command = Command::new("btrfs");
    command
        .args(["-q", "scrub", verb])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

/// Waits for the scrub; `false` when it was stopped as the machine went on
/// battery.
fn wait_for(child: &mut Child, gentle: bool) -> Result<bool> {
    let mut looked = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(200));
        if gentle && looked.elapsed() >= LOOK {
            looked = Instant::now();
            if !on_mains(supplies()) {
                let _ = scrub("cancel").arg(places::DATA_MOUNT).status();
                child.wait()?;
                return Ok(false);
            }
        }
    }
}

/// Runs the scrub to its end, or goes on with one that was stopped; the
/// places that did not heal and those that did, or `None` when it stopped.
fn scrub_all(gentle: bool, resume: bool) -> Result<Option<(u64, u64)>> {
    let mount = places::DATA_MOUNT;
    // Kept by the kernel while the partition is mounted, so written each time.
    let limit = if gentle {
        format!("{GENTLE_MIB}m")
    } else {
        "0".to_string()
    };
    let _ = scrub("limit").args(["-a", "-l", &limit, mount]).status();
    let run = |verb: &str| -> Result<Option<i32>> {
        let mut child = scrub(verb)
            .args(["-B", mount])
            .spawn()
            .context(tr("btrfs could not check the disk"))?;
        if !wait_for(&mut child, gentle)? {
            return Ok(None);
        }
        Ok(Some(child.wait()?.code().unwrap_or(1)))
    };
    // 2: there is nothing to go on with, so the check begins again.
    let mut done = if resume { run("resume")? } else { Some(2) };
    if done == Some(2) {
        done = run("start")?;
    }
    if done.is_none() {
        return Ok(None);
    }
    // A scrub that went on after a stop says only its own part's errors on
    // its output; its status has them all.
    let out = Command::new("btrfs")
        .args(["scrub", "status", "-R", mount])
        .output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let (finished, left, healed) = parse_status(&text);
    if !finished && done == Some(1) && !text.contains("aborted") && !text.contains("interrupted") {
        bail!("{}", tr("btrfs could not check the disk"));
    }
    Ok(finished.then_some((left, healed)))
}

/// `edel backup check [--if-due]`: finds the damaged files and records them,
/// then has the backup disk heal them when it is plugged in.
pub fn check(if_due: bool) -> Result<()> {
    if !backup::is_root() {
        return Err(update::io_failure(
            io::Error::from(io::ErrorKind::PermissionDenied),
            tr("edel backup check"),
        ));
    }
    if !backup::protected() {
        if !if_due {
            println!("{}", damaged::not_checked());
        }
        return Ok(());
    }
    let mut state = State::read();
    if if_due && !(is_due(&state, jiff::Timestamp::now().as_second()) && on_mains(supplies())) {
        return Ok(());
    }
    let Some(_lock) = Lock::try_take(LOCK, "edel backup check")? else {
        backup::say(&update::holder_of(LOCK));
        return Ok(());
    };
    let resume = state.under_way();
    if !resume {
        state = State {
            format: FORMAT,
            started: now_name(),
            reading: false,
            ..state
        };
        write_state(&state)?;
    }
    backup::say(if resume {
        tr("going on with the check for damaged files")
    } else {
        tr("checking every file for damage")
    });
    let stopped = || {
        backup::say(tr(
            "the check stopped; it goes on by itself, on mains power",
        ));
        Ok(())
    };
    if !state.reading {
        let Some((places, healed)) = scrub_all(if_due, resume)? else {
            return stopped();
        };
        (state.places, state.healed) = (places, healed);
        state.reading = true;
        let _ = fs::remove_file(place_path());
        write_state(&state)?;
    }
    let found = if state.places == 0 {
        BTreeMap::new()
    } else {
        match read_files(Path::new(places::DATA_MOUNT), if_due, resume)? {
            Some(found) => found,
            None => return stopped(),
        }
    };
    write_lists(&found)?;
    state.files = found.values().map(|files| files.len() as u64).sum();
    state.finished = now_name();
    // A check shorter than a second has ended all the same.
    state.started.clone_from(&state.finished);
    state.reading = false;
    write_state(&state)?;
    if state.healed > 0 {
        backup::say(&trf(
            "{count} damaged places healed from their second copy",
            &[("count", &state.healed.to_string())],
        ));
    }
    if let Some(line) = state.line() {
        backup::say(&line);
    }
    if found
        .iter()
        .any(|(uid, files)| *uid != 0 && !files.is_empty())
    {
        // Its own lock is let go of first: the send takes the backup's.
        drop(_lock);
        crate::backup_disk::send(true)?;
    }
    Ok(())
}

/// After a send that could not read a file: finds the damaged files of the
/// homes and records them, so their owners are told which.
pub fn find_in_homes() -> Result<()> {
    let Some(_lock) = Lock::try_take(LOCK, "edel backup check")? else {
        return Ok(());
    };
    let homes = Path::new(places::DATA_MOUNT).join(datafs::HOMES_SUBVOLUME);
    let Some(mut found) = read_files(&homes, false, false)? else {
        return Ok(());
    };
    // What is known of the files outside the homes stays.
    found.entry(0).or_default().extend(
        damaged::of(0)
            .into_iter()
            .filter(|file| !file.path.starts_with(places::HOMES)),
    );
    write_lists(&found)?;
    recount()
}

/// Writes how many files are still damaged into the state.
fn recount() -> Result<()> {
    let mut state = State::read();
    state.format = FORMAT;
    state.files = lists().values().map(|files| files.len() as u64).sum();
    if state.finished.is_empty() && state.files > 0 {
        // Found by a send before the first check: there is something to say.
        state.finished = now_name();
        state.started.clone_from(&state.finished);
        state.places = state.places.max(state.files);
    }
    write_state(&state)
}

/// Why a damaged file was not healed.
enum Not {
    /// The backup disk has no copy of the version that is damaged.
    NoCopy,
    /// Somebody has it open; the next send tries again.
    InUse,
    /// The data partition is short of space.
    NoRoom,
}

/// Heals the damaged files of the homes from the points in `points_dir` of
/// the backup disk, `points` oldest first. Says how many, never which.
pub fn heal(points_dir: &Path, points: &[String]) {
    let (mut healed, mut no_copy, mut in_use, mut no_room) = (0u32, 0u32, 0u32, 0u32);
    for (uid, files) in lists() {
        if uid == 0 || files.is_empty() {
            continue;
        }
        let mut left = Vec::new();
        for file in files {
            match heal_one(&file, points_dir, points) {
                Ok(None) => healed += 1,
                Ok(Some(why)) => {
                    match why {
                        Not::NoCopy => no_copy += 1,
                        Not::InUse => in_use += 1,
                        Not::NoRoom => no_room += 1,
                    }
                    left.push(file);
                }
                Err(_) => {
                    no_copy += 1;
                    left.push(file);
                }
            }
        }
        if let Err(err) = write_list(uid, &left) {
            backup::warn(&format!("{err:#}"));
        }
    }
    if healed + no_copy + in_use + no_room == 0 {
        return;
    }
    if let Err(err) = recount() {
        backup::warn(&format!("{err:#}"));
    }
    for (count, words) in [
        (
            healed,
            tr("{count} damaged files are whole again, from the backup disk"),
        ),
        (
            no_copy,
            tr("{count} damaged files stay so, as the backup disk has no copy of the same version"),
        ),
        (
            in_use,
            tr("{count} damaged files are in use, so the next backup heals them"),
        ),
        (
            no_room,
            tr("{count} damaged files stay so, as this computer is short of space"),
        ),
    ] {
        if count > 0 {
            backup::say(&words.replace("{count}", &count.to_string()));
        }
    }
}

/// Reads `file` into `block` as far as it goes, from `at`; `None` for a
/// block the disk does not give.
fn block_at(file: &mut File, at: u64, block: &mut [u8]) -> io::Result<Option<usize>> {
    file.seek(SeekFrom::Start(at))?;
    let mut filled = 0;
    while filled < block.len() {
        match file.read(&mut block[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(err) if is_io_error(&err) => return Ok(None),
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => return Err(err),
        }
    }
    Ok(Some(filled))
}

/// Copies `from` into `to`, a block at a time; false when it cannot be read
/// to its end, is not `size` long, or differs where `damaged` still reads.
fn same_version(
    from: &mut File,
    damaged: Option<&mut File>,
    to: &mut File,
    size: u64,
) -> io::Result<bool> {
    let (mut good, mut bad) = (vec![0; BLOCK], vec![0; BLOCK]);
    let mut damaged = damaged;
    to.set_len(0)?;
    to.seek(SeekFrom::Start(0))?;
    let mut at = 0;
    while at < size {
        let Some(read) = block_at(from, at, &mut good)? else {
            return Ok(false);
        };
        if read == 0 {
            return Ok(false);
        }
        if let Some(damaged) = damaged.as_deref_mut() {
            if let Some(has) = block_at(damaged, at, &mut bad)? {
                if good[..read] != bad[..has] {
                    return Ok(false);
                }
            }
        }
        to.write_all(&good[..read])?;
        at += read as u64;
    }
    Ok(at == size)
}

/// Heals one file, or says why not.
fn heal_one(file: &Damaged, points_dir: &Path, points: &[String]) -> Result<Option<Not>> {
    let rel = file.path.strip_prefix(places::HOMES)?;
    let homes = Path::new(places::DATA_MOUNT).join(datafs::HOMES_SUBVOLUME);
    let (free, total) = datafs::space(Path::new(places::DATA_MOUNT));
    if backup::short_of_space(free.saturating_sub(file.size), total) {
        return Ok(Some(Not::NoRoom));
    }
    let mut damaged = open_beneath(&homes, rel, libc::O_RDONLY)?;
    if !file.is(&damaged.metadata()?) || has_capability(&damaged) {
        return Ok(Some(Not::NoCopy));
    }
    // Nobody's but root's, with no name, and gone if this is cut.
    let mut whole = OpenOptions::new()
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_TMPFILE)
        .open(places::DATA_DIR)?;
    // The memory may still hold what the disk lost: the newest copy there is.
    let mut found = same_version(&mut damaged, None, &mut whole, file.size)?;
    for point in points.iter().rev() {
        if found {
            break;
        }
        // Changed after the point, whatever its other times say: that copy is
        // an older version, and must not come back unasked.
        if point_time(point).is_none_or(|taken| file.ctime.0 >= taken) {
            continue;
        }
        let Ok(mut copy) = open_beneath(&points_dir.join(point), rel, libc::O_RDONLY) else {
            continue;
        };
        let meta = copy.metadata()?;
        if meta.len() == file.size && (meta.mtime(), meta.mtime_nsec()) == file.mtime {
            found = same_version(&mut copy, Some(&mut damaged), &mut whole, file.size)?;
        }
    }
    if !found {
        return Ok(Some(Not::NoCopy));
    }
    whole.sync_all()?;
    drop(damaged);
    put_in_place(file, &homes, rel, &whole)
}

/// Whether the file carries a capability, which a write takes from it.
fn has_capability(file: &File) -> bool {
    // SAFETY: with no buffer the call only says how long the value is.
    unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"security.capability".as_ptr(),
            std::ptr::null_mut(),
            0,
        ) > 0
    }
}

/// The whole copy takes the damaged file's place in one step: the file stays
/// the same one, with its owner, mode and links, and gets the copy's blocks.
/// A lease keeps everybody else from opening it meanwhile.
fn put_in_place(file: &Damaged, homes: &Path, rel: &Path, whole: &File) -> Result<Option<Not>> {
    let to = match open_beneath(homes, rel, libc::O_RDWR) {
        Err(err) if err.raw_os_error() == Some(libc::ETXTBSY) => return Ok(Some(Not::InUse)),
        opened => opened?,
    };
    let fd = to.as_raw_fd();
    // SAFETY: plain calls on descriptors that are open here. SIGIO, which
    // tells of someone waiting for the lease, would end the process.
    let held = unsafe {
        libc::signal(libc::SIGIO, libc::SIG_IGN);
        libc::fcntl(fd, libc::F_SETLEASE, libc::F_WRLCK) == 0
    };
    if !held {
        return Ok(Some(Not::InUse));
    }
    if !file.is(&to.metadata()?) {
        return Ok(Some(Not::NoCopy));
    }
    let range = libc::file_clone_range {
        src_fd: i64::from(whole.as_raw_fd()),
        src_offset: 0,
        src_length: 0,
        dest_offset: 0,
    };
    let times = [
        libc::timespec {
            tv_sec: 0,
            tv_nsec: libc::UTIME_OMIT,
        },
        libc::timespec {
            tv_sec: file.mtime.0 as _,
            tv_nsec: file.mtime.1 as _,
        },
    ];
    // SAFETY: `range` and `times` live across the calls, both descriptors
    // are open, and the lease goes with `to`.
    let done = unsafe {
        libc::ioctl(fd, libc::FICLONERANGE as _, &range) == 0
            && libc::futimens(fd, times.as_ptr()) == 0
    };
    if !done {
        return Err(io::Error::last_os_error().into());
    }
    to.sync_all()?;
    drop(to);
    match has_damage(homes, rel, &mut Aligned::new(), &mut |_| true)? {
        Some(false) => Ok(None),
        _ => bail!("{}", tr("the disk damaged the healed file again")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_due_after_a_month_or_when_one_was_stopped() {
        let now = 1_797_761_700;
        let mut state = State::default();
        assert!(is_due(&state, now), "never checked");
        state.finished = point_name(now - 29 * 24 * 3600);
        state.started = state.finished.clone();
        assert!(!is_due(&state, now));
        state.started = point_name(now - 3600);
        assert!(is_due(&state, now), "one was stopped");
        state.finished = point_name(now - 30 * 24 * 3600);
        state.started = state.finished.clone();
        assert!(is_due(&state, now));
    }

    #[test]
    fn a_machine_on_its_battery_is_not_on_mains() {
        let dir = std::env::temp_dir().join(format!("edel-mains-{}", std::process::id()));
        let supply = |name: &str, file: &str, text: &str| {
            fs::create_dir_all(dir.join(name)).unwrap();
            fs::write(dir.join(name).join(file), text).unwrap();
        };
        assert!(on_mains(&dir), "no battery");
        supply("BAT0", "type", "Battery\n");
        supply("AC", "type", "Mains\n");
        supply("AC", "online", "0\n");
        assert!(!on_mains(&dir));
        supply("AC", "online", "1\n");
        assert!(on_mains(&dir));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_scrub_is_judged_by_its_whole_status() {
        let text = "UUID:             7783652a\nScrub started:    Tue Dec 22 00:42:09 2026\nStatus:           finished\nDuration:         0:00:00\n\tcsum_errors: 2\n\tuncorrectable_errors: 2\n\tunverified_errors: 0\n\tcorrected_errors: 1\n";
        assert_eq!(parse_status(text), (true, 2, 1));
        assert_eq!(
            parse_status(&text.replace("finished", "aborted")),
            (false, 2, 1)
        );
        assert_eq!(parse_status("no stats available"), (false, 0, 0));
    }

    #[test]
    fn the_files_come_in_order_and_go_on_after_the_place_saved() {
        let dir = std::env::temp_dir().join(format!("edel-files-in-{}", std::process::id()));
        for file in ["a/x", "a.b", "c/1/y", "c/z", "skip/no"] {
            let path = dir.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        let list = |after: &str| {
            let mut seen = Vec::new();
            let after = if after.is_empty() {
                PathBuf::new()
            } else {
                dir.join(after)
            };
            files_in(&dir, &[dir.join("skip")], &after, &mut |path| {
                seen.push(path.strip_prefix(&dir).unwrap().display().to_string());
                true
            });
            seen
        };
        assert_eq!(list(""), ["a/x", "a.b", "c/1/y", "c/z"]);
        assert_eq!(list("a/x"), ["a.b", "c/1/y", "c/z"]);
        assert_eq!(list("c/1/y"), ["c/z"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_is_opened_through_a_link() {
        let dir = std::env::temp_dir().join(format!("edel-beneath-{}", std::process::id()));
        fs::create_dir_all(dir.join("in")).unwrap();
        fs::write(dir.join("in/a"), "").unwrap();
        std::os::unix::fs::symlink("in", dir.join("link")).unwrap();
        let open = |rel: &str| open_beneath(&dir, Path::new(rel), libc::O_RDONLY);
        assert!(open("in/a").is_ok());
        assert!(open("link/a").is_err());
        assert!(open("../in/a").is_err());
        assert!(open("in").is_err(), "a folder is no file");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_copy_is_the_same_version_only_when_all_that_reads_agrees() {
        let dir = std::env::temp_dir().join(format!("edel-version-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let make = |name: &str, bytes: &[u8]| {
            fs::write(dir.join(name), bytes).unwrap();
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(dir.join(name))
                .unwrap()
        };
        let long = vec![7u8; BLOCK + 10];
        let mut other = long.clone();
        other[BLOCK + 2] = 8;
        let (mut good, mut damaged) = (make("good", &long), make("damaged", &long));
        let (mut changed, mut to) = (make("changed", &other), make("to", b"old"));
        let size = long.len() as u64;
        assert!(same_version(&mut good, Some(&mut damaged), &mut to, size).unwrap());
        assert_eq!(fs::read(dir.join("to")).unwrap(), long);
        assert!(!same_version(&mut changed, Some(&mut damaged), &mut to, size).unwrap());
        assert!(!same_version(&mut good, None, &mut to, size + 1).unwrap());
        fs::remove_dir_all(&dir).unwrap();
    }
}

//! `edel boot mount-data`: the data partition, partition 4, which holds
//! what outlives every update (roadmap M1.2). The `edel-data` service runs
//! it in sysinit, before the boot runlevel writes to `/var`. On the first
//! boot of a disk image on a disk larger than itself, slot B is made at the
//! end of the disk, as big as slot A, and the partition grows up to it
//! (`boot.rs`); on a disk that already has slot B before it, it grows to
//! the end. Then `/etc` gets an overlay whose upper layer is on it
//! (M1.4), `/home` and `/var` are bound onto it (M1.3) and `/tmp` becomes a
//! tmpfs, so the slot itself stays read-only while updates and rollbacks
//! keep people's files, settings, logs and service state.

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, Result};

use edel::{addon_state, base, hardware, places};

use crate::boot::{ALIGN_SECTORS, DATA_PARTITION, slot_b_line};
use crate::grubenv::Slot;
use crate::update::{Disk, run};

const MOUNT_POINT: &str = edel::places::DATA_MOUNT;
/// Leave the partition alone when less than this lies after it, in
/// 512-byte sectors (2 MiB): sfdisk aligns to 1 MiB, and GPT keeps its
/// backup copy in the last sectors of the disk.
const GROW_SLACK_SECTORS: u64 = 4096;

/// Whether the partition at `start` with `size` sectors should grow when
/// the next partition, or the end of the disk, is at sector `limit`.
fn should_grow(limit: u64, start: u64, size: u64) -> bool {
    limit.saturating_sub(start + size) > GROW_SLACK_SECTORS
}

/// Where slot B of `slot` sectors goes on a disk of `disk_sectors`
/// sectors: at its end, before GPT's backup copy, aligned as `sfdisk`
/// aligns; `None` when it would overlap the data partition, which ends at
/// sector `data_end`.
fn slot_b_start(disk_sectors: u64, slot: u64, data_end: u64) -> Option<u64> {
    let start =
        disk_sectors.checked_sub(GROW_SLACK_SECTORS + slot)? / ALIGN_SECTORS * ALIGN_SECTORS;
    (start >= data_end).then_some(start)
}

/// The partitions of disk `name` the kernel knows: number, first sector
/// and size in sectors.
fn partitions(name: &str) -> Vec<(u32, u64, u64)> {
    let dir = Path::new("/sys/block").join(name);
    let mut parts = Vec::new();
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let number = fs::read_to_string(path.join("partition"))
            .ok()
            .and_then(|n| n.trim().parse().ok());
        if let (Some(number), Ok(start), Ok(size)) = (
            number,
            sectors(&path.join("start")),
            sectors(&path.join("size")),
        ) {
            parts.push((number, start, size));
        }
    }
    parts
}

/// The first sector after the data partition that another partition
/// starts on, else the end of the disk: what the data partition may grow
/// up to.
fn grow_limit(parts: &[(u32, u64, u64)], disk_sectors: u64, data_end: u64) -> u64 {
    parts
        .iter()
        .map(|&(_, start, _)| start)
        .filter(|&start| start >= data_end)
        .min()
        .unwrap_or(disk_sectors)
}

/// Makes slot B at the end of `disk` on a disk image's first boot, as big
/// as slot A, when the disk has room for it after the data partition.
fn make_slot_b(
    disk: &Path,
    parts: &[(u32, u64, u64)],
    disk_sectors: u64,
    data_end: u64,
) -> Result<()> {
    let slot = parts
        .iter()
        .find(|&&(n, _, _)| n == Slot::A.partition())
        .map(|&(_, _, size)| size)
        .context("this disk has no slot A")?;
    let Some(start) = slot_b_start(disk_sectors, slot, data_end) else {
        println!(
            "edel-data: this disk has no room for slot B, so it starts and keeps files but cannot update; write Edel OS to a stick or disk at least {} MiB bigger to update it",
            slot / ALIGN_SECTORS + 2
        );
        return Ok(());
    };
    println!("edel-data: making slot B at the end of the disk");
    sfdisk(disk, &["--relocate", "gpt-bak-std"], "")?;
    let b = Slot::B.partition().to_string();
    sfdisk(disk, &["-N", &b], &slot_b_line(start, slot)).context("could not make slot B")?;
    run(Command::new("partx").args(["--add", "--nr", &b]).arg(disk))
}

/// Changes `disk`'s partition table with `sfdisk ARGS`, giving it `input`.
/// The root is on this disk, so sfdisk must not reread it. Its standard
/// error is told only when it fails: on a stick's first start it warns in
/// red that the backup table is not at the end and that the disk is busy,
/// which is what these calls are for, and people see it over the start
/// screen (M8.97).
fn sfdisk(disk: &Path, args: &[&str], input: &str) -> Result<()> {
    let mut child = Command::new("sfdisk")
        .arg("--no-reread")
        .args(args)
        .arg(disk)
        .stdin(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start sfdisk")?;
    child
        .stdin
        .take()
        .context("no stdin")?
        .write_all(input.as_bytes())?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        anyhow::bail!(
            "sfdisk {} {}: {}: {}",
            args.join(" "),
            disk.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

fn sectors(path: &Path) -> Result<u64> {
    let text =
        fs::read_to_string(path).with_context(|| format!("could not read {}", path.display()))?;
    Ok(text.trim().parse()?)
}

pub(crate) fn is_mounted(dir: &str) -> Result<bool> {
    let mountinfo = fs::read_to_string("/proc/self/mountinfo")?;
    Ok(mountinfo
        .lines()
        .any(|l| l.split_whitespace().nth(4) == Some(dir)))
}

/// Moves GPT's backup copy to the new end of the disk, then lets the data
/// partition take all the space after it; partx tells the kernel about the
/// one partition that changed.
fn grow(disk: &Path) -> Result<()> {
    sfdisk(disk, &["--relocate", "gpt-bak-std"], "")?;
    sfdisk(disk, &["-N", &DATA_PARTITION.to_string()], ", +\n")
        .with_context(|| format!("could not grow partition {DATA_PARTITION}"))?;
    run(Command::new("partx")
        .args(["--update", "--nr", &DATA_PARTITION.to_string()])
        .arg(disk))
}

fn names(dir: &Path) -> Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("could not read {}", dir.display()))? {
        names.push(entry?.file_name().to_string_lossy().into_owned());
    }
    names.sort();
    Ok(names)
}

fn present(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

fn is_real_dir(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}

/// Entries of the slot's `/var` that the data partition lacks, as paths
/// relative to `/var`: top-level names, and names inside `lib` and `log`,
/// where packages add their own directories. Copying them before the bind
/// means an update that adds a directory under `/var` boots with it.
fn missing_var_entries(slot: &Path, data: &Path) -> Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    for name in names(slot)? {
        if !present(&data.join(&name)) {
            missing.push(PathBuf::from(&name));
        } else if (name == "lib" || name == "log") && is_real_dir(&slot.join(&name)) {
            for child in names(&slot.join(&name))? {
                if !present(&data.join(&name).join(&child)) {
                    missing.push(Path::new(&name).join(child));
                }
            }
        }
    }
    Ok(missing)
}

/// Lines of the slot's account file (`slot`) whose name, the first field,
/// is missing from the machine's copy (`machine`): users and groups a
/// newer slot adds, which the machine's own copy would otherwise hide.
/// Returns the machine's file with them appended, or `None` when nothing
/// is missing.
fn merge_accounts(slot: &str, machine: &str) -> Option<String> {
    let name = |line: &str| line.split(':').next().unwrap_or_default().to_string();
    // passwd (7 fields) and group (4) give the id in field 3; in shadow
    // (9) that field is a date.
    let id = |line: &str| {
        let fields: Vec<&str> = line.split(':').collect();
        matches!(fields.len(), 4 | 7)
            .then(|| fields[2])
            .filter(|f| !f.is_empty() && f.bytes().all(|b| b.is_ascii_digit()))
            .map(String::from)
    };
    let known: std::collections::HashSet<String> = machine.lines().map(name).collect();
    let taken: std::collections::HashSet<String> = machine.lines().filter_map(id).collect();
    let missing: Vec<&str> = slot
        .lines()
        .filter(|l| !l.is_empty() && !known.contains(&name(l)))
        .filter(|l| {
            // Builds pin every system account's id (account_ids.rs), so
            // a slot's new account has an id no build gave another; a
            // machine made before the pins, or an account made by hand,
            // may still hold it, and adding the line would make two
            // names share one id.
            let clash = id(l).is_some_and(|i| taken.contains(&i));
            if clash {
                eprintln!(
                    "warning: edel-data: not adding {:?}: its id is already used here",
                    name(l)
                );
            }
            !clash
        })
        .collect();
    if missing.is_empty() {
        return None;
    }
    let mut merged = machine.to_string();
    if !merged.is_empty() && !merged.ends_with('\n') {
        merged.push('\n');
    }
    for line in missing {
        merged.push_str(line);
        merged.push('\n');
    }
    Some(merged)
}

/// Replaces an account file through a new file and a rename in the same
/// directory, keeping its mode and owner (`shadow` stays 0640
/// root:shadow), so a power cut leaves the old or the new file.
fn replace_keeping_mode(path: &Path, text: &str) -> Result<()> {
    // Never more open than the file while written, as it holds password
    // hashes (`edel::files`).
    fs::metadata(path)?;
    Ok(edel::files::replace(path, text.as_bytes())?)
}

/// Mounts an overlay on `/etc`: the slot's `/etc` below, this machine's
/// changes above on `/data`, so the upper directory is exactly what this
/// machine changed (stateless /etc, ADR-006). Before that, adds the system
/// users and groups the slot has but the machine's copies lack.
fn overlay_etc() -> Result<()> {
    if is_mounted("/etc")? {
        return Ok(());
    }
    let data = Path::new(MOUNT_POINT);
    let (upper, work) = (data.join("etc/upper"), data.join("etc/work"));
    fs::create_dir_all(&upper)?;
    fs::create_dir_all(&work)?;
    for file in crate::addons::ACCOUNT_FILES {
        let file = file.strip_prefix("etc/").unwrap_or(file);
        let machine_path = upper.join(file);
        // The mounted add-ons' users and groups (M7.2a) join the slot's;
        // a machine without its own copy gets one, from the slot's.
        let addons = crate::addons::account_lines(file);
        // And the members they add to the slot's groups (M7.2b).
        let members = if file == "group" {
            crate::addons::member_lines()
        } else {
            String::new()
        };
        if (!addons.is_empty() || !members.is_empty()) && !machine_path.exists() {
            run(Command::new("cp")
                .arg("-a")
                .arg(Path::new("/etc").join(file))
                .arg(&machine_path))?;
        }
        let Ok(machine) = fs::read_to_string(&machine_path) else {
            continue;
        };
        let slot = fs::read_to_string(Path::new("/etc").join(file)).unwrap_or_default() + &addons;
        let merged = merge_accounts(&slot, &machine);
        let text = merged.as_deref().unwrap_or(&machine);
        if let Some(joined) = crate::addons::add_members(text, &members) {
            replace_keeping_mode(&machine_path, &joined)?;
            println!("edel-data: added the slot's and the add-ons' new entries to /etc/{file}");
        } else if let Some(merged) = merged {
            replace_keeping_mode(&machine_path, &merged)?;
            println!("edel-data: added the slot's new entries to /etc/{file}");
        }
    }
    let _ = Command::new("modprobe").arg("overlay").status();
    run(Command::new("mount")
        .args(["-t", "overlay", "overlay", "-o"])
        .arg(format!(
            "lowerdir=/etc,upperdir={},workdir={}",
            upper.display(),
            work.display()
        ))
        .arg("/etc"))
    .context("cannot mount the /etc overlay")?;
    println!("edel-data: /etc changes are kept on {MOUNT_POINT}");
    // OpenRC read the services before this layer was there, so a service
    // whose script the layer links in, an add-on's (M7.2a), or one added
    // in developer mode's layer (M7.1, which mounts before this), would
    // never start without this. It costs a moment, only at a boot with
    // such an add-on or with developer mode on.
    let developer_on =
        fs::read_to_string(places::DEVELOPER_NOW).is_ok_and(|now| now.trim() == "on");
    if crate::addons::has_services() || developer_on {
        if let Err(err) = run(&mut base::reread_services()) {
            eprintln!(
                "warning: edel-data: OpenRC could not read the services of the add-ons and developer mode again, so they may not start: {err:#}"
            );
        }
    }
    Ok(())
}

/// Developer mode's layer over `/usr` (ADR-007 level 3, M7.1): this
/// machine's changes above the slot's `/usr`, kept on `/data`, so OS files
/// can be edited and `apk add` works (the images are `/usr`-merged). A
/// reset asked for is done first, while nothing is mounted over the layer
/// or `/etc`. A start with no slot left with a try (`boot::SAFE_ARG` on
/// the command line) holds the layer back, and so does every start after
/// it until developer mode is reset or switched off, so a change that
/// stops the machine starting is never mounted again by itself. Seam
/// (ADR-007, M7.2a): add-ons become more lower directories of this one
/// mount, held back the same way.
fn developer_layer() -> Result<()> {
    let (layer, work) = (
        Path::new(places::DEVELOPER_LAYER),
        Path::new(places::DEVELOPER_WORK),
    );
    let held = Path::new(places::DEVELOPER_HELD);
    let reset = Path::new(places::DEVELOPER_RESET);
    if reset.exists() {
        for dir in [layer, work] {
            if dir.exists() {
                fs::remove_dir_all(dir)
                    .with_context(|| format!("cannot delete {}", dir.display()))?;
            }
        }
        // apk's list of wanted packages, so it is the slot's again.
        let world = Path::new(places::ETC_UPPER).join("apk/world");
        for mark in [held, &world, reset] {
            if mark.exists() {
                fs::remove_file(mark)?;
            }
        }
        println!("edel-data: deleted developer mode's changes under /usr, as reset asked");
    }
    if !Path::new(places::DEVELOPER_FLAG).exists() {
        // Switching off ends a hold.
        if held.exists() {
            fs::remove_file(held)?;
        }
        return Ok(());
    }
    let now = Path::new(places::DEVELOPER_NOW);
    fs::create_dir_all(places::RUN_DIR)?;
    let safe = is_safe_start(&fs::read_to_string("/proc/cmdline").unwrap_or_default());
    if safe || held.exists() {
        fs::create_dir_all(held.parent().unwrap_or(Path::new(MOUNT_POINT)))?;
        fs::write(held, "")?;
        fs::write(now, "held\n")?;
        let why = if safe {
            "this start is a safe one, as no slot had a try left"
        } else {
            "a start found no slot with a try left"
        };
        println!(
            "edel-data: developer mode's layer over /usr is held back, as {why}; switch developer mode off and on again, or reset it, to end this"
        );
        return Ok(());
    }
    // Mounted once a start: `/run` is new each start, and an add-ons'
    // overlay may already be on /usr below the layer.
    if fs::read_to_string(now).unwrap_or_default().trim() != "on" {
        fs::create_dir_all(layer)?;
        fs::create_dir_all(work)?;
        let _ = Command::new("modprobe").arg("overlay").status();
        run(Command::new("mount")
            .args(["-t", "overlay", "overlay", "-o"])
            .arg(format!(
                "lowerdir=/usr,upperdir={},workdir={}",
                layer.display(),
                work.display()
            ))
            .arg("/usr"))
        .context("cannot mount developer mode's layer over /usr")?;
    }
    fs::write(now, "on\n")?;
    println!(
        "edel-data: developer mode is on: /usr is writable, its changes kept on {MOUNT_POINT}"
    );
    Ok(())
}

/// Whether the kernel's command line marks a safe start (M7.1).
pub(crate) fn is_safe_start(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|word| word == crate::boot::SAFE_ARG)
}

/// Where developer mode stands (M7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Developer {
    Off,
    On,
    /// On, with its layer held back by the boot guard.
    Held,
    OnAfterRestart,
    OffAfterRestart,
    ResetAtRestart,
}

impl Developer {
    /// From whether the flag is there now, what this boot's
    /// `places::DEVELOPER_NOW` says and whether a reset waits.
    fn from(flag: bool, now: Option<&str>, reset: bool) -> Developer {
        match (flag, now.map(str::trim)) {
            _ if reset => Developer::ResetAtRestart,
            (true, Some("on")) => Developer::On,
            (true, Some("held")) => Developer::Held,
            (true, _) => Developer::OnAfterRestart,
            (false, Some(_)) => Developer::OffAfterRestart,
            (false, None) => Developer::Off,
        }
    }

    /// Where it stands on this machine.
    pub fn read() -> Developer {
        Developer::from(
            Path::new(edel::places::DEVELOPER_FLAG).exists(),
            fs::read_to_string(edel::places::DEVELOPER_NOW)
                .ok()
                .as_deref(),
            Path::new(edel::places::DEVELOPER_RESET).exists(),
        )
    }

    /// Its stable word in `edel status --toml`.
    pub fn word(self) -> &'static str {
        match self {
            Developer::Off => "off",
            Developer::On => "on",
            Developer::Held => "held",
            Developer::OnAfterRestart => "on-after-restart",
            Developer::OffAfterRestart => "off-after-restart",
            Developer::ResetAtRestart => "reset-at-restart",
        }
    }

    /// What `edel status` says of it; nothing while it is off and stays off.
    pub fn line(self) -> Option<&'static str> {
        match self {
            Developer::Off => None,
            Developer::On => Some("on"),
            Developer::Held => Some(
                "on, but its layer over /usr is held back since a start found no slot with a try left; switch it off and on again to keep its changes, or reset it with edel settings reset system.developer_mode",
            ),
            Developer::OnAfterRestart => Some("on after a restart"),
            Developer::OffAfterRestart => Some("off after a restart"),
            Developer::ResetAtRestart => {
                Some("its changes under /usr are deleted when the computer next starts")
            }
        }
    }
}

/// `/tmp` in memory: the root is read-only, and Alpine does not do this by
/// default.
fn tmp_on_tmpfs() -> Result<()> {
    if is_mounted("/tmp")? {
        return Ok(());
    }
    run(Command::new("mount").args([
        "-t",
        "tmpfs",
        "-o",
        "mode=1777,nosuid,nodev",
        "tmpfs",
        "/tmp",
    ]))
}

/// Tops up `/data/var` from the slot, then binds `/data/home` over `/home`
/// and `/data/var` over `/var`.
fn bind_home_and_var() -> Result<()> {
    let data = Path::new(MOUNT_POINT);
    // root's home is on the read-only slot too; its first copy on /data
    // starts from the slot's, private to root.
    if !data.join("root").exists() {
        fs::create_dir_all(data.join("root"))?;
        fs::set_permissions(data.join("root"), fs::Permissions::from_mode(0o700))?;
        run(Command::new("cp")
            .args(["-a", "/root/."])
            .arg(data.join("root")))?;
    }
    for dir in ["home", "var", "edel"] {
        fs::create_dir_all(data.join(dir))?;
    }
    if !is_mounted("/var")? {
        // The slot's /var, then what the mounted add-ons keep there
        // (M7.2a), wherever this machine lacks it; nothing of the
        // machine's is replaced. Entry by entry, as busybox's `cp -n`
        // skips a folder that exists without looking inside it.
        let sources = std::iter::once(PathBuf::from("/var")).chain(crate::addons::var_dirs());
        for source in sources {
            for rel in missing_var_entries(&source, &data.join("var"))? {
                let dest = data.join("var").join(&rel);
                run(Command::new("cp")
                    .arg("-a")
                    .arg(source.join(&rel))
                    .arg(dest.parent().unwrap_or(data)))?;
            }
        }
        // Flatpak hands apps the first fonts' cache folder that exists, and
        // this one would be stale after an update, so the slot's cache
        // (M6.2a) replaces it. It is only a cache: a failure is said, not
        // fatal.
        let old_cache = data
            .join("var")
            .join(edel::places::VAR_FONT_CACHE.trim_start_matches("/var/"));
        if Path::new(edel::places::FONT_CACHE_DIR).is_dir() && old_cache.is_dir() {
            match fs::remove_dir_all(&old_cache) {
                Ok(()) => println!(
                    "edel-data: took the old fonts' cache out of {}, as the slot carries its own",
                    edel::places::VAR_FONT_CACHE
                ),
                Err(err) => eprintln!(
                    "warning: edel-data: could not take the old fonts' cache out of {}: {err}",
                    edel::places::VAR_FONT_CACHE
                ),
            }
        }
    }
    for dir in ["/home", "/var", "/root"] {
        if !is_mounted(dir)? {
            let from = data.join(dir.trim_start_matches('/'));
            run(Command::new("mount").arg("--bind").arg(&from).arg(dir))?;
        }
    }
    println!("edel-data: /home, /var and /root are on {MOUNT_POINT}");
    Ok(())
}

/// Makes sure the node `dev` exists. Right after partx resized partition 4
/// its `/dev` node has been missing for seconds (CI, 2026-10-02: resize2fs
/// said "No such file or directory while opening /dev/vda4"), so this
/// waits a second, asks mdev to scan, waits two more and then makes the
/// node itself from the numbers sysfs gives, readable by root only.
fn ensure_node(dev: &Path) {
    for tick in 0..30 {
        if dev.exists() {
            return;
        }
        if tick == 10 {
            let _ = base::scan_devices().status();
        }
        sleep(Duration::from_millis(100));
    }
    let numbers = dev.file_name().and_then(|name| {
        fs::read_to_string(Path::new("/sys/class/block").join(name).join("dev")).ok()
    });
    if let Some((major, minor)) = numbers.as_deref().and_then(|n| n.trim().split_once(':')) {
        eprintln!("edel-data: {} was missing; making it", dev.display());
        let _ = Command::new("mknod")
            .args(["-m", "600"])
            .arg(dev)
            .args(["b", major, minor])
            .status();
    }
}

/// Grows the mounted file system on `dev` to fill its partition, online; it
/// does nothing when the file system already fills it, and every boot runs
/// it, so a growth that failed is finished on the next boot, and a disk
/// image's btrfs, cut to its files when built, fills its partition. It
/// tries three times, a second apart, each time after `ensure_node`, and
/// prints the tool's own error if all fail.
fn grow_file_system(kind: crate::datafs::Kind, dev: &Path) {
    let mut why = String::new();
    for attempt in 1..=3 {
        ensure_node(dev);
        match crate::datafs::grow_command(kind, dev, Path::new(MOUNT_POINT)).output() {
            Ok(out) if out.status.success() => return,
            Ok(out) => {
                why = String::from_utf8_lossy(&out.stderr)
                    .trim()
                    .replace('\n', "; ")
            }
            Err(err) => why = err.to_string(),
        }
        if attempt < 3 {
            sleep(Duration::from_secs(1));
        }
    }
    eprintln!("warning: could not grow the data file system: {why}");
}

/// The hardware packs (M7.11, ADR-012), after the add-ons are mounted: when
/// a mounted pack holds a device's firmware (`probe`), each device it
/// serves that has no driver is started again, since its driver may have
/// asked for the firmware before the pack came; then the packs this
/// machine's devices match and it has not chosen are written to
/// `places::PACKS_FILE` for `edel status`, Settings and shell-ui, as an
/// empty file when there are none. Never fails the boot.
fn hardware_packs(probe: bool) {
    let mounted = addon_state::mounted();
    let offered = addon_state::offered_features_in(Path::new(places::OFFERED_ADDONS_DIR));
    if probe {
        let patterns: Vec<String> = offered
            .iter()
            .filter(|(name, _)| mounted.contains(name))
            .flat_map(|(_, feature)| feature.hardware.clone())
            .collect();
        for line in hardware::start_again_at(Path::new(hardware::BUS), &patterns) {
            println!("edel-data: {line}");
        }
    }
    let devices = hardware::devices();
    let facts = addon_state::Facts::read();
    let packs =
        addon_state::unchosen_packs(&offered, &devices, |name| addon_state::state(name, &facts));
    let written = fs::create_dir_all(places::RUN_DIR)
        .and_then(|()| fs::write(places::PACKS_FILE, hardware::packs_text(&packs)));
    if let Err(err) = written {
        eprintln!(
            "warning: edel-data: could not write {}: {err}",
            places::PACKS_FILE
        );
    }
}

/// The keyboard of the machine's settings file, else of its first
/// person's own file, for the encrypted data's prompt (M8.2b).
fn follow_keyboard(device: &Path) {
    let machine = edel::settings::on_machine("region.keyboard");
    let person = || crate::machine::first_persons_keyboard();
    // No keyboard anywhere (no settings yet, as after a factory reset,
    // M8.38) leaves the header's map as it is, so a passphrase typed in
    // another layout still matches; a chosen `us` sets the US map.
    if let Some(keyboard) = machine.or_else(person) {
        crate::crypt::follow_keyboard(device, &keyboard);
    }
}

/// Mounts the data partition at `/data`, after making slot B and growing
/// it where a first start has room, unlocking it when it is encrypted and
/// erasing it when a factory reset asked; returns the partition when it is
/// encrypted, and whether it was erased.
fn mount_partition() -> Result<(Option<PathBuf>, bool)> {
    let disk = Disk::find()?;
    let dev = disk
        .device(DATA_PARTITION)
        .context("this disk has no data partition; it predates M1.2")?;
    let part = dev.file_name().unwrap_or_default();
    let sys = Path::new("/sys/class/block");
    let disk_sectors = sectors(&sys.join(&disk.name).join("size"))?;
    let start = sectors(&sys.join(part).join("start"))?;
    let size = sectors(&sys.join(part).join("size"))?;
    let disk_dev = Path::new("/dev").join(&disk.name);
    let mut parts = partitions(&disk.name);
    if !parts.iter().any(|&(n, _, _)| n == Slot::B.partition()) {
        // A disk without slot B still starts and keeps its files.
        if let Err(err) = make_slot_b(&disk_dev, &parts, disk_sectors, start + size) {
            eprintln!("warning: could not make slot B: {err:#}");
        }
        parts = partitions(&disk.name);
    }
    if should_grow(grow_limit(&parts, disk_sectors, start + size), start, size) {
        println!("edel-data: growing the data partition to fill the disk");
        // A data partition that cannot grow is still worth mounting.
        if let Err(err) = grow(&disk_dev) {
            eprintln!("warning: could not grow the data partition: {err:#}");
        }
    }
    ensure_node(&dev);
    // An encrypted data partition (M8.2) is unlocked first; it grew above
    // while still closed, so the opened device is already its full size.
    let encrypted = crate::crypt::is_luks(&dev).unwrap_or(false);
    let part_device = dev.clone();
    let dev = if encrypted {
        crate::crypt::unlock(&dev)?
    } else {
        dev
    };
    // btrfs since M8.81, ext4 on disks made before, which are never
    // converted (ADR-013).
    let kind = crate::datafs::kind(&dev)?;
    if kind == crate::datafs::Kind::Btrfs {
        // Loaded here, not by the initramfs: Alpine's init scans for btrfs
        // devices when the module is in modules=, and has no btrfs tool.
        let _ = Command::new("modprobe").arg("btrfs").status();
    }
    // Whether a factory reset erased the partition in this start (M8.82): a
    // point of the erased homes would be empty.
    let mut erased = false;
    if !is_mounted(MOUNT_POINT)? {
        run(Command::new("mount")
            .args(["-t", kind.name(), "-o", "noatime"])
            .arg(&dev)
            .arg(MOUNT_POINT))
        .with_context(|| format!("cannot mount {} at {MOUNT_POINT}", dev.display()))?;
        // A factory reset (M8.38) erases on a fresh mount only, before
        // anything below mounts or reads the partition.
        erased = crate::reset::erase_if_asked(Path::new(MOUNT_POINT));
    }
    grow_file_system(kind, &dev);
    if let Err(err) = crate::datafs::ensure_homes(kind, Path::new(MOUNT_POINT)) {
        eprintln!("warning: edel-data: could not make the homes' subvolume: {err:#}");
    }
    let _ = Command::new("df").args(["-m", MOUNT_POINT]).status();
    println!("edel-data: mounted {MOUNT_POINT}");
    if encrypted {
        println!(
            "edel-data: {MOUNT_POINT} is encrypted, on {}",
            dev.display()
        );
    }
    Ok((encrypted.then_some(part_device), erased))
}

/// Started from the ISO (M8.95), which has no data partition: `/data` is
/// in memory, so nothing is kept after a restart, and the add-on images on
/// the ISO are linked into it where the add-ons are looked for, so they
/// mount from the ISO as from a stick's data partition, never copied.
fn mount_memory() -> Result<()> {
    if !is_mounted(MOUNT_POINT)? {
        run(Command::new("mount")
            .args(["-t", "tmpfs", "-o", "mode=0755,noatime", "edel-data"])
            .arg(MOUNT_POINT))
        .with_context(|| format!("cannot mount memory at {MOUNT_POINT}"))?;
    }
    let os_release = fs::read_to_string("/usr/lib/os-release").unwrap_or_default();
    let version = crate::release::os_release_value(&os_release, "VERSION_ID").unwrap_or_default();
    let dir = crate::addons::version_dir(&version);
    fs::create_dir_all(&dir)?;
    let on_iso = Path::new(places::ISO_MOUNT).join(places::ISO_ADDONS);
    for entry in
        fs::read_dir(&on_iso).with_context(|| format!("cannot read {}", on_iso.display()))?
    {
        let entry = entry?;
        let link = dir.join(entry.file_name());
        if fs::symlink_metadata(&link).is_err() {
            std::os::unix::fs::symlink(entry.path(), &link)?;
        }
    }
    println!(
        "edel-data: started from the ISO, so {MOUNT_POINT} is in memory and nothing is kept after a restart"
    );
    Ok(())
}

/// `edel boot mount-data`: grows the data partition if the disk has room,
/// mounts it at `/data` (memory on the ISO, M8.95), grows its file system to
/// fill it, then mounts the add-ons and lays `/etc`, `/home`, `/var` and
/// `/tmp` over it.
pub fn mount_data() -> Result<()> {
    let (encrypted, erased) = if edel::install::from_iso() {
        mount_memory()?;
        (None, false)
    } else {
        mount_partition()?
    };
    // Each step runs even when one before it failed: a failed /etc overlay
    // must not also leave /home, /var and /tmp off /data.
    let mut first_error = None;
    // A safe start (M7.1) leaves the add-ons off as it does developer
    // mode's layer: they live on /data, which both slots share.
    let safe = is_safe_start(&fs::read_to_string("/proc/cmdline").unwrap_or_default());
    let addons = if safe {
        println!(
            "edel-data: add-ons are left off, as this start is a safe one: no slot had a try left"
        );
        Ok(())
    } else {
        crate::addons::mount_all()
    };
    for (step, result) in [
        ("add-ons", addons),
        // After the add-ons, so the layer goes over their overlay too.
        ("developer mode", developer_layer()),
        ("/etc", overlay_etc()),
        ("/home, /var and /root", bind_home_and_var()),
        ("/tmp", tmp_on_tmpfs()),
    ] {
        if let Err(err) = result {
            eprintln!("edel-data: {step}: {err:#}");
            first_error.get_or_insert(err);
        }
    }
    if let Some(device) = &encrypted {
        follow_keyboard(device);
    }
    // After /etc, so the rules' groups are known (M8.17c).
    crate::addons::take_device_rules();
    hardware_packs(!safe);
    // This device's identity key (M6.12): made once, at the first boot; a
    // failure is said and never stops the boot.
    match crate::device_key::ensure(
        Path::new(edel::places::DEVICE_KEY),
        Path::new(edel::places::DEVICE_KEY_PUB),
    ) {
        Ok(true) => println!(
            "edel-data: made this device's identity key, {}",
            edel::places::DEVICE_KEY_PUB
        ),
        Ok(false) => {}
        Err(err) => eprintln!("warning: could not make this device's identity key: {err:#}"),
    }
    // The start's point of your files' history (M8.82), last, as it runs in
    // its own process and does not hold the start up.
    if !erased {
        crate::restore_machine::at_start();
        crate::backup::at_start();
    }
    first_error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tops_up_only_what_the_data_partition_lacks() {
        let dir = std::env::temp_dir().join(format!("edel-var-top-up-{}", std::process::id()));
        let (slot, data) = (dir.join("slot"), dir.join("data"));
        for d in ["cache", "lib/apk", "lib/ci-new", "log/nginx", "empty"] {
            fs::create_dir_all(slot.join(d)).unwrap();
        }
        std::os::unix::fs::symlink("/run", slot.join("run")).unwrap();
        for d in ["cache", "lib/apk", "log"] {
            fs::create_dir_all(data.join(d)).unwrap();
        }
        fs::write(data.join("lib/apk/changed-by-the-machine"), "kept").unwrap();
        let missing = missing_var_entries(&slot, &data).unwrap();
        let missing: Vec<_> = missing.iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(missing, ["empty", "lib/ci-new", "log/nginx", "run"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn adds_users_a_newer_slot_brings() {
        let slot = "root:x:0:0::/root:/bin/sh\nsshd:x:22:22::/dev/null:/sbin/nologin\nnew:x:90:90::/:/sbin/nologin\n";
        let machine = "root:x:0:0::/root:/bin/sh\nsshd:x:22:22::/dev/null:/sbin/nologin\nali:x:1000:1000::/home/ali:/bin/sh";
        let merged = merge_accounts(slot, machine).unwrap();
        assert_eq!(merged, format!("{machine}\nnew:x:90:90::/:/sbin/nologin\n"));
        assert_eq!(merge_accounts(slot, &merged), None);
    }

    #[test]
    fn only_the_word_edel_safe_marks_a_safe_start() {
        assert!(is_safe_start("root=PARTUUID=x quiet edel.safe\n"));
        assert!(!is_safe_start("root=PARTUUID=x quiet edel.safer"));
        assert!(!is_safe_start("edel.tag=edel.safe"));
    }

    #[test]
    fn status_names_developer_mode_only_when_it_is_or_will_be_on() {
        assert_eq!(Developer::from(false, None, false).line(), None);
        assert_eq!(
            Developer::from(true, Some("on\n"), false).line(),
            Some("on")
        );
        let held = Developer::from(true, Some("held"), false).line().unwrap();
        assert!(held.starts_with("on, but"), "{held}");
        assert_eq!(
            Developer::from(true, None, false).line(),
            Some("on after a restart")
        );
        let off = Developer::from(false, Some("on"), false).line();
        assert_eq!(off, Some("off after a restart"));
        let reset = Developer::from(false, None, true).line().unwrap();
        assert!(reset.contains("deleted"), "{reset}");
    }

    #[test]
    fn slot_b_goes_at_the_end_when_the_disk_has_room() {
        // A 1024 MiB slot after a data partition ending at 3 GiB.
        let slot = 1024 * 2048;
        let data_end = 3 * 1024 * 2048;
        let disk = 8 * 1024 * 2048;
        let start = slot_b_start(disk, slot, data_end).unwrap();
        assert_eq!(start % 2048, 0);
        assert!(start + slot <= disk - 34 && start + slot + GROW_SLACK_SECTORS + 2048 > disk);
        // Exactly the image's size: no room, the data partition stays.
        assert_eq!(slot_b_start(data_end + 4096, slot, data_end), None);
        assert_eq!(slot_b_start(1000, slot, data_end), None);
        // The data partition then grows up to slot B, and no further.
        let parts = [
            (1, 2048, 131_072),
            (2, 133_120, slot),
            (4, 2_230_272, 4096),
            (3, start, slot),
        ];
        assert_eq!(grow_limit(&parts, disk, 2_230_272 + 4096), start);
        // An installed disk, slot B before the data: up to the end.
        let parts = [
            (2, 133_120, slot),
            (3, 133_120 + slot, slot),
            (4, 4_327_424, 4096),
        ];
        assert_eq!(grow_limit(&parts, disk, 4_327_424 + 4096), disk);
    }

    #[test]
    fn grows_only_when_the_disk_has_room() {
        // The image as built: the partition ends 1 MiB before the end.
        assert!(!should_grow(4_460_544, 4_327_424, 131_072 - 2048));
        assert!(!should_grow(4_460_544, 4_327_424, 131_072));
        // The same image on a disk 2 GiB larger.
        assert!(should_grow(4_460_544 + 4_194_304, 4_327_424, 131_072));
    }

    #[test]
    fn never_adds_an_account_whose_id_is_taken() {
        let machine = "root:x:0:0::/root:/bin/sh\nali:x:1000:1000::/home/ali:/bin/sh\nsshd:x:22:22::/dev/null:/sbin/nologin\n";
        let slot = "root:x:0:0::/root:/bin/sh\nsshd:x:22:22::/dev/null:/sbin/nologin\nnew:x:22:22::/:/sbin/nologin\nalso:x:23:23::/:/sbin/nologin\n";
        let merged = merge_accounts(slot, machine).unwrap();
        assert!(!merged.contains("new:x:22"));
        assert!(merged.ends_with("also:x:23:23::/:/sbin/nologin\n"));
        // shadow lines carry a date there, which many accounts share.
        let shadow = merge_accounts(
            "a:*:19000:0:99999:7:::\nb:!:19000:0:99999:7:::\n",
            "a:*:19000:0:99999:7:::\n",
        );
        assert_eq!(
            shadow.unwrap(),
            "a:*:19000:0:99999:7:::\nb:!:19000:0:99999:7:::\n"
        );
    }
}

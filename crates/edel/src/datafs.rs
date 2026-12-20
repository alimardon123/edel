//! The data partition's file system (ADR-013, M8.81): ext4 by default, as
//! every image and every disk installed before, and btrfs when the install's
//! switch Protect your files is on, which gives every block a checksum and
//! lets `edel backup` keep snapshots of the homes. A disk is never
//! converted. The kind is read from the partition's own superblock, so
//! nothing records it twice.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The subvolume, at the top of a btrfs data partition, that holds the
/// homes `/home` is bound to: the one part of `/data` history keeps.
pub const HOMES_SUBVOLUME: &str = "home";

/// The kinds of data partition a machine can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Protect your files, since M8.81.
    Btrfs,
    /// The default, and every disk made before M8.81.
    Ext4,
}

impl Kind {
    /// The name `mount -t` knows it by.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Btrfs => "btrfs",
            Kind::Ext4 => "ext4",
        }
    }
}

/// Where btrfs keeps its first superblock, and its magic inside it.
const BTRFS_SUPER: u64 = 0x1_0000;
const BTRFS_MAGIC_AT: usize = 0x40;
const BTRFS_MAGIC: &[u8] = b"_BHRfS_M";
/// ext4's superblock is at 1024 and its magic, 0xEF53, at 0x38 in it.
const EXT4_MAGIC_AT: usize = 1024 + 0x38;

/// The kind of the file system whose first 0x10048 bytes, or as many as
/// it has, are `head`.
fn kind_of(head: &[u8]) -> Option<Kind> {
    let btrfs = BTRFS_SUPER as usize + BTRFS_MAGIC_AT;
    if head.get(btrfs..btrfs + BTRFS_MAGIC.len()) == Some(BTRFS_MAGIC) {
        return Some(Kind::Btrfs);
    }
    if head.get(EXT4_MAGIC_AT..EXT4_MAGIC_AT + 2) == Some(&[0x53, 0xEF][..]) {
        return Some(Kind::Ext4);
    }
    None
}

/// The kind of the file system on `dev`, an unlocked device or an image.
pub fn kind(dev: &Path) -> Result<Kind> {
    let mut file = File::open(dev).with_context(|| format!("cannot read {}", dev.display()))?;
    let mut head = vec![0u8; BTRFS_SUPER as usize + BTRFS_MAGIC_AT + BTRFS_MAGIC.len()];
    let mut read = 0;
    while read < head.len() {
        match file.read(&mut head[read..])? {
            0 => break,
            n => read += n,
        }
    }
    head.truncate(read);
    kind_of(&head).with_context(|| {
        format!(
            "{} holds neither btrfs nor ext4; it is not a data partition",
            dev.display()
        )
    })
}

/// The data partition's kind when the install's switch Protect your files
/// is left as it starts: ext4 while
/// [`edel::install::PROTECTS_FILES_BY_DEFAULT`] is off, as Alimardon chose
/// on 2026-12-19, "maybe we can keep it as a default later".
pub const DEFAULT: Kind = if edel::install::PROTECTS_FILES_BY_DEFAULT {
    Kind::Btrfs
} else {
    Kind::Ext4
};

/// The kind an install makes: btrfs with Protect your files, else
/// [`DEFAULT`].
pub fn chosen(protect_files: bool) -> Kind {
    if protect_files { Kind::Btrfs } else { DEFAULT }
}

/// The command that makes a data partition of `kind` on `dev`, labelled
/// `label`; a btrfs one gets its [`HOMES_SUBVOLUME`] at the first mount
/// (`ensure_homes`).
pub fn mkfs(kind: Kind, dev: &Path, label: &str) -> Command {
    let mut cmd = match kind {
        Kind::Btrfs => {
            let mut cmd = Command::new("mkfs.btrfs");
            cmd.args(["-q", "-f"]);
            cmd
        }
        Kind::Ext4 => {
            let mut cmd = Command::new("mkfs.ext4");
            cmd.arg("-q");
            cmd
        }
    };
    cmd.arg("-L").arg(label).arg(dev);
    cmd
}

/// Makes [`HOMES_SUBVOLUME`] at the top of the btrfs data partition mounted
/// at `mount` when it is missing, as on a disk `edel install` formatted;
/// an ext4 data partition gets a plain folder, as before.
pub fn ensure_homes(kind: Kind, mount: &Path) -> Result<()> {
    let homes = mount.join(HOMES_SUBVOLUME);
    if homes.exists() {
        return Ok(());
    }
    match kind {
        Kind::Ext4 => std::fs::create_dir_all(&homes)?,
        Kind::Btrfs => crate::update::run(
            Command::new("btrfs")
                .args(["-q", "subvolume", "create"])
                .arg(&homes),
        )?,
    }
    Ok(())
}

/// The command that grows the file system on `dev`, mounted at `mount`,
/// to fill its partition; it does nothing when it already does.
pub fn grow_command(kind: Kind, dev: &Path, mount: &Path) -> Command {
    match kind {
        Kind::Btrfs => {
            let mut cmd = Command::new("btrfs");
            cmd.args(["-q", "filesystem", "resize", "max"]).arg(mount);
            cmd
        }
        Kind::Ext4 => {
            let mut cmd = Command::new("resize2fs");
            cmd.arg(dev);
            cmd
        }
    }
}

/// The subvolumes under `inside`, a folder of the btrfs file system whose
/// top is mounted at `mount`, deepest first, from `btrfs subvolume list`'s
/// `output`, so each can be deleted before the one holding it.
fn subvolumes_under(output: &str, mount: &Path, inside: &Path) -> Vec<PathBuf> {
    let Ok(rel) = inside.strip_prefix(mount) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = output
        .lines()
        .filter_map(|line| line.split_once(" path ").map(|(_, path)| Path::new(path)))
        .filter(|path| path.starts_with(rel) && *path != rel)
        .map(|path| mount.join(path))
        .collect();
    found.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    found
}

/// The subvolumes under `inside` on the btrfs file system whose top is
/// mounted at `mount`, deepest first (see [`subvolumes_under`]), listed by
/// `btrfs subvolume list`.
pub fn subvolumes_in(mount: &Path, inside: &Path) -> Result<Vec<PathBuf>> {
    let out = Command::new("btrfs")
        .args(["subvolume", "list"])
        .arg(mount)
        .output()
        .context("cannot run btrfs")?;
    if !out.status.success() {
        bail!(
            "btrfs subvolume list: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(subvolumes_under(
        &String::from_utf8_lossy(&out.stdout),
        mount,
        inside,
    ))
}

/// Deletes the btrfs subvolume at `path`, snapshots too, which no `rm`
/// empties as they are read-only (ADR-013). The space comes back when the
/// file system commits it (`btrfs subvolume sync`).
pub fn delete_subvolume(path: &Path) -> Result<()> {
    crate::update::run(
        Command::new("btrfs")
            .args(["-q", "subvolume", "delete"])
            .arg(path),
    )
}

/// Deletes every subvolume under `inside` on the btrfs file system whose
/// top is mounted at `mount`, snapshots too, which no `rm` can empty as
/// they are read-only. A factory reset calls it on its trash (M8.38), so a
/// sold machine keeps none of the last owner's history.
pub fn delete_subvolumes_under(mount: &Path, inside: &Path) -> Result<()> {
    for sub in subvolumes_in(mount, inside)? {
        delete_subvolume(&sub)?;
    }
    Ok(())
}

/// Whether the data partition mounted at `mount` is btrfs, as Protect your
/// files makes it (ADR-013): read from `/proc/mounts`.
pub fn is_protected(mount: &Path) -> bool {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    mounted_kind(&mounts, mount) == Some(Kind::Btrfs)
}

/// The free and the total bytes of the file system mounted at `mount`, as
/// `statvfs` counts them; `(0, 0)` when it cannot be read. statvfs, not a
/// btrfs command: btrfs's own figure is free data space less a reserve,
/// and zero when metadata is nearly full, which the space rule must not
/// read as a full disk (M8.82).
pub fn space(mount: &Path) -> (u64, u64) {
    let Ok(path) = std::ffi::CString::new(mount.as_os_str().as_encoded_bytes()) else {
        return (0, 0);
    };
    // SAFETY: statvfs writes into the zeroed struct it is given and reads
    // only the path, which lives across the call.
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return (0, 0);
    }
    let unit = stats.f_frsize as u64;
    (stats.f_bavail as u64 * unit, stats.f_blocks as u64 * unit)
}

/// The kind of the file system mounted at `mount`, from `/proc/mounts`'s
/// text `mounts`.
pub fn mounted_kind(mounts: &str, mount: &Path) -> Option<Kind> {
    mounts.lines().find_map(|line| {
        let mut fields = line.split_whitespace();
        let (_, at, fs) = (fields.next()?, fields.next()?, fields.next()?);
        (Path::new(at) == mount).then_some(())?;
        match fs {
            "btrfs" => Some(Kind::Btrfs),
            "ext4" => Some(Kind::Ext4),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};

    use super::*;

    /// Writes `bytes` at `offset`, as a superblock sits at its place.
    fn at(file: &mut File, offset: u64, bytes: &[u8]) {
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(bytes).unwrap();
    }

    fn image(name: &str) -> (PathBuf, File) {
        let path = std::env::temp_dir().join(format!("edel-datafs-{}-{name}", std::process::id()));
        let file = File::create(&path).unwrap();
        file.set_len(0x2_0000).unwrap();
        (path, file)
    }

    #[test]
    fn reads_the_kind_from_the_superblock() {
        let (btrfs, mut f) = image("btrfs");
        at(&mut f, BTRFS_SUPER + BTRFS_MAGIC_AT as u64, BTRFS_MAGIC);
        assert_eq!(kind(&btrfs).unwrap(), Kind::Btrfs);
        let (ext4, mut f) = image("ext4");
        at(&mut f, EXT4_MAGIC_AT as u64, &[0x53, 0xEF]);
        assert_eq!(kind(&ext4).unwrap(), Kind::Ext4);
        let (none, _) = image("none");
        assert!(kind(&none).is_err());
        for p in [btrfs, ext4, none] {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn a_short_device_is_no_btrfs() {
        assert_eq!(kind_of(&[0u8; 2048]), None);
        let mut ext4 = vec![0u8; 2048];
        ext4[EXT4_MAGIC_AT] = 0x53;
        ext4[EXT4_MAGIC_AT + 1] = 0xEF;
        assert_eq!(kind_of(&ext4), Some(Kind::Ext4));
    }

    #[test]
    fn finds_the_subvolumes_in_a_folder_deepest_first() {
        let list = "ID 256 gen 9 top level 5 path home\n\
                    ID 257 gen 9 top level 5 path .edel-erasing/0/home\n\
                    ID 258 gen 9 top level 5 path .edel-erasing/0/history/2026-12-19T10\n\
                    ID 259 gen 9 top level 257 path .edel-erasing/0/home/ci/box\n";
        let mount = Path::new("/data");
        let found = subvolumes_under(list, mount, &mount.join(".edel-erasing"));
        assert_eq!(found[0], Path::new("/data/.edel-erasing/0/home/ci/box"));
        assert_eq!(found.len(), 3);
        assert!(!found.contains(&PathBuf::from("/data/home")));
        assert!(subvolumes_under(list, mount, Path::new("/elsewhere")).is_empty());
    }

    #[test]
    fn makes_ext4_unless_files_are_protected() {
        assert_eq!(chosen(false), Kind::Ext4);
        assert_eq!(chosen(true), Kind::Btrfs);
        let args = |c: Command| -> Vec<String> {
            c.get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let btrfs = mkfs(Kind::Btrfs, Path::new("/dev/mapper/d"), "edel-data");
        assert_eq!(btrfs.get_program(), "mkfs.btrfs");
        assert_eq!(
            args(btrfs),
            ["-q", "-f", "-L", "edel-data", "/dev/mapper/d"]
        );
        let ext4 = mkfs(Kind::Ext4, Path::new("/dev/sda4"), "edel-data");
        assert_eq!(args(ext4), ["-q", "-L", "edel-data", "/dev/sda4"]);
    }

    #[test]
    fn reads_the_mounted_kind() {
        let mounts = "/dev/mapper/edel-data /data btrfs rw,noatime 0 0\n/dev/vda2 / ext4 ro 0 0\n";
        assert_eq!(mounted_kind(mounts, Path::new("/data")), Some(Kind::Btrfs));
        assert_eq!(mounted_kind(mounts, Path::new("/")), Some(Kind::Ext4));
        assert_eq!(mounted_kind(mounts, Path::new("/home")), None);
    }
}

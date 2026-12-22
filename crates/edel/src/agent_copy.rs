//! The copy an AI agent app works on (roadmap M8.89, part b). The person
//! allows an app one folder of their home, `~/REL`, and the app sees its
//! own copy instead, kept at `~/.var/app/APP/REL`, where Flatpak's
//! `persistent=REL` maps the sandbox's `~/REL` (ADR-014: an agent is a
//! guest with limits). `copy` makes the copy, `changes` lists what the app
//! changed in it, `accept` puts those changes in `~/REL` except the files
//! the person has changed meanwhile, and `discard` throws them away.
//!
//! The baseline, what `~/REL` held when the copy was made, is a TOML file
//! in the person's state folder, outside the app's sandbox, so the app
//! cannot change it. Everything runs as the person, never as root. Links
//! are copied as links and never followed out of the folder: the app may
//! write anything in `~/.var/app/APP`, a link in the place of a folder
//! included, and may do it while we work, so each folder on the way is
//! opened without following a link and held open (`Folder`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use edel::app_permissions::{self, FOLDER};
use edel::apps::is_flatpak_id;
use edel::exit::{Coded, REFUSED};
use edel::files;
use edel::i18n::{tr, trf};
use edel::places;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::release::to_hex;

/// The baseline file's format; every file edel writes has one.
const FORMAT: u32 = 1;
/// Btrfs's and XFS's `FICLONE` ioctl: a copy-on-write copy of a file.
const FICLONE: u32 = 0x4004_9409;
/// Where an app keeps its data in the home folder, as Flatpak does.
pub(crate) const APPS_IN_HOME: &str = ".var/app";
/// The folder under the person's state folder that holds the baselines.
const AGENTS_DIR: &str = "agents";
/// How much of a file is read to tell a text file from a binary one.
const TEXT_HEAD: u64 = 8192;

/// What `~/REL` held when the copy was made: the folder's setting and each
/// file's hash, or `link:` and the hash of a link's target.
#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Baseline {
    format: u32,
    folder: String,
    #[serde(default)]
    files: BTreeMap<String, String>,
}

/// How the app changed a path in its copy since the baseline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Changed,
    Added,
    Removed,
}

impl Kind {
    /// The word `changes` prints before the path.
    fn word(self) -> &'static str {
        match self {
            Kind::Changed => "changed",
            Kind::Added => "added",
            Kind::Removed => "removed",
        }
    }
}

/// One path the app changed; `yours` when `~/REL` no longer holds what the
/// baseline says, because the person changed it meanwhile.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Change {
    path: String,
    kind: Kind,
    yours: bool,
}

/// A folder held open, so that nobody can put a link in its place while we
/// work in it.
struct Folder(File);

impl Folder {
    /// Opens the folder at `path`; a link there is refused, not followed.
    fn open(path: &Path) -> io::Result<Self> {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
            .open(path)
            .map(Self)
    }

    /// The path that names this very folder, wherever it is moved. It has
    /// our process's number rather than `self`, so `diff` can read it too.
    fn path(&self) -> PathBuf {
        PathBuf::from(format!(
            "/proc/{}/fd/{}",
            std::process::id(),
            self.0.as_raw_fd()
        ))
    }

    /// The folder `rel` below this one, each folder on the way opened from
    /// the one above it; with `make`, the missing ones are made.
    fn down(self, rel: &Path, make: bool) -> io::Result<Self> {
        let mut at = self;
        for part in rel.components() {
            let Component::Normal(name) = part else {
                return Err(io::ErrorKind::InvalidInput.into());
            };
            let next = at.path().join(name);
            if make {
                match fs::create_dir(&next) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
                    _ => {}
                }
            }
            at = Self::open(&next)?;
        }
        Ok(at)
    }

    /// The folder that holds `rel` below `root`, and `rel`'s own path in it.
    fn of(root: &Path, rel: &Path, make: bool) -> io::Result<(Self, PathBuf)> {
        let above = rel.parent().unwrap_or(Path::new(""));
        let name = rel.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = Self::open(root)?.down(above, make)?;
        let path = folder.path().join(name);
        Ok((folder, path))
    }
}

/// Opens a file to read it; a link is refused, and a pipe does not wait.
fn open_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// The places one app's copy uses. `folder` is the setting, such as
/// `~/REL`, and `rel` the same without `~/`. `copy` lies in `_held`, the
/// folder of the app's own that holds it.
struct Place {
    id: String,
    folder: String,
    rel: String,
    original: PathBuf,
    copy: PathBuf,
    baseline: PathBuf,
    _held: Folder,
}

/// The refusal `app_update` also gives: the person may not do this.
pub(crate) fn refused(words: String) -> anyhow::Error {
    anyhow::Error::new(Coded::new(REFUSED, format!("{}: {words}", tr("refused"))))
}

/// Refuses an id that is not a Flatpak app id.
pub(crate) fn check_app(id: &str) -> Result<()> {
    if !is_flatpak_id(id) {
        bail!(refused(trf(
            "{app} is not an app id; write one such as org.mozilla.firefox, as edel settings get apps.installed shows them",
            &[("app", id)]
        )));
    }
    Ok(())
}

/// The folder the settings give `id`, when it is one `folder_ok` accepts.
/// Read leniently, as the other readers of the permissions are.
fn folder_of(id: &str) -> Option<String> {
    let read = |path: Option<PathBuf>| {
        path.map(|p| places::found(&p))
            .and_then(|p| fs::read_to_string(p).ok())
    };
    let machine = fs::read_to_string(places::found(&places::machine_settings())).ok();
    let person = read(places::person_settings());
    app_permissions::choices_between(machine.as_deref(), person.as_deref())
        .get(FOLDER)
        .and_then(|table| table.get(id))
        .filter(|folder| app_permissions::folder_ok(folder))
        .cloned()
}

/// The person's home folder, from `HOME`, where the copies and the
/// agents' proposals live.
pub(crate) fn home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .context(tr("HOME is not set, so edel cannot find the folder"))
}

/// Where `id`'s copy of the person's folder lives, read from the
/// environment and the settings. None when the app has no folder.
fn place(id: &str) -> Result<Option<Place>> {
    let Some(folder) = folder_of(id) else {
        return Ok(None);
    };
    let rel = folder["~/".len()..].trim_end_matches('/').to_string();
    let home = home()?;
    let state = places::person_state_dir()
        .context(tr("HOME is not set, so edel cannot keep its record"))?;
    place_in(&home, &state, id, rel).map(Some)
}

/// [`place`] for a home and a state folder. The way to the copy is made
/// when it is missing, and refused when the app put a link on it.
fn place_in(home: &Path, state: &Path, id: &str, rel: String) -> Result<Place> {
    let own = home.join(APPS_IN_HOME).join(id);
    fs::create_dir_all(&own)?;
    let (held, copy) = Folder::of(&own, Path::new(&rel), true).map_err(|_| {
        refused(trf(
            "{path} is not in the agent's own folder; nothing was read",
            &[("path", &own.join(&rel).display().to_string())],
        ))
    })?;
    Ok(Place {
        id: id.to_string(),
        folder: format!("~/{rel}"),
        original: home.join(&rel),
        copy,
        baseline: state.join(AGENTS_DIR).join(format!("{id}.toml")),
        _held: held,
        rel,
    })
}

/// Reads a baseline, when it is there and of this format.
fn read_baseline_file(path: &Path) -> Option<Baseline> {
    let text = fs::read_to_string(path).ok()?;
    let base: Baseline = toml::from_str(&text).ok()?;
    (base.format == FORMAT).then_some(base)
}

/// Writes a baseline whole, so a cut write leaves the old one or the new.
fn write_baseline(path: &Path, base: &Baseline) -> Result<()> {
    let text = toml::to_string(base).context(tr("could not write the copy's record"))?;
    files::replace(path, text.as_bytes()).with_context(|| {
        trf(
            "could not write {path}",
            &[("path", &path.display().to_string())],
        )
    })
}

/// The baseline of `place`'s copy, when the copy exists and is of the
/// folder the settings give now.
fn current(place: &Place) -> Option<Baseline> {
    let copy_is_dir = fs::symlink_metadata(&place.copy).is_ok_and(|m| m.is_dir());
    read_baseline_file(&place.baseline).filter(|b| b.folder == place.folder && copy_is_dir)
}

/// The hex SHA-256 of `bytes`.
pub(crate) fn digest(bytes: &[u8]) -> String {
    to_hex(Sha256::digest(bytes).as_slice())
}

/// The hex SHA-256 of a file's content, read in pieces.
fn hash_file(path: &Path) -> io::Result<String> {
    let mut file = open_file(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        let read = file.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        hasher.update(&chunk[..read]);
    }
    Ok(to_hex(hasher.finalize().as_slice()))
}

/// Every file, link and folder-free path under `root`, with `/` separators:
/// a file's hash, or `link:` and the hash of a link's target. Sockets,
/// fifos and devices are skipped, and a folder is never followed.
pub(crate) fn manifest(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    walk(root, "", &mut out)?;
    Ok(out)
}

/// The recursive part of [`manifest`]; `under` is the folder's path so far.
fn walk(dir: &Path, under: &str, out: &mut BTreeMap<String, String>) -> Result<()> {
    let held = Folder::open(dir);
    let listed = held
        .as_ref()
        .map_err(|e| io::Error::from(e.kind()))
        .and_then(|held| fs::read_dir(held.path()))
        .with_context(|| {
            trf(
                "could not read {path}",
                &[("path", &dir.display().to_string())],
            )
        })?;
    for entry in listed {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            bail!(tr("a file name is not text, so edel cannot copy it"));
        };
        let rel = if under.is_empty() {
            name.to_string()
        } else {
            format!("{under}/{name}")
        };
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        let kind = meta.file_type();
        if kind.is_dir() {
            walk(&path, &rel, out)?;
        } else if kind.is_symlink() {
            let target = fs::read_link(&path)?;
            out.insert(
                rel,
                format!("link:{}", digest(target.as_os_str().as_bytes())),
            );
        } else if kind.is_file() {
            out.insert(rel, hash_file(&path)?);
        }
    }
    Ok(())
}

/// What the app changed: the copy against the baseline, each path once,
/// sorted. `original` is `~/REL` now, for the `yours` mark.
fn changes_between(
    base: &BTreeMap<String, String>,
    copy: &BTreeMap<String, String>,
    original: &BTreeMap<String, String>,
) -> Vec<Change> {
    let paths: BTreeSet<&str> = base.keys().chain(copy.keys()).map(String::as_str).collect();
    let mut out = Vec::new();
    for path in paths {
        let kind = match (base.get(path), copy.get(path)) {
            (Some(was), Some(now)) if was != now => Kind::Changed,
            (None, Some(_)) => Kind::Added,
            (Some(_), None) => Kind::Removed,
            _ => continue,
        };
        out.push(Change {
            path: path.to_string(),
            kind,
            yours: original.get(path) != base.get(path),
        });
    }
    out
}

/// Whether the file at `path` is a text file: no NUL in its first bytes.
fn is_text(path: &Path) -> bool {
    let mut head = Vec::new();
    open_file(path)
        .and_then(|f| f.take(TEXT_HEAD).read_to_end(&mut head))
        .is_ok()
        && !head.contains(&0)
}

/// The side of a diff for `path`: the file when it is a text file, the
/// empty device when there is no file, nothing for a link or a binary.
fn diff_side(path: &Path) -> Option<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() && is_text(path) => Some(path.to_path_buf()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(PathBuf::from("/dev/null")),
        _ => None,
    }
}

/// Prints `diff -u` of the original and the copy of one changed or added
/// file, its output passed through.
fn show_diff(place: &Place, change: &Change) -> Result<()> {
    let rel = Path::new(&change.path);
    // A folder that is not in the original yet leaves that side empty.
    let ours = Folder::of(&place.original, rel, false).ok();
    let (_held, theirs) = Folder::of(&place.copy, rel, false)?;
    let (Some(original), Some(copy)) = (
        ours.as_ref()
            .map_or(Some(PathBuf::from("/dev/null")), |(_, path)| {
                diff_side(path)
            }),
        diff_side(&theirs),
    ) else {
        return Ok(());
    };
    let out = Command::new("diff")
        .arg("-u")
        .args(["-L", &format!("{}/{}", place.folder, change.path)])
        .args([
            "-L",
            &format!("{}: {}/{}", place.id, place.folder, change.path),
        ])
        .arg(&original)
        .arg(&copy)
        .output()
        .context(tr("could not run diff"))?;
    print!("{}", String::from_utf8_lossy(&out.stdout));
    if !matches!(out.status.code(), Some(0 | 1)) {
        eprint!("{}", String::from_utf8_lossy(&out.stderr));
    }
    Ok(())
}

/// Asks the file system for a copy-on-write copy of `src` as `dst`; false
/// when it cannot, and `dst` then needs a plain copy.
fn reflink(src: &File, dst: &File) -> bool {
    // SAFETY: FICLONE reads the source descriptor it is given and changes
    // only the destination; both files stay open for the whole call.
    unsafe { libc::ioctl(dst.as_raw_fd(), FICLONE as _, src.as_raw_fd()) == 0 }
}

/// Copies one regular file, a reflink where the file system has one, and
/// keeps its permissions.
fn copy_file(from: &Path, to: &Path, meta: &fs::Metadata) -> Result<()> {
    let mut src = open_file(from)?;
    let mut dst = OpenOptions::new().write(true).create_new(true).open(to)?;
    if !reflink(&src, &dst) {
        io::copy(&mut src, &mut dst)?;
    }
    fs::set_permissions(to, meta.permissions())?;
    Ok(())
}

/// Copies the folder `from` to `to`, which must not exist. Links are made
/// as links, and each folder takes its permissions after its files.
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let meta = fs::symlink_metadata(&src)?;
        let kind = meta.file_type();
        if kind.is_dir() {
            copy_tree(&src, &dst)?;
        } else if kind.is_symlink() {
            symlink(fs::read_link(&src)?, &dst)?;
        } else if kind.is_file() {
            copy_file(&src, &dst, &meta)?;
        }
    }
    fs::set_permissions(to, fs::symlink_metadata(from)?.permissions())?;
    Ok(())
}

/// Removes a file, a link or a folder tree, and nothing when none is there.
/// A link is removed, never followed.
fn remove_path(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Makes the copy of `original` at `copy` and writes the baseline, unless
/// the baseline already holds a copy of the same `folder`. Returns whether
/// a copy was made.
fn copy_once(original: &Path, copy: &Path, baseline: &Path, folder: &str) -> Result<bool> {
    if read_baseline_file(baseline).is_some_and(|b| b.folder == folder) {
        return Ok(false);
    }
    match fs::symlink_metadata(original) {
        Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
            bail!(refused(trf(
                "{folder} is a link or not a folder, so no app can work on it",
                &[("folder", folder)]
            )));
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir_all(original)?,
        Err(e) => return Err(e.into()),
    }
    let files = manifest(original)?;
    remove_path(copy)?;
    copy_tree(original, copy)?;
    write_baseline(
        baseline,
        &Baseline {
            format: FORMAT,
            folder: folder.to_string(),
            files,
        },
    )?;
    Ok(true)
}

/// Puts `source` (a file or a link in the copy) at `target` in the person's
/// folder: written beside it, then renamed over it.
fn put(source: &Path, target: &Path) -> Result<()> {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let temp = target.with_file_name(format!(".{name}.edel-tmp-{}", std::process::id()));
    remove_path(&temp)?;
    let meta = fs::symlink_metadata(source)?;
    let written = if meta.file_type().is_symlink() {
        symlink(fs::read_link(source)?, &temp).map_err(anyhow::Error::from)
    } else {
        copy_file(source, &temp, &meta)
    }
    .and_then(|()| fs::rename(&temp, target).map_err(anyhow::Error::from));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }
    written
}

/// Puts each change the person has not changed meanwhile in `~/REL`, and
/// records it in the baseline, which is saved after each path. Returns the
/// paths put in place.
fn accept_changes(
    place: &Place,
    base: &mut Baseline,
    copied: &BTreeMap<String, String>,
    list: &[Change],
) -> Result<Vec<String>> {
    let mut accepted = Vec::new();
    for change in list.iter().filter(|c| !c.yours) {
        let rel = Path::new(&change.path);
        match change.kind {
            Kind::Removed => match Folder::of(&place.original, rel, false) {
                Ok((_held, target)) => remove_path(&target)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            },
            Kind::Changed | Kind::Added => {
                let (_from, source) = Folder::of(&place.copy, rel, false)?;
                let (_to, target) = Folder::of(&place.original, rel, true)?;
                put(&source, &target)?;
            }
        }
        match (change.kind, copied.get(&change.path)) {
            (Kind::Removed, _) => {
                base.files.remove(&change.path);
            }
            (_, Some(now)) => {
                base.files.insert(change.path.clone(), now.clone());
            }
            (_, None) => {}
        }
        write_baseline(&place.baseline, base)?;
        accepted.push(change.path.clone());
    }
    Ok(accepted)
}

/// Prints the `you changed ... meanwhile` line for each change left alone.
fn print_yours(place: &Place, list: &[Change]) {
    for change in list.iter().filter(|c| c.yours) {
        println!(
            "{}",
            trf(
                "you changed {path} meanwhile, so it stays as it is",
                &[("path", &format!("{}/{}", place.rel, change.path))],
            )
        );
    }
}

/// Says that `id` has no folder the settings give it, so no copy.
fn no_folder(id: &str) {
    println!(
        "{}",
        trf(
            "{app} works on no folder of your home, so it has no copy",
            &[("app", id)]
        )
    );
}

/// Says that `place` has no copy yet.
fn no_copy(place: &Place) {
    println!(
        "{}",
        trf(
            "{app} has no copy of {folder}; edel app copy {app} makes one",
            &[("app", &place.id), ("folder", &place.folder)],
        )
    );
}

/// `edel app copy APP`: makes the copy of the folder the settings give
/// the app, unless the baseline already holds one of that folder.
pub(crate) fn copy(id: &str) -> Result<()> {
    crate::refuse_root()?;
    check_app(id)?;
    let Some(place) = place(id)? else {
        return Ok(());
    };
    if copy_once(&place.original, &place.copy, &place.baseline, &place.folder)? {
        println!(
            "{}",
            trf(
                "edel app copy: {app} works on a copy of {folder}",
                &[("app", id), ("folder", &place.folder)],
            )
        );
    }
    Ok(())
}

/// `edel app changes APP [--diff]`: what the app changed in its copy since
/// the baseline, and with `diff` the diffs of the text files.
pub(crate) fn changes(id: &str, diff: bool) -> Result<()> {
    crate::refuse_root()?;
    check_app(id)?;
    let Some(place) = place(id)? else {
        no_folder(id);
        return Ok(());
    };
    let Some(base) = current(&place) else {
        no_copy(&place);
        return Ok(());
    };
    let copied = manifest(&place.copy)?;
    let original = manifest(&place.original)?;
    let list = changes_between(&base.files, &copied, &original);
    if list.is_empty() {
        println!(
            "{}",
            trf(
                "{app} changed nothing in {folder}",
                &[("app", id), ("folder", &place.folder)],
            )
        );
        return Ok(());
    }
    for change in &list {
        println!("{} {}/{}", change.kind.word(), place.rel, change.path);
    }
    print_yours(&place, &list);
    if diff {
        for change in list.iter().filter(|c| c.kind != Kind::Removed) {
            show_diff(&place, change)?;
        }
    }
    Ok(())
}

/// `edel app accept APP`: puts the app's changes in `~/REL`, except those
/// the person has changed meanwhile, which are named and refused.
pub(crate) fn accept(id: &str) -> Result<()> {
    crate::refuse_root()?;
    check_app(id)?;
    let Some(place) = place(id)? else {
        no_folder(id);
        return Ok(());
    };
    let Some(mut base) = current(&place) else {
        no_copy(&place);
        return Ok(());
    };
    let copied = manifest(&place.copy)?;
    let original = manifest(&place.original)?;
    let list = changes_between(&base.files, &copied, &original);
    if list.is_empty() {
        println!(
            "{}",
            trf(
                "{app} changed nothing in {folder}",
                &[("app", id), ("folder", &place.folder)],
            )
        );
        return Ok(());
    }
    let accepted = accept_changes(&place, &mut base, &copied, &list)?;
    for path in &accepted {
        println!("accepted {}/{}", place.rel, path);
    }
    let left = list.iter().filter(|c| c.yours).count();
    if left == 0 {
        return Ok(());
    }
    print_yours(&place, &list);
    bail!(refused(trf(
        "{count} change(s) were not put in {folder}, as you changed those files meanwhile",
        &[("count", &left.to_string()), ("folder", &place.folder)],
    )));
}

/// Throws the app's copy and baseline away and makes a fresh copy of the
/// folder; `~/REL` itself is never touched.
fn discard_in(place: &Place) -> Result<()> {
    remove_path(&place.baseline)?;
    remove_path(&place.copy)?;
    copy_once(&place.original, &place.copy, &place.baseline, &place.folder)?;
    Ok(())
}

/// `edel app discard APP`: the app's changes to `~/REL` are gone, and it
/// works on a fresh copy.
pub(crate) fn discard(id: &str) -> Result<()> {
    crate::refuse_root()?;
    check_app(id)?;
    let Some(place) = place(id)? else {
        no_folder(id);
        return Ok(());
    };
    discard_in(&place)?;
    println!(
        "{}",
        trf(
            "edel app discard: {app}'s changes to {folder} are gone; it works on a fresh copy",
            &[("app", id), ("folder", &place.folder)],
        )
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A scratch folder for one test, named after the test and the process,
    /// made empty here and removed when the test ends, even on a failure.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("edel-agent-copy-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// The place of an app `APP` with folder `REL` under this folder.
        fn place(&self) -> Place {
            self.place_of("REL").unwrap()
        }

        /// [`Scratch::place`] for the folder `rel`.
        fn place_of(&self, rel: &str) -> Result<Place> {
            place_in(
                &self.0.join("home"),
                &self.0.join("state"),
                "org.edel.Agent",
                rel.to_string(),
            )
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The original folder with one file and one nested file.
    fn seed(place: &Place) {
        fs::create_dir_all(place.original.join("dir")).unwrap();
        fs::write(place.original.join("a.txt"), "one").unwrap();
        fs::write(place.original.join("dir/b.txt"), "bee").unwrap();
    }

    /// The changes the app made in the copy now, as (path, kind, yours).
    fn listed(place: &Place) -> Vec<(String, Kind, bool)> {
        let base = read_baseline_file(&place.baseline).unwrap();
        changes_between(
            &base.files,
            &manifest(&place.copy).unwrap(),
            &manifest(&place.original).unwrap(),
        )
        .into_iter()
        .map(|c| (c.path, c.kind, c.yours))
        .collect()
    }

    /// The app's edit, add and removal in the copy.
    fn agent_edits(place: &Place) {
        fs::write(place.copy.join("a.txt"), "two").unwrap();
        fs::write(place.copy.join("new.txt"), "fresh").unwrap();
        fs::remove_file(place.copy.join("dir/b.txt")).unwrap();
    }

    #[test]
    fn a_fresh_copy_shows_no_changes() {
        let scratch = Scratch::new("fresh");
        let place = scratch.place();
        seed(&place);
        assert!(copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap());
        assert!(listed(&place).is_empty());
        // The baseline is there now, so a second copy makes nothing.
        assert!(!copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap());
    }

    #[test]
    fn an_edit_an_add_and_a_removal_show_in_the_copy() {
        let scratch = Scratch::new("edits");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        agent_edits(&place);
        assert_eq!(
            listed(&place),
            vec![
                ("a.txt".to_string(), Kind::Changed, false),
                ("dir/b.txt".to_string(), Kind::Removed, false),
                ("new.txt".to_string(), Kind::Added, false),
            ]
        );
    }

    #[test]
    fn accept_puts_the_changes_in_place_and_then_none_are_left() {
        let scratch = Scratch::new("accept");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        agent_edits(&place);
        let mut base = read_baseline_file(&place.baseline).unwrap();
        let copied = manifest(&place.copy).unwrap();
        let list = listed(&place)
            .into_iter()
            .map(|(path, kind, yours)| Change { path, kind, yours })
            .collect::<Vec<_>>();
        let accepted = accept_changes(&place, &mut base, &copied, &list).unwrap();
        assert_eq!(accepted.len(), 3);
        assert_eq!(
            fs::read_to_string(place.original.join("a.txt")).unwrap(),
            "two"
        );
        assert_eq!(
            fs::read_to_string(place.original.join("new.txt")).unwrap(),
            "fresh"
        );
        assert!(!place.original.join("dir/b.txt").exists());
        assert!(listed(&place).is_empty());
    }

    #[test]
    fn a_file_the_person_changed_meanwhile_is_refused_and_the_rest_accepted() {
        let scratch = Scratch::new("meanwhile");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        agent_edits(&place);
        fs::write(place.original.join("a.txt"), "mine").unwrap();
        let mut base = read_baseline_file(&place.baseline).unwrap();
        let copied = manifest(&place.copy).unwrap();
        let list = listed(&place)
            .into_iter()
            .map(|(path, kind, yours)| Change { path, kind, yours })
            .collect::<Vec<_>>();
        assert!(list.iter().any(|c| c.path == "a.txt" && c.yours));
        let accepted = accept_changes(&place, &mut base, &copied, &list).unwrap();
        assert_eq!(
            accepted,
            vec!["dir/b.txt".to_string(), "new.txt".to_string()]
        );
        assert_eq!(
            fs::read_to_string(place.original.join("a.txt")).unwrap(),
            "mine"
        );
        assert_eq!(
            listed(&place),
            vec![("a.txt".to_string(), Kind::Changed, true)]
        );
    }

    #[test]
    fn discard_leaves_the_original_as_it_was_and_the_copy_equal_to_it() {
        let scratch = Scratch::new("discard");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        agent_edits(&place);
        discard_in(&place).unwrap();
        assert_eq!(
            fs::read_to_string(place.original.join("a.txt")).unwrap(),
            "one"
        );
        assert!(!place.original.join("new.txt").exists());
        assert_eq!(
            fs::read_to_string(place.original.join("dir/b.txt")).unwrap(),
            "bee"
        );
        assert_eq!(
            manifest(&place.copy).unwrap(),
            manifest(&place.original).unwrap()
        );
        assert!(listed(&place).is_empty());
    }

    #[test]
    fn a_link_pointing_outside_is_copied_as_a_link_and_never_followed() {
        let scratch = Scratch::new("link");
        let place = scratch.place();
        seed(&place);
        let outside = scratch.0.join("outside.txt");
        fs::write(&outside, "secret").unwrap();
        symlink(&outside, place.original.join("link")).unwrap();
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        let made = place.copy.join("link");
        assert!(
            fs::symlink_metadata(&made)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(fs::read_link(&made).unwrap(), outside);
        let files = manifest(&place.original).unwrap();
        assert!(files["link"].starts_with("link:"));
        assert!(!files.contains_key("outside.txt"));
        assert!(listed(&place).is_empty());
    }

    #[test]
    fn a_link_the_app_put_on_the_way_to_its_copy_is_refused() {
        let scratch = Scratch::new("way");
        let place = scratch.place_of("Work/app").unwrap();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        // The app points Work at the person's home, whose app folder a
        // discard would then remove.
        let home = scratch.0.join("home");
        fs::create_dir_all(home.join("app")).unwrap();
        fs::write(home.join("app/mine.txt"), "mine").unwrap();
        let work = home.join(".var/app/org.edel.Agent/Work");
        fs::rename(&work, work.with_file_name("moved")).unwrap();
        symlink(&home, &work).unwrap();
        assert!(scratch.place_of("Work/app").is_err());
        // Put there after we opened the folder, it changes nothing either.
        discard_in(&place).unwrap();
        assert_eq!(
            fs::read_to_string(home.join("app/mine.txt")).unwrap(),
            "mine"
        );
    }

    #[test]
    fn a_link_in_the_place_of_the_copy_is_never_read() {
        let scratch = Scratch::new("root-link");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        let keys = scratch.0.join("home/.ssh");
        fs::create_dir_all(&keys).unwrap();
        fs::write(keys.join("id"), "secret").unwrap();
        fs::remove_dir_all(&place.copy).unwrap();
        symlink(&keys, &place.copy).unwrap();
        assert!(current(&place).is_none());
        assert!(manifest(&place.copy).is_err());
        discard_in(&place).unwrap();
        assert_eq!(fs::read_to_string(keys.join("id")).unwrap(), "secret");
        assert!(listed(&place).is_empty());
    }

    #[test]
    fn accept_never_writes_through_a_link_in_the_persons_folder() {
        let scratch = Scratch::new("target-link");
        let place = scratch.place();
        seed(&place);
        copy_once(&place.original, &place.copy, &place.baseline, &place.folder).unwrap();
        let outside = scratch.0.join("home/outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, place.original.join("later")).unwrap();
        fs::create_dir_all(place.copy.join("later")).unwrap();
        fs::write(place.copy.join("later/x"), "agent").unwrap();
        let mut base = read_baseline_file(&place.baseline).unwrap();
        let copied = manifest(&place.copy).unwrap();
        let list = vec![Change {
            path: "later/x".to_string(),
            kind: Kind::Added,
            yours: false,
        }];
        assert!(accept_changes(&place, &mut base, &copied, &list).is_err());
        assert!(!outside.join("x").exists());
    }
}

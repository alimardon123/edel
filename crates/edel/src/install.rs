//! The install plan (roadmap M2.4): what `edel install` erases and what it
//! writes, built once and shown three ways (ADR-008): `--plan` prints
//! it, a terminal run shows it before the person types the disk's name,
//! and a run with neither a terminal nor `--yes` prints it and exits 3.
//! Settings' installer page shows the same plan (M6.6a), so it lives in the
//! library.

use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::battery_care;
use crate::i18n::{n_, tr, trf};
use crate::settings;

const MIB: u64 = 1024 * 1024;
/// The EFI system partition, as `boot.rs` lays it out.
pub const ESP_MIB: u64 = 64;
/// The smallest data partition worth installing with.
pub const MIN_DATA_MIB: u64 = 256;
/// Each slot of an installed machine, whatever the medium it was installed
/// from: a machine installed from a preview must take every later update,
/// so slots are sized for the base's growth, not today's (roadmap M3.3b,
/// `docs/FORMATS.md`).
pub const SLOT_MIB: u64 = 4096;

/// A partition already on the target disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    /// Kernel name, such as `sda1`
    pub name: String,
    /// The file system's label, if it has one
    pub label: Option<String>,
    /// The file system's type as blkid names it, such as `ntfs`
    pub fs: Option<String>,
    pub bytes: u64,
}

/// The target disk as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    /// Kernel name, such as `sda`
    pub name: String,
    pub model: Option<String>,
    pub bytes: u64,
    pub partitions: Vec<Partition>,
}

/// What `edel install` will do to one disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub disk: Disk,
    /// Each slot's size, `SLOT_MIB`
    pub slot_mib: u64,
    /// The settings file the new machine starts with
    pub system_file: String,
    /// Whether the data partition is encrypted (M8.2)
    pub encrypted: bool,
    /// Whether Protect your files is on: the data partition is btrfs,
    /// with checksums and a history of the homes (M8.81, ADR-013)
    pub protected: bool,
    /// The release the online install downloads into slot A (M8.17b);
    /// none copies this system
    pub release: Option<String>,
}

impl Plan {
    /// The data partition fills the rest, less 1 MiB in front and 1 MiB
    /// for the backup partition table at the end.
    pub fn data_mib(&self) -> u64 {
        (self.disk.bytes / MIB).saturating_sub(1 + ESP_MIB + 2 * self.slot_mib + 1)
    }

    /// Refuses a disk too small for two slots and some data.
    pub fn check(&self) -> Result<()> {
        if self.data_mib() < MIN_DATA_MIB {
            let need = 2 + ESP_MIB + 2 * self.slot_mib + MIN_DATA_MIB;
            bail!(
                "{}",
                trf(
                    "/dev/{disk} has {has}, and Edel OS needs at least {needs}; use a larger disk",
                    &[
                        ("disk", &self.disk.name),
                        ("has", &size(self.disk.bytes)),
                        ("needs", &size(need * MIB))
                    ]
                )
            );
        }
        Ok(())
    }
}

/// Decimal sizes, as disks are sold: `2 TB`, `420 GB`, `3.2 GB`,
/// `512 MB`.
pub fn size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 999.5 {
        format!("{} TB", (gb / 100.0).round() / 10.0)
    } else if gb >= 10.0 {
        format!("{gb:.0} GB")
    } else if gb >= 1.0 {
        format!("{gb:.1} GB")
    } else {
        format!("{:.0} MB", bytes as f64 / 1e6)
    }
}

/// `ntfs` as people know it: `NTFS`.
fn fs_name(fs: &str) -> String {
    match fs {
        "vfat" => "FAT".into(),
        "ntfs" | "exfat" | "btrfs" | "xfs" | "zfs_member" => {
            fs.trim_end_matches("_member").to_uppercase()
        }
        "crypto_LUKS" => "encrypted".into(),
        "swap" => "swap".into(),
        other => other.to_string(),
    }
}

impl Partition {
    /// `Windows (NTFS, 420 GB)`, for a person who knows no kernel names.
    pub fn said(&self) -> String {
        let label = self.label.as_deref().unwrap_or(tr("no name"));
        match &self.fs {
            Some(fs) => format!("{label} ({}, {})", fs_name(fs), size(self.bytes)),
            None => format!("{label} ({})", size(self.bytes)),
        }
    }
}

impl fmt::Display for Partition {
    /// `sda3: Windows (NTFS, 420 GB)`
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = self.label.as_deref().unwrap_or(tr("no name"));
        match &self.fs {
            Some(fs) => write!(
                f,
                "{}",
                trf(
                    "{name}: {label} ({fs}, {size})",
                    &[
                        ("name", &self.name),
                        ("label", label),
                        ("fs", &fs_name(fs)),
                        ("size", &size(self.bytes))
                    ]
                )
            ),
            None => write!(
                f,
                "{}",
                trf(
                    "{name}: {label} (no file system, {size})",
                    &[
                        ("name", &self.name),
                        ("label", label),
                        ("size", &size(self.bytes))
                    ]
                )
            ),
        }
    }
}

impl fmt::Display for Plan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let disk = &self.disk;
        let model = disk.model.as_deref().unwrap_or(tr("no model name"));
        writeln!(
            f,
            "{}",
            trf(
                "Install Edel OS on /dev/{disk} ({model}, {size})",
                &[
                    ("disk", &disk.name),
                    ("model", model),
                    ("size", &size(disk.bytes))
                ]
            )
        )?;
        if disk.partitions.is_empty() {
            writeln!(f, "{}", tr("The disk has no partitions."))?;
        } else {
            writeln!(f, "{}", tr("This erases everything on it:"))?;
            for partition in &disk.partitions {
                writeln!(f, "  {partition}")?;
            }
        }
        writeln!(f, "{}", tr("and writes:"))?;
        writeln!(
            f,
            "{}",
            trf(
                "  1: start-up files, {size}",
                &[("size", &size(ESP_MIB * MIB))]
            )
        )?;
        let slot = size(self.slot_mib * MIB);
        let line = match &self.release {
            Some(version) => trf(
                "  2: Edel OS {version}, {size}, downloaded and checked",
                &[("version", version), ("size", &slot)],
            ),
            None => trf(
                "  2: Edel OS, {size}, a copy of this system",
                &[("size", &slot)],
            ),
        };
        writeln!(f, "{line}")?;
        writeln!(
            f,
            "{}",
            trf(
                "  3: room for the next update, {size}, empty until then",
                &[("size", &size(self.slot_mib * MIB))]
            )
        )?;
        // The answers' file is ours, so only a file the person named is
        // shown.
        let answers = self.system_file == crate::places::INSTALL_ANSWERS;
        let data = match (self.encrypted, answers) {
            (true, true) => {
                n_("  4: your files and settings, {size}, encrypted, with your answers")
            }
            (false, true) => n_("  4: your files and settings, {size}, with your answers"),
            (true, false) => n_("  4: your files and settings, {size}, encrypted, from {file}"),
            (false, false) => n_("  4: your files and settings, {size}, from {file}"),
        };
        writeln!(
            f,
            "{}",
            trf(
                data,
                &[
                    ("size", &size(self.data_mib() * MIB)),
                    ("file", &self.system_file)
                ]
            )
        )?;
        if self.protected {
            writeln!(
                f,
                "{}",
                tr("     with checksums against damage and a history of your files")
            )?;
        }
        Ok(())
    }
}

/// Text a disk reports about itself (a label, a model), as it is shown
/// before an install erases the disk: trimmed, with every control character
/// a `?`, so a crafted name cannot move the cursor or hide a line of the
/// plan (the security audit of 2026-12-19); `None` when nothing is left.
pub fn shown(raw: &str) -> Option<String> {
    let text: String = raw
        .trim()
        .chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect();
    Some(text).filter(|t| !t.is_empty())
}

/// Reads busybox or util-linux `blkid DEVICE` output: `LABEL` and `TYPE`.
pub fn parse_blkid(line: &str) -> (Option<String>, Option<String>) {
    let field = |name: &str| {
        let start = line.find(&format!(" {name}=\""))? + name.len() + 3;
        let len = line[start..].find('"')?;
        shown(&line[start..start + len])
    };
    (field("LABEL"), field("TYPE"))
}

/// One question the installer asks (roadmap M6.6a, M6.6b): the same list,
/// in the same order, on a terminal (`edel install` without `--settings`)
/// and on Settings' installer page, so the two never ask differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Question {
    /// What the answer is: a settings file key, or `user`, `password` and
    /// `disk`, which are no key of the file
    pub key: &'static str,
    /// The question as people read it
    pub title: &'static str,
    /// Under More options: asked only when the person asks for them, with
    /// a suggestion already filled in
    pub more: bool,
}

/// The installer's questions, in the order they are asked. A key the
/// release does not act on yet (`settings::KEYS`' `supported`, such as
/// `system.profiles` before its step) is left out by [`asked`], so the
/// file never holds a key `edel settings check` refuses.
pub const QUESTIONS: &[Question] = &[
    Question {
        key: "region.language",
        title: n_("Language"),
        more: false,
    },
    Question {
        key: "region.keyboard",
        title: n_("Keyboard"),
        more: false,
    },
    Question {
        key: "user",
        title: n_("Your username"),
        more: false,
    },
    Question {
        key: "password",
        title: n_("Your password"),
        more: false,
    },
    Question {
        key: "disk",
        title: n_("Disk to install on"),
        more: false,
    },
    Question {
        key: "region.timezone",
        title: n_("Time zone"),
        more: false,
    },
    Question {
        key: "network.hostname",
        title: n_("Computer name"),
        more: true,
    },
    Question {
        key: "layout.preset",
        title: n_("Layout"),
        more: true,
    },
    Question {
        key: "system.profiles",
        title: n_("Profile"),
        more: true,
    },
];

/// The questions this release asks: those that are no key, and the keys
/// it acts on.
pub fn asked() -> Vec<&'static Question> {
    QUESTIONS
        .iter()
        .filter(|q| {
            !q.key.contains('.')
                || settings::KEYS
                    .iter()
                    .any(|k| k.path == q.key && k.supported)
        })
        .collect()
}

/// The answers, each `None` while it is not given. The password is never
/// here: it goes from the question to its hash, and the hash to the new
/// machine's first boot, never into the settings file (ADR-006).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answers {
    pub language: Option<String>,
    pub keyboard: Option<String>,
    pub user: Option<String>,
    /// An ssh key instead of a password, for a vm or a server
    pub ssh_key: Option<String>,
    pub timezone: Option<String>,
    pub hostname: Option<String>,
    pub preset: Option<String>,
    /// One profile (M7.6), or [`NO_PROFILE`]
    pub profile: Option<String>,
}

/// The profile answer for none: the machine names no profile.
pub const NO_PROFILE: &str = "none";

/// The preset a new machine has when the file names none.
const DEFAULT_PRESET: &str = "classic";

impl Answers {
    /// The new machine's settings file: only what was answered, and never
    /// a value that applies anyway (ADR-008: writers never write a
    /// default), so the Classic preset is left out. The one person is an
    /// administrator. Checked by `settings::check` before it is returned.
    pub fn settings_text(&self) -> Result<String> {
        let mut text = String::from("format = 1\n");
        if let Some(user) = &self.user {
            if !settings::is_user_name(user) {
                bail!("{}", settings::not_a_username(user));
            }
            text.push_str(&format!("\n[users.{user}]\nadmin = true\n"));
            if let Some(key) = &self.ssh_key {
                text.push_str(&format!("ssh_keys = [{}]\n", quoted(key)));
            }
        }
        if let Some(hostname) = &self.hostname {
            text.push_str(&format!("\n[network]\nhostname = {}\n", quoted(hostname)));
        }
        let region: Vec<(&str, &String)> = [
            ("language", &self.language),
            ("keyboard", &self.keyboard),
            ("timezone", &self.timezone),
        ]
        .into_iter()
        .filter_map(|(key, value)| value.as_ref().map(|v| (key, v)))
        .collect();
        if !region.is_empty() {
            text.push_str("\n[region]\n");
            for (key, value) in region {
                text.push_str(&format!("{key} = {}\n", quoted(value)));
            }
        }
        if let Some(preset) = self.preset.as_ref().filter(|p| *p != DEFAULT_PRESET) {
            text.push_str(&format!("\n[layout]\npreset = {}\n", quoted(preset)));
        }
        if let Some(profile) = self.profile.as_ref().filter(|p| *p != NO_PROFILE) {
            text.push_str(&format!("\n[system]\nprofiles = [{}]\n", quoted(profile)));
        }
        let problems = settings::check(&text)?;
        if !problems.is_empty() {
            bail!("{}", problems.join("\n"));
        }
        Ok(text)
    }
}

/// The question keys a settings file answers already (M6.6b), so the
/// installer asks only the rest: `user` when it names anyone (the password
/// is still asked, as a file never holds one), and each region, network
/// and layout key the questions ask that it sets.
pub fn answered(file: &settings::SettingsFile) -> Vec<&'static str> {
    QUESTIONS
        .iter()
        .map(|q| q.key)
        .filter(|key| match *key {
            "user" => !file.users.is_empty(),
            "region.language" => file.region.language.is_some(),
            "region.keyboard" => file.region.keyboard.is_some(),
            "region.timezone" => file.region.timezone.is_some(),
            "network.hostname" => file.network.hostname.is_some(),
            "layout.preset" => file.layout.preset.is_some(),
            "system.profiles" => file.system.profiles.is_some(),
            _ => false,
        })
        .collect()
}

/// `text`, a settings file, with the answers to the questions it leaves
/// open added through `settings::set`, so the file's own lines and comments
/// stay as they are (M6.6b). An answer the file answers already is left
/// out, and so is the Classic preset, which applies anyway; the one person
/// asked for, when the file names nobody, is an administrator.
pub fn merged(text: &str, answers: &Answers) -> Result<String> {
    let file = settings::read(text)?.file;
    let done = answered(&file);
    let mut wanted: Vec<(String, String)> = Vec::new();
    if let Some(user) = answers.user.as_ref().filter(|_| !done.contains(&"user")) {
        wanted.push((format!("users.{user}.admin"), "true".into()));
    }
    let preset = answers.preset.clone().filter(|p| p != DEFAULT_PRESET);
    for (key, value) in [
        ("region.language", &answers.language),
        ("region.keyboard", &answers.keyboard),
        ("region.timezone", &answers.timezone),
        ("network.hostname", &answers.hostname),
        ("layout.preset", &preset),
    ] {
        if let Some(value) = value.as_ref().filter(|_| !done.contains(&key)) {
            wanted.push((key.to_string(), value.clone()));
        }
    }
    if let Some(profile) = answers
        .profile
        .as_ref()
        .filter(|p| *p != NO_PROFILE && !done.contains(&"system.profiles"))
    {
        wanted.push(("system.profiles".into(), format!("[{}]", quoted(profile))));
    }
    let mut text = text.to_string();
    for (key, value) in wanted {
        text = settings::set(&text, &key, &value)?;
    }
    // A language whose script the image has no font for brings its fonts'
    // add-on (M7.2a); a file that lists it already stays as it is.
    if let Some(addon) = answers
        .language
        .as_deref()
        .and_then(crate::languages::font_addon)
    {
        text = settings::edit_list(&text, "addons.installed", addon, true)?;
    }
    let problems = settings::check(&text)?;
    if !problems.is_empty() {
        bail!("{}", problems.join("\n"));
    }
    Ok(text)
}

/// The settings file for installing in `dir`, the top of a disk mounted
/// read-only: the settings file by its name or a former one, first at the
/// top, then in `EFI/edel` (where the stick's own seed is kept). Its path
/// and text, when one is there.
pub fn file_in(dir: &Path) -> Option<(std::path::PathBuf, String)> {
    for inner in [dir.to_path_buf(), crate::places::on_esp(dir, "")] {
        let path = crate::places::found(&crate::places::settings_in(&inner));
        if let Some(text) = read_inside(dir, &path) {
            return Some((path, text));
        }
    }
    None
}

/// The text of the plain file at `path` when it lies inside `top`, links
/// followed: on a disk somebody plugged in, a link may name any file of
/// this machine, such as its password hashes, which root reads for nobody.
pub fn read_inside(top: &Path, path: &Path) -> Option<String> {
    let top = fs::canonicalize(top).ok()?;
    let real = fs::canonicalize(path).ok()?;
    let meta = fs::metadata(&real).ok()?;
    // A settings file is a few KiB; a huge one on a plugged-in disk would
    // fill root's memory (the security audit of 2026-12-19).
    if !real.starts_with(&top) || !meta.is_file() || meta.len() > crate::settings::MOST_BYTES {
        return None;
    }
    let mut text = String::new();
    fs::File::open(&real)
        .ok()?
        .take(crate::settings::MOST_BYTES)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

/// A TOML basic string.
fn quoted(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

/// The computer's name suggested under More options: the login name and
/// the form factor, `ali-laptop`, cut to a hostname's 63 letters.
pub fn suggested_hostname(user: &str, form: &str) -> String {
    let name: String = format!("{user}-{form}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let name = name.trim_matches('-');
    name[..name.len().min(63)].trim_end_matches('-').to_string()
}

/// The keyboard a language suggests: its country's layout as xkb names it
/// (`de_DE` gives `de`, `en_GB` gives `gb`), `us` for a language with no
/// country, and a layout that writes no Latin letters gets `us` second, so
/// a login name and a password can be typed (M6.6a).
pub fn suggested_keyboard(language: &str) -> String {
    let base = language.split(['.', '@']).next().unwrap_or(language);
    let (lang, country) = match base.split_once('_') {
        Some((l, c)) => (l, c.to_ascii_lowercase()),
        None => (base, String::new()),
    };
    let layout = match (lang, country.as_str()) {
        // xkb names Arabic and Latin American Spanish by language, not country.
        ("ar", _) => "ara".to_string(),
        ("es", "mx") => "latam".to_string(),
        // Uzbek is written in Latin letters here; xkb's `uz` is Cyrillic.
        ("uz", _) => "uz(latin)".to_string(),
        (_, "") | ("en", "us") => "us".to_string(),
        ("en", "gb") => "gb".to_string(),
        (_, "us") => "us".to_string(),
        (_, c) => c.to_string(),
    };
    keyboard_for(&layout)
}

/// The keyboard a layout gives the installer: a layout that types no Latin
/// letters gets `us` as a second layout, so a login name and a password can
/// be typed.
pub fn keyboard_for(layout: &str) -> String {
    let name = layout.split('(').next().unwrap_or(layout);
    if NON_LATIN.contains(&name) {
        format!("{layout},us")
    } else {
        layout.to_string()
    }
}

/// xkb layouts that type no Latin letters.
pub const NON_LATIN: &[&str] = &[
    "ru", "ua", "by", "bg", "rs", "mk", "kz", "kg", "mn", "gr", "il", "ir", "ara", "th", "kr",
    "jp", "cn", "tw", "in", "am", "ge",
];

/// The language answer as the installer takes it, such as `de_DE.UTF-8`, or
/// the words that say what it should be; the terminal and Settings ask the
/// same.
pub fn language_answer(value: &str) -> Result<String, String> {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.@-".contains(c))
    {
        Ok(value.to_string())
    } else if value.is_empty() {
        Err(tr("choose a language, such as en_US.UTF-8 or de_DE.UTF-8").to_string())
    } else {
        Err(trf(
            "{value} is not a language; choose one such as en_US.UTF-8 or de_DE.UTF-8",
            &[("value", &format!("{value:?}"))],
        ))
    }
}

/// The login name answer: a login name, never root or the stick's own
/// account (`places::LIVE_USER`).
pub fn user_answer(value: &str) -> Result<String, String> {
    if !settings::is_user_name(value) {
        Err(settings::not_a_username(value))
    } else if value == "root" || value == crate::places::LIVE_USER {
        Err(trf(
            "{name} is the system's own account; choose another username",
            &[("name", &format!("{value:?}"))],
        ))
    } else {
        Ok(value.to_string())
    }
}

/// The profile answer (M7.6): one of the release's profiles, or
/// [`NO_PROFILE`].
pub fn profile_answer(value: &str) -> Result<String, String> {
    if value == NO_PROFILE || crate::profiles::is_built_in(value) {
        Ok(value.to_string())
    } else {
        Err(trf(
            "one of {names}",
            &[(
                "names",
                &format!("{NO_PROFILE}, {}", crate::profiles::NAMES.join(", ")),
            )],
        ))
    }
}

/// The computer name answer: a host name.
pub fn hostname_answer(value: &str) -> Result<String, String> {
    if settings::is_hostname(value) {
        Ok(value.to_string())
    } else if value.is_empty() {
        Err(
            tr("choose a computer name: letters, digits and hyphens, up to 63, such as ali-laptop")
                .to_string(),
        )
    } else {
        Err(trf(
            "{value} is not a computer name: use letters, digits and hyphens, up to 63, such as ali-laptop",
            &[("value", &format!("{value:?}"))],
        ))
    }
}

/// Whether a passphrase can be typed at a console in any layout: printable
/// ASCII only, since a console map gives no other letters for sure. The
/// data's passphrase is the person's password, so Settings' installer
/// page refuses an encrypted install with any other (M8.2).
pub fn typable(passphrase: &str) -> bool {
    !passphrase.is_empty() && passphrase.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// Whether an install puts the data partition on btrfs, Protect your files,
/// unless asked otherwise: not yet, Alimardon's choice of 2026-12-19 after
/// M8.80's numbers, to flip only on their word (ADR-013). `edel install
/// --protect-files` and Settings' installer page's switch turn it on.
pub const PROTECTS_FILES_BY_DEFAULT: bool = false;

/// Whether an install onto a computer of `form` (`form_factor`) encrypts
/// its data unless asked otherwise (M8.2): laptops and computers with a
/// screen do, as they are the ones lost or left; a virtual machine or a
/// computer without a screen starts unattended and stays plain.
pub fn encrypts_by_default(form: &str, screen: bool) -> bool {
    form == "laptop" || (form == "pc" && screen)
}

/// What kind of computer this is, for the suggested computer name, from
/// `sys` (`/sys`, or a test's tree): a laptop has a battery, a virtual
/// machine says so in its firmware, anything else is a pc.
pub fn form_factor(sys: &Path) -> &'static str {
    // The supplies folder is the one `battery_care` names, under `sys`.
    let supplies = sys.join(battery_care::POWER_SUPPLY.trim_start_matches("/sys/"));
    let battery = !battery_care::batteries(&supplies).is_empty();
    let vendor = fs::read_to_string(sys.join("class/dmi/id/sys_vendor")).unwrap_or_default();
    if battery {
        "laptop"
    } else if ["QEMU", "VMware", "innotek", "Xen", "Microsoft"]
        .iter()
        .any(|v| vendor.contains(v))
    {
        "vm"
    } else {
        "pc"
    }
}

/// `major:minor` of the device mounted at `/` in `mountinfo`'s text. The
/// last matching line wins, since a later mount hides an earlier one.
pub fn root_device(mountinfo: &str) -> Option<&str> {
    mountinfo.lines().rev().find_map(|line| {
        let mut fields = line.split_whitespace();
        let dev = fields.nth(2)?;
        (fields.nth(1)? == "/").then_some(dev)
    })
}

/// The `/sys` folder of the device `/` is on (`sys` is `/sys`, or a
/// test's tree): the device mounted there, or, for a slot opened through
/// its seal (M8.88), the one partition beneath that device-mapper device.
pub fn root_partition(mountinfo: &str, sys: &Path) -> Option<PathBuf> {
    let dev = fs::canonicalize(sys.join("dev/block").join(root_device(mountinfo)?)).ok()?;
    if !dev.join("dm").exists() {
        return Some(dev);
    }
    let mut below = fs::read_dir(dev.join("slaves")).ok()?;
    let one = below.next()?.ok()?;
    if below.next().is_some() {
        return None;
    }
    fs::canonicalize(one.path()).ok()
}

/// The whole disk, as `/sys/block` names it, whose partition is mounted at
/// `/`; none when `/` is not on a disk partition. `sys` is `/sys`, or a
/// test's tree.
pub fn running_disk(mountinfo: &str, sys: &Path) -> Option<String> {
    let part = root_partition(mountinfo, sys)?;
    if !part.join("partition").exists() {
        return None;
    }
    Some(part.parent()?.file_name()?.to_string_lossy().into_owned())
}

/// `/dev/sda` and `sda` both name the disk `sda` (M8.84 moved it here from
/// the installer, so the backup disk names its disks the same way).
pub fn disk_name(disk: &str) -> &str {
    disk.trim_start_matches("/dev/")
}

/// The kernel name of partition `number` of `disk`: `sda1`, `nvme0n1p1`.
pub fn partition_name(disk: &str, number: u32) -> String {
    if disk.ends_with(|c: char| c.is_ascii_digit()) {
        format!("{disk}p{number}")
    } else {
        format!("{disk}{number}")
    }
}

/// Whether the disk `name` is removable, or on USB, as a stick is; `sys` is
/// `/sys`, or a test's tree.
pub fn is_removable(sys: &Path, name: &str) -> bool {
    let block = sys.join("block").join(name);
    let removable = fs::read_to_string(block.join("removable")).is_ok_and(|r| r.trim() == "1");
    removable || is_on_usb(sys, name)
}

/// Whether the disk `name` is on USB; `sys` as for [`is_removable`].
pub fn is_on_usb(sys: &Path, name: &str) -> bool {
    fs::canonicalize(sys.join("block").join(name)).is_ok_and(|path| {
        path.components()
            .any(|c| c.as_os_str().to_string_lossy().starts_with("usb"))
    })
}

/// Whether a part of disk `name` is in use: mounted (`mounts`, as
/// `/proc/mounts` reads), swapped on (`swaps`, as `/proc/swaps`), or held
/// open below something else (an unlocked encrypted partition, a RAID),
/// which `sys`'s `holders` folders list and neither file names.
pub fn in_use(sys: &Path, mounts: &str, swaps: &str, name: &str) -> bool {
    let ours = |device: &str| {
        device
            .strip_prefix("/dev/")
            .and_then(|d| d.strip_prefix(name))
            .is_some_and(|rest| {
                let number = rest
                    .strip_prefix('p')
                    .filter(|_| name.ends_with(|c: char| c.is_ascii_digit()))
                    .unwrap_or(rest);
                rest.is_empty()
                    || (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
            })
    };
    let listed = |text: &str| {
        text.lines()
            .filter_map(|l| l.split_whitespace().next())
            .any(ours)
    };
    let block = sys.join("class/block");
    let held = |part: &str| {
        fs::read_dir(block.join(part).join("holders")).is_ok_and(|mut d| d.next().is_some())
    };
    let parts = fs::read_dir(sys.join("block").join(name))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|p| ours(&format!("/dev/{p}")));
    listed(mounts) || listed(swaps) || held(name) || parts.into_iter().any(|p| held(&p))
}

/// The disks a backup disk may be (M8.84, review fix 7): removable or on USB,
/// not the disk this system runs from, and with nothing of them mounted,
/// swapped on or held open (`in_use`). Pure over its inputs and the `sys`
/// tree, so Settings lists the same disks as `edel backup disk list`, with no
/// root. `mountinfo` is `/proc/self/mountinfo`, `mounts` `/proc/mounts`, and
/// `swaps` `/proc/swaps`.
pub fn backup_choices(sys: &Path, mountinfo: &str, mounts: &str, swaps: &str) -> Vec<DiskChoice> {
    let running = running_disk(mountinfo, sys);
    disk_choices(sys, running.as_deref())
        .into_iter()
        .filter(|choice| {
            is_removable(sys, &choice.name) && !in_use(sys, mounts, swaps, &choice.name)
        })
        .collect()
}

/// The name of a backup disk's one partition, and of the file system in it
/// (M8.84): the kernel shows it to everyone, so Settings tells a backup disk
/// from another with no root.
pub const BACKUP_DISK_NAME: &str = "Edel OS backup";

/// Whether the disk `name` was made a backup disk, as its first partition's
/// name in `sys` says. A name is no proof: the restore checks what it opens.
pub fn is_backup_disk(sys: &Path, name: &str) -> bool {
    fs::read_to_string(
        sys.join("block")
            .join(name)
            .join(partition_name(name, 1))
            .join("uevent"),
    )
    .is_ok_and(|text| {
        text.lines()
            .any(|line| line.strip_prefix("PARTNAME=") == Some(BACKUP_DISK_NAME))
    })
}

/// The backup disks plugged in now, which a new computer can be restored
/// from (M8.84): every disk but the one this system runs from.
pub fn backup_disks() -> Vec<DiskChoice> {
    let sys = Path::new("/sys");
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    disk_choices(sys, running_disk(&mountinfo, sys).as_deref())
        .into_iter()
        .filter(|choice| is_backup_disk(sys, &choice.name))
        .collect()
}

/// Whether a disk is a stick: removable, and not one `edel install` wrote,
/// which leaves [`places::INSTALLED`] on it (M6.17). A machine installed
/// onto a USB disk is a computer like any other.
pub fn is_stick(removable: bool, installed: bool) -> bool {
    removable && !installed
}

/// Whether the disk `name`, which the running system is on, is a stick.
pub fn running_from_stick(sys: &Path, name: &str) -> bool {
    is_stick(
        is_removable(sys, name),
        Path::new(crate::places::INSTALLED).exists(),
    )
}

/// Whether a disk is somebody's own Edel OS that travels with them
/// (M8.99): removable or on USB, and written by `edel install`. It logs
/// nobody in by itself and asks a password, as any computer's disk does,
/// yet it can install Edel OS on the computer it is plugged into.
pub fn is_own_usb_disk(removable: bool, installed: bool) -> bool {
    removable && installed
}

/// The disk this system runs from; none from the ISO, or when it is not
/// known.
fn this_disk(sys: &Path) -> Option<String> {
    if from_iso() {
        return None;
    }
    let mountinfo = fs::read_to_string("/proc/self/mountinfo").ok()?;
    running_disk(&mountinfo, sys)
}

/// Whether this system runs from somebody's own USB disk (M8.99): Settings
/// then offers to install on another computer, from its System page.
pub fn from_own_usb_disk() -> bool {
    let sys = Path::new("/sys");
    this_disk(sys).is_some_and(|disk| {
        is_own_usb_disk(
            is_removable(sys, &disk),
            Path::new(crate::places::INSTALLED).exists(),
        )
    })
}

/// Whether this system's disk travels between computers (M8.99): a stick,
/// or somebody's own USB disk. It keeps the hardware packs of every
/// computer, not only of the one it runs on now.
pub fn travels() -> bool {
    let sys = Path::new("/sys");
    this_disk(sys).is_some_and(|disk| is_removable(sys, &disk))
}

/// The machine's name, as the person sees it in Settings, which a factory
/// reset asks for (M8.38): `edel factory-reset` and Settings' Erase
/// everything read it here, so both ask for the same name.
pub fn machine_name() -> String {
    fs::read_to_string("/etc/hostname")
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// Whether what was typed is the machine's `name`, a factory reset's
/// confirmation: exact but for spaces round it, and never an empty name.
pub fn is_machine_name(typed: &str, name: &str) -> bool {
    !name.is_empty() && typed.trim() == name
}

/// Whether the kernel's command line `cmdline` is that of a start from
/// the ISO (M8.95): [`places::ISO_ARG`] as a word of its own, which only
/// the ISO's `grub.cfg` writes.
///
/// [`places::ISO_ARG`]: crate::places::ISO_ARG
pub fn started_from_iso(cmdline: &str) -> bool {
    cmdline
        .split_whitespace()
        .any(|word| word == crate::places::ISO_ARG)
}

/// Whether this system was started from the ISO (M8.95): it has no disk of
/// its own, keeps nothing after a restart and cannot be updated, but it
/// installs as a stick does.
pub fn from_iso() -> bool {
    started_from_iso(&fs::read_to_string("/proc/cmdline").unwrap_or_default())
}

/// The whole disk, as `/sys/block` names it, that holds the ISO mounted at
/// [`places::ISO_MOUNT`] (M8.95): `sr0` for a DVD, `sdb` for a stick the ISO
/// was written to or that Ventoy keeps it on as a file (Ventoy's
/// device-mapper device is followed to the partition beneath it). None
/// when nothing is mounted there. `sys` is `/sys`, or a test's tree.
///
/// [`places::ISO_MOUNT`]: crate::places::ISO_MOUNT
pub fn iso_disk(mountinfo: &str, sys: &Path) -> Option<String> {
    let dev = mountinfo.lines().rev().find_map(|line| {
        let mut fields = line.split_whitespace();
        let dev = fields.nth(2)?;
        (fields.nth(1)? == crate::places::ISO_MOUNT).then_some(dev)
    })?;
    let mut at = fs::canonicalize(sys.join("dev/block").join(dev)).ok()?;
    // Ventoy's device, and any other device-mapper device, over one device.
    while at.join("dm").exists() {
        let mut below = fs::read_dir(at.join("slaves")).ok()?;
        let one = below.next()?.ok()?;
        at = fs::canonicalize(one.path()).ok()?;
    }
    if at.join("partition").exists() {
        at = at.parent()?.to_path_buf();
    }
    Some(at.file_name()?.to_string_lossy().into_owned())
}

/// Whether this system runs from a stick, or from the ISO, which installs
/// as a stick does (M8.95): Settings then shows its installer page, and
/// the live account may install (M6.6a).
pub fn from_a_stick() -> bool {
    if from_iso() {
        return true;
    }
    let sys = Path::new("/sys");
    this_disk(sys).is_some_and(|disk| running_from_stick(sys, &disk))
}

/// A disk the installer page offers: its name, such as `sda`, how people
/// know it, its model and size, and its serial number where it reports
/// one, which tells two sticks of one model apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiskChoice {
    pub name: String,
    pub title: String,
    pub serial: Option<String>,
}

/// The disks Settings' installer page offers, read from `sys` (`/sys`, or
/// a test's tree) with no root: every candidate whole disk but `running`,
/// the one the system runs from, the computer's own first, then by name. Their partitions are what
/// `edel install --list` shows, as only root may read their labels.
pub fn disk_choices(sys: &Path, running: Option<&str>) -> Vec<DiskChoice> {
    let Ok(entries) = fs::read_dir(sys.join("block")) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_candidate(n) && Some(n.as_str()) != running)
        .collect();
    // A computer's own disks first, so the one offered first is never a
    // stick that happens to be plugged in.
    names.sort_by_key(|n| (is_removable(sys, n), n.clone()));
    names
        .into_iter()
        .filter_map(|name| {
            let block = sys.join("block").join(&name);
            let sectors: u64 = fs::read_to_string(block.join("size"))
                .ok()?
                .trim()
                .parse()
                .ok()?;
            let model = fs::read_to_string(block.join("device/model"))
                .ok()
                .and_then(|m| shown(&m));
            let capacity = size(sectors * 512);
            // The name (`sda`) stays in the choice, not the title people read.
            let title = match model {
                Some(model) => trf(
                    "{model} · {size}",
                    &[("model", &model), ("size", &capacity)],
                ),
                None => trf("{size} disk", &[("size", &capacity)]),
            };
            let serial = ["device/serial", "device/wwid", "wwid"]
                .iter()
                .find_map(|f| fs::read_to_string(block.join(f)).ok())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            (sectors > 0).then_some(DiskChoice {
                name,
                title,
                serial,
            })
        })
        .collect()
}

/// A disk the installer may offer: a whole disk, not a loop, RAM, zram,
/// optical or device-mapper one.
pub fn is_candidate(name: &str) -> bool {
    !["loop", "ram", "zram", "sr", "dm-", "md", "fd", "nbd"]
        .iter()
        .any(|p| name.starts_with(p))
        && !name.is_empty()
}

/// One line of `edel install --list`: a disk, its model and size, whether
/// it is removable and whether Edel OS is running from it, then its
/// partitions as the plan names them.
pub fn list_entry(disk: &Disk, removable: bool, running: bool) -> String {
    let mut marks = Vec::new();
    if removable {
        marks.push(tr("removable"));
    }
    if running {
        marks.push(tr("running from it, so not offered"));
    }
    let mut line = format!(
        "/dev/{}: {}, {}",
        disk.name,
        disk.model.as_deref().unwrap_or(tr("no model name")),
        size(disk.bytes)
    );
    if !marks.is_empty() {
        line.push_str(&format!(" ({})", marks.join(", ")));
    }
    if disk.partitions.is_empty() {
        line.push_str(&format!("\n  {}", tr("no partitions")));
    }
    for partition in &disk.partitions {
        line.push_str(&format!("\n  {partition}"));
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_size_reads_as_the_box_says_it() {
        for (bytes, words) in [
            (2_000_398_934_016, "2 TB"),
            (1_500_301_910_016, "1.5 TB"),
            (1_000_204_886_016, "1 TB"),
            (500_107_862_016, "500 GB"),
            (3_200_000_000, "3.2 GB"),
            (512_000_000, "512 MB"),
        ] {
            assert_eq!(size(bytes), words);
        }
    }

    #[test]
    fn partition_names_follow_the_disk_name() {
        assert_eq!(partition_name("sda", 2), "sda2");
        assert_eq!(partition_name("vdb", 4), "vdb4");
        assert_eq!(partition_name("nvme0n1", 1), "nvme0n1p1");
        assert_eq!(partition_name("mmcblk0", 3), "mmcblk0p3");
        assert_eq!(disk_name("/dev/vdb"), "vdb");
        assert_eq!(disk_name("vdb"), "vdb");
    }

    #[test]
    fn only_printable_ascii_is_typable_at_a_console() {
        assert!(typable("edel-ci-tty 42!"));
        assert!(!typable("grüße"));
        assert!(!typable(""));
        assert!(!typable("tab\there"));
    }

    #[test]
    fn a_removable_disk_edel_install_wrote_is_no_stick() {
        assert!(is_stick(true, false));
        assert!(!is_stick(true, true));
        assert!(!is_stick(false, false));
        assert!(!is_stick(false, true));
        // Somebody's own USB disk (M8.99) is never also a stick, and a
        // computer's own disk is neither.
        assert!(is_own_usb_disk(true, true));
        assert!(!is_own_usb_disk(true, false));
        assert!(!is_own_usb_disk(false, true));
    }

    fn plan(partitions: Vec<Partition>) -> Plan {
        Plan {
            disk: Disk {
                name: "sda".into(),
                model: Some("Samsung SSD 870".into()),
                bytes: 500_107_862_016,
                partitions,
            },
            slot_mib: SLOT_MIB,
            system_file: "/run/media/seed.toml".into(),
            encrypted: false,
            protected: false,
            release: None,
        }
    }

    #[test]
    fn shows_what_it_erases_as_people_know_it() {
        let shown = plan(vec![
            Partition {
                name: "sda1".into(),
                label: None,
                fs: Some("vfat".into()),
                bytes: 104_857_600,
            },
            Partition {
                name: "sda3".into(),
                label: Some("Windows".into()),
                fs: Some("ntfs".into()),
                bytes: 420_000_000_000,
            },
        ])
        .to_string();
        assert!(shown.starts_with(
            "Install Edel OS on /dev/sda (Samsung SSD 870, 500 GB)\nThis erases everything on it:\n"
        ));
        assert!(shown.contains("  sda1: no name (FAT, 105 MB)\n"));
        assert!(shown.contains("  sda3: Windows (NTFS, 420 GB)\n"));
        assert!(shown.contains(", from "), "{shown}");
        assert!(!shown.contains("history of your files"));
        let mut protected = plan(Vec::new());
        protected.protected = true;
        assert!(
            protected
                .to_string()
                .ends_with("     with checksums against damage and a history of your files\n")
        );
        let mut encrypted = plan(Vec::new());
        encrypted.encrypted = true;
        assert!(encrypted.to_string().contains(", encrypted, from "));
        assert!(
            shown.contains("  2: Edel OS, 4.3 GB, a copy of this system\n"),
            "{shown}"
        );
        let mut online = plan(Vec::new());
        online.release = Some("2027.1.5".into());
        assert!(
            online
                .to_string()
                .contains("  2: Edel OS 2027.1.5, 4.3 GB, downloaded and checked\n")
        );
    }

    #[test]
    fn the_data_partition_takes_the_rest() {
        let mut plan = plan(Vec::new());
        assert_eq!(plan.data_mib(), 476_940 - 1 - 64 - 8192 - 1);
        assert!(plan.check().is_ok());
        plan.disk.bytes = 8 * 1024 * MIB;
        let error = plan.check().unwrap_err().to_string();
        assert!(error.contains("needs at least 8.9 GB"), "{error}");
    }

    #[test]
    fn reads_blkid_lines() {
        assert_eq!(
            parse_blkid("/dev/vdb3: LABEL=\"Windows\" UUID=\"1234\" TYPE=\"ntfs\""),
            (Some("Windows".into()), Some("ntfs".into()))
        );
        assert_eq!(
            parse_blkid("/dev/vdb1: UUID=\"ab\" TYPE=\"vfat\""),
            (None, Some("vfat".into()))
        );
        assert_eq!(parse_blkid(""), (None, None));
    }

    #[test]
    fn asks_only_the_keys_this_release_acts_on() {
        let keys: Vec<&str> = asked().iter().map(|q| q.key).collect();
        assert_eq!(
            &keys[..5],
            [
                "region.language",
                "region.keyboard",
                "user",
                "password",
                "disk"
            ]
        );
        for q in asked() {
            if q.key.contains('.') {
                assert!(
                    settings::KEYS
                        .iter()
                        .any(|k| k.path == q.key && k.supported),
                    "{}",
                    q.key
                );
            }
        }
        for q in QUESTIONS.iter().filter(|q| q.key.contains('.')) {
            assert!(
                settings::KEYS.iter().any(|k| k.path == q.key),
                "{} is no key",
                q.key
            );
        }
    }

    #[test]
    fn a_profile_answer_names_only_the_profile_and_none_writes_nothing() {
        let gaming = Answers {
            profile: Some("gaming".into()),
            ..Answers::default()
        };
        let text = gaming.settings_text().unwrap();
        assert!(text.contains("[system]\nprofiles = [\"gaming\"]"), "{text}");
        assert!(!text.contains("Steam"), "{text}");
        let none = Answers {
            profile: Some(NO_PROFILE.into()),
            ..Answers::default()
        };
        assert!(!none.settings_text().unwrap().contains("profiles"));
        assert!(profile_answer("chess").unwrap_err().contains("office"));
        let added = merged("format = 1\n", &gaming).unwrap();
        assert!(added.contains("profiles = [\"gaming\"]"), "{added}");
        let kept = merged("format = 1\n[system]\nprofiles = [\"office\"]\n", &gaming).unwrap();
        assert!(!kept.contains("gaming"), "{kept}");
    }

    #[test]
    fn a_zone_answer_is_written_unless_the_file_has_one() {
        let answers = Answers {
            timezone: Some("Europe/Berlin".into()),
            ..Answers::default()
        };
        assert!(
            answers
                .settings_text()
                .unwrap()
                .contains("timezone = \"Europe/Berlin\"")
        );
        let added = merged("format = 1\n", &answers).unwrap();
        assert!(added.contains("timezone = \"Europe/Berlin\""), "{added}");
        let kept = merged(
            "format = 1\n[region]\ntimezone = \"Asia/Tashkent\"\n",
            &answers,
        )
        .unwrap();
        assert!(
            kept.contains("Asia/Tashkent") && !kept.contains("Berlin"),
            "{kept}"
        );
    }

    #[test]
    fn the_file_holds_only_the_answers() {
        let answers = Answers {
            language: Some("de_DE.UTF-8".into()),
            keyboard: Some("de".into()),
            user: Some("ali".into()),
            hostname: Some("ali-laptop".into()),
            preset: Some("classic".into()),
            ..Answers::default()
        };
        let text = answers.settings_text().unwrap();
        assert_eq!(
            text,
            "format = 1\n\n[users.ali]\nadmin = true\n\n[network]\nhostname = \"ali-laptop\"\n\n[region]\nlanguage = \"de_DE.UTF-8\"\nkeyboard = \"de\"\n"
        );
        assert_eq!(Answers::default().settings_text().unwrap(), "format = 1\n");
        let mac = Answers {
            preset: Some("mac-like".into()),
            ssh_key: Some("ssh-ed25519 AAAA ali@home".into()),
            user: Some("ali".into()),
            ..Answers::default()
        };
        let text = mac.settings_text().unwrap();
        assert!(
            text.contains("ssh_keys = [\"ssh-ed25519 AAAA ali@home\"]"),
            "{text}"
        );
        assert!(text.contains("[layout]\npreset = \"mac-like\""), "{text}");
    }

    #[test]
    fn refuses_a_bad_answer() {
        let bad = Answers {
            user: Some("Ali Baba".into()),
            ..Answers::default()
        };
        assert!(bad.settings_text().is_err());
        let bad = Answers {
            hostname: Some("not a name".into()),
            ..Answers::default()
        };
        assert!(bad.settings_text().is_err());
    }

    #[test]
    fn suggests_a_computer_name_and_a_keyboard() {
        assert_eq!(suggested_hostname("ali", "laptop"), "ali-laptop");
        assert_eq!(suggested_hostname("_x", "vm"), "x-vm");
        assert_eq!(suggested_keyboard("en_US.UTF-8"), "us");
        assert_eq!(suggested_keyboard("en_GB"), "gb");
        assert_eq!(suggested_keyboard("de_DE.UTF-8"), "de");
        assert_eq!(suggested_keyboard("ru_RU.UTF-8"), "ru,us");
        assert_eq!(suggested_keyboard("C"), "us");
        assert_eq!(suggested_keyboard("ar_SA.UTF-8"), "ara,us");
        assert_eq!(suggested_keyboard("es_MX.UTF-8"), "latam");
        assert_eq!(suggested_keyboard("uz_UZ.UTF-8"), "uz(latin)");
        assert_eq!(keyboard_for("ru"), "ru,us");
        assert_eq!(keyboard_for("de"), "de");
        assert_eq!(keyboard_for("ru(phonetic)"), "ru(phonetic),us");
        assert_eq!(keyboard_for("uz(latin)"), "uz(latin)");
    }

    #[test]
    fn lists_whole_disks_with_their_marks() {
        assert!(is_candidate("sda") && is_candidate("nvme0n1") && is_candidate("vdb"));
        for name in ["loop0", "ram0", "zram0", "sr0", "dm-0", "md0"] {
            assert!(!is_candidate(name), "{name}");
        }
        let disk = Disk {
            name: "sdb".into(),
            model: Some("SanDisk Ultra".into()),
            bytes: 32_000_000_000,
            partitions: vec![],
        };
        assert_eq!(
            list_entry(&disk, true, true),
            "/dev/sdb: SanDisk Ultra, 32 GB (removable, running from it, so not offered)\n  no partitions"
        );
    }

    /// A sysfs tree with a USB stick `sda` (root on its second partition),
    /// a NVMe disk with a model and a CD drive, under `/sys/block` links as
    /// the kernel makes them.
    fn sysfs(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("edel-{test}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let disks = [
            (
                "sda",
                "devices/pci0/usb1/1-1/host0/block/sda",
                "1",
                "60000000",
            ),
            (
                "nvme0n1",
                "devices/pci0/nvme/nvme0/block/nvme0n1",
                "0",
                "1000215216",
            ),
            ("sr0", "devices/pci0/ata1/block/sr0", "1", "2097151"),
            (
                "sdb",
                "devices/pci0/usb1/1-2/host1/block/sdb",
                "1",
                "8000000",
            ),
        ];
        fs::create_dir_all(dir.join("block")).unwrap();
        fs::create_dir_all(dir.join("dev/block")).unwrap();
        for (name, path, removable, sectors) in disks {
            let disk = dir.join(path);
            fs::create_dir_all(disk.join("device")).unwrap();
            fs::write(disk.join("removable"), format!("{removable}\n")).unwrap();
            fs::write(disk.join("size"), format!("{sectors}\n")).unwrap();
            std::os::unix::fs::symlink(format!("../{path}"), dir.join("block").join(name)).unwrap();
        }
        fs::write(
            dir.join("devices/pci0/nvme/nvme0/block/nvme0n1/device/model"),
            "Samsung SSD 980   \n",
        )
        .unwrap();
        let part = dir.join("devices/pci0/usb1/1-1/host0/block/sda/sda2");
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("partition"), "2\n").unwrap();
        std::os::unix::fs::symlink(
            "../../devices/pci0/usb1/1-1/host0/block/sda/sda2",
            dir.join("dev/block/8:2"),
        )
        .unwrap();
        dir
    }

    const MOUNTINFO: &str = "1 0 0:2 / / rw - rootfs rootfs rw\n\
        22 1 8:2 / / ro,relatime - ext4 /dev/root rw\n\
        23 22 0:5 / /dev rw - devtmpfs devtmpfs rw\n";

    #[test]
    fn finds_the_stick_it_runs_from_and_offers_the_other_disks() {
        let sys = sysfs("install-disks");
        assert_eq!(root_device(MOUNTINFO), Some("8:2"));
        assert_eq!(
            root_device("23 22 0:5 / /dev rw - devtmpfs devtmpfs rw\n"),
            None
        );
        let running = running_disk(MOUNTINFO, &sys);
        assert_eq!(running.as_deref(), Some("sda"));
        assert!(is_removable(&sys, "sda"));
        assert!(!is_removable(&sys, "nvme0n1"));
        assert_eq!(
            disk_choices(&sys, running.as_deref()),
            [
                DiskChoice {
                    name: "nvme0n1".into(),
                    title: "Samsung SSD 980 · 512 GB".into(),
                    serial: None,
                },
                DiskChoice {
                    name: "sdb".into(),
                    title: "4.1 GB disk".into(),
                    serial: None,
                },
            ],
            "the computer's own disk first, then another stick; the running stick and the CD drive are not offered"
        );
        let tmpfs = "1 0 0:2 / / rw - tmpfs tmpfs rw\n";
        assert_eq!(running_disk(tmpfs, &sys), None, "/ on no disk");
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn finds_the_disk_the_iso_is_on() {
        let sys = sysfs("iso-disk");
        let at = |dev: &str| {
            format!(
                "1 0 0:2 / / rw - rootfs rootfs rw\n30 1 {dev} / {} ro - iso9660 /dev/x ro\n",
                crate::places::ISO_MOUNT
            )
        };
        // A DVD: the drive itself.
        std::os::unix::fs::symlink(
            "../../devices/pci0/ata1/block/sr0",
            sys.join("dev/block/11:0"),
        )
        .unwrap();
        assert_eq!(iso_disk(&at("11:0"), &sys).as_deref(), Some("sr0"));
        // A stick the ISO was written to: its first partition.
        let sdb1 = sys.join("devices/pci0/usb1/1-2/host1/block/sdb/sdb1");
        fs::create_dir_all(&sdb1).unwrap();
        fs::write(sdb1.join("partition"), "1\n").unwrap();
        std::os::unix::fs::symlink(
            "../../devices/pci0/usb1/1-2/host1/block/sdb/sdb1",
            sys.join("dev/block/8:17"),
        )
        .unwrap();
        assert_eq!(iso_disk(&at("8:17"), &sys).as_deref(), Some("sdb"));
        // Ventoy: its device-mapper device over the stick's partition.
        let dm = sys.join("devices/virtual/block/dm-0");
        fs::create_dir_all(dm.join("dm")).unwrap();
        fs::create_dir_all(dm.join("slaves")).unwrap();
        std::os::unix::fs::symlink(&sdb1, dm.join("slaves/sdb1")).unwrap();
        std::os::unix::fs::symlink(
            "../../devices/virtual/block/dm-0",
            sys.join("dev/block/253:0"),
        )
        .unwrap();
        assert_eq!(iso_disk(&at("253:0"), &sys).as_deref(), Some("sdb"));
        assert_eq!(iso_disk(MOUNTINFO, &sys), None, "no ISO mounted");
        let _ = fs::remove_dir_all(&sys);
    }

    #[test]
    fn only_the_iso_word_marks_a_start_from_the_iso() {
        assert!(started_from_iso("root=LABEL=EDEL_LIVE edel.iso quiet"));
        assert!(!started_from_iso("root=PARTUUID=x edel.isolated"));
        assert!(!started_from_iso("edel.tag=edel.iso"));
    }

    #[test]
    fn tells_a_laptop_from_a_vm_and_a_pc() {
        let dir = std::env::temp_dir().join(format!("edel-form-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("class/dmi/id")).unwrap();
        assert_eq!(form_factor(&dir), "pc");
        fs::write(dir.join("class/dmi/id/sys_vendor"), "QEMU\n").unwrap();
        assert_eq!(form_factor(&dir), "vm");
        fs::create_dir_all(dir.join("class/power_supply/BAT0")).unwrap();
        fs::write(dir.join("class/power_supply/BAT0/type"), "Battery\n").unwrap();
        assert_eq!(form_factor(&dir), "laptop");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn checks_each_answer_the_way_the_terminal_and_settings_do() {
        assert_eq!(language_answer("de_DE.UTF-8").as_deref(), Ok("de_DE.UTF-8"));
        assert!(language_answer("").is_err() && language_answer("de DE").is_err());
        assert_eq!(user_answer("ali").as_deref(), Ok("ali"));
        for name in ["root", "live", "Ali", "1ali", ""] {
            assert!(user_answer(name).is_err(), "{name}");
        }
        assert_eq!(
            user_answer("root").unwrap_err(),
            "\"root\" is the system's own account; choose another username"
        );
        assert_eq!(
            user_answer("Ali").unwrap_err(),
            settings::not_a_username("Ali")
        );
        assert_eq!(hostname_answer("ali-laptop").as_deref(), Ok("ali-laptop"));
        assert!(hostname_answer("ali laptop").is_err());
    }

    #[test]
    fn a_file_answers_its_own_questions_and_the_rest_are_added_to_it() {
        let text = "format = 1\n\n# The office's laptops\n[network]\nhostname = \"office-1\"\n\n[users.bea]\nadmin = true\n";
        let file = settings::read(text).unwrap().file;
        assert_eq!(answered(&file), ["user", "network.hostname"]);
        let answers = Answers {
            language: Some("de_DE.UTF-8".into()),
            keyboard: Some("de".into()),
            user: Some("ali".into()),
            hostname: Some("ali-laptop".into()),
            preset: Some("classic".into()),
            ..Answers::default()
        };
        let out = merged(text, &answers).unwrap();
        assert!(
            out.contains("# The office's laptops"),
            "the file's own lines stay: {out}"
        );
        assert!(out.contains("hostname = \"office-1\""), "{out}");
        assert!(!out.contains("ali"), "the file names its people: {out}");
        assert!(out.contains("language = \"de_DE.UTF-8\""), "{out}");
        assert!(out.contains("keyboard = \"de\""), "{out}");
        assert!(!out.contains("classic"), "Classic applies anyway: {out}");
        let empty = merged("format = 1\n", &answers).unwrap();
        assert!(
            empty.contains("[users.ali]") && empty.contains("admin = true"),
            "{empty}"
        );
        assert!(empty.contains("hostname = \"ali-laptop\""), "{empty}");
        assert!(merged("format = 9\n", &answers).is_err());
        assert!(!empty.contains("addons"), "{empty}");
        let japanese = Answers {
            language: Some("ja_JP.UTF-8".into()),
            ..answers
        };
        let out = merged("format = 1\n", &japanese).unwrap();
        assert!(out.contains("installed = [\"fonts-cjk\"]"), "{out}");
        let twice = merged(&out, &japanese).unwrap();
        assert_eq!(twice.matches("fonts-cjk").count(), 1, "{twice}");
    }

    #[test]
    fn finds_the_settings_file_at_the_top_before_efi() {
        let dir = std::env::temp_dir().join(format!("edel-file-in-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("EFI/edel")).unwrap();
        assert_eq!(file_in(&dir), None);
        let efi = crate::places::settings_in(&dir.join("EFI/edel"));
        fs::write(&efi, "format = 1\n# efi\n").unwrap();
        assert_eq!(file_in(&dir), Some((efi, "format = 1\n# efi\n".into())));
        let top = crate::places::settings_in(&dir);
        fs::write(&top, "format = 1\n# top\n").unwrap();
        assert_eq!(file_in(&dir).unwrap().0, top);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_link_out_of_a_plugged_in_disk_is_not_read() {
        let dir = std::env::temp_dir().join(format!("edel-read-inside-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("disk")).unwrap();
        fs::write(dir.join("secret"), "hash").unwrap();
        fs::write(dir.join("disk/own.toml"), "format = 1\n").unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), dir.join("disk/out.toml")).unwrap();
        std::os::unix::fs::symlink("own.toml", dir.join("disk/in.toml")).unwrap();
        let disk = dir.join("disk");
        assert_eq!(
            read_inside(&disk, &disk.join("own.toml")).as_deref(),
            Some("format = 1\n")
        );
        assert_eq!(
            read_inside(&disk, &disk.join("in.toml")).as_deref(),
            Some("format = 1\n")
        );
        assert_eq!(read_inside(&disk, &disk.join("out.toml")), None);
        assert_eq!(read_inside(&disk, &disk), None, "a folder is no file");
        let huge = fs::File::create(disk.join("huge.toml")).unwrap();
        huge.set_len(crate::settings::MOST_BYTES + 1).unwrap();
        assert_eq!(
            read_inside(&disk, &disk.join("huge.toml")),
            None,
            "a file past MOST_BYTES is never read into root's memory"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_disk_s_own_words_cannot_steer_the_terminal() {
        assert_eq!(
            shown(" Data\x1b[2K\nsda1: empty ").as_deref(),
            Some("Data?[2K?sda1: empty")
        );
        assert_eq!(shown(" \n "), None);
        assert_eq!(
            parse_blkid("/dev/sda1: LABEL=\"a\x1b[1Ab\" TYPE=\"ext4\""),
            (Some("a?[1Ab".into()), Some("ext4".into()))
        );
    }

    #[test]
    fn a_backup_disk_is_removable_and_has_nothing_in_use() {
        let sys = std::env::temp_dir().join(format!("edel-backup-choices-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        let disk = |name: &str, removable: &str| {
            let dir = sys.join("block").join(name);
            fs::create_dir_all(dir.join("device")).unwrap();
            fs::write(dir.join("size"), "62533296\n").unwrap();
            fs::write(dir.join("removable"), format!("{removable}\n")).unwrap();
        };
        disk("sda", "0"); // the running disk: left out
        disk("sdb", "1"); // a stick, offered
        disk("sdc", "1"); // a stick with a partition mounted: left out
        for (part, name) in [("sdb/sdb1", BACKUP_DISK_NAME), ("sde/sde1", "Edel OS")] {
            let dir = sys.join("block").join(part);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("uevent"), format!("PARTN=1\nPARTNAME={name}\n")).unwrap();
        }
        disk("sde", "0"); // a fixed disk: left out
        fs::create_dir_all(sys.join("block/sda/sda1")).unwrap();
        fs::write(sys.join("block/sda/sda1/partition"), "1\n").unwrap();
        fs::create_dir_all(sys.join("block/sdc/sdc1")).unwrap();
        fs::create_dir_all(sys.join("dev/block")).unwrap();
        std::os::unix::fs::symlink("../../block/sda/sda1", sys.join("dev/block/8:1")).unwrap();
        let mountinfo = "1 0 8:1 / / rw - ext4 /dev/sda1 rw\n";
        let mounts = "/dev/sdc1 /media/x vfat rw 0 0\n";
        let names: Vec<String> = backup_choices(&sys, mountinfo, mounts, "")
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(names, ["sdb"]);
        assert!(is_backup_disk(&sys, "sdb"));
        assert!(!is_backup_disk(&sys, "sde") && !is_backup_disk(&sys, "sdc"));
        fs::remove_dir_all(&sys).unwrap();
    }
}

//! Image definitions (format 2, roadmap M4.0): the TOML files under
//! `images/` that list an image's features and its facts. What goes into
//! an image (packages, services, kernel modules, mkinitfs features, health
//! files and files) comes only from the feature files it lists
//! (`features/NAME.toml`, ADR-008), which [`ImageDef::load`] merges here.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use edel::features::{self, Feature, Services};
use serde::Deserialize;

use crate::boot;
use crate::guard;

/// The only definition format this version of `edel` understands. Every
/// definition lives in this repository, so a bump converts them all in the
/// same PR, and the older format is refused.
pub const FORMAT: u32 = 2;

/// A definition as written.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DefFile {
    #[allow(dead_code)]
    format: u32,
    name: String,
    variant: Variant,
    arch: String,
    hostname: Option<String>,
    /// Feature names, merged in this order.
    features: Vec<String>,
    /// Switchable features shipped with their services off.
    #[serde(default)]
    off: Vec<String>,
    /// Switchable features on by default where there is no screen (M8.17).
    #[serde(default)]
    headless: Vec<String>,
    /// Add-ons built from this image's root (M7.2a).
    #[serde(default)]
    addons: Vec<String>,
    /// Refused with a pointer to the owner: the Alpine branch is the
    /// `base` feature's (M5.27).
    alpine: Option<toml::Value>,
    vm: Option<Vm>,
    #[serde(default)]
    image: ImageFacts,
    #[serde(default)]
    release: ReleaseKeys,
}

/// A feature file found next to a definition.
#[derive(Debug)]
pub struct Listed {
    pub name: String,
    /// `features/NAME.toml`
    pub path: PathBuf,
    /// The file's text, copied into the image as it is.
    pub text: String,
    /// `features/NAME/`, when the feature ships files.
    pub files: Option<PathBuf>,
    pub feature: Feature,
    /// The features an add-on is made of, its `features` list (M8.17c);
    /// empty for a feature and for an add-on of its own packages.
    pub members: Vec<Listed>,
}

impl Listed {
    /// This add-on and the features it is made of: what its build installs
    /// and ships.
    pub fn parts(&self) -> impl Iterator<Item = &Listed> {
        std::iter::once(self).chain(&self.members)
    }
}

/// An image definition with its features merged.
#[derive(Debug)]
pub struct ImageDef {
    pub name: String,
    pub variant: Variant,
    pub arch: String,
    pub hostname: Option<String>,
    pub alpine: Alpine,
    pub vm: Option<Vm>,
    pub image: ImageFacts,
    pub release: ReleaseKeys,
    /// The listed features, in order.
    pub features: Vec<Listed>,
    /// The add-ons built from the image's root, in order (M7.2a). Their
    /// packages and services are not the image's.
    pub addons: Vec<Listed>,
    /// Switchable features shipped with their services off, written as
    /// `EDEL_SERVICES_OFF` in os-release.
    pub off: Vec<String>,
    /// Switchable features on by default on a machine with no screen,
    /// written as `EDEL_SERVICES_HEADLESS` (M8.17).
    pub headless: Vec<String>,
    /// The packages of every listed feature, each once, in order.
    pub packages: Vec<String>,
    /// The services to enable: those of the features not in `off`.
    pub services: Services,
    /// The modules the initramfs loads first (`modules=`), in order.
    pub modules: Vec<String>,
    /// The mkinitfs features, sorted.
    pub initramfs: Vec<String>,
    /// The health files the boot guard waits for (`EDEL_HEALTH`).
    pub health: Vec<String>,
    /// Those of `health` only a machine with a screen waits for: the
    /// health of the features marked `screen` (`EDEL_HEALTH_SCREEN`, M8.17).
    pub health_screen: Vec<String>,
    /// Our own programs to copy to `/usr/bin`, each once, in order.
    pub programs: Vec<String>,
    /// What to keep of the packages' files under a folder (M5.30), one
    /// `[[keep]]` per folder.
    pub keep: Vec<edel::keep::Keep>,
    /// The files the features take out of their packages (M8.118).
    pub drop: Vec<String>,
    /// The default apps, the `apps` feature's `flatpak` list (M6.2), which
    /// the build installs onto the data partition.
    pub apps: Vec<String>,
    /// The default apps that come from our own repository, its
    /// `flatpak_own` (M10.13).
    pub apps_own: Vec<String>,
    /// The default apps a release dropped, the apps feature's
    /// `flatpak_dropped` (M6.2), kept for each person who used them.
    pub apps_dropped: Vec<String>,
}

/// `[release]`: public key files (relative to the definition) that may sign
/// this image's updates, copied to `/usr/share/edel/keys/` (M1.6).
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseKeys {
    #[serde(default)]
    pub public_keys: Vec<PathBuf>,
}

/// `[image]`: how long `edel boot guard` waits for the health files before
/// the watchdog restarts the machine (M1.5), as `EDEL_HEALTH_TIMEOUT`. The
/// health files themselves come from the features.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageFacts {
    #[serde(default = "default_health_timeout")]
    pub health_timeout: u64,
}

impl Default for ImageFacts {
    fn default() -> Self {
        ImageFacts {
            health_timeout: default_health_timeout(),
        }
    }
}

fn default_health_timeout() -> u64 {
    guard::DEFAULT_TIMEOUT
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variant {
    Container,
    Vm,
}

pub use edel::features::Alpine;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vm {
    /// Alpine kernel flavor; a feature must install `linux-<flavor>`.
    pub kernel: String,
    /// Size of each of the two root slots on the disk (ADR-006).
    pub slot_mib: u64,
    /// Kernel arguments added to the ones the A/B boot needs, for example
    /// the console to use. `modules=` is not one of them: `edel image
    /// build` writes it from the features' `modules`.
    #[serde(default)]
    pub cmdline: String,
    /// Size of the data partition in the image (M1.2). It grows to the
    /// end of the disk on first boot, so it only needs room for a start.
    #[serde(default = "default_data_mib")]
    pub data_mib: u64,
    /// Add-ons of this image the disk image holds on its data partition
    /// and turns on (M8.17c): the stick carries the desktop, so a person
    /// who starts or installs from it has the desktop with no extra step.
    #[serde(default)]
    pub carry: Vec<String>,
    /// Which default apps the disk image holds on its data partition
    /// (M6.2). The stick holds ours alone (M8.108): the first connection to
    /// the internet installs the others, as `edel boot default-apps` does.
    #[serde(default)]
    pub carry_apps: CarryApps,
    /// Whether the build also writes `IMAGE.iso` (M8.95): the same slot A
    /// and carried add-ons on an ISO that starts live, from a DVD, a stick
    /// or a Ventoy stick, and installs as the disk image does.
    #[serde(default)]
    pub iso: bool,
}

fn default_data_mib() -> u64 {
    64
}

/// The default apps a disk image holds (`[vm] carry_apps`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CarryApps {
    /// Those of Flathub
    #[default]
    Flathub,
    /// Those of our own repository
    Own,
    /// None of them
    None,
}

/// Where a definition's features come from: `features/` in its own
/// directory, if there is one (CI's test features, under `ci/`), and the
/// repository's, the `features/` of the nearest directory above that also
/// holds `images/`.
pub fn feature_dirs(def_dir: &Path) -> Result<Vec<PathBuf>> {
    let dir = fs::canonicalize(def_dir)
        .with_context(|| format!("finding the directory {}", def_dir.display()))?;
    let mut dirs = Vec::new();
    if dir.join("features").is_dir() {
        dirs.push(dir.join("features"));
    }
    let Some(repo) = dir
        .ancestors()
        .find(|d| d.join("features").is_dir() && d.join("images").is_dir())
    else {
        bail!(
            "no directory at or above {} holds both features/ and images/",
            dir.display()
        );
    };
    if !dirs.contains(&repo.join("features")) {
        dirs.push(repo.join("features"));
    }
    Ok(dirs)
}

/// Every feature in `dirs`, each checked strictly. A name found twice, a
/// `NAME/` without its `NAME.toml` and anything else in a features
/// directory are refused, so a dropped feature leaves nothing behind.
pub fn find_features(dirs: &[PathBuf]) -> Result<BTreeMap<String, Listed>> {
    let mut found: BTreeMap<String, Listed> = BTreeMap::new();
    for dir in dirs {
        let mut entries: Vec<PathBuf> = fs::read_dir(dir)
            .with_context(|| format!("reading {}", dir.display()))?
            .map(|e| e.map(|e| e.path()))
            .collect::<std::io::Result<_>>()?;
        entries.sort();
        for path in entries {
            let file_name = path.file_name().unwrap_or_default().to_string_lossy();
            if path.is_dir() {
                if !dir.join(format!("{file_name}.toml")).is_file() {
                    bail!("{} has no {file_name}.toml beside it", path.display());
                }
                continue;
            }
            let Some(name) = file_name.strip_suffix(".toml") else {
                bail!("{} is neither NAME.toml nor NAME/", path.display());
            };
            if let Some(other) = found.get(name) {
                bail!(
                    "feature {name} is both {} and {}",
                    other.path.display(),
                    path.display()
                );
            }
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            let feature = features::check(name, &text)
                .with_context(|| format!("checking feature file {}", path.display()))?;
            let files = Some(dir.join(name)).filter(|d| d.is_dir());
            found.insert(
                name.to_string(),
                Listed {
                    name: name.to_string(),
                    path: path.clone(),
                    text,
                    files,
                    feature,
                    members: Vec::new(),
                },
            );
        }
    }
    Ok(found)
}

/// Every file below `dir` (not directories), relative to it.
fn files_below(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut todo = vec![PathBuf::new()];
    while let Some(rel) = todo.pop() {
        for entry in fs::read_dir(dir.join(&rel))? {
            let entry = entry?;
            let path = rel.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                todo.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Appends the entries of `from` that `to` lacks.
fn add_new(to: &mut Vec<String>, from: &[String]) {
    for item in from {
        if !to.contains(item) {
            to.push(item.clone());
        }
    }
}

impl ImageDef {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path)
            .with_context(|| format!("reading image definition {}", path.display()))?;
        let def_dir = path.parent().filter(|d| !d.as_os_str().is_empty());
        let found = feature_dirs(def_dir.unwrap_or(Path::new(".")))
            .and_then(|dirs| find_features(&dirs))
            .with_context(|| format!("finding the features of {}", path.display()))?;
        Self::merge(&text, found)
            .with_context(|| format!("checking image definition {}", path.display()))
    }

    /// Reads the definition `text` and merges the features it lists from
    /// `found`: packages, services, modules, mkinitfs features and health
    /// as sets, in the order listed.
    pub fn merge(text: &str, mut found: BTreeMap<String, Listed>) -> Result<Self> {
        let table: toml::Table = toml::from_str(text).context("parsing the definition")?;
        match table.get("format").and_then(|f| f.as_integer()) {
            Some(2) => {}
            Some(1) => bail!(
                "format 1 is no longer read: a definition lists features now (format 2, docs/FEATURES.md)"
            ),
            Some(n) => bail!("format {n} is not supported; this edel understands format {FORMAT}"),
            None => bail!("the definition has no format; add format = {FORMAT} at the top"),
        }
        let file: DefFile = toml::Value::Table(table).try_into()?;

        let known: Vec<String> = found.keys().cloned().collect();
        for name in &file.addons {
            if file.features.contains(name) {
                bail!("{}", both_refusal(name));
            }
        }
        let mut listed: Vec<Listed> = Vec::new();
        for name in &file.features {
            if listed.iter().any(|l| &l.name == name) {
                bail!("feature {name} is listed twice");
            }
            let Some(feature) = found.remove(name) else {
                bail!(
                    "unknown feature {name}; the features are {}",
                    known.join(", ")
                );
            };
            listed.push(feature);
        }
        for (key, names) in [("off", &file.off), ("headless", &file.headless)] {
            for name in names {
                match listed.iter().find(|l| &l.name == name) {
                    None => bail!("{key} lists {name}, which is not in features"),
                    Some(l) if !l.feature.switchable => {
                        bail!("{key} lists {name}, which is not switchable")
                    }
                    Some(_) => {}
                }
            }
        }

        let mut packages = Vec::new();
        let mut services = Services::default();
        let mut runlevel: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
        let mut modules = Vec::new();
        let mut initramfs = Vec::new();
        let mut health = Vec::new();
        let mut health_screen = Vec::new();
        let mut health_always = Vec::new();
        let mut programs = Vec::new();
        let mut keep: Vec<(edel::keep::Keep, String)> = Vec::new();
        let mut drop = Vec::new();
        let mut shipped: BTreeMap<PathBuf, &str> = BTreeMap::new();
        for l in &listed {
            let f = &l.feature;
            add_new(&mut packages, &f.packages);
            for (level, service) in f.services.entries() {
                match runlevel.get(service) {
                    Some((other_level, other)) if *other_level != level => bail!(
                        "service {service} is in {other_level} in {other} and in {level} in {}; a service has one runlevel",
                        l.name
                    ),
                    _ => {
                        runlevel.insert(service, (level, &l.name));
                    }
                }
                if !file.off.contains(&l.name) {
                    services.add(level, service);
                }
            }
            add_new(&mut modules, &f.modules);
            add_new(&mut initramfs, &f.initramfs);
            add_new(&mut health, &f.health);
            if f.screen {
                add_new(&mut health_screen, &f.health);
            } else {
                add_new(&mut health_always, &f.health);
            }
            add_new(&mut programs, &f.programs);
            add_new(&mut drop, &f.drop);
            for k in &f.keep {
                let under = k.under.trim_matches('/');
                if let Some((_, other)) = keep
                    .iter()
                    .find(|(o, _)| o.under.trim_matches('/') == under)
                {
                    bail!(
                        "both {other} and {} say what to keep under /{under}; one feature owns a folder's list",
                        l.name
                    );
                }
                keep.push((k.clone(), l.name.clone()));
            }
            if let Some(dir) = &l.files {
                for path in files_below(dir)? {
                    if let Some(other) = shipped.insert(path.clone(), &l.name) {
                        bail!(
                            "{} is shipped by both {other} and {}; a file belongs to one feature",
                            path.display(),
                            l.name
                        );
                    }
                }
            }
        }
        initramfs.sort();
        // A health a feature without `screen` lists too is waited for everywhere.
        health_screen.retain(|h| !health_always.contains(h));
        if file.alpine.is_some() {
            bail!(
                "[alpine] belongs to the base feature (features/base.toml), which every image lists, so the branch is written once (M5.27); remove it here"
            );
        }
        let owners: Vec<(&str, &Alpine)> = listed
            .iter()
            .filter_map(|l| l.feature.alpine.as_ref().map(|a| (l.name.as_str(), a)))
            .collect();
        let alpine = match owners.as_slice() {
            [(_, alpine)] => (*alpine).clone(),
            [(one, _), (two, _), ..] => {
                bail!("both {one} and {two} name the Alpine branch; only the base feature does")
            }
            [] => bail!("no feature names the Alpine branch; list the base feature first"),
        };

        // An add-on's apps (M7.9) are installed by edel settings apply for
        // the people who chose it, never baked into an image, even where
        // the add-on is built in.
        let apps: Vec<String> = listed
            .iter()
            .filter(|l| !l.feature.addon)
            .flat_map(|l| l.feature.flatpak.iter().cloned())
            .collect();
        let apps_own: Vec<String> = listed
            .iter()
            .flat_map(|l| l.feature.flatpak_own.iter().cloned())
            .collect();
        let apps_dropped: Vec<String> = listed
            .iter()
            .flat_map(|l| l.feature.flatpak_dropped.iter().cloned())
            .collect();
        let mut def = ImageDef {
            name: file.name,
            variant: file.variant,
            arch: file.arch,
            hostname: file.hostname,
            alpine,
            vm: file.vm,
            image: file.image,
            release: file.release,
            features: listed,
            addons: Vec::new(),
            off: file.off,
            headless: file.headless,
            packages,
            services,
            modules,
            initramfs,
            health,
            health_screen,
            programs,
            keep: keep.into_iter().map(|(k, _)| k).collect(),
            drop,
            apps,
            apps_own,
            apps_dropped,
        };
        for name in &file.addons {
            let addon = take_addon(&def, &[], name, &mut found, &known)?;
            def.addons.push(addon);
        }
        // The default apps come with the desktop the stick carries (M8.17c).
        let carry = def
            .vm
            .as_ref()
            .map(|vm| vm.carry.clone())
            .unwrap_or_default();
        for name in &carry {
            let Some(addon) = def.addons.iter().find(|l| &l.name == name) else {
                bail!("carry lists {name}, which is not in addons");
            };
            for part in addon.parts() {
                def.apps.extend(part.feature.flatpak.iter().cloned());
                def.apps_own
                    .extend(part.feature.flatpak_own.iter().cloned());
                def.apps_dropped
                    .extend(part.feature.flatpak_dropped.iter().cloned());
            }
        }
        def.validate()?;
        Ok(def)
    }

    fn validate(&self) -> Result<()> {
        if !is_simple_name(&self.name) {
            bail!("name {:?} must use only a-z, 0-9 and '-'", self.name);
        }
        if !is_simple_name(&self.arch.replace('_', "-")) {
            bail!("arch {:?} is not a valid architecture name", self.arch);
        }
        if let Some(hostname) = &self.hostname {
            if !is_simple_name(hostname) {
                bail!("hostname {hostname:?} must use only a-z, 0-9 and '-'");
            }
        }
        if self.alpine.repositories.is_empty() {
            bail!("alpine.repositories must list at least one repository");
        }
        if let Some(digest) = &self.alpine.image_digest {
            let hex = digest.strip_prefix("sha256:").unwrap_or("");
            if hex.len() != 64
                || !hex
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                bail!(
                    "alpine.image_digest {digest:?} must be sha256: and 64 lowercase hex digits, as `docker buildx imagetools inspect alpine:BRANCH` prints it"
                );
            }
        }
        let ends = &self.alpine.fixes_until;
        if !ends.is_empty() {
            for (repo, day) in ends {
                if !edel::version::is_date(day) {
                    bail!(
                        "alpine.fixes_until.{repo} {day:?} must be a day written YYYY-MM-DD, the repository's eol_date in alpinelinux.org/releases.json"
                    );
                }
            }
            if let Some(repo) = self
                .alpine
                .repositories
                .iter()
                .find(|r| !ends.contains_key(*r))
            {
                bail!(
                    "alpine.fixes_until has no date for the repository {repo:?}; add `{repo} = \"YYYY-MM-DD\"`, its eol_date in alpinelinux.org/releases.json"
                );
            }
        }
        crate::account_ids::check(&self.alpine.users, &self.alpine.groups)?;
        if self.packages.is_empty() {
            bail!("the features install no package; list the base feature");
        }
        for name in &self.health {
            if guard::health_file(name).is_none() {
                bail!("health {name:?} is not a health name: use only a-z, 0-9 and '-'");
            }
            if !guard::is_built_in(name) && !self.writes_health(name)? {
                bail!(
                    "health {name:?} is never written: no feature of this image ships a file that writes $health_dir/{name}, so the boot guard would wait for it in vain and every update would fall back"
                );
            }
        }
        match (self.variant, &self.vm) {
            (Variant::Vm, None) => bail!("a vm image needs a [vm] section"),
            (Variant::Container, Some(_)) => {
                bail!("a container image must not have a [vm] section")
            }
            (Variant::Container, None) => {
                if !self.health.is_empty() {
                    bail!("a container has no boot guard, so no feature of it may list health");
                }
            }
            (Variant::Vm, Some(vm)) => {
                if self.health.is_empty() {
                    bail!(
                        "a vm image needs a feature with health, the files the boot guard waits for"
                    );
                }
                if self.modules.is_empty() || self.initramfs.is_empty() {
                    bail!(
                        "a vm image needs features with modules and initramfs, or it cannot find its root"
                    );
                }
                if self.image.health_timeout < 10 {
                    bail!("image.health_timeout must be at least 10 seconds");
                }
                let kernel_pkg = format!("linux-{}", vm.kernel);
                if !self.packages.contains(&kernel_pkg) {
                    bail!(
                        "vm.kernel is {:?} but no feature installs {kernel_pkg}",
                        vm.kernel
                    );
                }
                if vm.slot_mib < 64 {
                    bail!("vm.slot_mib must be at least 64");
                }
                if vm.data_mib < 16 {
                    bail!("vm.data_mib must be at least 16");
                }
                if vm
                    .cmdline
                    .split_whitespace()
                    .any(|a| a.starts_with("modules="))
                {
                    bail!(
                        "vm.cmdline must not set modules=; edel image build writes it from the features"
                    );
                }
                if boot::names_a_screen_console(&vm.cmdline) {
                    bail!(
                        "vm.cmdline {:?} names the screen as a console; leave it out, as GRUB adds {} itself on every start that shows its messages",
                        vm.cmdline,
                        boot::SCREEN_CONSOLE
                    );
                }
                if !boot::is_safe_cmdline(&vm.cmdline) {
                    bail!(
                        "vm.cmdline {:?} may only hold plain kernel arguments",
                        vm.cmdline
                    );
                }
                boot::efi_target(&self.arch)?;
            }
        }
        Ok(())
    }

    /// Repository URLs, one per line, as Alpine's `/etc/apk/repositories`
    /// expects them; edge's last, tagged `@edge`, so apk takes from them
    /// only a package named `NAME@edge`.
    pub fn repositories_file(&self) -> String {
        let mirror = self.alpine.mirror.trim_end_matches('/');
        let branch = self
            .alpine
            .repositories
            .iter()
            .map(|repo| format!("{mirror}/{}/{repo}\n", self.alpine.branch));
        let edge = self
            .alpine
            .edge
            .iter()
            .map(|repo| format!("@edge {mirror}/edge/{repo}\n"));
        branch.chain(edge).collect()
    }

    /// File name stem shared by every output of this image.
    pub fn stem(&self) -> String {
        format!("{}-{}", self.name, self.arch)
    }
}

impl ImageDef {
    /// Whether a file one of the features ships writes the health file
    /// `name`, as `$health_dir/NAME` from `places.sh` (M1.11).
    fn writes_health(&self, name: &str) -> Result<bool> {
        let needle = format!("$health_dir/{name}");
        for dir in self.features.iter().filter_map(|l| l.files.as_ref()) {
            for path in files_below(dir)? {
                let text = fs::read(dir.join(&path)).unwrap_or_default();
                if String::from_utf8_lossy(&text).contains(&needle) {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// The refusal of a name that is both a feature and an add-on of one
/// image: an image builds a feature in or offers it as an add-on, not both.
fn both_refusal(name: &str) -> String {
    format!(
        "{name} is both a feature and an add-on of this image; an image builds a feature in or offers it as an add-on, not both"
    )
}

/// Takes add-on `name` out of `found` with the features it is made of
/// (M8.17c), and checks it: `earlier` are the add-ons resolved before it
/// beside the image's own, which an `on` names and whose parts it may not
/// share. `known` lists every feature, for the message.
pub fn take_addon(
    image: &ImageDef,
    earlier: &[Listed],
    name: &str,
    found: &mut BTreeMap<String, Listed>,
    known: &[String],
) -> Result<Listed> {
    let before: Vec<&Listed> = image.addons.iter().chain(earlier).collect();
    if before.iter().any(|l| l.name == name) {
        bail!("add-on {name} is listed twice");
    }
    if before
        .iter()
        .any(|l| l.members.iter().any(|m| m.name == name))
    {
        bail!("{name} is a part of another add-on of this image, so it is not an add-on too");
    }
    let Some(mut addon) = found.remove(name) else {
        bail!(
            "unknown feature {name}; the features are {}",
            known.join(", ")
        );
    };
    for part in addon.feature.features.clone() {
        if image.features.iter().any(|l| l.name == part) {
            bail!(
                "{part} is both a feature of this image and a part of add-on {name}; an image builds a feature in or carries it in an add-on, not both"
            );
        }
        if let Some(other) = before
            .iter()
            .find(|l| l.name == part || l.members.iter().any(|m| m.name == part))
        {
            bail!(
                "{part} is a part of add-on {name} and of {}; a feature is a part of one add-on",
                other.name
            );
        }
        let Some(member) = found.remove(&part) else {
            bail!(
                "add-on {name} is made of {part}, which is no feature; the features are {}",
                known.join(", ")
            );
        };
        if member.feature.addon {
            bail!(
                "add-on {name} is made of {part}, which is an add-on itself; its parts are features"
            );
        }
        addon.members.push(member);
    }
    if let Some(base) = &addon.feature.on {
        match before.iter().find(|l| &l.name == base) {
            None => bail!(
                "add-on {name} is built on {base}, which is not an add-on listed before it in this image"
            ),
            Some(l) if l.feature.on.is_some() => bail!(
                "add-on {name} is built on {base}, which is built on another add-on; an add-on is built on the image or on one add-on over it"
            ),
            Some(_) => {}
        }
    }
    check_addon(image, &addon)?;
    Ok(addon)
}

/// Refuses an add-on the image cannot build (M7.2a). `merge` checks the
/// definition's own add-ons and `edel image build --addon` the test ones,
/// with these same rules, for the add-on and each feature it is made of.
pub fn check_addon(image: &ImageDef, listed: &Listed) -> Result<()> {
    let name = &listed.name;
    if image.variant == Variant::Container {
        bail!("an add-on needs a bootable image; container images have none");
    }
    if !listed.feature.addon {
        bail!("add-on {name}: its feature file has no addon = true");
    }
    if image.features.iter().any(|l| &l.name == name) {
        bail!("{}", both_refusal(name));
    }
    for part in listed.parts() {
        let feature = &part.feature;
        // The kernel's and the initramfs's parts are the image's: an
        // add-on mounts over /usr once the system has started (M8.17c).
        if !feature.modules.is_empty() || !feature.initramfs.is_empty() || feature.alpine.is_some()
        {
            bail!(
                "add-on {name}: {} names kernel modules, mkinitfs features or the Alpine branch, which belong to the image",
                part.name
            );
        }
    }
    Ok(())
}

fn is_simple_name(s: &str) -> bool {
    features::is_name(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VM: &str = r#"
        format = 2
        name = "edel-vm"
        variant = "vm"
        arch = "x86_64"
        hostname = "edel"
        features = ["base", "boot", "ssh"]

        [vm]
        kernel = "virt"
        slot_mib = 1024
        cmdline = "console=ttyS0"
    "#;

    const FEATURES: [(&str, &str); 4] = [
        (
            "base",
            r#"format = 1
            summary = "base"
            why = "w"
            packages = ["alpine-base"]
            modules = ["ext4", "overlay"]
            [services]
            sysinit = ["devfs"]
            [alpine]
            branch = "v3.24"
            mirror = "https://dl-cdn.alpinelinux.org/alpine/"
            repositories = ["main", "community"]
            "#,
        ),
        (
            "boot",
            r#"format = 1
            summary = "boot"
            why = "w"
            packages = ["linux-virt", "alpine-base"]
            modules = ["softdog", "ext4"]
            initramfs = ["virtio", "base"]
            health = ["default-runlevel"]
            [services]
            boot = ["hostname"]
            "#,
        ),
        (
            "ssh",
            r#"format = 1
            summary = "ssh"
            why = "w"
            packages = ["openssh-server"]
            switchable = true
            [services]
            default = ["sshd"]
            "#,
        ),
        (
            "dbus-user",
            r#"format = 1
            summary = "another feature that needs dbus"
            why = "w"
            packages = ["dbus"]
            [services]
            default = ["dbus"]
            "#,
        ),
    ];

    fn listed(name: &str, text: &str) -> Listed {
        Listed {
            name: name.into(),
            path: PathBuf::from(format!("features/{name}.toml")),
            text: text.into(),
            files: None,
            feature: features::check(name, text).unwrap(),
            members: Vec::new(),
        }
    }

    fn found() -> BTreeMap<String, Listed> {
        FEATURES
            .iter()
            .map(|(name, text)| (name.to_string(), listed(name, text)))
            .collect()
    }

    fn parse(text: &str) -> Result<ImageDef> {
        ImageDef::merge(text, found())
    }

    #[test]
    fn merges_the_features_in_order() {
        let def = parse(VM).unwrap();
        assert_eq!(def.variant, Variant::Vm);
        assert_eq!(def.stem(), "edel-vm-x86_64");
        assert_eq!(
            def.packages,
            ["alpine-base", "linux-virt", "openssh-server"]
        );
        assert_eq!(
            def.services.entries(),
            [
                ("sysinit", "devfs"),
                ("boot", "hostname"),
                ("default", "sshd")
            ]
        );
        assert_eq!(def.modules, ["ext4", "overlay", "softdog"]);
        assert_eq!(def.initramfs, ["base", "virtio"]);
        assert_eq!(def.health, ["default-runlevel"]);
        let order = parse(&VM.replace(r#"["base", "boot", "ssh"]"#, r#"["boot", "base", "ssh"]"#));
        assert_eq!(order.unwrap().modules, ["softdog", "ext4", "overlay"]);
    }

    #[test]
    fn a_service_two_features_list_is_enabled_once() {
        let text = FEATURES[3]
            .1
            .replace("summary = \"another", "summary = \"a second");
        let mut found = found();
        found.insert("dbus-too".into(), listed("dbus-too", &text));
        let def = ImageDef::merge(
            &VM.replace(r#""ssh"]"#, r#""ssh", "dbus-user", "dbus-too"]"#),
            found,
        )
        .unwrap();
        assert_eq!(def.services.default, ["sshd", "dbus"]);
        assert_eq!(def.packages.iter().filter(|p| *p == "dbus").count(), 1);
    }

    #[test]
    fn off_keeps_the_packages_and_drops_the_services() {
        let def = parse(&VM.replace("[vm]", "off = [\"ssh\"]\n[vm]")).unwrap();
        assert!(def.packages.contains(&"openssh-server".to_string()));
        assert!(def.services.default.is_empty());
        assert_eq!(def.off, ["ssh"]);
    }

    #[test]
    fn refuses_what_the_merge_cannot_settle() {
        let cases = [
            (
                VM.replace(r#""ssh"]"#, r#""ssh", "bluetooth"]"#),
                "unknown feature bluetooth; the features are base, boot, dbus-user, ssh",
            ),
            (VM.replace(r#""ssh"]"#, r#""ssh", "ssh"]"#), "listed twice"),
            (
                VM.replace("[vm]", "off = [\"dbus-user\"]\n[vm]"),
                "off lists dbus-user, which is not in features",
            ),
            (
                VM.replace("[vm]", "off = [\"base\"]\n[vm]"),
                "off lists base, which is not switchable",
            ),
        ];
        for (text, message) in cases {
            let err = parse(&text).unwrap_err();
            assert!(format!("{err:#}").contains(message), "{err:#}");
        }
    }

    #[test]
    fn refuses_one_service_in_two_runlevels() {
        let mut found = found();
        let text = FEATURES[3]
            .1
            .replace("default = [\"dbus\"]", "boot = [\"sshd\"]");
        found.insert("dbus-user".into(), listed("dbus-user", &text));
        let err =
            ImageDef::merge(&VM.replace(r#""ssh"]"#, r#""ssh", "dbus-user"]"#), found).unwrap_err();
        assert!(
            err.to_string()
                .contains("service sshd is in default in ssh and in boot in dbus-user"),
            "{err}"
        );
    }

    #[test]
    fn refuses_a_file_two_features_ship() {
        let dir = std::env::temp_dir().join(format!("edel-def-files-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for name in ["base", "ssh"] {
            fs::create_dir_all(dir.join(name).join("etc")).unwrap();
            fs::write(dir.join(name).join("etc/motd"), name).unwrap();
        }
        let mut found = found();
        for name in ["base", "ssh"] {
            found.get_mut(name).unwrap().files = Some(dir.join(name));
        }
        let err = ImageDef::merge(VM, found).unwrap_err();
        fs::remove_dir_all(&dir).unwrap();
        assert!(
            err.to_string()
                .contains("etc/motd is shipped by both base and ssh"),
            "{err}"
        );
    }

    #[test]
    fn finds_features_beside_the_definition_and_above_it() {
        let dir = std::env::temp_dir().join(format!("edel-def-dirs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let repo = dir.join("repo");
        fs::create_dir_all(repo.join("features/ssh")).unwrap();
        fs::create_dir_all(repo.join("images")).unwrap();
        fs::create_dir_all(repo.join("ci/test/features")).unwrap();
        // A features/ above the definition that is not the repository's
        // is not looked in.
        fs::create_dir_all(repo.join("ci/features")).unwrap();
        fs::write(repo.join("features/ssh.toml"), FEATURES[2].1).unwrap();
        fs::write(repo.join("ci/test/features/base.toml"), FEATURES[0].1).unwrap();
        let dirs = feature_dirs(&repo.join("ci/test")).unwrap();
        assert_eq!(dirs, [repo.join("ci/test/features"), repo.join("features")]);
        let found = find_features(&dirs).unwrap();
        assert_eq!(found.keys().collect::<Vec<_>>(), ["base", "ssh"]);
        assert_eq!(found["ssh"].files, Some(repo.join("features/ssh")));
        assert_eq!(found["base"].files, None);

        fs::write(repo.join("ci/test/features/ssh.toml"), FEATURES[2].1).unwrap();
        let err = find_features(&dirs).unwrap_err();
        assert!(err.to_string().contains("feature ssh is both"), "{err}");
        fs::remove_file(repo.join("ci/test/features/ssh.toml")).unwrap();

        fs::create_dir_all(repo.join("features/gone")).unwrap();
        let err = find_features(&dirs).unwrap_err();
        assert!(
            err.to_string().contains("has no gone.toml beside it"),
            "{err}"
        );
        fs::remove_dir(repo.join("features/gone")).unwrap();

        fs::write(
            repo.join("features/ssh.toml"),
            format!("shiny = 1\n{}", FEATURES[2].1),
        )
        .unwrap();
        let err = find_features(&dirs).unwrap_err();
        assert!(
            format!("{err:#}").contains("unknown field shiny"),
            "{err:#}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_repositories_without_double_slashes() {
        let mut def = parse(VM).unwrap();
        def.alpine.edge.clear();
        assert_eq!(
            def.repositories_file(),
            "https://dl-cdn.alpinelinux.org/alpine/v3.24/main\n\
             https://dl-cdn.alpinelinux.org/alpine/v3.24/community\n"
        );
        let mut edge = parse(VM).unwrap();
        edge.alpine.edge = vec!["community".into()];
        assert!(
            edge.repositories_file().ends_with(
                "/v3.24/community\n@edge https://dl-cdn.alpinelinux.org/alpine/edge/community\n"
            ),
            "{}",
            edge.repositories_file()
        );
    }

    #[test]
    fn refuses_format_1_and_unknown_formats() {
        let err = parse(&VM.replace("format = 2", "format = 1")).unwrap_err();
        assert!(err.to_string().contains("format 1 is no longer read"));
        let err = parse(&VM.replace("format = 2", "format = 3")).unwrap_err();
        assert!(err.to_string().contains("format 3 is not supported"));
    }

    #[test]
    fn a_vm_needs_health_and_its_kernel_from_its_features() {
        let err = parse(&VM.replace(r#""boot", "#, "")).unwrap_err();
        assert!(
            err.to_string().contains("needs a feature with health"),
            "{err}"
        );
        let err = parse(&VM.replace(r#"kernel = "virt""#, r#"kernel = "lts""#)).unwrap_err();
        assert!(
            err.to_string().contains("no feature installs linux-lts"),
            "{err}"
        );
        let mut found = found();
        let unknown = FEATURES[1]
            .1
            .replace("\"default-runlevel\"", "\"desktop-ish\"");
        found.insert("boot".into(), listed("boot", &unknown));
        let err = ImageDef::merge(VM, found).unwrap_err();
        assert!(err.to_string().contains("is never written"), "{err}");
    }

    #[test]
    fn a_features_own_health_check_needs_a_file_that_writes_it() {
        let dir = std::env::temp_dir().join(format!("edel-def-health-{}", std::process::id()));
        let service = dir.join("etc/init.d/net-check");
        fs::create_dir_all(service.parent().unwrap()).unwrap();
        fs::write(&service, "touch \"$health_dir/elsewhere\"\n").unwrap();
        let with = |health: &str| {
            let mut found = found();
            let text = FEATURES[2].1.replace(
                "switchable = true",
                &format!("switchable = true\nhealth = [\"{health}\"]"),
            );
            let mut ssh = listed("ssh", &text);
            ssh.files = Some(dir.clone());
            found.insert("ssh".into(), ssh);
            ImageDef::merge(VM, found)
        };
        // Nothing writes $health_dir/network yet.
        let err = with("network").unwrap_err();
        assert!(
            err.to_string()
                .contains("no feature of this image ships a file that writes $health_dir/network"),
            "{err}"
        );
        fs::write(&service, "touch \"$health_dir/network\"\n").unwrap();
        let def = with("network").unwrap();
        assert_eq!(def.health, ["default-runlevel", "network"]);
        let err = with("No_Name").unwrap_err();
        assert!(err.to_string().contains("is not a health name"), "{err}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn leaves_the_module_list_to_the_builder() {
        let err = parse(&VM.replace("console=ttyS0", "console=ttyS0 modules=ext4")).unwrap_err();
        assert!(err.to_string().contains("must not set modules="));
    }

    #[test]
    fn rejects_kernel_arguments_grub_would_expand() {
        let err = parse(&VM.replace("console=ttyS0", "init=$evil")).unwrap_err();
        assert!(err.to_string().contains("plain kernel arguments"));
    }

    #[test]
    fn rejects_a_vm_for_an_arch_without_efi_boot() {
        assert!(parse(&VM.replace(r#"arch = "x86_64""#, r#"arch = "s390x""#)).is_err());
    }

    #[test]
    fn rejects_unknown_fields() {
        assert!(parse(&format!("{VM}\nsurprise = true")).is_err());
        let packages = VM.replace("[vm]", "[packages]\ninstall = [\"x\"]\n[vm]");
        assert!(parse(&packages).is_err());
    }

    #[test]
    fn rejects_unsafe_names() {
        assert!(parse(&VM.replace(r#"name = "edel-vm""#, r#"name = "../x""#)).is_err());
        assert!(parse(&VM.replace(r#"hostname = "edel""#, r#"hostname = "a b""#)).is_err());
    }

    /// An add-on that ships a service and files, as a test feature.
    const ADDON: &str = r#"format = 1
            summary = "a test add-on"
            why = "w"
            packages = ["hello"]
            addon = true
            [services]
            default = ["hello"]
            "#;

    /// The VM with `text`'s feature `hello` found and listed as the
    /// image's add-on, `addons` being the definition's list.
    fn with_addon(text: &str, addons: &str) -> Result<ImageDef> {
        let mut found = found();
        found.insert("hello".into(), listed("hello", text));
        ImageDef::merge(
            &VM.replace("[vm]", &format!("addons = {addons}\n[vm]")),
            found,
        )
    }

    #[test]
    fn builds_a_good_add_on_and_keeps_the_packages() {
        let def = with_addon(ADDON, r#"["hello"]"#).unwrap();
        assert_eq!(def.addons.len(), 1);
        assert_eq!(def.addons[0].name, "hello");
        let plain = parse(VM).unwrap();
        assert_eq!(def.packages, plain.packages);
        assert_eq!(def.services.entries(), plain.services.entries());
        assert!(!def.packages.contains(&"hello".to_string()));
        // A file-only add-on with a keep of its own files is fine too.
        let keep = format!("{ADDON}\n[[keep]]\nunder = \"usr/share/fonts\"\nfiles = [\"Noto*\"]\n");
        assert_eq!(
            with_addon(&keep, r#"["hello"]"#).unwrap().addons[0]
                .feature
                .keep
                .len(),
            1
        );
    }

    #[test]
    fn refuses_what_an_add_on_cannot_be() {
        let both = {
            let mut found = found();
            found.insert("hello".into(), listed("hello", ADDON));
            ImageDef::merge(
                &VM.replace(r#""ssh"]"#, r#""ssh", "hello"]"#)
                    .replace("[vm]", "addons = [\"hello\"]\n[vm]"),
                found,
            )
        };
        let cases: Vec<(Result<ImageDef>, &str)> = vec![
            (with_addon(ADDON, r#"["nope"]"#), "unknown feature nope"),
            (
                with_addon(ADDON, r#"["hello", "hello"]"#),
                "add-on hello is listed twice",
            ),
            (
                with_addon(&ADDON.replace("addon = true", ""), r#"["hello"]"#),
                "add-on hello: its feature file has no addon = true",
            ),
            (both, "hello is both a feature and an add-on of this image"),
            (
                with_addon(
                    &ADDON.replace(
                        "packages = [\"hello\"]",
                        "packages = [\"hello\"]\nmodules = [\"ext4\"]",
                    ),
                    r#"["hello"]"#,
                ),
                "names kernel modules, mkinitfs features or the Alpine branch, which belong to the image",
            ),
            (
                with_addon(
                    &ADDON.replace(
                        "packages = [\"hello\"]",
                        "packages = [\"hello\"]\ninitramfs = [\"base\"]",
                    ),
                    r#"["hello"]"#,
                ),
                "names kernel modules, mkinitfs features or the Alpine branch, which belong to the image",
            ),
            (
                with_addon(
                    &format!(
                        "{ADDON}\n[alpine]\nbranch = \"v3.24\"\nmirror = \"https://dl-cdn.alpinelinux.org/alpine/\"\nrepositories = [\"main\"]\n"
                    ),
                    r#"["hello"]"#,
                ),
                "names kernel modules, mkinitfs features or the Alpine branch, which belong to the image",
            ),
            (
                {
                    let mut found = found();
                    found.insert("hello".into(), listed("hello", ADDON));
                    ImageDef::merge(
                        &VM.replace("variant = \"vm\"", "variant = \"container\"")
                            .replace("[vm]", "addons = [\"hello\"]\n[vm]"),
                        found,
                    )
                },
                "an add-on needs a bootable image; container images have none",
            ),
        ];
        for (result, message) in cases {
            let err = result.unwrap_err();
            assert!(format!("{err:#}").contains(message), "{err:#}");
        }
    }

    #[test]
    fn an_addons_flatpak_apps_are_never_baked_in() {
        let with_apps = ADDON.replace(
            "addon = true",
            "addon = true\nflatpak = [\"org.example.App\"]",
        );
        // Accepted as an add-on (M7.9), and not among the image's apps.
        let def = with_addon(&with_apps, r#"["hello"]"#).unwrap();
        assert!(
            !def.apps.iter().any(|a| a == "org.example.App"),
            "{:?}",
            def.apps
        );
        // Built in, as CI's desktop image builds its add-ons: still not.
        let mut found = found();
        found.insert("hello".into(), listed("hello", &with_apps));
        let def = ImageDef::merge(&VM.replace(r#""ssh"]"#, r#""ssh", "hello"]"#), found).unwrap();
        assert!(
            !def.apps.iter().any(|a| a == "org.example.App"),
            "{:?}",
            def.apps
        );
    }

    /// The image `VM` with the add-ons `addons` and the features `extra`
    /// beside the usual ones, merged.
    fn with_parts(extra: &[(&str, &str)], addons: &str, vm: &str) -> Result<ImageDef> {
        let mut found = found();
        for (name, text) in extra {
            found.insert(name.to_string(), listed(name, text));
        }
        ImageDef::merge(
            &VM.replace("[vm]", &format!("addons = {addons}\n[vm]{vm}")),
            found,
        )
    }

    const PART: &str = "format = 1\nsummary = \"part\"\nwhy = \"w\"\npackages = [\"mesa\"]\nprograms = [\"edel-compositor\"]\nhealth = [\"compositor\"]\nscreen = true\n[services]\ndefault = [\"seatd\"]\n";
    const DESKTOP: &str =
        "format = 1\nsummary = \"desktop\"\naddon = true\nfeatures = [\"part\"]\n";
    const OVER: &str = "format = 1\nsummary = \"over\"\nwhy = \"w\"\npackages = [\"orca\"]\naddon = true\non = \"desktop\"\n";

    #[test]
    fn an_add_on_is_made_of_features_and_carried_on_the_disk() {
        let def = with_parts(
            &[("part", PART), ("desktop", DESKTOP), ("over", OVER)],
            r#"["desktop", "over"]"#,
            "\ncarry = [\"desktop\"]",
        )
        .unwrap();
        assert_eq!(def.addons[0].members.len(), 1);
        assert_eq!(
            def.addons[0]
                .parts()
                .map(|l| l.name.as_str())
                .collect::<Vec<_>>(),
            ["desktop", "part"]
        );
        // The parts are the add-on's, not the image's.
        assert!(!def.packages.contains(&"mesa".to_string()));
        assert!(!def.health.contains(&"compositor".to_string()));
        assert_eq!(def.vm.unwrap().carry, ["desktop"]);
    }

    #[test]
    fn refuses_parts_and_bases_an_add_on_cannot_have() {
        let modules = PART.replace("screen = true", "modules = [\"i915\"]");
        let cases = [
            (
                with_parts(
                    &[("part", PART), ("desktop", DESKTOP)],
                    r#"["desktop"]"#,
                    "\ncarry = [\"over\"]",
                ),
                "carry lists over, which is not in addons",
            ),
            (
                with_parts(&[("desktop", DESKTOP)], r#"["desktop"]"#, ""),
                "add-on desktop is made of part, which is no feature",
            ),
            (
                with_parts(
                    &[("part", &modules), ("desktop", DESKTOP)],
                    r#"["desktop"]"#,
                    "",
                ),
                "add-on desktop: part names kernel modules",
            ),
            (
                with_parts(
                    &[("part", PART), ("desktop", DESKTOP), ("over", OVER)],
                    r#"["over", "desktop"]"#,
                    "",
                ),
                "add-on over is built on desktop, which is not an add-on listed before it",
            ),
            (
                with_parts(
                    &[
                        ("part", PART),
                        ("desktop", DESKTOP),
                        ("over", OVER),
                        ("top", &OVER.replace("\"desktop\"", "\"over\"")),
                    ],
                    r#"["desktop", "over", "top"]"#,
                    "",
                ),
                "add-on top is built on over, which is built on another add-on",
            ),
            (
                with_parts(
                    &[
                        ("part", PART),
                        ("desktop", DESKTOP),
                        ("other", &DESKTOP.replace("desktop", "other")),
                    ],
                    r#"["desktop", "other"]"#,
                    "",
                ),
                "part is a part of add-on other and of desktop",
            ),
            (
                with_parts(
                    &[("part", PART), ("desktop", DESKTOP)],
                    r#"["desktop", "part"]"#,
                    "",
                ),
                "part is a part of another add-on of this image",
            ),
        ];
        for (result, message) in cases {
            let err = result.unwrap_err();
            assert!(format!("{err:#}").contains(message), "{err:#}");
        }
        let in_image = {
            let mut found = found();
            found.insert("part".into(), listed("part", PART));
            found.insert("desktop".into(), listed("desktop", DESKTOP));
            ImageDef::merge(
                &VM.replace(r#""ssh"]"#, r#""ssh", "part"]"#)
                    .replace("[vm]", "addons = [\"desktop\"]\n[vm]"),
                found,
            )
        };
        assert!(
            format!("{:#}", in_image.unwrap_err())
                .contains("part is both a feature of this image and a part of add-on desktop")
        );
    }

    /// The repository's definitions, merged from the repository's
    /// features.
    fn repo_def(name: &str) -> ImageDef {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../images/{name}.toml"));
        ImageDef::load(&path).unwrap()
    }

    fn sorted<T: Ord + Clone>(items: &[T]) -> Vec<T> {
        let mut items = items.to_vec();
        items.sort();
        items
    }

    /// M5.27: the Alpine branch has one owner, the base feature.
    #[test]
    fn only_the_base_feature_names_the_alpine_branch() {
        assert_eq!(parse(VM).unwrap().alpine.branch, "v3.24");
        let own = VM.replace("[vm]", "[alpine]\nbranch = \"v3.25\"\n[vm]");
        assert!(
            parse(&own)
                .unwrap_err()
                .to_string()
                .contains("belongs to the base feature")
        );
    }

    /// M3.9: the digest CI pins the build container to is written in the
    /// base feature, and checked there.
    #[test]
    fn the_alpine_image_digest_is_checked() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        let with = |d: &str| {
            let text = FEATURES[0].1.replace(
                "repositories = [\"main\", \"community\"]",
                &format!("repositories = [\"main\", \"community\"]\nimage_digest = \"{d}\""),
            );
            let mut found = found();
            found.insert("base".into(), listed("base", &text));
            ImageDef::merge(VM, found)
        };
        assert_eq!(
            with(&digest).unwrap().alpine.image_digest.as_deref(),
            Some(digest.as_str())
        );
        assert!(parse(VM).unwrap().alpine.image_digest.is_none());
        let wrong_hex = format!("sha256:{}", "g".repeat(64));
        for bad in ["v3.24", "sha256:abc", &digest.to_uppercase(), &wrong_hex] {
            assert!(
                with(bad).unwrap_err().to_string().contains("image_digest"),
                "{bad}"
            );
        }
    }

    /// M8.44: each repository's last day of fixes is the base's, checked
    /// there, and an image's is main's, the branch's own.
    #[test]
    fn the_alpine_fixes_until_dates_are_checked_and_main_s_counts() {
        let with = |dates: &str| {
            let text = FEATURES[0].1.replace(
                "repositories = [\"main\", \"community\"]",
                &format!("repositories = [\"main\", \"community\"]\nfixes_until = {{ {dates} }}"),
            );
            let mut found = found();
            found.insert("base".into(), listed("base", &text));
            ImageDef::merge(VM, found)
        };
        let def = with("main = \"2028-06-01\", community = \"2026-11-01\"").unwrap();
        assert_eq!(def.alpine.fixes_until(), Some("2028-06-01"));
        assert_eq!(parse(VM).unwrap().alpine.fixes_until(), None);
        let missing = with("main = \"2028-06-01\"").unwrap_err().to_string();
        assert!(
            missing.contains("no date for the repository \"community\""),
            "{missing}"
        );
        let bad = with("main = \"2028-6-1\", community = \"2026-11-01\"")
            .unwrap_err()
            .to_string();
        assert!(bad.contains("YYYY-MM-DD"), "{bad}");
        // The repository's own base has a date for every repository.
        assert!(repo_def("edel").alpine.fixes_until().is_some());
    }

    /// Roadmap M4.0: the container image made of features installs what
    /// main's format-1 definition did. The VM's became the one image
    /// (M8.17), which is no longer the same image.
    #[test]
    fn features_rebuild_the_format_1_container() {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/format1");
        let text = fs::read_to_string(fixtures.join("container.toml")).unwrap();
        let old: toml::Table = toml::from_str(&text).unwrap();
        let install: Vec<String> = old["packages"]["install"].clone().try_into().unwrap();
        let new = repo_def("container");
        assert_eq!(sorted(&new.packages), sorted(&install), "packages");
        assert!(new.services.entries().is_empty(), "services");
        assert_eq!(repo_def("edel").off, ["ssh"]);
    }

    /// Roadmap M4.0: dropping a feature from a definition drops exactly
    /// what it brought.
    #[test]
    fn dropping_ssh_from_the_vm_drops_sshd_and_openssh_server() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ci/vm/vm.toml");
        let text = fs::read_to_string(&path).unwrap();
        let without = text.replace(r#""ab-boot", "ssh", "kernel""#, r#""ab-boot", "kernel""#);
        assert_ne!(text, without);
        let dirs = feature_dirs(path.parent().unwrap()).unwrap();
        let with = ImageDef::merge(&text, find_features(&dirs).unwrap()).unwrap();
        let without = ImageDef::merge(&without, find_features(&dirs).unwrap()).unwrap();
        let lost: Vec<&String> = with
            .packages
            .iter()
            .filter(|p| !without.packages.contains(p))
            .collect();
        assert_eq!(lost, ["openssh-server"]);
        assert_eq!(without.packages.len(), with.packages.len() - 1);
        let lost: Vec<(&str, &str)> = with
            .services
            .entries()
            .into_iter()
            .filter(|e| !without.services.entries().contains(e))
            .collect();
        assert_eq!(lost, [("default", "sshd")]);
        assert_eq!(
            without.services.entries().len(),
            with.services.entries().len() - 1
        );
    }
}

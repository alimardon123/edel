//! `edel image build`: turns an image definition into a container tarball or
//! a bootable A/B VM disk, using Alpine's own `apk` to install packages.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;

use std::os::unix::fs::{FileExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use edel::features;

use crate::addons;
use crate::boot::{self, Layout};
use crate::def::{CarryApps, ImageDef, Listed, Variant};
use crate::run::{Runner, ensure_nothing_mounted_under};

const MIB: u64 = 1024 * 1024;

/// Where Alpine keeps its trusted package signing keys. The build host must
/// be Alpine (or the alpine container) so these are present and trusted.
const HOST_KEYS: &str = "/etc/apk/keys";

pub struct Build<'a> {
    pub def: &'a ImageDef,
    /// Directory holding the definition file; `[release] public_keys` are
    /// relative to it.
    pub def_dir: PathBuf,
    /// More directories copied over the image after the definition's own,
    /// for test images. Not part of the definition, so a release image can
    /// never pick them up by accident.
    pub extra_files: Vec<PathBuf>,
    /// More add-ons to build, by name, beside the definition's; for test
    /// images (M7.2a).
    pub extra_addons: Vec<Listed>,
    /// The merged settings file baked in as the slot's own
    /// (M7.3), checked already; none leaves the slot's own, if any.
    pub settings: Option<String>,
    /// Another health timeout in seconds, for test images (M1.5).
    pub health_timeout: Option<u64>,
    /// Another slot size in MiB, for test images.
    pub slot_mib: Option<u64>,
    /// More public keys for updates, for test images (M1.6).
    pub extra_keys: Vec<PathBuf>,
    /// A tag written into grub.cfg so the loader differs, for test images
    /// (M1.8).
    pub loader_tag: Option<String>,
    /// The release version (`YYYY.MM.N`) written into os-release (M3.1);
    /// without one the overlay's development version stays
    pub version: Option<String>,
    /// The channel written into os-release, such as `preview` (M3.1)
    pub channel: String,
    /// An apk cache shared by every image of one run, so they all install
    /// from one package index (M3.1)
    pub apk_cache: Option<PathBuf>,
    /// Our own apk repository (`packages/`, built by `ci/packages.sh`),
    /// its signing keys in its `keys/` folder: apk takes packages from it
    /// before Alpine's, and neither it nor its keys stay in the image.
    pub repository: Option<PathBuf>,
    /// Where the default apps come from (M6.2): a `.flatpakrepo` file's
    /// address or a repository's.
    pub apps_from: String,
    /// Where machines update the default apps from, when not `apps_from`.
    pub apps_url: Option<String>,
    /// The default apps the data partition gets (M6.2): the definition's,
    /// or a test's own.
    pub apps: Vec<String>,
    /// The default apps from our own repository (M10.13): a disk with
    /// `carry_apps = "own"` carries them (M8.108), and on others
    /// `edel boot default-apps` installs them once online.
    pub apps_own: Vec<String>,
    /// The default apps a release dropped (M6.2): the definition's, or a
    /// test's own.
    pub apps_dropped: Vec<String>,
    /// Whether to write the disk's `.gz` copy releases publish; test
    /// images nobody downloads skip it (the slot's `.gz` is always made)
    pub compress: bool,
    pub out: PathBuf,
    pub runner: Runner,
}

/// `os-release` with the build's version and channel (M3.1): the version
/// replaces `VERSION_ID`, `VERSION` and `PRETTY_NAME` when given, and
/// `EDEL_CHANNEL`, `EDEL_ARCH` and `EDEL_PLATFORM_LEVEL` are added, and
/// `SUPPORT_END`, the last day of fixes, when the base knows it (M8.44).
pub fn with_version(
    os_release: &str,
    version: Option<&str>,
    channel: &str,
    arch: &str,
    fixes_until: Option<&str>,
) -> String {
    let mut out = String::new();
    for line in os_release.lines() {
        let key = line.split('=').next().unwrap_or_default();
        let replaced = match (key, version) {
            ("VERSION_ID", Some(v)) => format!("VERSION_ID={v}"),
            ("VERSION", Some(v)) => format!("VERSION=\"{v} ({channel})\""),
            ("PRETTY_NAME", Some(v)) => format!("PRETTY_NAME=\"Edel OS {v}\""),
            _ => line.to_string(),
        };
        out.push_str(&replaced);
        out.push('\n');
    }
    let key = edel::platform::OS_RELEASE_KEY;
    let level = edel::platform::LEVEL;
    out.push_str(&format!(
        "EDEL_CHANNEL=\"{channel}\"\nEDEL_ARCH=\"{arch}\"\n{key}={level}\n"
    ));
    if let Some(day) = fixes_until {
        out.push_str(&format!("{}={day}\n", edel::version::SUPPORT_END));
    }
    out
}

/// `YYYY.MM.N` and the like (`edel::version::is_version`).
pub use edel::version::is_version;

/// The default apps' folder in the data partition's content `data`.
fn apps_folder(data: &Path) -> PathBuf {
    edel::places::on_data(data, Path::new(edel::places::DEFAULT_APPS))
}

/// How many times the build fetches a file from the network before it
/// fails, and how long it waits between tries.
const FETCH_TRIES: u32 = 3;
const FETCH_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

impl Build<'_> {
    pub fn run(&self) -> Result<()> {
        let def = self.def;
        let work = self.out.join("work").join(def.stem());
        let root = work.join("rootfs");

        self.prepare_root(&work, &root)?;
        // Our files come with the packages (install_packages): some of
        // them are services to enable.
        self.install_packages(&root)?;
        // After the files, so `--settings` wins over a file of the same name.
        self.install_settings(&root)?;
        self.install_features(&root)?;
        self.install_places(&root)?;
        self.bake_font_cache(&root)?;
        if def.variant == Variant::Vm {
            self.install_edel(&root)?;
            self.install_keys(&root)?;
            self.install_programs(&root)?;
            self.install_apps_conf(&root)?;
            self.install_app_lists(&root)?;
        }
        self.enable_services(&root)?;
        self.configure(&root)?;
        // Last, once every file is in: what changes /usr alone then
        // changes all of the system (M7.1).
        self.merge_usr(&root)?;

        // A VM image builds its add-ons before its disk, as the disk
        // carries some of them (M8.17c); a container has none.
        match def.variant {
            Variant::Container => self.pack_container(&root),
            Variant::Vm => self.pack_vm(&work, &root),
        }
    }

    fn prepare_root(&self, work: &Path, root: &Path) -> Result<()> {
        self.runner.step(&format!(
            "start a fresh root filesystem in {}",
            root.display()
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        if work.exists() {
            ensure_nothing_mounted_under(work)?;
            fs::remove_dir_all(work).with_context(|| format!("removing {}", work.display()))?;
        }
        let apk_dir = root.join("etc/apk");
        fs::create_dir_all(apk_dir.join("keys"))?;
        for key in fs::read_dir(HOST_KEYS).with_context(|| format!("reading {HOST_KEYS}"))? {
            let key = key?;
            fs::copy(key.path(), apk_dir.join("keys").join(key.file_name()))?;
        }
        fs::write(apk_dir.join("repositories"), self.def.repositories_file())?;
        Ok(())
    }

    fn install_packages(&self, root: &Path) -> Result<()> {
        // Package scripts (for example the one that builds the initramfs)
        // run inside the new root and need proc, sys and dev there.
        let _mounts = self.runner.mount_kernel_fs(root)?;
        let mut apk = Command::new("apk");
        apk.arg("--root").arg(root).args(["--arch", &self.def.arch]);
        apk.args(["--initdb", "--no-progress"]);
        // With a shared cache, only the first image of a run fetches the
        // index; the others install from the same one.
        match &self.apk_cache {
            Some(cache) if has_index(cache) => {
                apk.arg("--cache-dir").arg(cache);
            }
            Some(cache) => {
                if !self.runner.dry_run {
                    fs::create_dir_all(cache)?;
                }
                apk.arg("--cache-dir").arg(cache).arg("--update-cache");
            }
            None => {
                apk.arg("--update-cache");
            }
        }
        let keys = self.trust_repository(root, &mut apk)?;
        self.runner.run(apk.arg("add").args(&self.def.packages))?;
        forget_keys(&keys)?;
        self.pin_accounts(root)?;
        // Before the initramfs is made, so it holds only what stays.
        self.keep_files(root)?;
        self.drop_files("the image", root, &self.def.drop, |_| true)?;
        // Our files before the initramfs, which takes the features' own
        // mkinitfs features and the tools they name (M8.88).
        self.copy_files(root)?;
        if let Some(vm) = &self.def.vm {
            self.make_initramfs(root, &vm.kernel)?;
        }
        self.record_packages(root)
    }

    /// Takes out the files the features' `drop` lists name (M8.118), of
    /// those `ours` says `what` brought, then reads every program and
    /// library left and fails when one links a file that went. An entry
    /// that matches nothing at all fails too: its package changed, so the
    /// list is looked at again.
    fn drop_files(
        &self,
        what: &str,
        root: &Path,
        drops: &[String],
        ours: impl Fn(&str) -> bool,
    ) -> Result<()> {
        if drops.is_empty() {
            return Ok(());
        }
        self.runner.step(&format!(
            "take the files the features drop out of {what}: {}",
            drops.join(", ")
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let mut gone = BTreeSet::new();
        let mut bytes = 0;
        for pattern in drops {
            let (folder, name) = pattern.rsplit_once('/').unwrap_or(("", pattern));
            let dir = root.join(folder);
            let mut found = false;
            for entry in fs::read_dir(&dir).with_context(|| format!("listing /{folder}"))? {
                let entry = entry?;
                let file = entry.file_name().to_string_lossy().into_owned();
                let meta = fs::symlink_metadata(entry.path())?;
                if meta.is_dir() || !edel::keep::matches(name, &file) {
                    continue;
                }
                found = true;
                if ours(&format!("{folder}/{file}")) {
                    fs::remove_file(entry.path())?;
                    bytes += meta.len();
                    gone.insert(file);
                }
            }
            if !found {
                bail!(
                    "{what} has no file /{pattern} to take out; its package changed, so look at the feature's drop list"
                );
            }
        }
        for folder in ["usr", "lib", "bin", "sbin"] {
            // A link into usr where the root is merged, whose files usr has.
            let dir = root.join(folder);
            if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
                continue;
            }
            for file in keep_entries(&dir)?.iter().filter(|f| f.link.is_none()) {
                if let Some(library) = needed_by(&dir.join(&file.path))?
                    .iter()
                    .find(|library| gone.contains(*library))
                {
                    bail!(
                        "/{folder}/{} links {library}, which a feature's drop takes out of {what}; keep the library, or take that file out too",
                        file.path
                    );
                }
            }
        }
        println!(
            "{what}: took out {} files nothing uses ({:.1} MiB)",
            gone.len(),
            mib(bytes)
        );
        Ok(())
    }

    /// Points `apk` at our own repository, when there is one, and copies
    /// its keys into the root's, returning the keys copied so they go
    /// again once apk is done: the image's repositories file names only
    /// Alpine's mirrors, so a package of ours is trusted only while the
    /// image is built.
    fn trust_repository(&self, root: &Path, apk: &mut Command) -> Result<Vec<PathBuf>> {
        let Some(repository) = &self.repository else {
            return Ok(Vec::new());
        };
        self.runner.step(&format!(
            "take packages from our own repository {} before Alpine's",
            repository.display()
        ));
        apk.arg("--repository").arg(repository);
        if self.runner.dry_run {
            return Ok(Vec::new());
        }
        let from = repository.join("keys");
        let into = root.join("etc/apk/keys");
        let mut copied = Vec::new();
        for key in fs::read_dir(&from).with_context(|| format!("reading {}", from.display()))? {
            let key = key?;
            let to = into.join(key.file_name());
            if !to.exists() {
                fs::copy(key.path(), &to)?;
                copied.push(to);
            }
        }
        if copied.is_empty() {
            bail!(
                "{} has no signing key in its keys folder; run sh ci/packages.sh",
                repository.display()
            );
        }
        Ok(copied)
    }

    /// Takes out what the features' `[[keep]]` lists do not keep (M5.30):
    /// under each folder, every file and link no listed pattern keeps,
    /// and every version of a versioned file but the newest its driver
    /// loads. Prints what stayed and what went, in MiB.
    fn keep_files(&self, root: &Path) -> Result<()> {
        for keep in &self.def.keep {
            let under = keep.under.trim_matches('/');
            self.runner.step(&format!(
                "keep under /{under} only the files the features list"
            ));
            if self.runner.dry_run {
                continue;
            }
            let dir = root.join(under);
            let entries = keep_entries(&dir)
                .with_context(|| format!("listing /{under} to keep its listed files"))?;
            let declared = match &keep.newest_by {
                Some(module) => declared_firmware(root, module)?,
                None => Vec::new(),
            };
            let plan = edel::keep::plan(&entries, keep, &declared)?;
            for path in &plan.removed {
                let at = dir.join(path);
                fs::remove_file(&at).with_context(|| format!("removing {}", at.display()))?;
            }
            remove_empty_dirs(&dir)?;
            println!(
                "kept {} files under /{under} ({:.1} MiB), took out {} ({:.1} MiB)",
                plan.kept.len(),
                mib(plan.kept_bytes),
                plan.removed.len(),
                mib(plan.removed_bytes)
            );
        }
        Ok(())
    }

    /// Rebuilds the initramfs with the mkinitfs features the image's
    /// features name (`initramfs`, roadmap M4.0), and leaves them in
    /// `/etc/mkinitfs/mkinitfs.conf` for any later kernel install.
    fn make_initramfs(&self, root: &Path, flavor: &str) -> Result<()> {
        let features = self.def.initramfs.join(" ");
        self.runner.step(&format!(
            "rebuild /boot/initramfs-{flavor} with the features {features}"
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let conf = root.join("etc/mkinitfs/mkinitfs.conf");
        fs::create_dir_all(conf.parent().unwrap_or(root))?;
        fs::write(&conf, format!("features=\"{features}\"\n"))?;
        let suffix = format!("-{flavor}");
        let mut kernels = Vec::new();
        for entry in fs::read_dir(root.join("lib/modules"))? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            if name.ends_with(&suffix) {
                kernels.push(name);
            }
        }
        let [kernel] = kernels.as_slice() else {
            bail!("expected one {flavor} kernel in /lib/modules, found {kernels:?}");
        };
        // Alpine's init, changed to mount a root GRUB names by its partition
        // (M1.12), written beside our other files and handed to mkinitfs.
        let alpine = root.join("usr/share/mkinitfs/initramfs-init");
        let text = fs::read_to_string(&alpine)
            .with_context(|| format!("reading Alpine's {}", alpine.display()))?;
        let ours = root.join(edel::places::INITRAMFS_INIT.trim_start_matches('/'));
        fs::create_dir_all(ours.parent().unwrap_or(root))?;
        fs::write(&ours, partuuid_init(&text)?)?;
        self.runner.run(Command::new("chroot").arg(root).args([
            "mkinitfs",
            "-i",
            edel::places::INITRAMFS_INIT,
            "-o",
            &format!("/boot/initramfs-{flavor}"),
            kernel,
        ]))
    }

    /// Writes the installed packages, one `name-version` a line, into the
    /// image (`/usr/share/edel/packages`) and beside it
    /// (`out/<image>.packages`), so every release says what is inside it,
    /// and writes the bill of materials beside it
    /// (`out/<image>.cdx.json`, M8.12). Both come from apk's own record of
    /// the root, read once.
    fn record_packages(&self, root: &Path) -> Result<()> {
        let stem = self.def.stem();
        let beside = self.out.join(format!("{stem}.packages"));
        let bom = self.out.join(format!("{stem}.cdx.json"));
        self.runner.step(&format!(
            "record the installed packages in {} and {} and their bill of materials in {}, and check them against platform level {}",
            edel::places::PACKAGES_FILE,
            beside.display(),
            bom.display(),
            edel::platform::LEVEL
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let db = root.join(crate::bom::INSTALLED_DB);
        let text = fs::read_to_string(&db).with_context(|| {
            format!(
                "reading apk's record of installed packages {}",
                db.display()
            )
        })?;
        let packages = crate::bom::parse_installed(&text);
        let features: Vec<&str> = self.def.features.iter().map(|f| f.name.as_str()).collect();
        self.check_platform(&packages, &features)?;
        let list = crate::bom::list(&packages);
        let inside = root.join(edel::places::PACKAGES_FILE.trim_start_matches('/'));
        fs::create_dir_all(inside.parent().unwrap_or(root))?;
        fs::write(&inside, &list)?;
        self.write_package_record(&stem, &packages)
    }

    /// Writes `out/<name>.packages`, one `name-version` a line, and the
    /// bill of materials `out/<name>.cdx.json` (M8.12) for an image or,
    /// named `IMAGE.ADDON`, for an add-on (M8.42), so CI's security check
    /// and the release see every package a machine can run.
    fn write_package_record(&self, name: &str, packages: &[crate::bom::Package]) -> Result<()> {
        let beside = self.out.join(format!("{name}.packages"));
        fs::write(&beside, crate::bom::list(packages))
            .with_context(|| format!("writing the package list {}", beside.display()))?;
        let distro = format!("alpine-{}", self.def.alpine.branch.trim_start_matches('v'));
        let version = self.version.as_deref().unwrap_or("");
        let bom = self.out.join(format!("{name}.cdx.json"));
        let document = crate::bom::cyclonedx(name, version, &distro, packages);
        fs::write(&bom, document)
            .with_context(|| format!("writing the bill of materials {}", bom.display()))?;
        Ok(())
    }

    /// Refuses an image that falls below the platform level it promises
    /// (ADR-005, M8.8): its kernel and the app platform's packages, read
    /// from the level's file, against the packages apk recorded, and the
    /// level's processor floor for its architecture (M8.45).
    fn check_platform(&self, packages: &[crate::bom::Package], features: &[&str]) -> Result<()> {
        let number = edel::platform::LEVEL;
        let Some(level) = edel::platform::level(number) else {
            bail!("platform level {number} is not built in; see platform/level-{number}.toml");
        };
        let pairs: Vec<(&str, &str)> = packages
            .iter()
            .map(|p| (p.name.as_str(), p.version.as_str()))
            .collect();
        let kernel = self
            .def
            .vm
            .as_ref()
            .map(|vm| format!("linux-{}", vm.kernel));
        let mut short =
            edel::platform::shortfalls(number, &level, &pairs, kernel.as_deref(), features);
        if let Err(missing) = edel::platform::processor(number, &level, &self.def.arch) {
            short.push(missing);
        }
        if !short.is_empty() {
            bail!(
                "the image falls below platform level {number} (platform/level-{number}.toml): {}",
                short.join("; ")
            );
        }
        Ok(())
    }

    fn enable_services(&self, root: &Path) -> Result<()> {
        for (level, service) in self.def.services.entries() {
            self.runner
                .step(&format!("enable {service} in runlevel {level}"));
            if self.runner.dry_run {
                continue;
            }
            if !root.join("etc/init.d").join(service).exists() {
                bail!(
                    "service {service} has no /etc/init.d/{service}; \
                     is its package installed or its file in a files directory?"
                );
            }
            let dir = root.join("etc/runlevels").join(level);
            fs::create_dir_all(&dir)?;
            let link = dir.join(service);
            // symlink_metadata, not exists: the link points at a path inside
            // the image, which exists() would look up on the build host.
            if link.symlink_metadata().is_err() {
                std::os::unix::fs::symlink(format!("/etc/init.d/{service}"), &link)
                    .with_context(|| format!("linking {}", link.display()))?;
            }
        }
        Ok(())
    }

    /// Copies each feature's `features/NAME/` over the root, in the order
    /// the definition lists them, then the test directories of `--files`.
    fn copy_files(&self, root: &Path) -> Result<()> {
        let dirs = self.def.features.iter().filter_map(|f| f.files.clone());
        for src in dirs.chain(self.extra_files.iter().cloned()) {
            self.copy_tree(&src, root)?;
        }
        Ok(())
    }

    /// Copies the files of one folder (a feature's `features/NAME/`, or a
    /// test's `--files`) over `root`.
    fn copy_tree(&self, src: &Path, root: &Path) -> Result<()> {
        if !self.runner.dry_run && !src.is_dir() {
            bail!("files directory {} does not exist", src.display());
        }
        // "src/." copies the directory's contents, including dotfiles.
        // Plain -R (not -a) so copies are owned by root, not by whoever
        // checked out the repository; modes such as +x are kept.
        self.runner
            .run(Command::new("cp").arg("-R").arg(src.join(".")).arg(root))?;
        self.drop_apps_not_to_come(root)
    }

    /// Takes out of `root` each entry of an app still to come
    /// (`places::APPS_TO_COME`) that is none of this image's default apps
    /// from Flathub, as a test image has others: it would never come.
    fn drop_apps_not_to_come(&self, root: &Path) -> Result<()> {
        let folder = root
            .join(&edel::places::APPS_TO_COME[1..])
            .join("applications");
        if self.runner.dry_run || !folder.is_dir() {
            return Ok(());
        }
        for entry in fs::read_dir(folder)? {
            let path = entry?.path();
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            if !self.apps.iter().any(|app| *app == id) {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }

    /// Writes the merged settings file as the slot's own (M7.3), which
    /// seeds a machine's first boot when no stick or partition holds one.
    fn install_settings(&self, root: &Path) -> Result<()> {
        let Some(text) = &self.settings else {
            return Ok(());
        };
        // The path is edel::settings's to name, as it writes the file.
        self.runner
            .step("write the fleet's settings file as the image's own, with edel::settings");
        if self.runner.dry_run {
            return Ok(());
        }
        edel::settings::write_slot_copy(root, text)
    }

    /// Copies the running `edel` into the image as `/usr/bin/edel`, the
    /// updater of a bootable image. CI builds it inside the Alpine release the base feature names, so it
    /// links against the image's musl.
    fn install_edel(&self, root: &Path) -> Result<()> {
        self.runner.step("copy this edel binary to /usr/bin/edel");
        self.runner.step(&format!(
            "write edel's tab completion, from its own command table, to {}",
            crate::completion::PATH
        ));
        self.runner.step(&format!(
            "write the guide to this version to {}",
            edel::places::GUIDE_DIR
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        // The completion (M5.26): bash reads it where the completion
        // feature brings bash; elsewhere it is a few kilobytes unused.
        let completion = root.join(crate::completion::PATH.trim_start_matches('/'));
        fs::create_dir_all(completion.parent().unwrap_or(root))?;
        fs::write(&completion, crate::completion::bash(&crate::cli_command()))?;
        // The guide (M8.91): the same version as the slot it lies in.
        let guide = root.join(edel::places::GUIDE_DIR.trim_start_matches('/'));
        for (name, text) in crate::guide::files() {
            let path = guide.join(name);
            fs::create_dir_all(path.parent().unwrap_or(&guide))?;
            fs::write(path, text)?;
        }
        // The data partition's mount point; / may be read-only at boot.
        fs::create_dir_all(root.join("data"))?;
        let exe = std::env::current_exe().context("finding the running edel binary")?;
        let dest = root.join(edel::places::EDEL_BIN.trim_start_matches('/'));
        fs::create_dir_all(root.join("usr/bin"))?;
        fs::copy(&exe, &dest).with_context(|| format!("copying {}", exe.display()))?;
        fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
        Ok(())
    }

    /// Copies the programs the features name (`programs`) from beside the
    /// running `edel`, where `cargo build --release --workspace` leaves
    /// them, to `/usr/bin`.
    fn install_programs(&self, root: &Path) -> Result<()> {
        self.copy_programs(&self.def.programs, root)
    }

    /// Copies `programs` from beside the running `edel` to `root`'s
    /// `/usr/bin`: the image's, or an add-on's (M8.17c).
    fn copy_programs(&self, programs: &[String], root: &Path) -> Result<()> {
        if programs.is_empty() {
            return Ok(());
        }
        let exe = std::env::current_exe().context("finding the running edel binary")?;
        let dir = exe.parent().context("finding the directory of edel")?;
        for program in programs {
            let src = dir.join(program);
            self.runner
                .step(&format!("copy {} to /usr/bin/{program}", src.display()));
            if self.runner.dry_run {
                continue;
            }
            if !src.is_file() {
                bail!(
                    "{} is missing; build it beside edel with cargo build --release --locked --workspace",
                    src.display()
                );
            }
            let dest = root.join("usr/bin").join(program);
            fs::copy(&src, &dest).with_context(|| format!("copying {}", src.display()))?;
            fs::set_permissions(&dest, fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    }

    /// Copies the public keys that may sign updates to
    /// `/usr/share/edel/keys/`, checking that each one is a key.
    fn install_keys(&self, root: &Path) -> Result<()> {
        let keys: Vec<PathBuf> = self
            .def
            .release
            .public_keys
            .iter()
            .map(|k| self.def_dir.join(k))
            .chain(self.extra_keys.iter().cloned())
            .collect();
        for key in &keys {
            // A secret key is 32 bytes of hex too; only the name tells
            // them apart, so a slot never carries NAME.key by mistake.
            if key.extension().is_none_or(|e| e != "pub") {
                bail!(
                    "{} is not a *.pub file; images carry only public keys, and NAME.key is the secret",
                    key.display()
                );
            }
            self.runner.step(&format!(
                "copy the public key {} to {}/",
                key.display(),
                edel::places::KEYS_DIR
            ));
        }
        if self.runner.dry_run {
            return Ok(());
        }
        let dir = root.join(edel::places::KEYS_DIR.trim_start_matches('/'));
        fs::create_dir_all(&dir)?;
        for key in &keys {
            crate::release::read_public_key(key)?;
            let name = key.file_name().context("a key file needs a name")?;
            fs::copy(key, dir.join(name)).with_context(|| format!("copying {}", key.display()))?;
        }
        Ok(())
    }

    /// The image facts for os-release (one standard file for them, roadmap
    /// default row "Image facts"): the health keys, the switchable features
    /// shipped off (M4.0), and the hostname that `edel settings apply` goes
    /// back to when the settings file has none; none for containers.
    fn health_keys(&self) -> Option<String> {
        if self.def.health.is_empty() {
            return None;
        }
        let timeout = self.health_timeout.unwrap_or(self.def.image.health_timeout);
        let mut keys = format!(
            "EDEL_IMAGE=\"{}\"\nEDEL_HEALTH=\"{}\"\nEDEL_HEALTH_TIMEOUT={timeout}\n",
            self.def.stem(),
            self.def.health.join(" ")
        );
        if !self.def.health_screen.is_empty() {
            keys.push_str(&format!(
                "EDEL_HEALTH_SCREEN=\"{}\"\n",
                self.def.health_screen.join(" ")
            ));
        }
        if !self.def.off.is_empty() {
            keys.push_str(&format!(
                "EDEL_SERVICES_OFF=\"{}\"\n",
                self.def.off.join(" ")
            ));
        }
        if !self.def.headless.is_empty() {
            keys.push_str(&format!(
                "EDEL_SERVICES_HEADLESS=\"{}\"\n",
                self.def.headless.join(" ")
            ));
        }
        // The add-ons the disk carries are the machine's while its settings
        // file names none of its own (M8.17c).
        let carried = self.carried();
        if !carried.is_empty() {
            keys.push_str(&format!(
                "{}=\"{}\"\n",
                edel::addon_state::DEFAULT_KEY,
                carried.join(" ")
            ));
        }
        if let Some(hostname) = &self.def.hostname {
            keys.push_str(&format!("EDEL_HOSTNAME=\"{hostname}\"\n"));
        }
        Some(keys)
    }

    /// Copies each listed feature's file to `/usr/share/edel/features/`,
    /// so the parts can ask what this machine has (ADR-008).
    fn install_features(&self, root: &Path) -> Result<()> {
        let names: Vec<&str> = self.def.features.iter().map(|f| f.name.as_str()).collect();
        self.runner.step(&format!(
            "copy the feature files of {} to {}",
            names.join(", "),
            features::DIR
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let dir = root.join(features::DIR.trim_start_matches('/'));
        fs::create_dir_all(&dir)?;
        for feature in &self.def.features {
            fs::write(dir.join(format!("{}.toml", feature.name)), &feature.text)?;
        }
        // The add-ons built beside it, so the machine knows what it can
        // add without the network (M7.2b).
        let offered: Vec<&Listed> = self.def.addons.iter().chain(&self.extra_addons).collect();
        if !offered.is_empty() {
            let dir = root.join(edel::places::OFFERED_ADDONS_DIR.trim_start_matches('/'));
            fs::create_dir_all(&dir)?;
            for addon in offered {
                fs::write(dir.join(format!("{}.toml", addon.name)), &addon.text)?;
            }
        }
        Ok(())
    }

    /// Writes Edel OS's places as shell variables to `places.sh`, which
    /// the slot's own scripts source, so a path is written once, in
    /// `edel::places` (ADR-010, M5.27), and links `places::ADDON_CONF_DIR`
    /// to `/etc/conf.d` (M8.17c).
    fn install_places(&self, root: &Path) -> Result<()> {
        self.runner.step(&format!(
            "write Edel OS's places to {}",
            edel::places::PLACES_SH
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let file = root.join(edel::places::PLACES_SH.trim_start_matches('/'));
        fs::create_dir_all(file.parent().unwrap_or(root))?;
        fs::write(
            file,
            edel::places::shell_file("Edel OS's places, for the slot's own scripts (M5.27)"),
        )?;
        let conf = root.join(edel::places::ADDON_CONF_DIR.trim_start_matches('/'));
        if conf.symlink_metadata().is_err() {
            fs::create_dir_all(conf.parent().unwrap_or(root))?;
            std::os::unix::fs::symlink(edel::base::SERVICE_CONF_DIR, conf)?;
        }
        Ok(())
    }

    /// Bakes the fonts' cache into the slot (M6.2a): `fc-cache` writes it
    /// at build time, in the folder `places::FONT_CACHE_DIR` that Flatpak
    /// hands every app, so no app builds its own on its first start. The
    /// data partition's old cache (`places::VAR_FONT_CACHE`) is left out,
    /// as it predates the fonts this image has.
    fn bake_font_cache(&self, root: &Path) -> Result<()> {
        self.runner.step(&format!(
            "bake the fonts' cache into {}, so no app builds its own (M6.2a)",
            edel::places::FONT_CACHE_DIR
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        // An image without fonts (the container, a server) has no cache
        // to bake, even when fontconfig came in with another package.
        if !root.join("usr/bin/fc-cache").is_file() || !has_file(&root.join("usr/share/fonts"))? {
            return Ok(());
        }
        let conf = root.join(edel::places::FONT_CACHE_CONF.trim_start_matches('/'));
        fs::create_dir_all(conf.parent().unwrap_or(root))?;
        fs::write(conf, font_cache_conf(edel::places::FONT_CACHE_DIR))?;
        let var = root.join(edel::places::VAR_FONT_CACHE.trim_start_matches('/'));
        if var.is_dir() {
            fs::remove_dir_all(&var)?;
        }
        let dir = root.join(edel::places::FONT_CACHE_DIR.trim_start_matches('/'));
        fs::create_dir_all(&dir)?;
        // fontconfig keeps each folder's time to the nanosecond and drops a
        // cache whose folder differs, and `mkfs.ext4 -d` keeps whole seconds
        // only, and no time later than SOURCE_DATE_EPOCH when that is set,
        // so the folders get the times they will have in the slot before
        // the cache is made. Until 2026-12-22 the released images missed the
        // second part, and every person's fontconfig built its own cache.
        let epoch = source_date_epoch(std::env::var("SOURCE_DATE_EPOCH").ok().as_deref())?;
        slot_times(&root.join("usr/share/fonts"), epoch)?;
        let mut chroot = Command::new("chroot");
        chroot
            .arg(root)
            .args(["fc-cache", "--system-only", "--really-force"])
            // fc-cache given SOURCE_DATE_EPOCH (M8.6) writes no cache for a
            // folder newer than that date (1 cache file against 5 in a test
            // on 2026-10-17), so it runs without it.
            .env_remove("SOURCE_DATE_EPOCH");
        self.runner.run(&mut chroot)?;
        // fc-cache may still write to the old folder: move its files over,
        // so that folder never exists in the slot.
        if var.is_dir() {
            for entry in fs::read_dir(&var)? {
                let entry = entry?;
                fs::rename(entry.path(), dir.join(entry.file_name()))?;
            }
            fs::remove_dir_all(&var)?;
        }
        let wrote = fs::read_dir(&dir)?
            .filter_map(Result::ok)
            .any(|entry| entry.file_name().to_string_lossy().contains(".cache-"));
        if !wrote {
            bail!(
                "fc-cache wrote no cache into {}; the fonts' cache is baked so no app builds its own",
                dir.display()
            );
        }
        Ok(())
    }

    /// Tells Flatpak where the default apps' installation lies on the
    /// data partition (M6.2), when the image has default apps.
    fn install_apps_conf(&self, root: &Path) -> Result<()> {
        if self.apps.is_empty() && self.apps_own.is_empty() && self.apps_dropped.is_empty() {
            return Ok(());
        }
        let list = edel::apps::DefaultApps {
            flatpak: self.apps.clone(),
            flatpak_own: self.apps_own.clone(),
            flatpak_dropped: self.apps_dropped.clone(),
        };
        self.runner.step(&format!(
            "record the default apps in {}",
            edel::places::DEFAULT_APPS_LIST
        ));
        if !self.runner.dry_run {
            let file = root.join(edel::places::DEFAULT_APPS_LIST.trim_start_matches('/'));
            fs::create_dir_all(file.parent().unwrap_or(root))?;
            fs::write(file, list.text())?;
        }
        let file =
            Path::new(edel::places::FLATPAK_INSTALLATIONS).join(edel::apps::installation_file());
        self.runner.step(&format!(
            "tell Flatpak of the default apps at {} in {}",
            edel::places::DEFAULT_APPS,
            file.display()
        ));
        let file = root.join(file.strip_prefix("/")?);
        if !self.runner.dry_run {
            fs::create_dir_all(file.parent().unwrap_or(root))?;
            fs::write(
                file,
                edel::apps::installation_conf(edel::places::DEFAULT_APPS),
            )?;
        }
        self.fetch_flathub_remote(root)
    }

    /// Downloads `url` into `file` with wget.
    fn download(&self, url: &str, file: &Path) -> Result<()> {
        self.tries(|| {
            let mut wget = Command::new("wget");
            wget.args(["-q", "-O"]).arg(file).arg(url);
            wget
        })
    }

    /// Runs a command that downloads, `make` giving it afresh. A connection
    /// Flathub resets once fails no build (CI's run of 2026-10-25): three
    /// tries, five seconds apart.
    fn tries(&self, make: impl Fn() -> Command) -> Result<()> {
        for left in (0..FETCH_TRIES).rev() {
            match self.runner.run(&mut make()) {
                Ok(_) => break,
                Err(err) if left == 0 => return Err(err),
                Err(err) => {
                    eprintln!("edel image: {err:#}; trying again");
                    std::thread::sleep(FETCH_WAIT);
                }
            }
        }
        Ok(())
    }

    /// Puts the lists the system ships into the slot (M8.108), where the
    /// image has the default apps' `app` command: the apps Flathub has, which `app find` answers from at once,
    /// and the terminal tools, read from the package indexes of the build.
    fn install_app_lists(&self, root: &Path) -> Result<()> {
        if self.apps.is_empty() && self.apps_own.is_empty() {
            return Ok(());
        }
        self.fetch_app_list(root)?;
        self.write_tools_list(root)
    }

    /// Fetches Flathub's app list for the slot's architecture, and writes
    /// the cut-down list `app_catalogue::list` makes (`places::APP_LIST`),
    /// gzipped. Fails below `app_lists::MIN` apps.
    fn fetch_app_list(&self, root: &Path) -> Result<()> {
        let url = format!(
            "https://dl.flathub.org/repo/appstream/{}/appstream.xml.gz",
            self.def.arch
        );
        let target = root.join(edel::places::APP_LIST.trim_start_matches('/'));
        self.runner.step(&format!(
            "fetch Flathub's app list from {url} and cut it into {}",
            edel::places::APP_LIST
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        fs::create_dir_all(target.parent().unwrap_or(root))?;
        let download = target.with_extension("gz.part");
        self.download(&url, &download)?;
        let xml = crate::app_lists::gunzip(&fs::read(&download)?)?;
        fs::remove_file(&download)?;
        let (text, count) = crate::app_catalogue::list(&xml)?;
        if count < crate::app_lists::MIN {
            bail!(
                "Flathub's app list from {url} holds {count} apps, fewer than {}; it is cut short or not the list",
                crate::app_lists::MIN
            );
        }
        fs::write(target, crate::app_lists::gzip(text.as_bytes())?)?;
        Ok(())
    }

    /// Writes the terminal tools (`places::TOOLS_LIST`) from the package
    /// indexes in the apk cache the image was installed from (M8.108).
    /// Fails below `app_lists::MIN` tools.
    fn write_tools_list(&self, root: &Path) -> Result<()> {
        let cache = self
            .apk_cache
            .clone()
            .unwrap_or_else(|| root.join("var/cache/apk"));
        let target = root.join(edel::places::TOOLS_LIST.trim_start_matches('/'));
        self.runner.step(&format!(
            "list the terminal tools of the package indexes in {} as {}",
            cache.display(),
            edel::places::TOOLS_LIST
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let (text, count) = crate::app_lists::tools(&crate::app_lists::read_indexes(&cache)?);
        if count < crate::app_lists::MIN {
            bail!(
                "the package indexes in {} name {count} terminal tools, fewer than {}",
                cache.display(),
                crate::app_lists::MIN
            );
        }
        fs::create_dir_all(target.parent().unwrap_or(root))?;
        fs::write(target, crate::app_lists::gzip(text.as_bytes())?)?;
        Ok(())
    }

    /// Fetches Flathub's remote file (M6.4) into the slot's share folder, so
    /// each person's session adds Flathub from it offline on a first start
    /// and the store lists apps without the network. The file must hold a
    /// `GPGKey`, or the store could not check what it installs.
    fn fetch_flathub_remote(&self, root: &Path) -> Result<()> {
        let url = edel::apps::FLATHUB_REMOTE;
        let target = edel::places::FLATHUB_REPO_FILE;
        self.runner.step(&format!(
            "fetch Flathub's remote file from {url} into {target}"
        ));
        let file = root.join(target.trim_start_matches('/'));
        if !self.runner.dry_run {
            fs::create_dir_all(file.parent().unwrap_or(root))?;
        }
        self.download(url, &file)?;
        if self.runner.dry_run {
            return Ok(());
        }
        let text = fs::read_to_string(&file)
            .with_context(|| format!("reading the Flathub remote file {}", file.display()))?;
        if !is_flatpakrepo(&text) {
            bail!(
                "Flathub's remote file from {url} holds no GPGKey; the store could not check what it installs"
            );
        }
        Ok(())
    }

    /// Installs the default apps (M6.2) into what becomes the data
    /// partition, `work/data` below the place the partition is mounted
    /// at, from `apps_from`, with Flatpak's own installer told of a
    /// build-time installation there; returns that folder, or None when
    /// the image has no default apps.
    fn fill_apps(&self, work: &Path) -> Result<Option<PathBuf>> {
        if self.apps.is_empty() {
            return Ok(None);
        }
        let data = work.join("data");
        self.runner.step(&format!(
            "install the default apps {} from {} into {}",
            self.apps.join(", "),
            self.apps_from,
            apps_folder(&data).display()
        ));
        let flatpak = self.apps_installation(work, &data)?;
        let apps = apps_folder(&data);
        let mut add = flatpak();
        add.args(["remote-add", "--if-not-exists"]);
        add.args(edel::apps::remote_add_args(&self.apps_from));
        add.arg(edel::apps::APPS_REMOTE).arg(&self.apps_from);
        self.runner.run(&mut add)?;
        // Before anything is installed, and kept in the installation's
        // own config, so later updates fetch no other language either.
        let mut languages = flatpak();
        languages.args(["config", "--set", "languages", edel::apps::LANGUAGES]);
        self.runner.run(&mut languages)?;
        // One Mesa driver a runtime, kept in the installation's config
        // too, so updates on machines leave the plain one out as well.
        let mut mesa = flatpak();
        mesa.args(["mask", edel::apps::MESA_MASK]);
        self.runner.run(&mut mesa)?;
        let mut install = flatpak();
        install
            .args(["install", "--noninteractive", "-y", edel::apps::APPS_REMOTE])
            .args(&self.apps);
        self.runner.run(&mut install)?;
        // Each runtime that asks for the Mesa driver must have it now: an
        // app without it draws in software (M6.2a).
        if !self.runner.dry_run {
            let missing = gl_missing(&apps)?;
            if !missing.is_empty() {
                bail!(
                    "the default apps' runtimes {} have no Mesa driver, so their apps would draw in software; flatpak install should have installed it with them (M6.2a)",
                    missing.join(", ")
                );
            }
        }
        if let Some(url) = &self.apps_url {
            let mut point = flatpak();
            point
                .args(["remote-modify", &format!("--url={url}")])
                .arg(edel::apps::APPS_REMOTE);
            self.runner.run(&mut point)?;
        }
        Ok(Some(data))
    }

    /// Installs the default apps of our own repository into the data
    /// partition's content (M8.108), from the file of the feature that names
    /// the repository, one at a time in the list's order: the first comes packed and holds
    /// nearly all the libraries of the next ones (ci/alpine-apps/pack.sh).
    /// The machine adds Flathub and the rest of the installation's settings
    /// itself, before it installs the others (`default_apps.rs`).
    fn fill_own_apps(&self, work: &Path) -> Result<Option<PathBuf>> {
        if self.apps_own.is_empty() {
            return Ok(None);
        }
        let data = work.join("data");
        let from = self.own_repo_file()?;
        self.runner.step(&format!(
            "install our own default apps {} into {}; edel boot default-apps installs the others once the machine is online",
            self.apps_own.join(", "),
            apps_folder(&data).display()
        ));
        let flatpak = self.apps_installation(work, &data)?;
        let mut add = flatpak();
        add.args(["remote-add", "--if-not-exists"]);
        add.args(edel::apps::remote_add_args(&from.to_string_lossy()));
        add.arg(edel::apps::OWN_REMOTE).arg(&from);
        self.runner.run(&mut add)?;
        let mut languages = flatpak();
        languages.args(["config", "--set", "languages", edel::apps::LANGUAGES]);
        self.runner.run(&mut languages)?;
        for id in &self.apps_own {
            self.tries(|| {
                let mut install = flatpak();
                install.args(["install", "--noninteractive", "-y", "--or-update"]);
                install.args([edel::apps::OWN_REMOTE, id]);
                install
            })?;
        }
        Ok(Some(data))
    }

    /// Our own repository's file (`places::OWN_APPS_REPO_FILE`) in the
    /// folder of the feature that has it, whether that is part of the slot
    /// or of an add-on such as the desktop.
    fn own_repo_file(&self) -> Result<PathBuf> {
        let name = edel::places::OWN_APPS_REPO_FILE.trim_start_matches('/');
        let own = self.def.features.iter();
        own.chain(self.def.addons.iter().flat_map(|addon| addon.parts()))
            .filter_map(|part| Some(part.files.as_ref()?.join(name)))
            .find(|file| file.is_file())
            .with_context(|| format!("no feature of the image has {name}, which names the repository its default apps come from"))
    }

    /// Makes the default apps' installation in the data partition's content
    /// `data`, and gives `flatpak` on it.
    fn apps_installation(&self, work: &Path, data: &Path) -> Result<impl Fn() -> Command + use<>> {
        let apps = apps_folder(data);
        let config = work.join("flatpak-config");
        if !self.runner.dry_run {
            fs::create_dir_all(&apps)?;
            let installations = config.join("installations.d");
            fs::create_dir_all(&installations)?;
            fs::write(
                installations.join(edel::apps::installation_file()),
                edel::apps::installation_conf(&apps.to_string_lossy()),
            )?;
        }
        Ok(move || {
            let mut command = Command::new("flatpak");
            command
                .env("FLATPAK_CONFIG_DIR", &config)
                .arg(format!("--installation={}", edel::apps::INSTALLATION));
            command
        })
    }

    /// Makes the root `/usr`-merged with Alpine's `merge-usr` (M7.1):
    /// `/bin`, `/sbin` and `/lib` become links into `/usr`, so busybox,
    /// the C library and apk's database live there, and developer mode's
    /// one layer over `/usr` takes `apk add` (ADR-007). The tool runs on
    /// the build host, so the image carries none of it.
    fn merge_usr(&self, root: &Path) -> Result<()> {
        self.runner
            .run(Command::new("merge-usr").arg("--root").arg(root))
    }

    fn configure(&self, root: &Path) -> Result<()> {
        // OS defaults live in /usr (stateless /etc, ADR-006); /etc only points at them.
        self.runner
            .step("point /etc/os-release at /usr/lib/os-release");
        let health = self.health_keys();
        if let Some(keys) = &health {
            self.runner.step(&format!(
                "add {} to /usr/lib/os-release",
                keys.trim().replace('\n', " ")
            ));
        }
        self.runner.step(&format!(
            "write version {}, channel {} and platform level {} into /usr/lib/os-release",
            self.version.as_deref().unwrap_or("of the overlay"),
            self.channel,
            edel::platform::LEVEL
        ));
        self.runner.step("lock the root password");
        if let Some(hostname) = &self.def.hostname {
            self.runner.step(&format!("set the hostname to {hostname}"));
        }
        if self.runner.dry_run {
            return Ok(());
        }

        if !root.join("usr/lib/os-release").is_file() {
            bail!("the image has no /usr/lib/os-release; it comes from features/base/");
        }
        let os_release = root.join("etc/os-release");
        if os_release.symlink_metadata().is_ok() {
            fs::remove_file(&os_release)?;
        }
        std::os::unix::fs::symlink("../usr/lib/os-release", &os_release)?;
        let path = root.join("usr/lib/os-release");
        let mut text = with_version(
            &fs::read_to_string(&path)?,
            self.version.as_deref(),
            &self.channel,
            &self.def.arch,
            self.def.alpine.fixes_until(),
        );
        if let Some(keys) = &health {
            text += keys;
        }
        fs::write(&path, text)?;

        let shadow_path = root.join("etc/shadow");
        let shadow = fs::read_to_string(&shadow_path).context("reading /etc/shadow")?;
        let mut shadow = lock_root(&shadow)?;
        if let Some(seconds) =
            source_date_epoch(std::env::var("SOURCE_DATE_EPOCH").ok().as_deref())?
        {
            shadow = date_shadow(&shadow, seconds);
        }
        fs::write(&shadow_path, shadow)?;

        if let Some(hostname) = &self.def.hostname {
            fs::write(root.join("etc/hostname"), format!("{hostname}\n"))?;
        }
        // Machine identity is made on the machine, never shipped in a slot.
        for file in ["machine-id", "passwd-", "group-", "shadow-"] {
            let path = root.join("etc").join(file);
            if path.symlink_metadata().is_ok() {
                fs::remove_file(&path)?;
            }
        }
        // apk's log of this build holds the build's path and clock and is read
        // by nothing on a machine; left in, no two builds would match (M8.6).
        let apk_log = root.join(addons::APK_LOG);
        if apk_log.symlink_metadata().is_ok() {
            fs::remove_file(&apk_log)?;
        }
        Ok(())
    }

    fn pack_container(&self, root: &Path) -> Result<()> {
        let tarball = self.out.join(format!("{}.tar.gz", self.def.stem()));
        let epoch = source_date_epoch(std::env::var("SOURCE_DATE_EPOCH").ok().as_deref())?;
        self.runner.run(
            Command::new("tar")
                .args(container_tar_args(epoch))
                .arg(&tarball)
                .arg("-C")
                .arg(root)
                .arg("."),
        )?;
        println!("container image: {}", tarball.display());
        Ok(())
    }

    /// Writes the VM's two outputs: `<stem>.ext4`, one root slot, which is
    /// also what an update installs; and `<stem>.img`, a bootable disk with
    /// GRUB, slot A filled and slot B empty (see `boot.rs`).
    fn pack_vm(&self, work: &Path, root: &Path) -> Result<()> {
        let vm = self
            .def
            .vm
            .as_ref()
            .context("vm image without a [vm] section")?;
        let stem = self.out.join(self.def.stem());
        let update = stem.with_extension("ext4");
        let disk = stem.with_extension("img");
        let slot_mib = self.slot_mib.unwrap_or(vm.slot_mib);
        let loader = work.join("esp");
        self.install_boot_picture(root)?;
        self.make_loader(&loader, root, &vm.kernel, &vm.cmdline)?;
        self.take_kernel_drivers(work, root)?;
        // The add-ons are built before the slot is made, as the slot
        // lists the devices each hardware pack serves.
        self.build_addons(work, root)?;
        // The folder the ISO stays mounted at, as the read-only root can
        // make none (M8.95); empty on every other start.
        self.runner.step(&format!(
            "make {} in the root for a start from the ISO",
            edel::places::ISO_MOUNT
        ));
        if !self.runner.dry_run {
            fs::create_dir_all(root.join(edel::places::ISO_MOUNT.trim_start_matches('/')))?;
        }
        self.make_slot(root, &update, slot_mib, "edel")?;
        self.shrink(&update)?;
        self.seal(root, &update)?;
        let data_root = match vm.carry_apps {
            CarryApps::Flathub => self.fill_apps(work)?,
            CarryApps::Own => self.fill_own_apps(work)?,
            CarryApps::None => None,
        };
        let data_root = self.carry_addons(work, root, data_root)?;
        let data_mib = match &data_root {
            Some(dir) if !self.runner.dry_run => data_mib_for(vm.data_mib, tree_bytes(dir)?),
            _ => vm.data_mib,
        };
        let layout = Layout { slot_mib, data_mib };

        // Slot A is the update image itself, byte for byte, as every slot
        // stays what was signed (M1.12): GRUB finds a slot by its
        // partition, so two slots may hold one file system UUID.
        let data = work.join("data.ext4");
        self.make_data(&data, data_mib, data_root.as_deref())?;
        // The disk holds no room it does not need, so it fits small sticks;
        // its first boot grows the data partition and makes slot B where
        // the stick or disk has room (`boot.rs`).
        let layout = Layout {
            data_mib: self.fit_data(&data, data_mib, data_root.as_deref())?,
            ..layout
        };
        let esp = work.join("esp.img");
        self.make_esp(&loader, &esp)?;

        self.runner.step(&format!(
            "create a sparse {} MiB disk image, slot B left for its first boot",
            layout.image_mib()
        ));
        if !self.runner.dry_run {
            File::create(&disk)?.set_len(layout.image_mib() * MIB)?;
        }
        self.runner.run_with_input(
            Command::new("sfdisk").arg("--quiet").arg(&disk),
            &layout.image_sfdisk_script(),
        )?;
        self.runner
            .step("copy the EFI system partition, slot A and the data partition into the disk");
        if !self.runner.dry_run {
            copy_sparse(&esp, &disk, layout.esp_start_mib() * MIB)?;
            copy_sparse(&update, &disk, layout.slot_start_mib(0) * MIB)?;
            copy_sparse(&data, &disk, layout.image_data_start_mib() * MIB)?;
        }
        if vm.iso {
            self.make_iso(work, root, &update, &vm.kernel, &vm.cmdline)?;
        }
        // The update image is small; the disk holds slot A at its full size.
        self.gzip(&update)?;
        if self.compress {
            self.gzip_and_qcow2(&disk)?;
        }
        println!("vm disk: {}", disk.display());
        println!("update image: {}", update.display());
        Ok(())
    }

    /// Writes `OUT/IMAGE.iso` (M8.95): a hybrid ISO that starts with UEFI
    /// from a DVD, from a stick it is written to and as a file on a Ventoy
    /// stick. It holds the slot's kernel, initramfs and microcode, GRUB on
    /// an EFI system partition of its own with [`boot::iso_cfg`], slot A's
    /// update image `update` byte for byte (compressed with ISO 9660's
    /// zisofs, which the kernel reads back to the same bytes, so its seal
    /// holds and `edel install` copies it as from a stick) and the add-ons
    /// the disk carries, already compressed. No data partition, no slot B:
    /// a start from it keeps its files in memory.
    fn make_iso(
        &self,
        work: &Path,
        root: &Path,
        update: &Path,
        kernel: &str,
        cmdline: &str,
    ) -> Result<()> {
        let (target, efi_name) = boot::efi_target(&self.def.arch)?;
        let iso = self.out.join(self.def.stem()).with_extension("iso");
        let dir = work.join("iso");
        let efi = work.join(efi_name);
        let early = work.join("iso-early.cfg");
        let esp = work.join("iso-esp.img");
        let microcode: Vec<&str> = boot::MICROCODE
            .iter()
            .copied()
            .filter(|f| root.join("boot").join(f).is_file())
            .collect();
        self.runner.step(&format!(
            "lay out the ISO in {}: the kernel, slot A's image and the add-ons the disk carries",
            dir.display()
        ));
        if !self.runner.dry_run {
            if dir.exists() {
                fs::remove_dir_all(&dir)?;
            }
            let at = |path: &str| dir.join(path.trim_start_matches('/'));
            for sub in ["boot", boot::ISO_GRUB_PREFIX, edel::places::ISO_ADDONS] {
                fs::create_dir_all(at(sub))?;
            }
            let boot_files = [format!("vmlinuz-{kernel}"), format!("initramfs-{kernel}")];
            for file in boot_files
                .iter()
                .map(String::as_str)
                .chain(microcode.iter().copied())
            {
                fs::copy(root.join("boot").join(file), at("boot").join(file))
                    .with_context(|| format!("copying /boot/{file} onto the ISO"))?;
            }
            let picture = root.join(edel::places::BOOT_PICTURE.trim_start_matches('/'));
            if picture.is_file() {
                fs::copy(&picture, at(edel::places::BOOT_PICTURE))
                    .context("copying the start picture onto the ISO")?;
            }
            link_or_copy(update, &at(edel::places::ISO_SLOT))?;
            for name in self.carried() {
                let file = self.out.join(format!("{}.{name}.ext4", self.def.stem()));
                link_or_copy(
                    &file,
                    &at(edel::places::ISO_ADDONS).join(format!("{name}.ext4")),
                )?;
            }
            let modules = self.def.modules.join(",");
            fs::write(
                at(boot::ISO_GRUB_PREFIX).join(edel::places::GRUB_CFG),
                boot::iso_cfg(kernel, &modules, cmdline, &microcode),
            )?;
            fs::write(&early, boot::iso_early_cfg())?;
        }
        self.runner.run(
            Command::new("grub-mkimage")
                .args(["-O", target, "-d"])
                .arg(Path::new("/usr/lib/grub").join(target))
                .args(["-p", boot::ISO_GRUB_PREFIX, "-c"])
                .arg(&early)
                .arg("-o")
                .arg(&efi)
                .args(boot::GRUB_MODULES)
                .args(boot::ISO_GRUB_MODULES),
        )?;
        self.runner.step(&format!(
            "create a sparse {} MiB EFI system partition image for the ISO",
            boot::ISO_ESP_MIB
        ));
        if !self.runner.dry_run {
            File::create(&esp)?.set_len(boot::ISO_ESP_MIB * MIB)?;
        }
        self.runner.run(
            Command::new("mkfs.vfat")
                .args(["-n", boot::ISO_ESP_LABEL])
                .arg(&esp),
        )?;
        self.runner.run(
            Command::new("mmd")
                .arg("-i")
                .arg(&esp)
                .args(["::/EFI", "::/EFI/BOOT"]),
        )?;
        self.runner.run(
            Command::new("mcopy")
                .arg("-i")
                .arg(&esp)
                .arg(&efi)
                .arg(format!("::/EFI/BOOT/{efi_name}")),
        )?;
        self.runner.run(&mut iso_command(&dir, &esp, &iso))?;
        println!("iso: {}", iso.display());
        Ok(())
    }

    /// The add-ons of this build the disk carries ([`Vm::carry`] that were
    /// built), in order (M8.17c).
    fn carried(&self) -> Vec<String> {
        let built: Vec<&Listed> = self.def.addons.iter().chain(&self.extra_addons).collect();
        self.def
            .vm
            .iter()
            .flat_map(|vm| vm.carry.iter())
            .filter(|name| built.iter().any(|l| &l.name == *name))
            .cloned()
            .collect()
    }

    /// Puts the add-ons the disk carries onto its data partition (M8.17c),
    /// in the running version's folder, where a machine started from the
    /// disk mounts them at its first boot: the stick's desktop. `data` is
    /// the data partition's tree so far (the default apps), if any; the
    /// tree is returned, made when there was none.
    fn carry_addons(
        &self,
        work: &Path,
        root: &Path,
        data: Option<PathBuf>,
    ) -> Result<Option<PathBuf>> {
        let carried = self.carried();
        if carried.is_empty() {
            return Ok(data);
        }
        let tree = data.unwrap_or_else(|| work.join("data"));
        let os_release = if self.runner.dry_run {
            String::new()
        } else {
            fs::read_to_string(root.join("usr/lib/os-release"))?
        };
        let version =
            crate::release::os_release_value(&os_release, "VERSION_ID").unwrap_or_default();
        let dir = edel::places::on_data(&tree, &crate::addons::version_dir(&version));
        for name in carried {
            let file = self.out.join(format!("{}.{name}.ext4", self.def.stem()));
            self.runner.step(&format!(
                "carry add-on {name} on the data partition, in {}",
                dir.display()
            ));
            if !self.runner.dry_run {
                fs::create_dir_all(&dir)?;
                fs::copy(&file, dir.join(format!("{name}.ext4")))
                    .with_context(|| format!("copying {}", file.display()))?;
            }
        }
        Ok(Some(tree))
    }

    /// Shrinks the update image to its file system, so it fits any slot at
    /// least that big; a slot keeps it that size, as a read-only root
    /// needs no room, so its bytes stay those signed (M1.12).
    fn shrink(&self, image: &Path) -> Result<()> {
        self.shrink_to_files(image)?;
        self.runner.step(&format!(
            "cut {} to the size of its file system",
            image.display()
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let size = ext4_file_size(image)?;
        OpenOptions::new().write(true).open(image)?.set_len(size)?;
        Ok(())
    }

    /// Seals the update image (M8.88): the slot's own `edel-verity`, the
    /// one owner of the seal's format, adds the seal and dm-verity's hash
    /// tree after its file system, so the initramfs refuses the slot once
    /// a byte of it changed.
    fn seal(&self, root: &Path, image: &Path) -> Result<()> {
        let tool = root.join(edel::places::VERITY_TOOL.trim_start_matches('/'));
        self.runner
            .run(Command::new("sh").arg(tool).arg("seal").arg(image))
    }

    fn shrink_to_files(&self, image: &Path) -> Result<()> {
        self.runner
            .run(Command::new("e2fsck").arg("-fp").arg(image))?;
        self.runner
            .run(Command::new("resize2fs").arg("-M").arg(image))
    }

    /// Makes the data partition's image again at the size its files use
    /// with [`DATA_ROOM_MIB`] more, the room a stick too small to grow it
    /// into still has for people's files and logs, and returns its size in
    /// MiB. `resize2fs -M` cannot do it: on 2026-12-11 it grew a data
    /// partition of 4330 MiB in use from 5441 to 5697 MiB, as its minimum
    /// is a cautious guess. A smaller file system needs fewer inode
    /// tables, so the files fit; if they do not, the first size stays.
    fn fit_data(&self, image: &Path, built_mib: u64, root: Option<&Path>) -> Result<u64> {
        if self.runner.dry_run {
            self.runner.step(&format!(
                "make {} again with {DATA_ROOM_MIB} MiB of room past its files",
                image.display()
            ));
            return Ok(built_mib);
        }
        let mut head = vec![0u8; 2048];
        File::open(image)?.read_exact(&mut head)?;
        let mib = data_mib_fitted(ext4_used(&head)?.div_ceil(MIB));
        if mib >= built_mib {
            return Ok(built_mib);
        }
        match self.make_data(image, mib, root) {
            Ok(()) => Ok(mib),
            Err(err) => {
                eprintln!("edel image: {err:#}; keeping the data partition at {built_mib} MiB");
                self.make_data(image, built_mib, root)?;
                Ok(built_mib)
            }
        }
    }

    /// Writes `FILE.gz` next to `file`, the form releases publish, with
    /// pigz: one ordinary gzip stream, made on every core, so the desktop
    /// image's two files take seconds instead of most of a minute each.
    /// `-n` leaves out the file's name and time, so the same file always
    /// gives the same bytes.
    fn gzip(&self, file: &Path) -> Result<()> {
        self.runner.run(&mut gzip_command(file))
    }

    /// The disk's `.gz` and `.qcow2` at once: each reads the disk and
    /// writes its own file, and one after the other they were 98 and 97 s
    /// of the build's slowest image on CI's runner (#615), while neither
    /// kept every core busy. A dry run prints them in order, so the plan
    /// reads the same each time.
    fn gzip_and_qcow2(&self, disk: &Path) -> Result<()> {
        if self.runner.dry_run {
            self.gzip(disk)?;
            return self.qcow2(disk);
        }
        let runner = &self.runner;
        std::thread::scope(|scope| {
            let gzip = scope.spawn(|| runner.run(&mut gzip_command(disk)));
            let qcow2 = runner
                .run(&mut qcow2_command(disk))
                .and_then(|()| runner.run(&mut qcow2_size_command(disk)));
            let gzip = gzip
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("pigz's thread panicked")));
            gzip.and(qcow2)
        })
    }

    /// Writes `<stem>.qcow2` next to the disk `disk`, compressed, the form
    /// clouds and virtual machine hosts import (M7.4). `-W -m 16` compresses
    /// on every core, a third of the time on one (31 s against 10 s for a
    /// 973 MiB disk, measured 2026-10-24), with the same bytes' size; the
    /// compression stays zlib, which every host reads, as zstd needs QEMU
    /// 5.1 or newer to open the file (Reliable before Efficient).
    fn qcow2(&self, disk: &Path) -> Result<()> {
        self.runner.run(&mut qcow2_command(disk))?;
        self.runner.run(&mut qcow2_size_command(disk))
    }

    /// Makes the file system `image` of `root`'s files, labelled `label`:
    /// the slot's is `edel`, an add-on's its name (M7.2a).
    fn make_slot(&self, root: &Path, image: &Path, size_mib: u64, label: &str) -> Result<()> {
        self.runner.step(&format!(
            "create a sparse {size_mib} MiB slot image {}",
            image.display()
        ));
        if !self.runner.dry_run {
            File::create(image)?.set_len(size_mib * MIB)?;
        }
        // No journal: a slot is only ever mounted read-only, so it has
        // nothing to replay, and Linux writes its checksum settings into a
        // journal's superblock at every mount, read-only ones too, which
        // left a booted slot 6 bytes off its signed image (M1.12).
        self.runner.run(
            Command::new("mkfs.ext4")
                .args(["-q", "-F", "-O", "^has_journal", "-L"])
                .arg(label)
                .arg("-d")
                .arg(root)
                .arg(image),
        )
    }

    /// The ext4 data partition, empty or holding `root`'s files (the
    /// default apps, M6.2); it grows to the end of the disk on first boot
    /// (`edel boot mount-data`).
    fn make_data(&self, image: &Path, size_mib: u64, root: Option<&Path>) -> Result<()> {
        self.runner.step(&format!(
            "create a sparse {size_mib} MiB data partition image {}",
            image.display()
        ));
        if !self.runner.dry_run {
            File::create(image)?.set_len(size_mib * MIB)?;
        }
        let mut mkfs = Command::new("mkfs.ext4");
        mkfs.args(["-q", "-F", "-L", boot::DATA_LABEL]);
        if let Some(root) = root {
            mkfs.arg("-d").arg(root);
        }
        self.runner.run(mkfs.arg(image))
    }

    /// Copies the start screen's background beside the kernel, where GRUB
    /// shows it first (M8.97): the desktop's own file, so only for an image
    /// that has the desktop or whose disk carries it as an add-on, as the
    /// add-on itself is a file GRUB does not look into.
    fn install_boot_picture(&self, root: &Path) -> Result<()> {
        let carried = self.carried();
        let from = self
            .def
            .features
            .iter()
            .chain(
                self.def
                    .addons
                    .iter()
                    .filter(|addon| carried.contains(&addon.name)),
            )
            .flat_map(Listed::parts)
            .filter_map(|part| part.files.as_ref())
            .map(|files| files.join(edel::places::START_BACKGROUND.trim_start_matches('/')))
            .find(|file| file.is_file());
        let Some(from) = from else {
            return Ok(());
        };
        self.runner.step(&format!(
            "copy {} to {}, the picture GRUB shows",
            from.display(),
            edel::places::BOOT_PICTURE
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let to = root.join(edel::places::BOOT_PICTURE.trim_start_matches('/'));
        fs::copy(&from, &to).with_context(|| format!("copying {}", from.display()))?;
        Ok(())
    }

    /// Builds the boot loader in `dir` (GRUB as the removable-disk boot
    /// file, its config, its environment block and `loader.toml`) and puts
    /// a copy into the slot's `/usr/lib/edel/boot/`, so an update carries
    /// its loader and installs it once the slot is confirmed (M1.8), with
    /// the slot's own [`boot::SLOT_CFG`], which GRUB starts it by (M6.17).
    fn make_loader(&self, dir: &Path, root: &Path, kernel: &str, cmdline: &str) -> Result<()> {
        let (target, efi_name) = boot::efi_target(&self.def.arch)?;
        let efi = dir.join(efi_name);
        let cfg = dir.join(edel::places::GRUB_CFG);
        let env = dir.join(edel::places::GRUBENV);

        self.runner.step(&format!(
            "write GRUB's config and environment block in {}",
            dir.display()
        ));
        let microcode: Vec<&str> = boot::MICROCODE
            .iter()
            .copied()
            .filter(|f| root.join("boot").join(f).is_file())
            .collect();
        let modules = self.def.modules.join(",");
        if !self.runner.dry_run {
            fs::create_dir_all(dir)?;
            let mut text = boot::grub_cfg(kernel, &modules, cmdline, &microcode);
            if let Some(tag) = &self.loader_tag {
                // A test tag makes a loader that differs from the last one.
                text += &format!("\n# loader tag: {tag}\n");
            }
            fs::write(&cfg, text)?;
            fs::write(&env, boot::initial_grubenv(true))?;
        }
        self.runner.run(
            Command::new("grub-mkimage")
                .args(["-O", target, "-d"])
                .arg(Path::new("/usr/lib/grub").join(target))
                .args(["-p", boot::GRUB_PREFIX, "-o"])
                .arg(&efi)
                .args(boot::GRUB_MODULES),
        )?;
        let slot_dir = root.join(crate::loader::SLOT_DIR.trim_start_matches('/'));
        self.runner.step(&format!(
            "write loader.toml and copy the loader and {} to {}",
            boot::SLOT_CFG,
            crate::loader::SLOT_DIR
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let version = crate::loader::loader_toml(&fs::read(&efi)?, &fs::read(&cfg)?);
        fs::write(dir.join(edel::places::LOADER_TOML), &version)?;
        fs::create_dir_all(&slot_dir)?;
        for file in [efi_name, edel::places::GRUB_CFG, edel::places::LOADER_TOML] {
            fs::copy(dir.join(file), slot_dir.join(file))?;
        }
        // How GRUB starts this slot, read from the slot itself (M6.17). A
        // test tag goes on the slot's command line too, so the A/B test
        // sees that an update starts with its own lines under the loader
        // before it.
        let cmdline = match &self.loader_tag {
            Some(tag)
                if !tag.is_empty()
                    && tag
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') =>
            {
                format!("{cmdline} edel.tag={tag}")
            }
            Some(tag) => bail!("the loader tag {tag:?} must be letters, digits, - and _ only"),
            None => cmdline.to_string(),
        };
        fs::write(
            slot_dir.join(boot::SLOT_CFG),
            boot::slot_cfg(kernel, &modules, &cmdline, &microcode),
        )?;
        // The slot says which loader it carries (M3.1).
        let os_release = root.join("usr/lib/os-release");
        let loader = crate::release::os_release_value(&version, "version").unwrap_or_default();
        let text =
            fs::read_to_string(&os_release)? + &format!("EDEL_LOADER_VERSION=\"{loader}\"\n");
        fs::write(&os_release, text)?;
        Ok(())
    }

    /// Builds the EFI system partition image from the loader in `dir`.
    fn make_esp(&self, dir: &Path, esp: &Path) -> Result<()> {
        let (_, efi_name) = boot::efi_target(&self.def.arch)?;
        let efi = dir.join(efi_name);
        let cfg = dir.join(edel::places::GRUB_CFG);
        let env = dir.join(edel::places::GRUBENV);
        let version = dir.join(edel::places::LOADER_TOML);

        self.runner.step(&format!(
            "create a sparse {} MiB EFI system partition image",
            boot::ESP_MIB
        ));
        if !self.runner.dry_run {
            File::create(esp)?.set_len(boot::ESP_MIB * MIB)?;
        }
        self.runner.run(
            Command::new("mkfs.vfat")
                .args(["-F", "32", "-n", boot::ESP_LABEL])
                .arg(esp),
        )?;
        // mtools writes into the FAT image directly, without mounting it.
        let on_esp = |path: &str| format!("::{path}");
        self.runner.run(
            Command::new("mmd")
                .arg("-i")
                .arg(esp)
                .args(["::/EFI", "::/EFI/BOOT"])
                .arg(on_esp(boot::GRUB_PREFIX)),
        )?;
        self.runner.run(
            Command::new("mcopy")
                .arg("-i")
                .arg(esp)
                .arg(&efi)
                .arg(on_esp(&format!("/EFI/BOOT/{efi_name}"))),
        )?;
        self.runner.run(
            Command::new("mcopy")
                .arg("-i")
                .arg(esp)
                .arg(&cfg)
                .arg(&env)
                .arg(&version)
                .arg(on_esp(&format!("{}/", boot::GRUB_PREFIX))),
        )
    }

    /// Builds the image's add-ons (M7.2a) once its slot is packed. Each
    /// starts as a copy of the root, or of the add-on it is built on
    /// (`on`, M8.17c), and gets its packages and files, its parts' too
    /// (`features`); what it adds becomes its own tree, packed as
    /// `OUT/IMAGE.NAME.ext4` with its feature file beside it. Packages come
    /// from the image's own package index, so an add-on matches the image
    /// exactly.
    fn build_addons(&self, work: &Path, root: &Path) -> Result<()> {
        let list: Vec<&Listed> = self.def.addons.iter().chain(&self.extra_addons).collect();
        if list.is_empty() {
            return Ok(());
        }
        // A plan has no cache yet, so it names a placeholder for it.
        let cache = match &self.apk_cache {
            Some(cache) if self.runner.dry_run || has_index(cache) => cache.clone(),
            None if self.runner.dry_run => PathBuf::from("APK_CACHE"),
            _ => bail!(
                "building add-ons needs --apk-cache with the image's package index, so they match the image exactly"
            ),
        };
        let a_root_of = |name: &str| work.join("addons").join(name).join("rootfs");
        let scan = |from: &Path| {
            if self.runner.dry_run {
                Ok(BTreeMap::new())
            } else {
                addons::scan(from)
            }
        };
        let image = scan(root)?;
        let mut bases: BTreeMap<String, BTreeMap<String, addons::Stamp>> = BTreeMap::new();
        let mut trees = Vec::new();
        let mut sets: Vec<(String, String)> = Vec::new();
        for addon in list.iter().copied() {
            let base = addon.feature.on.as_deref();
            let start = base.map_or(root.to_path_buf(), a_root_of);
            if let Some(base) = base
                && !bases.contains_key(base)
            {
                bases.insert(base.to_string(), scan(&start)?);
            }
            let before = base.and_then(|b| bases.get(b)).unwrap_or(&image);
            let earlier: Vec<String> = sets.iter().map(|(name, _)| name.clone()).collect();
            let (mut files, accounts) =
                self.build_addon(work, &start, addon, before, &cache, &earlier)?;
            // An add-on another is built `on` keeps its copy of the root
            // until that one is built; the others go at once.
            if !list
                .iter()
                .any(|a| a.feature.on.as_deref() == Some(&addon.name))
            {
                self.remove_addon_root(&a_root_of(&addon.name))?;
            }
            // Its copies of the merged caches lie over its base's by design.
            if base.is_some() {
                files.retain(|path| !addons::is_merged_cache(path) && !addons::is_font_cache(path));
            }
            trees.push((addon.name.clone(), files));
            sets.push((addon.name.clone(), accounts));
        }
        for base in bases.keys() {
            self.remove_addon_root(&a_root_of(base))?;
        }
        let clashes = addons::account_clashes(&sets);
        if !clashes.is_empty() {
            bail!(
                "add-ons clash in the account database: {}",
                clashes.join("; ")
            );
        }
        let tree_of = |name: &str| work.join("addons").join(name).join("tree");
        let same = |path: &str, a: &str, b: &str| {
            same_entry(&tree_of(a).join(path), &tree_of(b).join(path))
        };
        let collisions = addons::collisions(&trees, &same);
        if !collisions.is_empty() {
            let cache = collisions.iter().any(|line| {
                line.split_once(" is shipped by ")
                    .is_some_and(|(path, _)| addons::is_merged_cache(path))
            });
            let second = if cache {
                "; a cache two add-ons both change goes with its packages into one add-on"
            } else {
                ""
            };
            bail!(
                "add-ons ship the same files: {}{second}",
                collisions.join("; ")
            );
        }
        self.write_pack_devices(work, root, &list, &trees)
    }

    /// Writes beside each hardware pack's offered feature file the devices
    /// its firmware serves (`addon_state::devices_file`): the aliases of
    /// every driver, the slot's and the add-ons' own (M8.17e), that may
    /// load a firmware file the pack ships (`hardware::served_by`). So a
    /// chip sold under another maker's id gets its pack (M8.17d).
    fn write_pack_devices(
        &self,
        work: &Path,
        root: &Path,
        list: &[&Listed],
        trees: &[(String, Vec<String>)],
    ) -> Result<()> {
        let packs: Vec<&&Listed> = list
            .iter()
            .filter(|a| !a.feature.hardware.is_empty())
            .collect();
        if packs.is_empty() {
            return Ok(());
        }
        self.runner.step(&format!(
            "list the devices the firmware of {} serves, from the drivers' own aliases",
            packs
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        if self.runner.dry_run {
            return Ok(());
        }
        let mut modules = read_modules(&root.join("usr/lib/modules"))?;
        for addon in list {
            let held = drivers_held(work, &addon.name).join("usr/lib/modules");
            if held.is_dir() {
                modules.extend(read_modules(&held)?);
            }
        }
        let dir = root.join(edel::places::OFFERED_ADDONS_DIR.trim_start_matches('/'));
        for pack in packs {
            let firmware: Vec<String> = trees
                .iter()
                .filter(|(name, _)| name == &pack.name)
                .flat_map(|(_, files)| files)
                .filter_map(|f| {
                    f.split_once("lib/firmware/")
                        .map(|(_, rest)| rest.to_string())
                })
                .collect();
            let served = edel::hardware::served_by(&firmware, &modules);
            let text: String = served.iter().map(|p| format!("{p}\n")).collect();
            fs::write(
                edel::addon_state::devices_file(&dir, &pack.name),
                format!(
                    "# The devices add-on {}'s firmware serves, from its drivers' aliases (edel image build).\n{text}",
                    pack.name
                ),
            )?;
        }
        Ok(())
    }

    /// Adds the account lines of the add-ons built before (`earlier`) to an
    /// add-on's copy of the root, so its packages take ids none of them
    /// has (M8.17c, `addons::held_accounts`). Returns what it added to
    /// each account file, for [`Build::release_accounts`].
    fn hold_accounts(
        &self,
        a_root: &Path,
        work: &Path,
        earlier: &[String],
    ) -> Result<Vec<(&'static str, String)>> {
        let mut held = Vec::new();
        if self.runner.dry_run || earlier.is_empty() {
            return Ok(held);
        }
        for path in addons::ACCOUNT_FILES {
            let file = path.rsplit('/').next().unwrap_or(path);
            let lines: String = earlier
                .iter()
                .map(|other| {
                    let tree = work.join("addons").join(other).join("tree");
                    fs::read_to_string(tree.join(addons::accounts_dir(other)).join(file))
                        .unwrap_or_default()
                })
                .collect();
            let at = a_root.join(path);
            let Ok(text) = fs::read_to_string(&at) else {
                continue;
            };
            let add = addons::held_accounts(&text, &lines);
            if !add.is_empty() {
                fs::write(&at, format!("{text}{add}"))?;
                held.push((path, add));
            }
        }
        Ok(held)
    }

    /// Moves the system accounts apk just added to `root` to the ids
    /// `features/base.toml` pins, and fails on one it does not
    /// (`account_ids`).
    fn pin_accounts(&self, root: &Path) -> Result<()> {
        self.runner
            .step("move the system accounts to their pinned ids (features/base.toml)");
        if self.runner.dry_run {
            return Ok(());
        }
        crate::account_ids::pin(root, &self.def.alpine.users, &self.def.alpine.groups)
    }

    /// Takes the lines [`Build::hold_accounts`] added out again.
    fn release_accounts(&self, a_root: &Path, held: &[(&'static str, String)]) -> Result<()> {
        for (path, add) in held {
            let at = a_root.join(path);
            let text = fs::read_to_string(&at).with_context(|| format!("reading {path}"))?;
            fs::write(&at, addons::without_held(&text, add))?;
        }
        Ok(())
    }

    /// Takes an add-on's copy of the root away once its tree is made.
    fn remove_addon_root(&self, a_root: &Path) -> Result<()> {
        if self.runner.dry_run {
            return Ok(());
        }
        ensure_nothing_mounted_under(a_root)?;
        fs::remove_dir_all(a_root).with_context(|| format!("removing {}", a_root.display()))
    }

    /// The add-ons' kernel drivers (M8.17e): each folder an add-on's
    /// features name in `kernel_drivers` moves out of the slot's
    /// `lib/modules/VERSION/kernel` to the add-on's holding folder, before
    /// the slot is made, so the slot never carries it and `build_addon`
    /// puts it in the add-on. A feature the image lists itself keeps its
    /// drivers in the slot. The kernel's module index stays whole, so
    /// modprobe finds a driver as soon as its add-on is mounted. A folder
    /// the kernel lacks fails the build, as a `[[keep]]` pattern does.
    fn take_kernel_drivers(&self, work: &Path, root: &Path) -> Result<()> {
        let own: Vec<&str> = self.def.features.iter().map(|f| f.name.as_str()).collect();
        for addon in self.def.addons.iter().chain(&self.extra_addons) {
            let folders: Vec<&String> = addon
                .parts()
                .filter(|part| !own.contains(&part.name.as_str()))
                .flat_map(|part| &part.feature.kernel_drivers)
                .collect();
            if folders.is_empty() {
                continue;
            }
            let shown: Vec<&str> = folders.iter().map(|f| f.as_str()).collect();
            self.runner.step(&format!(
                "move the kernel drivers {} out of the slot into add-on {}",
                shown.join(", "),
                addon.name
            ));
            if self.runner.dry_run {
                continue;
            }
            let modules = root.join("usr/lib/modules");
            let kernels: Vec<String> = fs::read_dir(&modules)
                .with_context(|| format!("reading {}", modules.display()))?
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            let [kernel] = kernels.as_slice() else {
                bail!(
                    "expected one kernel in /usr/lib/modules to take add-on {}'s drivers from, found {kernels:?}",
                    addon.name
                );
            };
            let rel = Path::new("usr/lib/modules").join(kernel).join("kernel");
            let held = drivers_held(work, &addon.name);
            if held.exists() {
                fs::remove_dir_all(&held)?;
            }
            for folder in folders {
                let from = root.join(&rel).join(folder);
                if !from.exists() {
                    bail!(
                        "add-on {}: kernel driver folder {folder} is not in kernel {kernel}: the kernel's layout changed, or the folder is wrong; fix kernel_drivers in the feature",
                        addon.name
                    );
                }
                let to = held.join(&rel).join(folder);
                fs::create_dir_all(to.parent().unwrap_or(work))?;
                fs::rename(&from, &to)
                    .with_context(|| format!("moving {} to {}", from.display(), to.display()))?;
            }
        }
        Ok(())
    }

    /// Builds one add-on (see [`Build::build_addons`]) from a copy of
    /// `start`, the image's root or its base add-on's. Returns the files
    /// its tree ships and its new account lines, for the checks that span
    /// the add-ons.
    fn build_addon(
        &self,
        work: &Path,
        start: &Path,
        addon: &Listed,
        before: &BTreeMap<String, addons::Stamp>,
        cache: &Path,
        earlier: &[String],
    ) -> Result<(Vec<String>, String)> {
        let name = addon.name.as_str();
        let dir = work.join("addons").join(name);
        let a_root = dir.join("rootfs");
        let tree = dir.join("tree");

        self.runner.step(&format!(
            "start add-on {name} from a copy of {}",
            start.display()
        ));
        if !self.runner.dry_run {
            if dir.exists() {
                ensure_nothing_mounted_under(&dir)?;
                fs::remove_dir_all(&dir).with_context(|| format!("removing {}", dir.display()))?;
            }
            fs::create_dir_all(&dir)?;
        }
        self.runner.run(
            Command::new("cp")
                .arg("-a")
                .arg(start.join("."))
                .arg(&a_root),
        )?;
        let held = self.hold_accounts(&a_root, work, earlier)?;
        let mut packages: Vec<String> = Vec::new();
        let mut programs: Vec<String> = Vec::new();
        for part in addon.parts() {
            add_new_names(&mut packages, &part.feature.packages);
            add_new_names(&mut programs, &part.feature.programs);
        }
        if packages.is_empty() {
            self.runner
                .step(&format!("add-on {name} installs no packages"));
        } else {
            // The package scripts run inside the copy, so it needs proc, sys
            // and dev too; the mounts end with this block.
            let _mounts = self.runner.mount_kernel_fs(&a_root)?;
            let mut apk = Command::new("apk");
            apk.arg("--root")
                .arg(&a_root)
                .args(["--arch", &self.def.arch, "--no-progress"]);
            let keys = self.trust_repository(&a_root, &mut apk)?;
            self.runner
                .run(apk.arg("--cache-dir").arg(cache).arg("add").args(&packages))?;
            forget_keys(&keys)?;
            self.pin_accounts(&a_root)?;
        }
        self.release_accounts(&a_root, &held)?;
        for part in addon.parts() {
            if let Some(files) = &part.files {
                self.copy_tree(files, &a_root)?;
            }
        }
        self.copy_programs(&programs, &a_root)?;
        // The kernel's drivers it takes from the slot (M8.17e), new files
        // of its tree as its packages' are.
        let drivers = drivers_held(work, name);
        if !self.runner.dry_run && drivers.is_dir() {
            self.runner.run(
                Command::new("cp")
                    .arg("-a")
                    .arg(drivers.join("."))
                    .arg(&a_root),
            )?;
        }
        self.runner.step(&format!(
            "write the feature files of {name} to {}",
            features::DIR
        ));
        if !self.runner.dry_run {
            let features_dir = a_root.join(features::DIR.trim_start_matches('/'));
            fs::create_dir_all(&features_dir)?;
            for part in addon.parts() {
                fs::write(features_dir.join(format!("{}.toml", part.name)), &part.text)?;
            }
        }
        // A machine with the add-on keeps the platform level too (M8.17c):
        // the desktop brings Flatpak and its portals. Its own packages, those
        // `start` lacks, get their list and bill of materials (M8.42).
        let record = format!("{}.{name}", self.def.stem());
        self.runner.step(&format!(
            "record add-on {name}'s own packages in {} and their bill of materials in {}",
            self.out.join(format!("{record}.packages")).display(),
            self.out.join(format!("{record}.cdx.json")).display()
        ));
        if !self.runner.dry_run {
            let db = a_root.join(crate::bom::INSTALLED_DB);
            let text = fs::read_to_string(&db)
                .with_context(|| format!("reading apk's record of add-on {name}"))?;
            let packages = crate::bom::parse_installed(&text);
            let start_db = start.join(crate::bom::INSTALLED_DB);
            let had = fs::read_to_string(&start_db)
                .with_context(|| format!("reading apk's record of {}", start.display()))?;
            let own = crate::bom::added(&crate::bom::parse_installed(&had), &packages);
            self.write_package_record(&record, &own)
                .with_context(|| format!("recording add-on {name}'s packages"))?;
            let features: Vec<&str> = self
                .def
                .features
                .iter()
                .chain(addon.parts())
                .map(|f| f.name.as_str())
                .collect();
            self.check_platform(&packages, &features)
                .with_context(|| format!("checking add-on {name}"))?;
        }
        let drops: Vec<String> = addon
            .parts()
            .flat_map(|part| part.feature.drop.iter().cloned())
            .collect();
        if keeps_font_cache(addon) || !drops.is_empty() {
            self.drop_unkept(addon, &a_root, before)?;
        }
        self.drop_files(&format!("add-on {name}"), &a_root, &drops, |path| {
            !before.contains_key(path)
        })?;
        if keeps_font_cache(addon) {
            self.bake_font_cache(&a_root)?;
        }

        let (files, accounts) = self.make_addon_tree(addon, start, &a_root, &tree, before)?;
        self.pack_addon(name, &tree, &addon.text)?;
        Ok((files, accounts))
    }

    /// Takes out of an add-on's root the new files its `[[keep]]` lists
    /// leave out, before its fonts' cache is baked (M8.17c), so the cache
    /// names only the fonts the add-on ships.
    fn drop_unkept(
        &self,
        addon: &Listed,
        a_root: &Path,
        before: &BTreeMap<String, addons::Stamp>,
    ) -> Result<()> {
        let keeps: Vec<edel::keep::Keep> = addon
            .parts()
            .flat_map(|part| part.feature.keep.iter().cloned())
            .collect();
        if self.runner.dry_run || keeps.is_empty() {
            return Ok(());
        }
        let after = addons::scan(a_root)?;
        let all = addons::diff(before, &after);
        let mut kept = all.clone();
        keep_addon(&addon.name, &keeps, &mut kept, &after, a_root)?;
        let kept: BTreeSet<&String> = kept.new.iter().collect();
        for path in all.new.iter().filter(|p| !kept.contains(p)) {
            let at = a_root.join(path);
            fs::remove_file(&at).with_context(|| format!("removing {}", at.display()))?;
        }
        Ok(())
    }

    /// Makes an add-on's tree (M7.2a): what its copy of the root adds, less
    /// what its `[[keep]]` lists leave out, sorted by `addons::plan_tree`
    /// into the slot's layout. Returns the files it ships and its new
    /// account lines; `build_addons` takes its copy of the root away.
    fn make_addon_tree(
        &self,
        addon: &Listed,
        root: &Path,
        a_root: &Path,
        tree: &Path,
        before: &BTreeMap<String, addons::Stamp>,
    ) -> Result<(Vec<String>, String)> {
        let name = addon.name.as_str();
        let keeps: Vec<edel::keep::Keep> = addon
            .parts()
            .flat_map(|part| part.feature.keep.iter().cloned())
            .collect();
        let font_cache = keeps_font_cache(addon);
        self.runner.step(&format!(
            "make the tree of add-on {name} at {}, with only the files it adds",
            tree.display()
        ));
        if self.runner.dry_run {
            return Ok((Vec::new(), String::new()));
        }
        let after = addons::scan(a_root)?;
        let mut diff = addons::diff(before, &after);
        // A trigger that writes a file again with the same bytes changes
        // only its time (the certificates' bundle when a package brings
        // ca-certificates, the fonts' cache setting the desktop bakes
        // again, M8.17c): the image's copy stays, so it is no change.
        diff.changed
            .retain(|path| !same_entry(&root.join(path), &a_root.join(path)));
        keep_addon(name, &keeps, &mut diff, &after, a_root)?;
        let plan = addons::plan_tree(&diff, &after, name, font_cache)?;
        let is_dir = |path: &str| after.get(path).is_some_and(|s| s.dir);

        fs::create_dir_all(tree)?;
        let mut shipped = Vec::new();
        let mut merged = Vec::new();
        for copy in &plan.copies {
            if !is_dir(&copy.from) {
                // A merged cache is in the image by design, so only any other
                // path the image already has is refused.
                let is_merged = plan.merged.contains(&copy.to);
                if !is_merged && root.join(&copy.to).symlink_metadata().is_ok() {
                    bail!(
                        "{} is already in the image; add-on {name} cannot ship it",
                        copy.to
                    );
                }
                // The packages rewrite the MIME database though nothing in it
                // changed; the image's copy shows through the overlay instead.
                if is_merged && same_entry(&root.join(&copy.to), &a_root.join(&copy.to)) {
                    continue;
                }
                if is_merged {
                    merged.push(copy.to.clone());
                }
                shipped.push(copy.to.clone());
            }
            copy_into_tree(a_root, tree, copy)?;
        }
        // Each copy keeps its root's time, set once all are in place, as a
        // file put into a folder moves that folder's time on: fontconfig
        // drops a baked cache whose folder's time differs (M6.2a). So do
        // the folders made as their parents, such as /usr/share/fonts that
        // the image has too, which the overlay shows with the add-on's time.
        for copy in &plan.copies {
            keep_time(&a_root.join(&copy.from), &tree.join(&copy.to))?;
        }
        keep_folder_times(a_root, tree, Path::new(""))?;
        // One line per add-on in the build's log: what it ships, the caches
        // it carries a merged copy of, those left out, and the base's small
        // tools it keeps where a package brought its own.
        let mut line = format!("add-on {name}: {} files", shipped.len());
        for (what, list) in [
            ("keeps the merged caches", addons::folded(&merged)),
            ("left out the system caches", addons::folded(&plan.caches)),
            (
                "keeps the base's small tools at",
                diff.kept_applets.join(", "),
            ),
        ] {
            if !list.is_empty() {
                line.push_str(&format!(", {what}: {list}"));
            }
        }
        println!("{line}");
        let mut accounts = String::new();
        for path in &plan.accounts {
            let read = |base: &Path| {
                fs::read_to_string(base.join(path)).with_context(|| format!("reading {path}"))
            };
            let (image, addon) = (read(root)?, read(a_root)?);
            let file = path.rsplit('/').next().unwrap_or(path);
            let dir = tree.join(addons::accounts_dir(name));
            // Members added to a group the image has, as QEMU puts its
            // user into kvm, join that group at boot (M7.2b).
            let members = if file == "group" {
                addons::added_members(&image, &addon)
            } else {
                String::new()
            };
            if !members.is_empty() {
                fs::create_dir_all(&dir)?;
                fs::write(dir.join(addons::MEMBERS_FILE), &members)?;
                fs::set_permissions(
                    dir.join(addons::MEMBERS_FILE),
                    fs::Permissions::from_mode(0o644),
                )?;
            }
            let was: BTreeMap<&str, &str> = image
                .lines()
                .map(|line| (line.split(':').next().unwrap_or_default(), line))
                .collect();
            let changed: Vec<String> = addons::changed_accounts(&image, &addon)
                .into_iter()
                .filter(|changed| {
                    let now = addon.lines().find(|l| l.split(':').next() == Some(changed));
                    !(file == "group"
                        && now
                            .zip(was.get(changed.as_str()))
                            .is_some_and(|(now, was)| addons::members_only(was, now)))
                })
                .collect();
            if !changed.is_empty() {
                let names = changed.join(", ");
                eprintln!(
                    "warning: add-on {name} changes the image's {path} line of {names}; the image's line stays, so put what it needs into the feature's files"
                );
            }
            let new = addons::new_accounts(&image, &addon);
            if new.is_empty() {
                continue;
            }
            fs::create_dir_all(&dir)?;
            fs::write(dir.join(file), &new)?;
            let mode = if file == "shadow" { 0o640 } else { 0o644 };
            fs::set_permissions(dir.join(file), fs::Permissions::from_mode(mode))?;
            accounts.push_str(&new);
        }

        Ok((shipped, accounts))
    }

    /// Packs an add-on's tree as `OUT/IMAGE.NAME.ext4`, an EROFS image
    /// compressed with lz4 ([`erofs_command`]), gzipped as a slot is, with
    /// its feature file beside it as `OUT/IMAGE.NAME.toml` (M7.2a). The
    /// name stays `.ext4`, as a machine's older `edel` fetches each add-on
    /// to `NAME.ext4` before it starts the slot that mounts it; a machine
    /// reads the kind from the file's first bytes ([`addon_fs_type`]).
    fn pack_addon(&self, name: &str, tree: &Path, text: &str) -> Result<()> {
        let stem = self.def.stem();
        let image = self.out.join(format!("{stem}.{name}.ext4"));
        self.runner.step(&format!(
            "pack add-on {name} as a compressed EROFS image {}",
            image.display()
        ));
        self.runner.run(&mut erofs_command(name, tree, &image))?;
        self.gzip(&image)?;
        let feature = self.out.join(format!("{stem}.{name}.toml"));
        self.runner.step(&format!(
            "write the feature file of {name} to {}",
            feature.display()
        ));
        if !self.runner.dry_run {
            fs::write(&feature, text)?;
        }
        Ok(())
    }
}

/// Whether `addon` keeps the fonts' cache it bakes (M8.17c): the desktop
/// brings the fonts, so it brings their cache too, and an add-on over it
/// the cache with its own fonts; any other add-on leaves the cache out and
/// its apps rebuild it, as before.
fn keeps_font_cache(addon: &Listed) -> bool {
    !addon.members.is_empty() || addon.feature.on.is_some()
}

/// Appends the names of `from` that `to` lacks.
fn add_new_names(to: &mut Vec<String>, from: &[String]) {
    for item in from {
        if !to.contains(item) {
            to.push(item.clone());
        }
    }
}

/// Reads the standard `SOURCE_DATE_EPOCH` variable (reproducible-builds.org),
/// which dates every file of a container image, so two builds of one commit
/// give the same bytes (M8.6). Unset or empty means no date.
fn source_date_epoch(value: Option<&str>) -> Result<Option<u64>> {
    match value {
        None | Some("") => Ok(None),
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) if text.bytes().all(|b| b.is_ascii_digit()) => Ok(Some(seconds)),
            _ => bail!(
                "SOURCE_DATE_EPOCH is {text:?}, not a number of seconds since 1970; unset it or give the commit's time, as `git log -1 --format=%ct` prints it"
            ),
        },
    }
}

/// The arguments `tar` gets to pack a container image (M8.6). Names are
/// sorted so the order never depends on the file system; every file is dated
/// by the epoch when one is given, so files the build writes do not carry its
/// clock; gzip reads standard input, so its header holds no time.
fn container_tar_args(epoch: Option<u64>) -> Vec<String> {
    let mut args: Vec<String> = ["--numeric-owner", "--sort=name"].map(String::from).into();
    if let Some(seconds) = epoch {
        args.push(format!("--mtime=@{seconds}"));
    }
    args.push("-czf".into());
    args
}

/// Where `take_kernel_drivers` holds add-on `name`'s kernel drivers until
/// its add-on is built, laid out as in a root.
fn drivers_held(work: &Path, name: &str) -> PathBuf {
    work.join("addons").join(format!("{name}.drivers"))
}

/// The folder `under` names in `root`, through the links `merge_usr` made
/// there (`lib` leads to `usr/lib`), as an add-on's copy of the root is
/// merged before its packages go in, so their files are found under
/// `usr/lib/firmware` when a feature says `lib/firmware`. A folder that is
/// not there, or a link out of the root, is taken as written.
fn real_under(root: &Path, under: &str) -> String {
    match (fs::canonicalize(root.join(under)), fs::canonicalize(root)) {
        (Ok(at), Ok(root)) => at
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| under.to_string()),
        _ => under.to_string(),
    }
}

/// Takes out of an add-on's new files what its `[[keep]]` lists do not keep
/// (M7.2a), with the plan the image's own `[[keep]]` uses for its packages
/// (`edel::keep::plan`): under each folder, the new files a listed pattern
/// matches stay, a link only with what it points at, and of a `newest`
/// family only the newest version the `newest_by` module of the add-on's
/// root asks for (the Wi-Fi packs, M8.17d). A pattern that matches no new
/// file is a mistake, as in the image. The image's own files are never
/// touched: the add-on only ships fewer of them.
fn keep_addon(
    name: &str,
    keeps: &[edel::keep::Keep],
    diff: &mut addons::Diff,
    after: &BTreeMap<String, addons::Stamp>,
    a_root: &Path,
) -> Result<()> {
    for keep in keeps {
        let real = real_under(a_root, keep.under.trim_matches('/'));
        let under = real.as_str();
        let prefix = format!("{under}/");
        let files: Vec<&str> = diff
            .new
            .iter()
            .map(String::as_str)
            .filter(|p| p.starts_with(&prefix) && after.get(*p).is_some_and(|s| !s.dir))
            .collect();
        let entries: Vec<edel::keep::Entry> = files
            .iter()
            .map(|path| {
                let stamp = &after[*path];
                edel::keep::Entry {
                    path: path[prefix.len()..].to_string(),
                    link: stamp.link.clone(),
                    size: stamp.size,
                }
            })
            .collect();
        let declared = match &keep.newest_by {
            Some(module) => declared_firmware(a_root, module)?,
            None => Vec::new(),
        };
        // A file the image below brings already is there, and not the
        // add-on's to keep: a test image has parts the released one lacks.
        let mut own = keep.clone();
        own.files.retain(|pattern| {
            let has = |path: &str| {
                path.strip_prefix(&prefix)
                    .is_some_and(|p| edel::keep::matches(pattern, p))
            };
            files.iter().any(|p| has(p)) || !after.keys().any(|p| has(p))
        });
        let plan = edel::keep::plan(&entries, &own, &declared)
            .with_context(|| format!("add-on {name}"))?;
        let kept = plan.kept.len();
        let taken: BTreeSet<String> = plan
            .removed
            .iter()
            .map(|path| format!("{prefix}{path}"))
            .collect();
        diff.new.retain(|p| !taken.contains(p));
        let keeps_it = |path: &str| {
            keep.files
                .iter()
                .any(|pattern| edel::keep::matches(pattern, &path[prefix.len()..]))
        };
        // A file of the start the packages rewrote below the folder (the
        // fonts' X index over the desktop, M8.17c) is no file the add-on
        // keeps either: its start's copy shows, or none where the add-on
        // under it took that copy out too.
        diff.changed
            .retain(|p| !(p.starts_with(&prefix) && !keeps_it(p)));
        println!(
            "add-on {name}: kept {kept} files under /{under}, took out {}",
            taken.len()
        );
    }
    Ok(())
}

/// Whether two add-ons' trees hold the same entry at `a` and `b`: links
/// to one target, or files with the same mode and bytes (M7.2a).
fn same_entry(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;

    let (Ok(ma), Ok(mb)) = (fs::symlink_metadata(a), fs::symlink_metadata(b)) else {
        return false;
    };
    if ma.file_type().is_symlink() || mb.file_type().is_symlink() {
        return fs::read_link(a)
            .ok()
            .is_some_and(|t| fs::read_link(b).ok() == Some(t));
    }
    ma.mode() == mb.mode()
        && ma.len() == mb.len()
        && fs::read(a)
            .ok()
            .is_some_and(|bytes| fs::read(b).ok() == Some(bytes))
}

/// Copies one path of an add-on's root into its tree (M7.2a): a folder or
/// a file with its mode and owner, a link with its target. Parents the plan
/// does not name are made as root's folders.
fn copy_into_tree(a_root: &Path, tree: &Path, copy: &addons::Copy) -> Result<()> {
    use std::os::unix::fs::MetadataExt;

    let src = a_root.join(&copy.from);
    let dst = tree.join(&copy.to);
    let meta = fs::symlink_metadata(&src).with_context(|| format!("reading {}", src.display()))?;
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    let link = meta.file_type().is_symlink();
    if link {
        let target = match &copy.link {
            Some(target) => PathBuf::from(target),
            None => fs::read_link(&src)?,
        };
        std::os::unix::fs::symlink(&target, &dst)
            .with_context(|| format!("linking {}", dst.display()))?;
    } else if meta.is_dir() {
        fs::create_dir_all(&dst)?;
    } else {
        fs::copy(&src, &dst).with_context(|| format!("copying {}", src.display()))?;
    }
    // The owner first: a change of owner drops the set-id bits and the
    // file's capabilities, which the mode and the attributes then put back.
    std::os::unix::fs::lchown(&dst, Some(meta.uid()), Some(meta.gid()))
        .with_context(|| format!("setting the owner of {}", dst.display()))?;
    if !link {
        fs::set_permissions(&dst, fs::Permissions::from_mode(meta.mode() & 0o7777))?;
    }
    crate::xattrs::write(&dst, &crate::xattrs::read(&src)?)
}

/// Gives each folder below `tree` at `rel` the time of the folder at the
/// same place in `a_root`, where there is one: the parents the copies made.
fn keep_folder_times(a_root: &Path, tree: &Path, rel: &Path) -> Result<()> {
    for entry in fs::read_dir(tree.join(rel))? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            keep_folder_times(a_root, tree, &rel.join(entry.file_name()))?;
        }
    }
    let src = a_root.join(rel);
    if fs::symlink_metadata(&src).is_ok_and(|m| m.is_dir()) {
        keep_time(&src, &tree.join(rel))?;
    }
    Ok(())
}

/// Gives `dst` the time `src` was last changed; a link keeps its own, as
/// nothing reads a link's time.
fn keep_time(src: &Path, dst: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(src).with_context(|| format!("reading {}", src.display()))?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    fs::File::open(dst)
        .and_then(|f| f.set_modified(meta.modified()?))
        .with_context(|| format!("setting the time of {}", dst.display()))
}

/// The data partition's size in MiB (M6.2): the definition's, or more
/// when its files need it, with a quarter more and 64 MiB for ext4's own
/// tables and journal; it grows to the disk on first boot anyway.
/// pigz writing `FILE.gz` next to `file` ([`Build::gzip`]).
/// Links `from` to `to`, or copies it where a link cannot be made (another
/// file system): the ISO's files are the build's own, never changed after.
fn link_or_copy(from: &Path, to: &Path) -> Result<()> {
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to)
            .with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    }
    Ok(())
}

/// xorriso writing the ISO `iso` from the tree `dir` (M8.95), labelled
/// [`edel::places::ISO_LABEL`] for GRUB and the initramfs to find: the EFI
/// system partition image `esp` is appended as a GPT partition, so the ISO
/// written to a stick starts as a disk, and is its El Torito boot image, so
/// it starts as a DVD and from Ventoy. Slot A's image is stored with zisofs,
/// which the kernel's ISO 9660 driver unpacks as it reads; the add-ons are
/// compressed already. `SOURCE_DATE_EPOCH`, when set, dates the ISO.
fn iso_command(dir: &Path, esp: &Path, iso: &Path) -> Command {
    let mut cmd = Command::new("xorriso");
    cmd.args(["-as", "mkisofs", "-o"])
        .arg(iso)
        .args(["-V", edel::places::ISO_LABEL, "-iso-level", "3", "-R"])
        .args(["-partition_offset", "16", "-append_partition", "2", "0xef"])
        .arg(esp)
        .args([
            "-appended_part_as_gpt",
            "-e",
            "--interval:appended_partition_2:all::",
            "-no-emul-boot",
        ])
        .arg(dir)
        .arg("--")
        .args(["-zisofs", "level=9:block_size=128k"])
        .args(["-set_filter_r", "--zisofs"])
        .arg(format!("/{}", edel::places::ISO_SLOT))
        .arg("--");
    cmd
}

fn gzip_command(file: &Path) -> Command {
    let mut cmd = Command::new("pigz");
    cmd.args(["-k", "-f", "-n"]).arg(file);
    cmd
}

/// mkfs.erofs packing `tree` as the add-on image `image`, labelled with
/// the first 16 bytes of `name`. lz4hc in 64 KiB clusters: the desktop
/// add-on measured 300 MiB this way against 689 MiB as ext4 on
/// 2026-12-11, its gzipped download the same (250 and 246 MiB), and lz4
/// reads back at memory speed, so a slow stick reads less. Files keep
/// their times, as the fonts' cache the desktop bakes is checked against
/// its folders' times. Fragments pack small files and files' ends together:
/// the desktop measured 187.9 MiB against 196.4 on 2026-12-26, an app's
/// files read back in the same time (M8.117). One worker: with several,
/// mkfs.erofs 1.9.4 now and then dies packing fragments (SIGSEGV, 1,363 of
/// 10,024 tries on a small tree on 2026-12-27, none of 10,641 with one).
fn erofs_command(name: &str, tree: &Path, image: &Path) -> Command {
    let mut cmd = Command::new("mkfs.erofs");
    cmd.args(["-zlz4hc", "-C65536", "-Efragments", "--workers=1", "-L"])
        .arg(&name[..name.len().min(16)])
        .arg(image)
        .arg(tree);
    cmd
}

/// qemu-img writing `<stem>.qcow2` next to `disk` ([`Build::qcow2`]).
fn qcow2_command(disk: &Path) -> Command {
    let mut cmd = Command::new("qemu-img");
    cmd.args([
        "convert", "-q", "-c", "-W", "-m", "16", "-f", "raw", "-O", "qcow2",
    ])
    .arg(disk)
    .arg(disk.with_extension("qcow2"));
    cmd
}

/// Free room the data partition of a disk image keeps past its files
/// ([`Build::fit_data`]): enough for a disk just the image's size to log
/// and keep a few files. Any real stick or VM disk grows the partition to
/// the disk on its first boot, so more room here only made the stick
/// bigger to write (256 MiB until 2026-12-11, asked by Alimardon).
const DATA_ROOM_MIB: u64 = 64;

/// The size of the ext4 file system in the file `image`.
fn ext4_file_size(image: &Path) -> Result<u64> {
    let mut superblock = vec![0u8; 2048];
    File::open(image)?.read_exact(&mut superblock)?;
    ext4_size(&superblock)
}

/// The size a VM sees its `.qcow2` disk as, in GiB. The file holds only
/// what the raw disk holds, so the size costs nothing to download, and a
/// VM started from it as it is has room on its first boot for slot B and
/// a data partition worth having (`boot.rs`).
const QCOW2_GIB: u64 = 32;

/// qemu-img giving `<stem>.qcow2` its size, [`QCOW2_GIB`].
fn qcow2_size_command(disk: &Path) -> Command {
    let mut cmd = Command::new("qemu-img");
    cmd.args(["resize", "-q", "-f", "qcow2"])
        .arg(disk.with_extension("qcow2"))
        .arg(format!("{QCOW2_GIB}G"));
    cmd
}

/// The data partition's size for `used` MiB of files and their file
/// system's own tables: [`DATA_ROOM_MIB`] more, and a twentieth on top,
/// as ext4 keeps 5 percent for root.
fn data_mib_fitted(used: u64) -> u64 {
    (used + DATA_ROOM_MIB) * 20 / 19 + 1
}

fn data_mib_for(defined: u64, bytes: u64) -> u64 {
    defined.max((bytes + bytes / 4).div_ceil(MIB) + 64)
}

/// The bytes the files under `dir` hold, each file once however many hard
/// links it has, as Flatpak's checkouts link the repository's objects.
fn tree_bytes(dir: &Path) -> Result<u64> {
    use std::collections::HashSet;
    use std::os::unix::fs::MetadataExt;

    let mut seen = HashSet::new();
    let mut total = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(dir) = todo.pop() {
        for entry in fs::read_dir(&dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = entry?.path();
            let meta = fs::symlink_metadata(&path)?;
            if meta.is_dir() {
                todo.push(path);
            } else if seen.insert((meta.dev(), meta.ino())) {
                total += meta.blocks() * 512;
            }
        }
    }
    Ok(total)
}

/// The size in bytes of the ext4 file system whose first 2048 bytes are
/// `head`: block count times block size, from the superblock at 1024.
/// The bytes in use in the ext4 file system whose first 2048 bytes are
/// `head`, its tables included.
fn ext4_used(head: &[u8]) -> Result<u64> {
    let size = ext4_size(head)?;
    let sb = &head[1024..];
    let u32_at = |off: usize| {
        u64::from(u32::from_le_bytes([
            sb[off],
            sb[off + 1],
            sb[off + 2],
            sb[off + 3],
        ]))
    };
    let free = u32_at(0x0C) | (u32_at(0x158) << 32);
    Ok(size.saturating_sub(free * (1024 << u32_at(0x18))))
}

fn ext4_size(head: &[u8]) -> Result<u64> {
    let sb = head
        .get(1024..1024 + 0x160)
        .context("too short for an ext4 superblock")?;
    let u32_at = |off: usize| {
        u64::from(u32::from_le_bytes([
            sb[off],
            sb[off + 1],
            sb[off + 2],
            sb[off + 3],
        ]))
    };
    if sb[0x38] != 0x53 || sb[0x39] != 0xEF {
        bail!("not an ext4 file system");
    }
    let blocks = u32_at(0x04) | (u32_at(0x150) << 32);
    Ok(blocks * (1024 << u32_at(0x18)))
}

/// Copies `src` into `dst` starting `offset` bytes in, skipping blocks of
/// zeros so sparse images stay sparse. That region of `dst` must already be
/// zeros, as it is in a freshly created disk image.
fn copy_sparse(src: &Path, dst: &Path, offset: u64) -> Result<()> {
    let mut input = File::open(src).with_context(|| format!("opening {}", src.display()))?;
    let output = OpenOptions::new()
        .write(true)
        .open(dst)
        .with_context(|| format!("opening {}", dst.display()))?;
    let mut block = vec![0u8; 64 * 1024];
    let mut pos = offset;
    loop {
        let mut filled = 0;
        while filled < block.len() {
            let n = input.read(&mut block[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        if filled == 0 {
            return Ok(());
        }
        let chunk = &block[..filled];
        if chunk.iter().any(|&b| b != 0) {
            output
                .write_all_at(chunk, pos)
                .with_context(|| format!("writing {}", dst.display()))?;
        }
        pos += filled as u64;
    }
}

/// Replaces root's password hash with `*`, so nobody can log in as root with
/// a password. Access is granted later by keys or the settings file.
fn lock_root(shadow: &str) -> Result<String> {
    let mut found = false;
    let mut out = String::with_capacity(shadow.len() + 1);
    for line in shadow.lines() {
        match line.split_once(':') {
            Some(("root", rest)) => {
                found = true;
                let after_hash = rest.split_once(':').map_or("", |(_, after)| after);
                out.push_str("root:*:");
                out.push_str(after_hash);
            }
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    if !found {
        bail!("/etc/shadow has no root entry");
    }
    Ok(out)
}

/// Dates every account's last password change in `/etc/shadow` by the
/// epoch's day (M8.6): busybox's `adduser` writes the day it runs there, so
/// two builds either side of midnight made different images. An empty field
/// stays empty.
fn date_shadow(shadow: &str, epoch: u64) -> String {
    let day = (epoch / 86_400).to_string();
    let mut out = String::with_capacity(shadow.len() + 1);
    for line in shadow.lines() {
        let mut fields: Vec<&str> = line.split(':').collect();
        if fields.get(2).is_some_and(|field| !field.is_empty()) {
            fields[2] = &day;
        }
        out.push_str(&fields.join(":"));
        out.push('\n');
    }
    out
}

/// Takes out the keys `Build::trust_repository` copied into a root.
fn forget_keys(keys: &[PathBuf]) -> Result<()> {
    for key in keys {
        fs::remove_file(key).with_context(|| format!("removing {}", key.display()))?;
    }
    Ok(())
}

/// Whether an apk cache already holds a package index.
fn has_index(cache: &Path) -> bool {
    fs::read_dir(cache).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("APKINDEX."))
    })
}

/// Where Alpine's init waits for the root device, just before it may drop
/// to a shell and then mounts it.
const ROOT_FOUND: &str = "\tif [ \"$SINGLEMODE\" = \"yes\" ]; then\n";

/// Our change to Alpine's init (M1.12): once nlplug-findfs has found the
/// root, a `root=PARTUUID=` becomes its device, read from the kernel's
/// partition events, as busybox `mount` knows only `UUID=` and `LABEL=`.
const PARTUUID_ROOT: &str = "\t# Edel OS (M1.12): GRUB names the slot by its partition, which
\t# nlplug-findfs found; busybox mount needs its device.
\tcase \"$KOPT_root\" in
\tPARTUUID=*)
\t\tfor _uevent in /sys/class/block/*/uevent; do
\t\t\tif grep -qix \"PARTUUID=${KOPT_root#PARTUUID=}\" \"$_uevent\"; then
\t\t\t\tKOPT_root=/dev/$(sed -n 's/^DEVNAME=//p' \"$_uevent\")
\t\t\t\t# Not on USB, so the machine's own disks are wanted now.
\t\t\t\tcase \"$(readlink -f \"${_uevent%/uevent}\")\" in
\t\t\t\t*/usb[0-9]*) ;;
\t\t\t\t*) [ -z \"$_edel_own\" ] || $MOCK modprobe -q -a $_edel_own ;;
\t\t\t\tesac
\t\t\t\tbreak
\t\t\tfi
\t\tdone
\t\t;;
\tesac
";

/// Our fourth change to Alpine's init (M8.95): started from the ISO, whose
/// `grub.cfg` names the ISO by its label as the root, the root is slot A's
/// own image file on it, opened read-only through a loop device; the ISO
/// stays mounted, and Alpine's init then moves that mount into the root,
/// which has its folder, so the add-ons on it mount in the root too.
fn iso_root() -> String {
    format!(
        "\t# Edel OS (M8.95): from the ISO, the root is slot A's file on it.
\tcase \" $(cat /proc/cmdline) \" in
\t*\" {arg} \"*)
\t\t$MOCK modprobe -a -q isofs loop
\t\tmkdir -p {mount}
\t\tif $MOCK mount -t iso9660 -o ro \"$KOPT_root\" {mount} &&
\t\t\t_edel_loop=$(losetup -f) &&
\t\t\tlosetup -r \"$_edel_loop\" {mount}/{slot}; then
\t\t\tKOPT_root=$_edel_loop
\t\telse
\t\t\techo \"Edel OS: the ISO it started from was not found or is damaged; download it again.\"
\t\tfi
\t\t;;
\tesac
",
        arg = edel::places::ISO_ARG,
        mount = edel::places::ISO_MOUNT,
        slot = edel::places::ISO_SLOT,
    )
}

/// Our second change to Alpine's init (M8.88): the slot found is opened
/// through dm-verity by its own `edel-verity`, so the kernel checks every
/// block of it as it is read, and a slot whose seal is missing or wrong
/// never starts: the machine restarts, and GRUB's tries bring it back on
/// the other slot (ADR-006).
fn verity_root() -> String {
    format!(
        "\t# Edel OS (M8.88): the slot opens only through its seal. A root
\t# that was not found fails to mount below, as before.
\tif [ -b \"$KOPT_root\" ]; then
\t\tif _verified=$({tool} open \"$KOPT_root\" edel-root); then
\t\t\tKOPT_root=$_verified
\t\telse
\t\t\techo \"Edel OS: this system was changed or damaged, so it does not start. Starting again, on the other system if there is one.\"
\t\t\tsleep 10
\t\t\treboot -f
\t\tfi
\tfi
",
        tool = edel::places::VERITY_TOOL
    )
}

/// The search Alpine's init gives nlplug-findfs, as the last line of
/// that call.
const FINDFS_SEARCH: &str = "\t\t\"$KOPT_root\"\n";

/// Our third change to Alpine's init (2026-12-21): nlplug-findfs reads
/// every disk in turn with blkid, in the one loop that also loads the
/// drivers, to find the root by its name, so a disk that does not answer
/// held the start for minutes (the family desktop's failing SATA disk: the
/// root was found 133 s in). A `root=PARTUUID=` is in the kernel's own
/// event for the partition, so nlplug-findfs is given no search, which
/// leaves it loading drivers and reading no disk, and runs in the
/// background while the partition is looked for there; once it is there,
/// or nlplug-findfs is done, or 60 s have gone, nlplug-findfs is stopped,
/// as it stops itself once it finds a root it searches for, and udev loads
/// the rest in the root. Any other root is searched as before.
///
/// It is stopped with SIGKILL: its SIGTERM handler calls `exit`, which is
/// not safe in a handler, and one start in three of ab-test's slot with no
/// root then hung for good in `wait` (PR #760's run of 2026-12-21). A
/// finished nlplug-findfs stays a zombie until `wait`, which `kill -0`
/// still finds, so its state in `/proc` says whether it is done, and a slot
/// with no root fails at once rather than after the 60 s. Its
/// `wait` is told to say nothing: the shell wrote "Killed" after "Mounting
/// root:" on the starts that show every message.
///
/// On a start from a stick, the machine's own SATA disks are left alone
/// ([`boot::OWN_DISKS_LATER`]): any driver loaded after theirs waits in the
/// kernel until each of them answered, and a broken one took the desktop
/// half a minute and more (Alimardon's family PC, 2027-01-02). `_edel_own`
/// holds those drivers, loaded here only when the root did not come on its
/// own in 5 s, as where the stick's image was written to a SATA disk.
const FINDFS_IN_BACKGROUND: &str = "\t\t$_edel_search &
\t_edel_finder=$!
\tcase \"$KOPT_root\" in
\tPARTUUID=*)
\t\t_edel_tenths=0
\t\tuntil grep -qix \"PARTUUID=${KOPT_root#PARTUUID=}\" /sys/class/block/*/uevent 2>/dev/null; do
\t\t\t_edel_state=Z
\t\t\tread -r _ _ _edel_state _ 2>/dev/null </proc/\"$_edel_finder\"/stat
\t\t\tif [ -n \"$_edel_own\" ] && { [ \"$_edel_state\" = Z ] || [ \"$_edel_tenths\" -ge 50 ]; }; then
\t\t\t\t$MOCK modprobe -q -a $_edel_own
\t\t\t\t_edel_own=
\t\t\t\tcontinue
\t\t\tfi
\t\t\t[ \"$_edel_state\" != Z ] || break
\t\t\t[ \"$_edel_tenths\" -lt 600 ] || break
\t\t\tsleep 0.1
\t\t\t_edel_tenths=$((_edel_tenths + 1))
\t\tdone
\t\tkill -9 \"$_edel_finder\" 2>/dev/null
\t\t;;
\tesac
\twait \"$_edel_finder\" 2>/dev/null
";

/// Our fifth change to Alpine's init (M8.95): Ventoy starts the ISO, kept
/// as a file on its stick, and adds its own hook to the initramfs. Its
/// hook for Alpine maps the file as `/dev/mapper/ventoy` only from Alpine's
/// own ISO's path, which our root path never takes, so it runs here, before
/// the search, which then finds the ISO's label on that device; without
/// Ventoy the file is not there and nothing runs. Ventoy says, in its hook,
/// that Alpine's initramfs lacks device-mapper, which ours has (the seal's),
/// and looks for it in Alpine's `modloop`, which the ISO has not, so what
/// it says of that (usage lines, a failed mount) is not shown; when the
/// mapping fails, the ISO is not found and [`iso_root`] says so.
const VENTOY_HOOK: &str = "\t# Edel OS (M8.95): started by Ventoy, its hook maps the ISO's file.
\tif [ -f /ventoy/hook/alpine/udev_disk_hook.sh ]; then
\t\t$MOCK modprobe -q dm-mod
\t\t/ventoy/busybox/sh /ventoy/hook/alpine/udev_disk_hook.sh >/dev/null 2>&1
\tfi
";

/// What nlplug-findfs searches for: nothing for a root named by its
/// partition, which [`FINDFS_IN_BACKGROUND`] finds without reading a disk.
fn findfs_what() -> String {
    format!(
        "\t# Edel OS (2026-12-21): a root named by its partition is found in
\t# the kernel's events below, so no disk is read for it.
\t_edel_search=\"$KOPT_root\"
\tcase \"$KOPT_root\" in PARTUUID=*) _edel_search=\"\" ;; esac
\t# A start from a stick: the machine's own disks wait (2027-01-02).
\tcase \" $(cat /proc/cmdline) \" in
\t*\" {arg} \"*) _edel_own=\"{drivers}\" ;;
\t*) _edel_own= ;;
\tesac
",
        arg = boot::own_disks_later(),
        drivers = boot::OWN_DISKS.join(" "),
    )
}

/// Alpine's initramfs `init`, `alpine`, with Ventoy's hook run first
/// ([`VENTOY_HOOK`]) and nlplug-findfs searching as
/// [`findfs_what`] and [`FINDFS_IN_BACKGROUND`] say, then [`PARTUUID_ROOT`],
/// [`iso_root`] and [`verity_root`] where it has found the root device; an error when
/// a place is not where it was, so a changed Alpine init stops the build
/// rather than the boot.
pub fn partuuid_init(alpine: &str) -> Result<String> {
    let start = alpine
        .find("ebegin \"Mounting root\"")
        .context("Alpine's initramfs init no longer says \"Mounting root\"; M1.12's change needs a new place")?;
    let at = alpine[start..]
        .find(ROOT_FOUND)
        .map(|i| start + i)
        .context("Alpine's initramfs init no longer checks SINGLEMODE after finding the root; M1.12's change needs a new place")?;
    let search = alpine[start..at]
        .find(FINDFS_SEARCH)
        .map(|i| start + i)
        .context("Alpine's initramfs init no longer ends its nlplug-findfs call with \"$KOPT_root\"; the change that reads no disk for the root needs a new place")?;
    let call = alpine[start..search]
        .rfind("\t$MOCK nlplug-findfs")
        .map(|i| start + i)
        .context("Alpine's initramfs init no longer calls nlplug-findfs as $MOCK nlplug-findfs; the change that reads no disk for the root needs a new place")?;
    Ok(format!(
        "{}{VENTOY_HOOK}{}{}{FINDFS_IN_BACKGROUND}{}{PARTUUID_ROOT}{}{}{}",
        &alpine[..call],
        findfs_what(),
        &alpine[call..search],
        &alpine[search + FINDFS_SEARCH.len()..at],
        iso_root(),
        verity_root(),
        &alpine[at..]
    ))
}

/// The libraries the file at `path` links, none when it is no program or
/// library; only such a file is read whole.
fn needed_by(path: &Path) -> Result<Vec<String>> {
    let mut file = fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
    let mut elf = Vec::new();
    file.by_ref().take(4).read_to_end(&mut elf)?;
    if elf != b"\x7fELF" {
        return Ok(Vec::new());
    }
    file.read_to_end(&mut elf)?;
    Ok(edel::needed::needed(&elf))
}

/// Every file and link below `dir`, with its path from `dir`, where a
/// link points and a file's size.
fn keep_entries(dir: &Path) -> Result<Vec<edel::keep::Entry>> {
    let mut entries = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        for entry in fs::read_dir(&at)? {
            let entry = entry?;
            let path = entry.path();
            let meta = fs::symlink_metadata(&path)?;
            let rel = path
                .strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            if meta.is_dir() {
                stack.push(path);
            } else if meta.file_type().is_symlink() {
                let to = fs::read_link(&path)?.to_string_lossy().into_owned();
                entries.push(edel::keep::Entry {
                    path: rel,
                    link: Some(to),
                    size: 0,
                });
            } else {
                entries.push(edel::keep::Entry {
                    path: rel,
                    link: None,
                    size: meta.len(),
                });
            }
        }
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// The firmware names kernel module `module` declares (`firmware=` in its
/// `.modinfo`), read from the root's kernel; the module may be gzipped, as
/// Alpine ships them.
fn declared_firmware(root: &Path, module: &str) -> Result<Vec<String>> {
    let wanted = [format!("{module}.ko"), format!("{module}.ko.gz")];
    let mut stack = vec![root.join("lib/modules")];
    while let Some(at) = stack.pop() {
        let Ok(dir) = fs::read_dir(&at) else { continue };
        for entry in dir.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !wanted.contains(&name) {
                continue;
            }
            let bytes = unpacked(&path)?;
            return Ok(edel::hardware::Module::from_modinfo(&bytes).firmware);
        }
    }
    bail!(
        "no kernel module {module} in the root's /lib/modules: keep.newest_by names the driver that loads the versioned files, so the kernel's own limit can be read"
    )
}

/// A kernel module's bytes, unpacked when it is gzipped.
fn unpacked(path: &Path) -> Result<Vec<u8>> {
    let raw = fs::read(path)?;
    if path.extension().is_none_or(|e| e != "gz") {
        return Ok(raw);
    }
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(raw.as_slice())
        .read_to_end(&mut bytes)
        .with_context(|| format!("unpacking {}", path.display()))?;
    Ok(bytes)
}

/// What every kernel module under `dir` says of itself
/// (`hardware::Module`); a module may be gzipped, as Alpine ships them.
fn read_modules(dir: &Path) -> Result<Vec<edel::hardware::Module>> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(at) = stack.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                stack.push(path);
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if !(name.ends_with(".ko") || name.ends_with(".ko.gz")) {
                continue;
            }
            found.push(edel::hardware::Module::from_modinfo(&unpacked(&path)?));
        }
    }
    Ok(found)
}

/// Removes the folders below `dir` that hold nothing any more.
fn remove_empty_dirs(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)?.flatten() {
        let path = entry.path();
        if fs::symlink_metadata(&path)?.is_dir() {
            remove_empty_dirs(&path)?;
            if fs::read_dir(&path)?.next().is_none() {
                fs::remove_dir(&path)?;
            }
        }
    }
    Ok(())
}

/// Bytes as MiB.
fn mib(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

/// Sets the modification time of `dir` and every folder below it to what
/// the slot's file system keeps of it (M6.2a): its whole second, and no
/// later than `epoch`, `SOURCE_DATE_EPOCH`, as `mkfs.ext4 -d` caps it.
fn slot_times(dir: &Path, epoch: Option<u64>) -> Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() && !path.is_symlink() {
            slot_times(&path, epoch)?;
        }
    }
    let modified = fs::metadata(dir)?.modified()?;
    let secs = modified
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
        .min(epoch.unwrap_or(u64::MAX));
    fs::File::open(dir)
        .and_then(|f| f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs)))
        .with_context(|| format!("rounding the time of {}", dir.display()))
}

/// Whether `dir` holds a file anywhere below it; false when it is not
/// there (M6.2a).
fn has_file(dir: &Path) -> Result<bool> {
    if !dir.is_dir() {
        return Ok(false);
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_file() || (path.is_dir() && has_file(&path)?) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The fontconfig file that names `dir` as a cache folder (M6.2a), the
/// text `bake_font_cache` writes to `places::FONT_CACHE_CONF`.
fn font_cache_conf(dir: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\n\
         <!DOCTYPE fontconfig SYSTEM \"urn:fontconfig:fonts.dtd\">\n\
         <!-- Written by edel image build (M6.2a): the fonts' cache baked into the slot, read first. -->\n\
         <fontconfig>\n\
         \t<cachedir>{dir}</cachedir>\n\
         </fontconfig>\n"
    )
}

/// The Mesa driver extension a runtime's metadata asks for (M6.2a): the
/// `versions=` of its `[Extension org.freedesktop.Platform.GL]` section,
/// else its `version=`; None when the section is absent.
fn gl_versions(metadata: &str) -> Option<Vec<String>> {
    let mut lines = metadata.lines().map(str::trim);
    lines.find(|line| *line == "[Extension org.freedesktop.Platform.GL]")?;
    let mut versions = None;
    let mut version = None;
    for line in lines {
        if line.starts_with('[') {
            break;
        }
        if let Some(list) = line.strip_prefix("versions=") {
            versions = Some(
                list.split(';')
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(String::from)
                    .collect(),
            );
        } else if let Some(one) = line.strip_prefix("version=") {
            version = Some(vec![one.trim().to_string()]).filter(|v| !v[0].is_empty());
        }
    }
    versions.or(version)
}

/// The folders directly inside `dir`, sorted.
fn subdirs(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// The last part of a path, as text.
fn name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The runtimes under `apps` whose Mesa driver (`org.freedesktop.Platform.GL.default`)
/// is missing (M6.2a): each runtime's metadata says which versions of the
/// driver it wants, and one of them must be installed for its arch. Sorted.
fn gl_missing(apps: &Path) -> Result<Vec<String>> {
    let runtimes = apps.join("runtime");
    let mut missing = Vec::new();
    if !runtimes.is_dir() {
        return Ok(missing);
    }
    for name_dir in subdirs(&runtimes)? {
        let name = name_of(&name_dir);
        for arch_dir in subdirs(&name_dir)? {
            let arch = name_of(&arch_dir);
            for branch_dir in subdirs(&arch_dir)? {
                let branch = name_of(&branch_dir);
                let metadata = branch_dir.join("active/metadata");
                if !metadata.is_file() {
                    continue;
                }
                let Some(versions) = gl_versions(&fs::read_to_string(&metadata)?) else {
                    continue;
                };
                let driver = runtimes
                    .join("org.freedesktop.Platform.GL.default")
                    .join(&arch);
                if !versions.iter().any(|v| driver.join(v).is_dir()) {
                    missing.push(format!(
                        "{name}//{branch} (wants org.freedesktop.Platform.GL.default of {})",
                        versions.join(" or ")
                    ));
                }
            }
        }
    }
    missing.sort();
    Ok(missing)
}

/// Whether a Flatpak remote file (M6.4) has what the store needs: the
/// `[Flatpak Repo]` group and a `GPGKey` line, the key its apps are checked
/// with.
fn is_flatpakrepo(text: &str) -> bool {
    text.lines().any(|line| line.trim() == "[Flatpak Repo]")
        && text
            .lines()
            .any(|line| line.trim_start().starts_with("GPGKey="))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keep_under_lib_is_found_under_usr_lib_in_a_merged_root() {
        let root = std::env::temp_dir().join(format!("edel-real-under-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("usr/lib/firmware/amdgpu")).unwrap();
        std::os::unix::fs::symlink("usr/lib", root.join("lib")).unwrap();
        assert_eq!(real_under(&root, "lib/firmware"), "usr/lib/firmware");
        assert_eq!(real_under(&root, "usr/share/fonts"), "usr/share/fonts");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn source_date_epoch_takes_digits_and_nothing_else() {
        assert_eq!(source_date_epoch(None).unwrap(), None);
        assert_eq!(source_date_epoch(Some("")).unwrap(), None);
        assert_eq!(
            source_date_epoch(Some("1760000000")).unwrap(),
            Some(1760000000)
        );
        for bad in ["abc", "-1", "1.5", " 1"] {
            assert!(
                source_date_epoch(Some(bad)).is_err(),
                "{bad:?} must be refused"
            );
        }
    }

    #[test]
    fn container_tar_sorts_and_dates_every_file() {
        assert_eq!(
            container_tar_args(None),
            ["--numeric-owner", "--sort=name", "-czf"]
        );
        assert_eq!(
            container_tar_args(Some(42)),
            ["--numeric-owner", "--sort=name", "--mtime=@42", "-czf"]
        );
    }

    #[test]
    fn alpines_init_resolves_a_root_named_by_its_partition() {
        let alpine = "if [ -n \"$KOPT_root\" ]; then\n\tebegin \"Mounting root\"\n\t$MOCK nlplug-findfs $cryptopts -p /sbin/mdev \\\n\t\t\"$KOPT_root\"\n\n\tif [ \"$SINGLEMODE\" = \"yes\" ]; then\n\t\tsh\n\tfi\n\tmount \"${KOPT_root#ZFS=}\" \"$sysroot\"\nfi\n";
        let ours = partuuid_init(alpine).unwrap();
        let resolve = ours.find("busybox mount needs its device").unwrap();
        assert!(ours.find("nlplug-findfs").unwrap() < resolve);
        // nlplug-findfs reads no disk for a root named by its partition:
        // it gets no search, runs in the background and is stopped once
        // the kernel's event names the partition (2026-12-21).
        assert!(ours.contains(
            "\t_edel_search=\"$KOPT_root\"\n\tcase \"$KOPT_root\" in PARTUUID=*) _edel_search=\"\" ;; esac\n"
        ));
        // A stick leaves the machine's own SATA disks for later, unless the
        // root does not come without them or is not on USB (2027-01-02).
        assert!(
            ours.contains(
                "*\" modprobe.blacklist=ahci,ata_piix \"*) _edel_own=\"ahci ata_piix\" ;;"
            )
        );
        assert_eq!(ours.matches("modprobe -q -a $_edel_own").count(), 2);
        assert!(ours.contains(
            "\t$MOCK nlplug-findfs $cryptopts -p /sbin/mdev \\\n\t\t$_edel_search &\n\t_edel_finder=$!\n"
        ));
        assert!(!ours.contains("\t\t\"$KOPT_root\"\n"));
        let wait = ours.find("\twait \"$_edel_finder\" 2>/dev/null\n").unwrap();
        assert!(ours.find("kill -9 \"$_edel_finder\"").unwrap() < wait && wait < resolve);
        // A finished nlplug-findfs, a zombie until `wait`, ends the wait.
        assert!(
            ours.contains("read -r _ _ _edel_state _ 2>/dev/null </proc/\"$_edel_finder\"/stat")
        );
        assert!(resolve < ours.find("SINGLEMODE").unwrap());
        assert!(ours.contains("KOPT_root=/dev/$(sed -n 's/^DEVNAME=//p' \"$_uevent\")"));
        // The slot found by its partition then opens through its seal
        // (M8.88), before anything is mounted.
        let seal = ours
            .find("/usr/libexec/edel-verity open \"$KOPT_root\" edel-root")
            .unwrap();
        assert!(resolve < seal && seal < ours.find("SINGLEMODE").unwrap());
        assert!(ours.contains("reboot -f"));
        // From the ISO, slot A's file on it becomes the root device before
        // the seal is checked (M8.95), so the ISO's slot is checked alike.
        let iso = ours.find("*\" edel.iso \"*)").unwrap();
        assert!(resolve < iso && iso < seal);
        assert!(ours.contains("losetup -r \"$_edel_loop\" /media/edel-iso/edel/slot.ext4"));
        // Ventoy's own hook maps its file before the root is searched.
        let ventoy = ours.find("/ventoy/hook/alpine/udev_disk_hook.sh").unwrap();
        assert!(ventoy < ours.find("nlplug-findfs").unwrap());
        // A changed Alpine init stops the build.
        assert!(partuuid_init("ebegin \"Mounting root\"\n").is_err());
        assert!(partuuid_init("no root here").is_err());
    }

    #[test]
    fn locks_an_empty_root_password() {
        let shadow = "root::0:0:99999:7:::\nbin:!::0:::::\n";
        assert_eq!(
            lock_root(shadow).unwrap(),
            "root:*:0:0:99999:7:::\nbin:!::0:::::\n"
        );
    }

    #[test]
    fn locks_a_set_root_password() {
        let shadow = "root:$6$salt$hash:19000:0:::::\n";
        assert_eq!(lock_root(shadow).unwrap(), "root:*:19000:0:::::\n");
    }

    #[test]
    fn leaves_lookalike_users_alone() {
        let shadow = "rootless::0:::::\nroot::0:::::\n";
        assert_eq!(
            lock_root(shadow).unwrap(),
            "rootless::0:::::\nroot:*:0:::::\n"
        );
    }

    #[test]
    fn dates_every_password_change_by_the_epoch() {
        // 1792281034 is 2026-10-17 23:50:34, day 20743; a build after
        // midnight once wrote 20744 for klogd.
        let shadow = "root:*:0:0:::::\nklogd:!:20744:0:99999:7:::\nbin:!::0:::::\n";
        assert_eq!(
            date_shadow(shadow, 1_792_281_034),
            "root:*:20743:0:::::\nklogd:!:20743:0:99999:7:::\nbin:!::0:::::\n"
        );
    }

    #[test]
    fn fails_without_a_root_entry() {
        assert!(lock_root("bin:!::0:::::\n").is_err());
    }

    #[test]
    fn reads_the_ext4_size_from_the_superblock() {
        let mut head = vec![0u8; 2048];
        head[1024 + 0x04..1024 + 0x08].copy_from_slice(&40_000u32.to_le_bytes());
        head[1024 + 0x18..1024 + 0x1c].copy_from_slice(&2u32.to_le_bytes());
        head[1024 + 0x38] = 0x53;
        head[1024 + 0x39] = 0xEF;
        assert_eq!(ext4_size(&head).unwrap(), 40_000 * 4096);
        head[1024 + 0x0c..1024 + 0x10].copy_from_slice(&30_000u32.to_le_bytes());
        assert_eq!(ext4_used(&head).unwrap(), 10_000 * 4096);
        head[1024 + 0x38] = 0;
        assert!(ext4_size(&head).is_err());
    }

    #[test]
    fn the_data_partition_keeps_room_and_roots_share() {
        // The stick of 2026-12-11: 4330 MiB in use.
        assert_eq!(data_mib_fitted(4330), 4626);
        assert!(data_mib_fitted(0) > DATA_ROOM_MIB);
    }

    #[test]
    fn copies_into_place_and_keeps_holes() {
        let dir = std::env::temp_dir().join(format!("edel-copy-sparse-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("src");
        let dst = dir.join("dst");

        // 200 KiB: data, a 128 KiB hole, more data at an odd length.
        let mut data = vec![0u8; 200 * 1024];
        data[..10].copy_from_slice(b"first part");
        data[196 * 1024..196 * 1024 + 4].copy_from_slice(b"last");
        fs::write(&src, &data).unwrap();
        File::create(&dst).unwrap().set_len(MIB).unwrap();

        copy_sparse(&src, &dst, 4096).unwrap();

        let out = fs::read(&dst).unwrap();
        assert_eq!(out.len() as u64, MIB);
        assert!(out[..4096].iter().all(|&b| b == 0));
        assert_eq!(&out[4096..4096 + data.len()], &data[..]);
        assert!(out[4096 + data.len()..].iter().all(|&b| b == 0));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn writes_the_version_into_os_release() {
        let os = "NAME=\"Edel OS\"\nVERSION_ID=0.1\nVERSION=\"0.1 (development)\"\nPRETTY_NAME=\"Edel OS 0.1 (development)\"\n";
        let text = with_version(os, Some("2026.10.57"), "preview", "x86_64", None);
        assert!(text.contains("\nVERSION_ID=2026.10.57\n"));
        assert!(text.contains("\nVERSION=\"2026.10.57 (preview)\"\n"));
        assert!(text.contains("\nPRETTY_NAME=\"Edel OS 2026.10.57\"\n"));
        assert!(
            text.ends_with(
                "EDEL_CHANNEL=\"preview\"\nEDEL_ARCH=\"x86_64\"\nEDEL_PLATFORM_LEVEL=1\n"
            )
        );
        let dev = with_version(os, None, "dev", "x86_64", None);
        assert!(dev.starts_with(os), "{dev}");
        // The base's last day of fixes, read back by the one reader (M8.44).
        let dated = with_version(
            os,
            Some("2026.11.1"),
            "stable",
            "x86_64",
            Some("2026-11-01"),
        );
        assert!(dated.ends_with("EDEL_PLATFORM_LEVEL=1\nSUPPORT_END=2026-11-01\n"));
        assert_eq!(
            edel::version::fixes_until(&dated).as_deref(),
            Some("2026-11-01")
        );
        assert_eq!(edel::version::fixes_until(os), None);
    }

    #[test]
    fn versions_are_numbers_joined_by_dots() {
        assert!(is_version("2026.10.57") && is_version("0.1.1"));
        assert!(
            !is_version("")
                && !is_version("2026.10.")
                && !is_version("v2026.10.1")
                && !is_version("2026.10.1-rc1")
        );
        use std::cmp::Ordering;
        assert_eq!(
            crate::release::compare_versions("2026.10.57.1", "2026.10.57"),
            Ordering::Greater
        );
        assert_eq!(
            crate::release::compare_versions("2026.09.99", "2026.10.1"),
            Ordering::Less
        );
    }

    #[test]
    fn a_modules_firmware_names_are_read_from_its_modinfo() {
        let bytes = b"license=GPL\0firmware=iwlwifi-so-a0-gf-a0-89.ucode\0firmware=iwlwifi-cc-a0-77.ucode\0name=iwlwifi\0";
        assert_eq!(
            edel::hardware::Module::from_modinfo(bytes).firmware,
            ["iwlwifi-so-a0-gf-a0-89.ucode", "iwlwifi-cc-a0-77.ucode"]
        );
    }

    #[test]
    fn the_data_partition_grows_to_hold_the_default_apps() {
        assert_eq!(data_mib_for(64, 0), 64);
        // 800 MiB of apps: a quarter more and 64 MiB of room.
        assert_eq!(data_mib_for(64, 800 * MIB), 1064);
        assert_eq!(data_mib_for(2000, 800 * MIB), 2000);
    }

    #[test]
    fn hard_links_count_once() {
        let dir = std::env::temp_dir().join(format!("edel-tree-bytes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("a")).unwrap();
        fs::write(dir.join("a/one"), vec![1u8; 8192]).unwrap();
        fs::hard_link(dir.join("a/one"), dir.join("two")).unwrap();
        let bytes = tree_bytes(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!((8192..16384).contains(&bytes), "{bytes}");
    }

    #[test]
    fn a_copied_folder_keeps_its_time_after_files_go_in() {
        let dir = std::env::temp_dir().join(format!("edel-keep-time-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/fonts")).unwrap();
        let then = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        fs::File::open(dir.join("src/fonts"))
            .unwrap()
            .set_modified(then)
            .unwrap();
        fs::create_dir_all(dir.join("dst/fonts")).unwrap();
        fs::write(dir.join("dst/fonts/a.ttf"), b"x").unwrap();
        keep_time(&dir.join("src/fonts"), &dir.join("dst/fonts")).unwrap();
        let t = fs::metadata(dir.join("dst/fonts"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(t, then);
        // A parent the copies made takes its root's time too.
        fs::create_dir_all(dir.join("src/fonts/noto")).unwrap();
        fs::create_dir_all(dir.join("dst/fonts/noto")).unwrap();
        fs::File::open(dir.join("src/fonts"))
            .unwrap()
            .set_modified(then)
            .unwrap();
        keep_folder_times(&dir.join("src"), &dir.join("dst"), Path::new("")).unwrap();
        let t = fs::metadata(dir.join("dst/fonts"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(t, then);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folders_get_the_times_the_slot_keeps() {
        let dir = std::env::temp_dir().join(format!("edel-slot-times-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("noto")).unwrap();
        fs::write(dir.join("noto/a.ttf"), b"x").unwrap();
        slot_times(&dir, None).unwrap();
        for d in [dir.clone(), dir.join("noto")] {
            let t = fs::metadata(&d).unwrap().modified().unwrap();
            let nanos = t
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .subsec_nanos();
            assert_eq!(nanos, 0, "{}", d.display());
        }
        // An older epoch caps them; one still to come changes nothing.
        let secs = |d: &Path| {
            let t = fs::metadata(d).unwrap().modified().unwrap();
            t.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
        };
        let made = secs(&dir);
        slot_times(&dir, Some(made + 60)).unwrap();
        assert_eq!(secs(&dir), made);
        slot_times(&dir, Some(1_700_000_000)).unwrap();
        for d in [dir.clone(), dir.join("noto")] {
            assert_eq!(secs(&d), 1_700_000_000, "{}", d.display());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_font_cache_conf_names_the_baked_folder() {
        let text = font_cache_conf(edel::places::FONT_CACHE_DIR);
        assert!(text.contains(&format!(
            "<cachedir>{}</cachedir>",
            edel::places::FONT_CACHE_DIR
        )));
        assert!(text.starts_with("<?xml"));
    }

    #[test]
    fn reads_the_gl_versions_of_a_runtime() {
        let list = "[Runtime]\nname=x\n\n[Extension org.freedesktop.Platform.GL]\ndirectory=lib/GL\nversions=25.08;25.08-extra\n";
        assert_eq!(
            gl_versions(list),
            Some(vec!["25.08".to_string(), "25.08-extra".to_string()])
        );
        let one = "[Extension org.freedesktop.Platform.GL]\nversion=1.4\n";
        assert_eq!(gl_versions(one), Some(vec!["1.4".to_string()]));
        let other =
            "[Extension org.freedesktop.Platform.GL.default]\nversions=9\n[Runtime]\nname=x\n";
        assert_eq!(gl_versions(other), None);
        let none = "[Runtime]\nversions=3\n";
        assert_eq!(gl_versions(none), None);
    }

    #[test]
    fn names_a_runtime_whose_mesa_driver_is_missing() {
        let dir =
            std::env::temp_dir().join(format!("edel-gl-missing-named-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let runtime = dir.join("runtime/org.edel.Platform/x86_64/25.08/active");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(
            runtime.join("metadata"),
            "[Extension org.freedesktop.Platform.GL]\nversions=25.08\n",
        )
        .unwrap();
        let missing = gl_missing(&dir).unwrap();
        fs::create_dir_all(dir.join("runtime/org.freedesktop.Platform.GL.default/x86_64/25.08"))
            .unwrap();
        let found = gl_missing(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            missing,
            vec!["org.edel.Platform//25.08 (wants org.freedesktop.Platform.GL.default of 25.08)"]
        );
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn a_runtime_without_the_gl_section_is_never_named() {
        let dir =
            std::env::temp_dir().join(format!("edel-gl-missing-plain-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        assert!(gl_missing(&dir).unwrap().is_empty());
        let runtime = dir.join("runtime/org.edel.TestPlatform/x86_64/1/active");
        fs::create_dir_all(&runtime).unwrap();
        fs::write(
            runtime.join("metadata"),
            "[Runtime]\nname=org.edel.TestPlatform\n",
        )
        .unwrap();
        let missing = gl_missing(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(missing.is_empty(), "{missing:?}");
    }

    /// M7.2a: an add-on's `[[keep]]` takes out only its new files that no
    /// pattern keeps, and never a file the image already had.
    #[test]
    fn an_add_on_keeps_only_the_new_files_its_keep_lists() {
        let stamp = |dir: bool| addons::Stamp {
            dir,
            size: 1,
            mtime: 0,
            mode: 0o644,
            link: None,
        };
        let after: BTreeMap<String, addons::Stamp> = [
            ("usr", true),
            ("usr/share", true),
            ("usr/share/fonts", true),
            ("usr/share/fonts/NotoSansCJK-Regular.ttf", false),
            ("usr/share/fonts/DejaVu.ttf", false),
        ]
        .into_iter()
        .map(|(path, dir)| (path.to_string(), stamp(dir)))
        .collect();
        let keep = edel::keep::Keep {
            under: "usr/share/fonts".into(),
            files: vec!["NotoSansCJK-*".into()],
            newest: Vec::new(),
            newest_by: None,
        };
        let mut diff = addons::Diff {
            new: after.keys().cloned().collect(),
            changed: vec!["usr/share/fonts/fonts.scale".into(), "usr/bin/x".into()],
            ..Default::default()
        };
        keep_addon("fonts-cjk", &[keep], &mut diff, &after, Path::new("/none")).unwrap();
        // The index the packages rewrote below the folder stays out.
        assert_eq!(diff.changed, ["usr/bin/x"]);
        assert_eq!(
            diff.new,
            [
                "usr",
                "usr/share",
                "usr/share/fonts",
                "usr/share/fonts/NotoSansCJK-Regular.ttf"
            ]
        );

        let missing = edel::keep::Keep {
            under: "usr/share/fonts".into(),
            files: vec!["Hack-*".into()],
            newest: Vec::new(),
            newest_by: None,
        };
        let mut diff = addons::Diff {
            new: after.keys().cloned().collect(),
            ..Default::default()
        };
        let err = keep_addon(
            "fonts-hack",
            &[missing],
            &mut diff,
            &after,
            Path::new("/none"),
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("matches no file"), "{err:#}");
    }

    #[test]
    fn a_flatpakrepo_file_needs_its_group_and_a_key() {
        let file =
            "[Flatpak Repo]\nTitle=Flathub\nUrl=https://dl.flathub.org/repo/\nGPGKey=mQINBF\n";
        assert!(is_flatpakrepo(file));
        assert!(!is_flatpakrepo(
            "[Flatpak Repo]\nTitle=Flathub\nUrl=https://dl.flathub.org/repo/\n"
        ));
        assert!(!is_flatpakrepo(""));
    }
}

//! Where each add-on of this machine stands (M7.2b): the one reading that
//! `edel addon list` and Settings' Add-ons page show, so both say the same
//! (ADR-010). An add-on is offered when the image was built with it
//! (`places::OFFERED_ADDONS_DIR`, read without the network), and stands
//! as one of [`State`], from the files the tool leaves on the data
//! partition: the version's add-ons folder, its pending folder and its
//! failed list, and what is mounted now.

use std::fs;
use std::path::{Path, PathBuf};

use crate::features::Feature;
use crate::hardware::{self, Device, Pack};
use crate::i18n::{n_, trf};
use crate::places;
use crate::services;
use crate::settings::SettingsFile;
use crate::version;

/// The os-release key that names the add-ons a machine has while its
/// settings file sets no `addons.installed` of its own (M8.17c): those its
/// disk image carries, the stick's desktop, so a machine started or
/// installed from the stick has the desktop with no step of its own.
pub const DEFAULT_KEY: &str = "EDEL_ADDONS_DEFAULT";

/// The default add-ons `os_release` names ([`DEFAULT_KEY`]), in order.
pub fn default_in(os_release: &str) -> Vec<String> {
    os_release
        .lines()
        .find_map(|line| line.strip_prefix(DEFAULT_KEY)?.strip_prefix('='))
        .map(|value| {
            value
                .trim()
                .trim_matches('"')
                .split([' ', ','])
                .filter(|n| !n.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default()
}

/// The default add-ons of the running slot, for this machine
/// ([`for_this_machine`]).
pub fn running_default() -> Vec<String> {
    for_this_machine(default_in(
        &fs::read_to_string("/usr/lib/os-release").unwrap_or_default(),
    ))
}

/// `default` less the hardware packs among this slot's offered add-ons
/// that serve none of this machine's devices (M8.17d): the image carries
/// every laptop's firmware packs, and a machine has those of its own chips.
pub fn for_this_machine(default: Vec<String>) -> Vec<String> {
    let offered = offered_features_in(Path::new(places::OFFERED_ADDONS_DIR));
    matching(default, &offered, &hardware::devices())
}

/// [`for_this_machine`] on given add-ons and devices: an add-on that is
/// not a pack, or is not offered here, stays.
pub fn matching(
    default: Vec<String>,
    offered: &[(String, Feature)],
    devices: &[Device],
) -> Vec<String> {
    default
        .into_iter()
        .filter(|name| {
            offered
                .iter()
                .find(|(offered, _)| offered == name)
                .is_none_or(|(_, feature)| {
                    feature.hardware.is_empty() || hardware::serves(&feature.hardware, devices)
                })
        })
        .collect()
}

/// The hardware packs among `names`: the offered add-ons that serve a
/// device (M8.17d). They follow the machine's hardware, so a settings file
/// never lists them as its own (the whole-system review of 2026-10-25).
pub fn packs(names: &[String]) -> Vec<String> {
    let offered = offered_features_in(Path::new(places::OFFERED_ADDONS_DIR));
    packs_among(names, &offered)
}

/// [`packs`] on given offered add-ons.
pub fn packs_among(names: &[String], offered: &[(String, Feature)]) -> Vec<String> {
    names
        .iter()
        .filter(|name| {
            offered
                .iter()
                .any(|(offered, feature)| offered == *name && !feature.hardware.is_empty())
        })
        .cloned()
        .collect()
}

/// The hardware packs a disk that travels keeps for other computers
/// (M8.99): those the slot whose os-release text is given has by default,
/// less the ones already `wanted` for this machine and the ones `file`
/// leaves out. A start mounts them only where the hardware matches.
pub fn packs_for_others(os_release: &str, file: &SettingsFile, wanted: &[String]) -> Vec<String> {
    others(packs(&default_in(os_release)), file, wanted)
}

/// [`packs_for_others`] of given packs.
fn others(packs: Vec<String>, file: &SettingsFile, wanted: &[String]) -> Vec<String> {
    let without = file.system.profiles_without.clone().unwrap_or_default();
    packs
        .into_iter()
        .filter(|name| !wanted.contains(name) && !without.contains(name))
        .collect()
}

/// The add-ons `file` names, its profiles' included (M7.6), and while the
/// file sets no `addons.installed` of its own, the image's `default` first,
/// less what `system.profiles_without` leaves out (M8.17c). Every reader
/// of a machine's add-ons asks this, so the default is read in one place.
/// The default's hardware packs for this machine come with a list of the
/// file's own too, so a file copied to another machine brings that one's.
pub fn installed(file: &SettingsFile, default: &[String]) -> Vec<String> {
    installed_with(file, default, &packs(default))
}

/// [`installed`] with the default's hardware packs given.
pub fn installed_with(file: &SettingsFile, default: &[String], packs: &[String]) -> Vec<String> {
    let own = file.addons.installed.is_some();
    let mut named = crate::profiles::applied(file)
        .addons
        .installed
        .unwrap_or_default();
    if own {
        let without = file.system.profiles_without.clone().unwrap_or_default();
        for pack in packs {
            if !without.contains(pack) && !named.contains(pack) {
                named.push(pack.clone());
            }
        }
        return named;
    }
    let without = file.system.profiles_without.clone().unwrap_or_default();
    let mut all: Vec<String> = default
        .iter()
        .filter(|name| !without.contains(name))
        .cloned()
        .collect();
    for name in named {
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// The add-ons this machine's settings file has ([`installed`]) with the
/// running slot's default.
pub fn installed_on_machine() -> Vec<String> {
    installed_on_machine_or(&[])
}

/// As [`installed_on_machine`], but when the file is there and cannot be
/// read (a typo made by hand, a newer format with no older file beside
/// it), the running slot's default and `kept`, the fetched add-ons still
/// to try: a mistake in the file never takes the desktop away or throws a
/// downloaded add-on out, and the warning names the file.
pub fn installed_on_machine_or(kept: &[String]) -> Vec<String> {
    let path = places::found(&places::machine_settings());
    let default = running_default();
    match crate::settings::read_on_machine(&path) {
        Ok(read) => installed(&read.file, &default),
        // No file yet: the first boot, before apply seeds it.
        Err(_) if !path.exists() => default,
        Err(err) => {
            eprintln!(
                "warning: {}",
                trf(
                    "could not read {path} ({why}), so only the default add-ons start until it is fixed",
                    &[
                        ("path", &path.display().to_string()),
                        ("why", &format!("{err:#}"))
                    ]
                )
            );
            with_kept(default, kept)
        }
    }
}

/// `default` and then each of `kept` it does not name, in order.
fn with_kept(mut all: Vec<String>, kept: &[String]) -> Vec<String> {
    for name in kept {
        if !all.contains(name) {
            all.push(name.clone());
        }
    }
    all
}

/// Where one add-on stands on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Mounted now.
    Installed,
    /// Built into the slot, so always there.
    BuiltIn,
    /// Fetched, and tried at the next restart.
    Pending,
    /// Chosen, and its first boot did not finish.
    Failed,
    /// Chosen, and not fetched yet (no network, or the update brings it).
    Waiting,
    /// Here, and not chosen any more: it goes at the next restart.
    Leaving,
    /// Not chosen.
    Off,
}

impl State {
    /// The word `edel addon list` shows, the same in every language's
    /// columns: it is what a script reads.
    pub fn word(self) -> &'static str {
        match self {
            State::Installed => "installed",
            State::BuiltIn => "built-in",
            State::Pending => "pending",
            State::Failed => "failed",
            State::Waiting => "chosen",
            State::Leaving => "leaving",
            State::Off => "",
        }
    }

    /// What it means for the person, in one line (`n_` marked, to be
    /// shown with `tr`).
    pub fn line(self) -> &'static str {
        match self {
            State::Installed => n_("Installed"),
            State::BuiltIn => n_("Built into this version of Edel OS"),
            State::Pending => n_("Downloaded; it starts at the next restart"),
            State::Failed => n_(
                "It did not start, so Edel OS started without it; turn it off and on to try again",
            ),
            State::Waiting => {
                n_("Chosen; it downloads once this computer is online, or with the next update")
            }
            State::Leaving => n_("Goes at the next restart"),
            State::Off => n_("Not installed"),
        }
    }

    /// Whether the add-on is chosen in this state, which is what a switch
    /// shows.
    pub fn chosen(self) -> bool {
        matches!(
            self,
            State::Installed | State::BuiltIn | State::Pending | State::Failed | State::Waiting
        )
    }
}

/// What the machine's files say, read once ([`Facts::read`]).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Facts {
    /// `addons.installed` of the machine's settings file.
    pub wanted: Vec<String>,
    /// Mounted now.
    pub mounted: Vec<String>,
    /// In the slot as features of their own (not mounted).
    pub built_in: Vec<String>,
    /// In the version's pending folder.
    pub pending: Vec<String>,
    /// In the version's failed list.
    pub failed: Vec<String>,
}

/// Where `name` stands by `facts`.
pub fn state(name: &str, facts: &Facts) -> State {
    let has = |list: &[String]| list.iter().any(|n| n == name);
    let wanted = has(&facts.wanted);
    if has(&facts.built_in) {
        State::BuiltIn
    } else if has(&facts.mounted) {
        if wanted {
            State::Installed
        } else {
            State::Leaving
        }
    } else if !wanted {
        State::Off
    } else if has(&facts.failed) {
        State::Failed
    } else if has(&facts.pending) {
        State::Pending
    } else {
        State::Waiting
    }
}

/// The add-ons the image was built with, by name and summary, in name
/// order; none when the image has none.
pub fn offered() -> Vec<(String, String)> {
    offered_in(Path::new(places::OFFERED_ADDONS_DIR))
}

/// [`offered`] from the folder `dir`.
pub fn offered_in(dir: &Path) -> Vec<(String, String)> {
    offered_features_in(dir)
        .into_iter()
        .map(|(name, feature)| (name, feature.summary))
        .collect()
}

/// What to say when the chosen add-ons go from `before` to `after` (M8.92):
/// each newly chosen one of `offered` that has a caution, with it.
pub fn new_cautions(
    before: &[String],
    after: &[String],
    offered: &[(String, Feature)],
) -> Vec<(String, String)> {
    offered
        .iter()
        .filter(|(name, f)| !f.caution.is_empty() && after.contains(name) && !before.contains(name))
        .map(|(name, f)| (name.clone(), f.caution.clone()))
        .collect()
}

/// The feature files of the add-ons the image was built with, read from
/// the folder `dir` (`places::OFFERED_ADDONS_DIR`).
pub fn offered_features_in(dir: &Path) -> Vec<(String, Feature)> {
    let mut offered = services::installed_in(dir);
    for (name, feature) in &mut offered {
        if feature.hardware.is_empty() {
            continue;
        }
        let served = fs::read_to_string(devices_file(dir, name)).unwrap_or_default();
        feature.hardware.extend(
            served
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_string),
        );
    }
    offered
}

/// The file beside a hardware pack's offered feature file that lists, one
/// modalias pattern a line, every device its firmware's drivers name
/// (`hardware::served_by`), which `edel image build` writes; a pack serves
/// these as well as its own `hardware` list.
pub fn devices_file(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.devices"))
}

/// The hardware packs among `offered` that serve `devices` and that
/// `state` does not show as chosen (M7.11), in the order `offered` lists
/// them: what the packs file holds and `edel status` and Settings name.
pub fn unchosen_packs(
    offered: &[(String, Feature)],
    devices: &[Device],
    state: impl Fn(&str) -> State,
) -> Vec<Pack> {
    offered
        .iter()
        .filter(|(name, feature)| {
            !feature.hardware.is_empty()
                && hardware::serves(&feature.hardware, devices)
                && !state(name).chosen()
        })
        .map(|(name, feature)| Pack {
            name: name.clone(),
            summary: feature.summary.clone(),
        })
        .collect()
}

/// The add-ons folder of the running version (`VERSION_ID`).
pub fn running_dir() -> PathBuf {
    let os_release = fs::read_to_string("/usr/lib/os-release").unwrap_or_default();
    let version = version::os_release_value(&os_release, "VERSION_ID").unwrap_or_default();
    Path::new(places::ADDONS_DIR).join(version)
}

/// The add-ons in `dir`, by the names of their `.ext4` files, sorted.
pub fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .filter_map(|n| n.strip_suffix(".ext4").map(String::from))
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// The failed list in a version's add-ons folder.
pub fn failed_in(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(places::ADDONS_FAILED))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// The add-ons mounted now, by name, sorted: a folder in
/// `places::ADDONS_RUN` with a mount on it.
pub fn mounted() -> Vec<String> {
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let mut names: Vec<String> = mounts
        .lines()
        .filter_map(|line| line.split(' ').nth(1))
        .filter_map(|at| at.strip_prefix(places::ADDONS_RUN))
        .filter_map(|rest| rest.strip_prefix('/'))
        .filter(|name| !name.is_empty() && !name.contains('/'))
        .map(String::from)
        .collect();
    names.sort();
    names.dedup();
    names
}

impl Facts {
    /// Reads them from this machine; each part is empty where its file is
    /// missing.
    pub fn read() -> Facts {
        let dir = running_dir();
        let wanted = installed_on_machine();
        let mounted = mounted();
        let built_in = services::installed()
            .into_iter()
            .filter(|(name, f)| f.addon && !mounted.contains(name))
            .map(|(name, _)| name)
            .collect();
        Facts {
            wanted,
            mounted,
            built_in,
            pending: names_in(&dir.join(places::ADDONS_PENDING)),
            failed: failed_in(&dir),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newly_chosen_add_on_says_its_caution() {
        let feature = |caution: &str| Feature {
            caution: caution.to_string(),
            ..Feature::default()
        };
        let offered = [
            ("agents".to_string(), feature("It can send files away.")),
            ("gaming".to_string(), feature("")),
        ];
        let names = |l: &[&str]| l.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            new_cautions(&names(&["orca"]), &names(&["agents", "gaming"]), &offered),
            [("agents".to_string(), "It can send files away.".to_string())]
        );
        assert!(new_cautions(&names(&["agents"]), &names(&["agents"]), &offered).is_empty());
        assert!(new_cautions(&names(&["agents"]), &[], &offered).is_empty());
    }

    #[test]
    fn an_unreadable_file_keeps_the_default_and_what_is_here() {
        let names = |l: &[&str]| l.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert_eq!(
            with_kept(
                names(&["desktop", "wallpapers"]),
                &names(&["gaming", "desktop"])
            ),
            names(&["desktop", "wallpapers", "gaming"])
        );
    }

    fn file(text: &str) -> SettingsFile {
        crate::settings::read(text).unwrap().file
    }

    #[test]
    fn a_pack_serves_the_devices_its_image_found_for_it() {
        let dir = std::env::temp_dir().join(format!("edel-pack-devices-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pack =
            "format = 1\nsummary = \"Realtek\"\naddon = true\nhardware = [\"usb:v0BDAp*\"]\n";
        fs::write(dir.join("wifi-realtek.toml"), pack).unwrap();
        fs::write(
            devices_file(&dir, "wifi-realtek"),
            "# made by edel image build\nusb:v2357p0115d*\n",
        )
        .unwrap();
        fs::write(
            dir.join("desktop.toml"),
            "format = 1\nsummary = \"Desktop\"\naddon = true\n",
        )
        .unwrap();
        fs::write(devices_file(&dir, "desktop"), "usb:v2357p0115d*\n").unwrap();
        let offered = offered_features_in(&dir);
        assert_eq!(offered[1].1.hardware, ["usb:v0BDAp*", "usb:v2357p0115d*"]);
        assert!(offered[0].1.hardware.is_empty());
        let stick = Device {
            bus: "usb".into(),
            name: "1-1".into(),
            modalias: "usb:v2357p0115d0200dc00".into(),
        };
        assert_eq!(
            matching(names(&["wifi-realtek"]), &offered, &[stick]),
            ["wifi-realtek"]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_default_add_ons_are_the_machines_until_its_file_names_its_own() {
        let default = default_in("NAME=\"Edel OS\"\nEDEL_ADDONS_DEFAULT=\"desktop\"\n");
        assert_eq!(default, ["desktop"]);
        assert!(default_in("NAME=\"Edel OS\"\n").is_empty());
        assert_eq!(installed(&file("format = 1\n"), &default), ["desktop"]);
        // A profile's add-on comes on top of the default, not instead of it.
        assert_eq!(
            installed(
                &file("format = 1\n[system]\nprofiles = [\"office\"]\n"),
                &default
            ),
            ["desktop", "printing"]
        );
        assert!(
            installed(
                &file("format = 1\n[system]\nprofiles_without = [\"desktop\"]\n"),
                &default
            )
            .is_empty()
        );
        // A list of its own, even an empty one, is the machine's whole list.
        assert!(installed(&file("format = 1\n[addons]\ninstalled = []\n"), &default).is_empty());
        assert_eq!(
            installed(
                &file("format = 1\n[addons]\ninstalled = [\"printing\"]\n"),
                &default
            ),
            ["printing"]
        );
    }

    #[test]
    fn a_machine_s_hardware_packs_come_with_a_list_of_the_file_s_own() {
        let default = names(&["desktop", "wifi-realtek"]);
        let packs = names(&["wifi-realtek"]);
        // The file copied from another machine names its own list: this
        // machine's Wi-Fi pack still comes, and once only.
        let own = file("format = 1\n[addons]\ninstalled = [\"desktop\", \"printing\"]\n");
        assert_eq!(
            installed_with(&own, &default, &packs),
            ["desktop", "printing", "wifi-realtek"]
        );
        let listed = file("format = 1\n[addons]\ninstalled = [\"wifi-realtek\"]\n");
        assert_eq!(installed_with(&listed, &default, &packs), ["wifi-realtek"]);
        // A pack the person took out stays out.
        let without = file(
            "format = 1\n[addons]\ninstalled = [\"desktop\"]\n[system]\nprofiles_without = [\"wifi-realtek\"]\n",
        );
        assert_eq!(installed_with(&without, &default, &packs), ["desktop"]);
        let offered = vec![
            (
                "desktop".to_string(),
                Feature {
                    addon: true,
                    ..Default::default()
                },
            ),
            (
                "wifi-realtek".to_string(),
                Feature {
                    addon: true,
                    hardware: vec!["usb:v0BDAp*".into()],
                    ..Default::default()
                },
            ),
        ];
        assert_eq!(packs_among(&default, &offered), packs);
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn each_state_comes_from_the_files() {
        let facts = Facts {
            wanted: names(&["a", "b", "c", "d"]),
            mounted: names(&["a", "e"]),
            built_in: names(&["f"]),
            pending: names(&["b"]),
            failed: names(&["c"]),
        };
        assert_eq!(state("a", &facts), State::Installed);
        assert_eq!(state("b", &facts), State::Pending);
        assert_eq!(state("c", &facts), State::Failed);
        assert_eq!(state("d", &facts), State::Waiting);
        assert_eq!(state("e", &facts), State::Leaving);
        assert_eq!(state("f", &facts), State::BuiltIn);
        assert_eq!(state("g", &facts), State::Off);
        assert!(State::Pending.chosen() && !State::Leaving.chosen() && !State::Off.chosen());
    }

    #[test]
    fn the_offered_add_ons_are_read_from_their_feature_files() {
        let dir = std::env::temp_dir().join(format!("edel-offered-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("orca.toml"),
            "format = 1\nsummary = \"Screen reader\"\nwhy = \"x\"\naddon = true\n",
        )
        .unwrap();
        fs::write(dir.join("notes.txt"), "not a feature").unwrap();
        assert_eq!(
            offered_in(&dir),
            vec![("orca".to_string(), "Screen reader".to_string())]
        );
        fs::write(dir.join("x.ext4"), "").unwrap();
        fs::write(dir.join("failed"), "c\n\n d \n").unwrap();
        assert_eq!(names_in(&dir), names(&["x"]));
        assert_eq!(failed_in(&dir), names(&["c", "d"]));
        fs::remove_dir_all(&dir).unwrap();
    }

    fn pack(name: &str, hardware: &str) -> (String, Feature) {
        let text = format!(
            "format = 1\nsummary = \"{name} summary\"\nwhy = \"x\"\naddon = true\nhardware = [\"{hardware}\"]\n"
        );
        let (feature, _) = crate::features::read(&text).unwrap();
        (name.to_string(), feature)
    }

    fn device(modalias: &str) -> Device {
        Device {
            bus: "pci".into(),
            name: "0000:00:02.0".into(),
            modalias: modalias.into(),
        }
    }

    #[test]
    fn an_unchosen_pack_that_serves_this_machine_is_listed() {
        let offered = vec![
            pack("graphics-nvidia", "pci:v000010DEd*"),
            pack("ci-hello", "pci:v00001AF4d*"),
            ("orca".to_string(), Feature::default()),
        ];
        let devices = [device("pci:v000010DEd00001EB8sv0bc03")];
        let off = |_: &str| State::Off;
        assert_eq!(
            unchosen_packs(&offered, &devices, off),
            [Pack {
                name: "graphics-nvidia".into(),
                summary: "graphics-nvidia summary".into(),
            }]
        );
    }

    #[test]
    fn a_default_pack_stays_only_where_it_serves_a_device() {
        let offered = vec![
            pack("wifi-intel", "pci:v00008086d*bc02sc80*"),
            pack("graphics-amd", "pci:v00001002d*bc03*"),
            ("desktop".to_string(), Feature::default()),
        ];
        let default = ["desktop", "wifi-intel", "graphics-amd", "not-offered"].map(String::from);
        let laptop = [device(
            "pci:v00008086d0000A0F0sv00008086sd00000244bc02sc80i00",
        )];
        assert_eq!(
            matching(default.to_vec(), &offered, &laptop),
            ["desktop", "wifi-intel", "not-offered"]
        );
        assert_eq!(
            matching(default.to_vec(), &offered, &[]),
            ["desktop", "not-offered"]
        );
    }

    #[test]
    fn a_disk_that_travels_keeps_the_packs_of_other_computers() {
        let packs = || ["wifi-intel", "wifi-realtek", "wifi-qualcomm"].map(String::from);
        let wanted = ["desktop", "wifi-intel"].map(String::from);
        assert_eq!(
            others(packs().to_vec(), &SettingsFile::default(), &wanted),
            ["wifi-realtek", "wifi-qualcomm"]
        );
        // One the person left out stays out.
        let file = file("format = 1\n[system]\nprofiles_without = [\"wifi-qualcomm\"]\n");
        assert_eq!(others(packs().to_vec(), &file, &wanted), ["wifi-realtek"]);
        assert!(others(Vec::new(), &SettingsFile::default(), &wanted).is_empty());
    }

    #[test]
    fn a_chosen_pack_is_not_listed_as_one_to_add() {
        let offered = vec![pack("graphics-nvidia", "pci:v000010DEd*")];
        let devices = [device("pci:v000010DEd00001EB8sv0bc03")];
        let waiting = |_: &str| State::Waiting;
        assert!(unchosen_packs(&offered, &devices, waiting).is_empty());
        assert!(unchosen_packs(&offered, &[], |_: &str| State::Off).is_empty());
    }
}

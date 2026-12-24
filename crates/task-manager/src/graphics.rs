//! The graphics cards: how busy each one is, its memory in use, and which
//! app uses it, with no right beyond a person's own.
//!
//! Intel's and AMD's drivers count the time each open card file kept a part
//! of the card busy, in `/proc/PID/fdinfo` (the kernel's `drm-usage-stats`).
//! A person may read those of their own processes, the desktop's among
//! them, so their sum is what the card does. AMD's says it for the whole
//! card in `/sys` too. nouveau, for NVIDIA cards, and Intel's chips before
//! Broadwell count nothing, so there `busy` stays `None`: never a guess.
//!
//! A dedicated card in a laptop sleeps while nobody uses it, and most of
//! these files wake it or keep it from falling asleep. So whether it sleeps
//! is read first, which the kernel answers from memory, and nothing more of
//! a sleeping card. Of one that may fall asleep, only the apps' counters
//! are read until an app uses it.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use edel::graphics::{AMD, INTEL, PCI_IDS, card_name};
use edel::nvidia::VENDOR as NVIDIA;

use crate::model::{Card, Place};

/// Rounds between two looks at every process for open card files; in the
/// others only new processes and those known to hold one are looked at.
const ROUNDS_PER_SCAN: u8 = 5;

/// A card, and what never changes about it.
struct Found {
    /// `/sys/class/drm/cardN/device`.
    device: PathBuf,
    /// Its files under `/dev/dri`: `card0`, `renderD128`.
    nodes: Vec<String>,
    /// The part of `Card` that stays.
    card: Card,
    /// The driver counts how busy it is: known of these two, and of
    /// another once an open file of its says so.
    tells: bool,
    /// The driver may switch it off, and the desktop is not on it.
    sleeps: bool,
    /// nouveau's file, opened once, to ask how much memory is in use.
    nouveau: Option<File>,
}

/// An open card file, as `/proc/PID/fdinfo` tells it.
#[derive(Debug, Default, PartialEq)]
struct Client {
    id: u64,
    /// Each part of the card: how long this file kept it busy, what that is
    /// counted against (`None`: nanoseconds of the clock), and how many
    /// such parts there are.
    engines: Vec<(String, u64, Option<u64>, u64)>,
}

/// What one round found.
#[derive(Debug, Default, PartialEq)]
pub struct Use {
    pub cards: Vec<Card>,
    /// Percent of a card's busiest part, by process.
    pub by_process: HashMap<i32, f32>,
    /// Whether any driver tells which app uses its card.
    pub told: bool,
}

/// Each open file's parts when last read, by its card and its number there.
type Counted = HashMap<(usize, u64), HashMap<String, (u64, Option<u64>)>>;

pub struct Reader {
    root: PathBuf,
    /// The names in `/sys/class/drm` the cards were found by.
    names: Vec<String>,
    found: Vec<Found>,
    last: Counted,
    /// Processes that hold a card's file, and those looked at so far.
    holders: HashSet<i32>,
    seen: HashSet<i32>,
    rounds: u8,
}

impl Reader {
    pub fn new(root: &Path) -> Reader {
        Reader {
            root: root.to_path_buf(),
            names: Vec::new(),
            found: Vec::new(),
            last: HashMap::new(),
            holders: HashSet::new(),
            seen: HashSet::new(),
            rounds: 0,
        }
    }

    /// One reading, `seconds` after the last; 0 for the first, which only
    /// learns the counters. `mine` are the processes of the person.
    pub fn read(&mut self, mine: &[i32], seconds: f32) -> Use {
        self.find();
        if self.found.is_empty() {
            return Use::default();
        }
        let asleep: Vec<bool> = (self.found.iter()).map(|f| asleep(&f.device)).collect();
        let clients = self.clients(mine, &asleep);

        let mut used = Use::default();
        let mut counted = HashMap::new();
        // Percent of each part, by card and by process.
        let mut cards: Vec<HashMap<String, f32>> = vec![HashMap::new(); self.found.len()];
        let mut processes: HashMap<(i32, usize), HashMap<String, f32>> = HashMap::new();
        for (pid, card, client) in clients {
            let key = (card, client.id);
            // A file handed to a second process is the same file.
            if counted.contains_key(&key) {
                continue;
            }
            let before = self.last.get(&key);
            let mut now = HashMap::new();
            for (part, busy, all, parts) in client.engines {
                self.found[card].tells = true;
                let whole = cards[card].entry(part.clone()).or_default();
                let old = before.and_then(|b| b.get(&part)).copied();
                let percent = old.map_or(0.0, |old| share(old, (busy, all), parts, seconds));
                *whole += percent;
                *processes
                    .entry((pid, card))
                    .or_default()
                    .entry(part.clone())
                    .or_default() += percent;
                // The kernel may count a little back: the larger stays.
                let busy = old.map_or(busy, |old| old.0.max(busy));
                now.insert(part, (busy, all));
            }
            counted.insert(key, now);
        }
        self.last = counted;

        for ((pid, _), parts) in processes {
            let most = busiest(&parts).unwrap_or(0.0);
            let kept = used.by_process.entry(pid).or_default();
            *kept = kept.max(most);
        }
        for (i, found) in self.found.iter().enumerate() {
            let mut card = Card {
                asleep: asleep[i],
                ..found.card.clone()
            };
            if !card.asleep {
                card.busy = busiest(&cards[i]).or(found.tells.then_some(0.0));
                if !found.sleeps || card.busy.is_some_and(|busy| busy > 0.0) {
                    found.ask(&mut card);
                }
            }
            used.told |= found.tells;
            // A pretend card, as in a virtual machine, has nothing to show.
            if card.place != Place::Unknown || found.tells {
                used.cards.push(card);
            }
        }
        used
    }

    /// Finds the cards again when `/sys/class/drm` names others.
    fn find(&mut self) {
        let folder = self.root.join("sys/class/drm");
        let mut names: Vec<String> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| {
                // Not a screen of a card (`card0-eDP-1`) or its render node.
                let number = name.strip_prefix("card").unwrap_or_default();
                !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
            })
            .collect();
        names.sort();
        if names == self.names {
            return;
        }
        // Read for a new card only: the list is 1.5 MB.
        let ids = fs::read_to_string(self.root.join(PCI_IDS)).unwrap_or_default();
        self.found = (names.iter())
            .filter_map(|name| Found::read(&folder.join(name).join("device"), name, &ids))
            .collect();
        self.names = names;
        self.last.clear();
        (self.rounds, self.holders) = (0, HashSet::new());
    }

    /// The open files of the cards that are awake: the process, the card
    /// and what the kernel tells.
    fn clients(&mut self, mine: &[i32], asleep: &[bool]) -> Vec<(i32, usize, Client)> {
        let everyone = self.rounds == 0;
        self.rounds = (self.rounds + 1) % ROUNDS_PER_SCAN;
        let mut clients = Vec::new();
        let mut holders = HashSet::new();
        for pid in mine {
            if !everyone && self.seen.contains(pid) && !self.holders.contains(pid) {
                continue;
            }
            let folder = self.root.join("proc").join(pid.to_string());
            for entry in fs::read_dir(folder.join("fd"))
                .into_iter()
                .flatten()
                .flatten()
            {
                let Ok(target) = fs::read_link(entry.path()) else {
                    continue;
                };
                let Some(node) = target.to_str().and_then(|t| t.strip_prefix("/dev/dri/")) else {
                    continue;
                };
                let has = |found: &Found| found.nodes.iter().any(|n| n == node);
                let Some(card) = self.found.iter().position(has) else {
                    continue;
                };
                holders.insert(*pid);
                if asleep[card] {
                    continue;
                }
                let text = fs::read_to_string(folder.join("fdinfo").join(entry.file_name()));
                if let Some(client) = text.ok().and_then(|text| parse(&text)) {
                    clients.push((*pid, card, client));
                }
            }
        }
        self.holders = holders;
        self.seen = mine.iter().copied().collect();
        clients
    }
}

impl Found {
    fn read(device: &Path, id: &str, ids: &str) -> Option<Found> {
        let vendor = line(&device.join("vendor")).to_ascii_lowercase();
        let driver = fs::read_link(device.join("driver")).ok();
        let driver = driver.and_then(|d| Some(d.file_name()?.to_str()?.to_string()));
        let name = card_name(
            ids,
            &vendor,
            &line(&device.join("device")),
            driver.as_deref(),
        )?;
        let nodes = fs::read_dir(device.join("drm")).into_iter().flatten();
        let nodes: Vec<String> = nodes
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .collect();
        let desktop = line(&device.join("boot_vga")) == "1";
        let sleeps = !desktop && line(&device.join("power/control")) == "auto";
        let nouveau = (driver.as_deref() == Some("nouveau") && !sleeps)
            .then(|| nodes.iter().find(|node| node.starts_with("renderD")))
            .flatten()
            .and_then(|node| File::open(Path::new("/dev/dri").join(node)).ok());
        Some(Found {
            card: Card {
                id: id.to_string(),
                name,
                place: place(device, &vendor),
                memory_total: number(&device.join("mem_info_vram_total"))
                    .or_else(|| ask_nouveau(nouveau.as_ref()?, FB_SIZE)),
                ..Card::default()
            },
            tells: matches!(driver.as_deref(), Some("amdgpu" | "xe")),
            device: device.to_path_buf(),
            nodes,
            sleeps,
            nouveau,
        })
    }

    /// What the card says itself, once asking cannot wake it.
    fn ask(&self, card: &mut Card) {
        let busy = number(&self.device.join("gpu_busy_percent")).map(|n| n.min(100) as f32);
        // Other accounts' work is in the card's own number alone.
        card.busy = match (card.busy, busy) {
            (Some(apps), Some(all)) => Some(apps.max(all)),
            (apps, all) => apps.or(all),
        };
        card.memory_used = number(&self.device.join("mem_info_vram_used"))
            .or_else(|| ask_nouveau(self.nouveau.as_ref()?, VRAM_USED));
        card.temperature = sensors(&self.device)
            .into_iter()
            .filter_map(|folder| number(&folder.join("temp1_input")))
            .map(|milli| milli as f32 / 1000.0)
            .find(|degrees| (1.0..=150.0).contains(degrees));
    }
}

/// Whether the kernel has switched the card off, or is about to or back on.
/// The one file of a sleeping card that is safe to read.
fn asleep(device: &Path) -> bool {
    let status = line(&device.join("power/runtime_status"));
    matches!(status.as_str(), "suspended" | "suspending" | "resuming")
}

/// Whether a card is in the processor. Intel's own sits at one fixed
/// address; AMD's has a sensor only a chip in the processor has, or is on
/// the processor's own bus, as the old ones are.
fn place(device: &Path, vendor: &str) -> Place {
    let address = fs::canonicalize(device).unwrap_or_default();
    let address = address.file_name().unwrap_or_default().to_string_lossy();
    let north = |folder: &PathBuf| line(&folder.join("in1_label")) == "vddnb";
    match vendor {
        INTEL if address == "0000:00:02.0" => Place::BuiltIn,
        AMD if address.starts_with("0000:00:") => Place::BuiltIn,
        AMD if sensors(device).iter().any(north) => Place::BuiltIn,
        INTEL | NVIDIA | AMD => Place::Dedicated,
        _ => Place::Unknown,
    }
}

/// The folders of the card's own sensors.
fn sensors(device: &Path) -> Vec<PathBuf> {
    let folders = fs::read_dir(device.join("hwmon")).into_iter().flatten();
    folders.flatten().map(|entry| entry.path()).collect()
}

/// Percent of a part between two counts of one open file. `parts` such
/// parts work side by side, so all of them busy is 100.
fn share(old: (u64, Option<u64>), now: (u64, Option<u64>), parts: u64, seconds: f32) -> f32 {
    let busy = now.0.saturating_sub(old.0) as f64;
    let all = match (old.1, now.1) {
        (Some(old), Some(now)) => now.saturating_sub(old) as f64,
        _ => f64::from(seconds) * 1e9,
    };
    if all <= 0.0 {
        return 0.0;
    }
    (busy / all / parts.max(1) as f64 * 100.0).clamp(0.0, 100.0) as f32
}

/// The busiest part: drawing, video and copying work at the same time, so
/// their sum would say more than 100.
fn busiest(parts: &HashMap<String, f32>) -> Option<f32> {
    let most = parts.values().copied().reduce(f32::max);
    most.map(|percent| percent.min(100.0))
}

/// One open card file's text, or `None` when it is not a card's.
fn parse(text: &str) -> Option<Client> {
    let mut client = Client::default();
    let mut known = false;
    let mut busy: Vec<(&str, u64)> = Vec::new();
    let (mut parts, mut all) = (HashMap::new(), HashMap::new());
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let number = value.split_whitespace().next();
        let Some(n) = number.and_then(|word| word.parse::<u64>().ok()) else {
            continue;
        };
        if key == "drm-client-id" {
            (client.id, known) = (n, true);
        } else if let Some(part) = key.strip_prefix("drm-engine-capacity-") {
            parts.insert(part, n);
        } else if let Some(part) = key.strip_prefix("drm-total-cycles-") {
            all.insert(part, n);
        } else if let Some(part) =
            (key.strip_prefix("drm-engine-")).or_else(|| key.strip_prefix("drm-cycles-"))
        {
            busy.push((part, n));
        }
    }
    client.engines = (busy.into_iter())
        .map(|(part, n)| {
            let of = parts.get(part).copied().unwrap_or(1);
            (part.to_string(), n, all.get(part).copied(), of)
        })
        .collect();
    known.then_some(client)
}

/// The first line of a small file, empty when it cannot be read.
fn line(path: &Path) -> String {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.trim().to_string()
}

fn number(path: &Path) -> Option<u64> {
    line(path).parse().ok()
}

/// `struct drm_nouveau_getparam` of the kernel's `nouveau_drm.h`, and its
/// questions: all the card's memory, and what is in use, in bytes.
#[repr(C)]
struct GetParam {
    param: u64,
    value: u64,
}
const FB_SIZE: u64 = 8;
const VRAM_USED: u64 = 19;

/// Asks nouveau one number about the card `file` is of.
fn ask_nouveau(file: &File, param: u64) -> Option<u64> {
    // `DRM_IOCTL_NOUVEAU_GETPARAM`: read and write, group `d`, 0x40.
    const GETPARAM: u32 = 0xc010_6440;
    let mut asked = GetParam { param, value: 0 };
    // SAFETY: the number is nouveau's for this struct, which it fills in and
    // keeps no pointer to; the file is of a card that nouveau drives.
    let done = unsafe { libc::ioctl(file.as_raw_fd(), GETPARAM as _, &raw mut asked) };
    (done == 0 && asked.value > 0).then_some(asked.value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A laptop: Intel's chip draws the desktop, a Radeon may sleep, and a
    /// GeForce on nouveau tells nothing. Process 7 has both first cards open.
    fn laptop(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("edel-tm-gpu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let cards = [
            ("0000:00:02.0", "0x8086", "i915", "1"),
            ("0000:03:00.0", "0x1002", "amdgpu", "0"),
            ("0000:04:00.0", "0x10de", "nouveau", "0"),
        ];
        for (i, (address, vendor, driver, first)) in cards.iter().enumerate() {
            let device = root.join("sys/devices").join(address);
            for (file, text) in [
                ("vendor", *vendor),
                ("device", "0x0001"),
                ("boot_vga", *first),
                ("power/control", "auto"),
                ("power/runtime_status", "active"),
            ] {
                put(&device.join(file), text);
            }
            fs::create_dir_all(device.join(format!("drm/card{i}"))).unwrap();
            fs::create_dir_all(device.join(format!("drm/renderD{}", 128 + i))).unwrap();
            symlink(format!("/drivers/{driver}"), device.join("driver")).unwrap();
            let card = root.join(format!("sys/class/drm/card{i}"));
            fs::create_dir_all(&card).unwrap();
            symlink(&device, card.join("device")).unwrap();
        }
        fs::create_dir_all(root.join("sys/class/drm/card0-eDP-1")).unwrap();
        put(
            &root.join("sys/devices/0000:03:00.0/gpu_busy_percent"),
            "77\n",
        );
        put(
            &root.join("sys/devices/0000:03:00.0/mem_info_vram_total"),
            "4294967296\n",
        );
        fs::create_dir_all(root.join("proc/7/fd")).unwrap();
        symlink("/dev/dri/renderD128", root.join("proc/7/fd/3")).unwrap();
        symlink("/dev/dri/renderD129", root.join("proc/7/fd/4")).unwrap();
        intel(&root, 0, 0);
        put(
            &root.join("proc/7/fdinfo/4"),
            "drm-client-id:\t9\ndrm-engine-gfx:\t0 ns\n",
        );
        root
    }

    fn put(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn intel(root: &Path, render: u64, video: u64) {
        let text = format!(
            "pos:\t0\ndrm-driver:\ti915\ndrm-client-id:\t5\ndrm-engine-render:\t{render} ns\ndrm-engine-video:\t{video} ns\ndrm-engine-capacity-video:\t2\n"
        );
        put(&root.join("proc/7/fdinfo/3"), &text);
    }

    #[test]
    fn a_card_is_as_busy_as_its_busiest_part_and_an_app_too() {
        let root = laptop("busy");
        let mut reader = Reader::new(&root);
        let first = reader.read(&[7], 0.0);
        assert_eq!(first.cards[0].busy, Some(0.0), "the first only learns");
        assert_eq!(first.cards[0].name, "Intel graphics");
        // In two seconds: half a second drawing, two on one of two video parts.
        intel(&root, 500_000_000, 2_000_000_000);
        let now = reader.read(&[7], 2.0);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(now.cards[0].busy, Some(50.0));
        assert_eq!(now.by_process[&7], 50.0);
        assert!(now.told);
    }

    #[test]
    fn nothing_of_a_sleeping_card_is_read_and_a_resting_one_is_let_fall_asleep() {
        let root = laptop("sleep");
        let mut reader = Reader::new(&root);
        let resting = reader.read(&[7], 2.0).cards[1].clone();
        assert_eq!(
            resting.busy,
            Some(0.0),
            "its own number would keep it awake"
        );
        let used = "drm-client-id:\t9\ndrm-engine-gfx:\t200000000 ns\n";
        put(&root.join("proc/7/fdinfo/4"), used);
        assert_eq!(reader.read(&[7], 2.0).cards[1].busy, Some(77.0));
        put(
            &root.join("sys/devices/0000:03:00.0/power/runtime_status"),
            "suspended\n",
        );
        let asleep = reader.read(&[7], 2.0).cards[1].clone();
        fs::remove_dir_all(&root).unwrap();
        assert!(asleep.asleep);
        assert_eq!((asleep.busy, asleep.memory_used), (None, None));
        assert_eq!(asleep.memory_total, Some(4 << 30));
    }

    #[test]
    fn a_driver_that_does_not_tell_is_not_guessed_for() {
        let root = laptop("silent");
        let cards = Reader::new(&root).read(&[7], 2.0).cards;
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(cards[2].name, "NVIDIA graphics");
        assert_eq!((cards[2].busy, cards[2].memory_used), (None, None));
        let places: Vec<Place> = cards.iter().map(|c| c.place).collect();
        let expected = [Place::BuiltIn, Place::Dedicated, Place::Dedicated];
        assert_eq!(places, expected);
    }

    #[test]
    fn cycles_are_counted_against_the_cards_own_clock() {
        let text = "drm-client-id: 3\ndrm-cycles-rcs: 50\ndrm-total-cycles-rcs: 200\n";
        let client = parse(text).unwrap();
        assert_eq!(client.engines, [("rcs".to_string(), 50, Some(200), 1)]);
        assert_eq!(share((50, Some(200)), (100, Some(400)), 1, 9.0), 25.0);
        assert_eq!(parse("pos:\t0\nflags:\t02\n"), None, "not a card's file");
        assert_eq!(share((9, None), (3, None), 1, 1.0), 0.0, "counted back");
    }
}

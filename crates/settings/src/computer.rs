//! What this computer is made of, for the About page: a few short rows
//! everyone knows (its name, processor, memory, graphics and storage), and
//! under Hardware details the rest that can be read without root (Alimardon's
//! ask of 2026-12-24): cores, threads and speed, each graphics card with its
//! memory and driver, every disk and every screen. Read from `/proc`, `/sys`
//! and the compositor's state file when the page opens; what the machine
//! does not say has no row. Nothing here is a serial number, as Copy system
//! info carries it all.

use std::collections::BTreeSet;
use std::path::Path;

use gtk::gio;
use gtk::prelude::*;

use edel::i18n::{tr, trf};
use edel::install;

use crate::rows;

/// A row: its title and its value.
pub type Fact = (String, String);

/// What the page shows: the short rows, and the details in their groups.
pub struct Computer {
    pub short: Vec<Fact>,
    pub details: Vec<(&'static str, Vec<Fact>)>,
}

/// What the compositor's state file says of the screens and the drawing.
#[derive(Default)]
struct Shown {
    screens: Vec<Fact>,
    /// The processor draws the desktop, as no card can.
    by_processor: bool,
    video_memory_mib: Option<u64>,
}

/// Reads this computer from the system's own files under `root` (`/`, or a
/// folder holding a copy in a test) and the compositor's `state`.
pub fn read(root: &Path, state: Option<&str>) -> Computer {
    let read = |path: &str| std::fs::read_to_string(root.join(path)).ok();
    let cpuinfo = read("proc/cpuinfo").unwrap_or_default();
    let dmi = |name: &str| {
        read(&format!("sys/class/dmi/id/{name}"))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    let hostname = read("proc/sys/kernel/hostname").or_else(|| read("etc/hostname"));
    let (vendor, product) = (dmi("sys_vendor"), dmi("product_name"));
    let shown = shown(state);
    let cards = cards(root, shown.video_memory_mib);
    let memory = read("proc/meminfo")
        .and_then(|m| memory_text(&m))
        .unwrap_or_default();
    let fact = |title: &str, value: String| (title.to_string(), value);
    let mut short = vec![
        fact(
            tr("Name"),
            hostname.map(|h| h.trim().to_string()).unwrap_or_default(),
        ),
        fact(
            tr("Device"),
            device_name(vendor.as_deref(), product.as_deref())
                .or_else(|| board_model(&cpuinfo))
                .unwrap_or_default(),
        ),
        fact(tr("Processor"), cpu_name(&cpuinfo).unwrap_or_default()),
        fact(tr("Memory"), memory),
        fact(tr("Graphics"), graphics_text(&cards)),
        fact(tr("Storage"), storage()),
    ];
    short.retain(|(_, value)| !value.is_empty());
    let speed = read("sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq");
    let mut details = vec![
        (tr("Processor"), cpu_facts(&cpuinfo, speed.as_deref())),
        (tr("Graphics"), card_facts(&cards, shown.by_processor)),
        (tr("Storage"), disk_facts(root)),
        (tr("Screens"), shown.screens),
    ];
    details.retain(|(_, facts)| !facts.is_empty());
    Computer { short, details }
}

/// The state file's screens, `SAM S19B150` and `1366x768, 18.5 inches`, and
/// what draws them.
fn shown(state: Option<&str>) -> Shown {
    let Some(table) = state.and_then(|text| text.parse::<toml::Table>().ok()) else {
        return Shown::default();
    };
    let text = |o: &toml::Value, key: &str| o.get(key)?.as_str().map(String::from);
    let screens = table
        .get("outputs")
        .and_then(|outputs| outputs.as_array())
        .into_iter()
        .flatten()
        .filter_map(|o| {
            let name = text(o, "monitor").or_else(|| text(o, "name"))?;
            let inches = o.get("inches").and_then(|v| v.as_float());
            let facts = [
                text(o, "mode"),
                inches.map(|n| trf("{n} inches", &[("n", &n.to_string())])),
            ];
            Some((
                name,
                facts.into_iter().flatten().collect::<Vec<_>>().join(", "),
            ))
        })
        .collect();
    Shown {
        screens,
        by_processor: table
            .get("drawn_by_processor")
            .and_then(|v| v.as_bool())
            .unwrap_or(false),
        video_memory_mib: table
            .get("video_memory_mib")
            .and_then(|v| v.as_integer())
            .and_then(|mib| u64::try_from(mib).ok()),
    }
}

/// A graphics card, as sysfs shows it.
struct Card {
    name: String,
    memory_mib: Option<u64>,
    driver: Option<String>,
    /// What an NVIDIA card can do on the open driver, in a few words.
    nvidia: Option<String>,
    /// The firmware showed its start screen on this one, as does the desktop.
    first: bool,
}

/// The cards, each as it is sold, `NVIDIA GeForce GTX 650`, where the PCI
/// names say, else its maker or its driver. nouveau's card has
/// `video_memory_mib`, which only the compositor may ask for.
fn cards(root: &Path, video_memory_mib: Option<u64>) -> Vec<Card> {
    let Ok(entries) = std::fs::read_dir(root.join("sys/class/drm")) else {
        return Vec::new();
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("card") && !name.contains('-')
        })
        .map(|e| e.path().join("device"))
        .collect();
    paths.sort();
    let ids = std::fs::read_to_string(root.join(PCI_IDS)).unwrap_or_default();
    paths
        .iter()
        .filter_map(|card| {
            let read = |name: &str| std::fs::read_to_string(card.join(name)).unwrap_or_default();
            let (vendor, device) = (read("vendor"), read("device"));
            let driver = std::fs::read_link(card.join("driver"))
                .ok()
                .and_then(|d| d.file_name().map(|n| n.to_string_lossy().to_string()));
            let sold = maker_word(&vendor).and_then(|maker| {
                sold_as(&ids, &vendor, &device).map(|name| format!("{maker} {name}"))
            });
            let name = sold.or_else(|| {
                graphics_name(
                    Some(vendor.as_str()).filter(|v| !v.is_empty()),
                    driver.as_deref(),
                )
            })?;
            let own = read("mem_info_vram_total").trim().parse::<u64>().ok();
            let nouveau = driver.as_deref() == Some("nouveau");
            Some(Card {
                name,
                memory_mib: own
                    .map(|bytes| bytes >> 20)
                    .or(video_memory_mib.filter(|_| nouveau)),
                nvidia: edel::nvidia::in_short(
                    &vendor,
                    &read("class"),
                    &device,
                    driver.as_deref().unwrap_or("none"),
                ),
                driver,
                first: read("boot_vga").trim() == "1",
            })
        })
        .collect()
}

/// A card's memory, `2 GB` or `512 MB`.
fn video_memory(mib: u64) -> String {
    if mib >= 1024 {
        let n = (mib as f64 / 102.4).round() / 10.0;
        trf("{n} GB", &[("n", &n.to_string())])
    } else {
        trf("{n} MB", &[("n", &mib.to_string())])
    }
}

/// The Graphics row: each card's name, and its memory where it is known.
fn graphics_text(cards: &[Card]) -> String {
    let mut names: Vec<String> = Vec::new();
    for card in cards {
        let name = match card.memory_mib {
            Some(mib) => format!("{}, {}", card.name, video_memory(mib)),
            None => card.name.clone(),
        };
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names.join(tr(" and "))
}

/// The details of the cards, and what draws the desktop where that is not
/// the only card there is.
fn card_facts(cards: &[Card], by_processor: bool) -> Vec<Fact> {
    let mut facts = Vec::new();
    for card in cards {
        facts.push((tr("Model").to_string(), card.name.clone()));
        if let Some(mib) = card.memory_mib {
            facts.push((tr("Graphics memory").to_string(), video_memory(mib)));
        }
        let driver = match (&card.driver, &card.nvidia) {
            (Some(driver), Some(says)) => format!("{driver}, {says}"),
            (None, Some(says)) => says.clone(),
            (Some(driver), None) => driver.clone(),
            (None, None) => continue,
        };
        facts.push((tr("Driver").to_string(), driver));
    }
    let drawn = if by_processor {
        Some(tr("The processor").to_string())
    } else if cards.len() > 1 {
        cards
            .iter()
            .find(|card| card.first)
            .map(|card| card.name.clone())
    } else {
        None
    };
    facts.extend(drawn.map(|by| (tr("The desktop is drawn by").to_string(), by)));
    facts
}

/// Every disk: its model and size, then its kind, and what is free on the
/// one Edel OS runs from.
fn disk_facts(root: &Path) -> Vec<Fact> {
    let sys = root.join("sys");
    let mounts = std::fs::read_to_string(root.join("proc/self/mountinfo")).unwrap_or_default();
    let here = install::running_disk(&mounts, &sys);
    install::disk_choices(&sys, None)
        .into_iter()
        .map(|disk| {
            let file = |name: &str| {
                std::fs::read_to_string(sys.join("block").join(&disk.name).join(name))
                    .unwrap_or_default()
            };
            let kind = disk_kind(
                &disk.name,
                install::is_removable(&sys, &disk.name),
                file("queue/rotational").trim() == "1",
            );
            let value = if here.as_deref() == Some(disk.name.as_str()) {
                let mut value = trf("{kind}, Edel OS runs from it", &[("kind", kind)]);
                let room = storage();
                if !room.is_empty() {
                    value.push_str(", ");
                    value.push_str(&room);
                }
                value
            } else {
                kind.to_string()
            };
            (disk.title, value)
        })
        .collect()
}

/// What a disk is, as people call it.
fn disk_kind(name: &str, removable: bool, spins: bool) -> &'static str {
    if name.starts_with("mmcblk") {
        tr("Memory card")
    } else if removable {
        tr("Removable disk")
    } else if spins {
        tr("Hard disk")
    } else {
        tr("SSD")
    }
}

/// The processor's name without its trademark signs, and without the speed
/// some makers put in it, which is a row of its own.
fn cpu_name(cpuinfo: &str) -> Option<String> {
    let name =
        cpuinfo_value(cpuinfo, "model name").or_else(|| cpuinfo_value(cpuinfo, "Hardware"))?;
    let name = name
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace(" CPU", "");
    let name = name.split('@').next().unwrap_or_default();
    Some(name.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The processor's details: its name, cores, threads and highest speed,
/// from `/proc/cpuinfo` and cpufreq's `khz`, or the speed in its name.
fn cpu_facts(cpuinfo: &str, khz: Option<&str>) -> Vec<Fact> {
    let mut facts = Vec::new();
    let mut fact = |title: &str, value: Option<String>| {
        if let Some(value) = value {
            facts.push((title.to_string(), value));
        }
    };
    fact(tr("Model"), cpu_name(cpuinfo));
    let mut cores = BTreeSet::new();
    let (mut threads, mut package) = (0, "");
    for line in cpuinfo.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        match key.trim() {
            "processor" => threads += 1,
            "physical id" => package = value.trim(),
            "core id" => {
                cores.insert((package, value.trim()));
            }
            _ => {}
        }
    }
    fact(
        tr("Cores"),
        (!cores.is_empty()).then(|| cores.len().to_string()),
    );
    fact(tr("Threads"), (threads > 0).then(|| threads.to_string()));
    let ghz = khz
        .and_then(|khz| khz.trim().parse::<f64>().ok())
        .map(|khz| khz / 1_000_000.0)
        .or_else(|| {
            let name = cpuinfo_value(cpuinfo, "model name")?;
            let (_, speed) = name.split_once('@')?;
            speed.trim().strip_suffix("GHz")?.trim().parse().ok()
        });
    fact(
        tr("Highest speed"),
        ghz.map(|n| trf("{n} GHz", &[("n", &format!("{n:.1}"))])),
    );
    facts
}

/// What the machine's maker calls it, `HP 250 G8 Notebook PC`, not the
/// placeholders firmware ships when nobody filled them in.
fn device_name(vendor: Option<&str>, product: Option<&str>) -> Option<String> {
    let junk = |v: &str| {
        let v = v.to_lowercase();
        [
            "to be filled",
            "system product",
            "default string",
            "not specified",
            "o.e.m.",
        ]
        .iter()
        .any(|j| v.contains(j))
    };
    let product = product.filter(|p| !junk(p))?;
    match vendor.filter(|v| !junk(v)) {
        Some(vendor) if !product.to_lowercase().starts_with(&vendor.to_lowercase()) => {
            Some(format!("{vendor} {product}"))
        }
        _ => Some(product.to_string()),
    }
}

/// The board's own name where there is no firmware table, as a Raspberry Pi's
/// `Model` line of `/proc/cpuinfo`.
fn board_model(cpuinfo: &str) -> Option<String> {
    cpuinfo_value(cpuinfo, "Model").filter(|m| !m.is_empty())
}

/// The first `key` line's value in `/proc/cpuinfo` text.
fn cpuinfo_value(cpuinfo: &str, key: &str) -> Option<String> {
    cpuinfo.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        (k.trim() == key).then(|| v.trim().to_string())
    })
}

/// The memory as the box says it, `16 GB`, from `/proc/meminfo`'s total,
/// which the firmware and the kernel have taken a little from: the
/// usual size just above it when that is within 12 percent, else the total.
fn memory_text(meminfo: &str) -> Option<String> {
    let kib: f64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()?;
    let gib = kib / 1_048_576.0;
    const SIZES: [f64; 20] = [
        1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0, 192.0,
        256.0, 384.0, 512.0, 768.0, 1024.0,
    ];
    let shown = SIZES
        .iter()
        .copied()
        .find(|s| *s >= gib && *s <= gib * 1.12)
        .unwrap_or((gib * 10.0).round() / 10.0);
    let n = if shown.fract() == 0.0 {
        format!("{shown:.0}")
    } else {
        format!("{shown:.1}")
    };
    Some(trf("{n} GB", &[("n", &n)]))
}

/// The names of PCI devices, which libdrm's own packages bring along.
const PCI_IDS: &str = "usr/share/hwdata/pci.ids";

/// The name a card is sold under, from the PCI names in `ids`: the words in
/// brackets, `GeForce GTX 650` of `GK107 [GeForce GTX 650]`; none when the
/// list has no such name for it.
fn sold_as(ids: &str, vendor: &str, device: &str) -> Option<String> {
    let bare = |id: &str| id.trim().trim_start_matches("0x").to_lowercase();
    let (vendor, device) = (bare(vendor), bare(device));
    if vendor.is_empty() || device.is_empty() {
        return None;
    }
    let line = ids
        .lines()
        .skip_while(|line| {
            line.split_whitespace().next() != Some(&vendor) || line.starts_with('\t')
        })
        .skip(1)
        .take_while(|line| line.starts_with('\t') || line.starts_with('#'))
        .find_map(|line| line.strip_prefix('\t')?.strip_prefix(device.as_str()))?;
    let (_, name) = line.rsplit_once('[')?;
    Some(name.split_once(']')?.0.trim().to_string()).filter(|name| !name.is_empty())
}

/// The maker's own word before a card's name, for the makers of real cards.
fn maker_word(vendor: &str) -> Option<&'static str> {
    match vendor.trim().to_lowercase().as_str() {
        "0x8086" => Some("Intel"),
        "0x1002" => Some("AMD"),
        "0x10de" => Some("NVIDIA"),
        _ => None,
    }
}

/// A graphics card's name from its PCI vendor id (`0x8086`) or, for a
/// maker not listed, its driver; none when neither is known.
fn graphics_name(vendor: Option<&str>, driver: Option<&str>) -> Option<String> {
    let maker = match vendor.map(|v| v.trim().to_lowercase()).as_deref() {
        Some("0x8086") => Some(tr("Intel graphics")),
        Some("0x1002") => Some(tr("AMD graphics")),
        Some("0x10de") => Some(tr("NVIDIA graphics")),
        Some("0x15ad") => Some(tr("VMware graphics")),
        Some("0x1af4") => Some(tr("Virtual graphics")),
        Some("0x1234") => Some(tr("Virtual graphics")),
        Some("0x106b") => Some(tr("Apple graphics")),
        Some("0x13b5") => Some(tr("Arm graphics")),
        _ => None,
    };
    match (maker, driver) {
        (Some(maker), _) => Some(maker.to_string()),
        (None, Some(driver)) => Some(trf("Graphics driver {driver}", &[("driver", driver)])),
        (None, None) => None,
    }
}

/// The storage under the home folder, `74 GB free of 128 GB`; empty when
/// the system does not say.
pub(crate) fn storage() -> String {
    let home = std::env::var_os("HOME").map_or_else(|| "/".into(), std::path::PathBuf::from);
    let info = gio::File::for_path(home)
        .query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE);
    let Ok(info) = info else {
        return String::new();
    };
    let (size, free) = (
        info.attribute_uint64("filesystem::size"),
        info.attribute_uint64("filesystem::free"),
    );
    storage_text(size, free)
}

fn storage_text(size: u64, free: u64) -> String {
    if size == 0 {
        return String::new();
    }
    trf(
        "{free} free of {size}",
        &[
            ("free", &rows::bytes_text(free)),
            ("size", &rows::bytes_text(size)),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const I3: &str = "processor\t: 0\nmodel name\t: Intel(R) Core(TM) i3-2100 CPU @ 3.10GHz\nphysical id\t: 0\ncore id\t: 0\n\n\
processor\t: 1\nmodel name\t: Intel(R) Core(TM) i3-2100 CPU @ 3.10GHz\nphysical id\t: 0\ncore id\t: 1\n\n\
processor\t: 2\nphysical id\t: 0\ncore id\t: 0\n\nprocessor\t: 3\nphysical id\t: 0\ncore id\t: 1\n";

    fn facts(pairs: &[(&str, &str)]) -> Vec<Fact> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn a_processor_says_its_cores_and_its_threads_apart() {
        assert_eq!(
            cpu_facts(I3, None),
            facts(&[
                ("Model", "Intel Core i3-2100"),
                ("Cores", "2"),
                ("Threads", "4"),
                ("Highest speed", "3.1 GHz"),
            ])
        );
        assert_eq!(cpu_facts(I3, Some("3900000\n"))[3].1, "3.9 GHz");
        assert_eq!(
            cpu_facts("processor : 0\nCPU part : 0xd08\n", None),
            facts(&[("Threads", "1")]),
            "only what it says"
        );
        assert_eq!(
            board_model("Hardware\t: BCM2711\nModel\t\t: Raspberry Pi 4 Model B\n").as_deref(),
            Some("Raspberry Pi 4 Model B")
        );
    }

    /// A computer in a folder: a name, a processor, memory, two cards and
    /// two disks.
    fn made(name: &str) -> std::path::PathBuf {
        let root =
            std::env::temp_dir().join(format!("edel-computer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |p: &str, text: &str| {
            let path = root.join(p);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("proc/sys/kernel/hostname", "family\n");
        put("proc/cpuinfo", I3);
        put("proc/meminfo", "MemTotal:       3990000 kB\n");
        put("sys/class/drm/card0/device/vendor", "0x8086\n");
        put("sys/class/drm/card0/device/device", "0x9a49\n");
        put("sys/class/drm/card0/device/class", "0x030000\n");
        put("sys/class/drm/card1/device/vendor", "0x10de\n");
        put("sys/class/drm/card1/device/device", "0x0fc6\n");
        put("sys/class/drm/card1/device/class", "0x030000\n");
        put("sys/class/drm/card1/device/boot_vga", "1\n");
        std::os::unix::fs::symlink(
            "../../bus/pci/drivers/nouveau",
            root.join("sys/class/drm/card1/device/driver"),
        )
        .unwrap();
        put(PCI_IDS, PCI);
        put("sys/block/sda/size", "468862128\n");
        put("sys/block/sda/device/model", "Lexar SSD\n");
        put("sys/block/sda/queue/rotational", "0\n");
        put("sys/block/sdb/size", "976773168\n");
        put("sys/block/sdb/device/model", "ST500DM002\n");
        put("sys/block/sdb/queue/rotational", "1\n");
        root
    }

    const STATE: &str = "drawn_by_processor = false\nvideo_memory_mib = 1024\n[[outputs]]\nname = \"VGA-1\"\nmonitor = \"SAM S19B150\"\nmode = \"1366x768\"\ninches = 18.5\n";

    #[test]
    fn the_short_rows_name_each_thing_once() {
        let root = made("short");
        let short = read(&root, Some(STATE)).short;
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            short[..4],
            facts(&[
                ("Name", "family"),
                ("Processor", "Intel Core i3-2100"),
                ("Memory", "4 GB"),
                (
                    "Graphics",
                    "Intel Iris Xe Graphics and NVIDIA GeForce GTX 650, 1 GB"
                ),
            ])
        );
    }

    #[test]
    fn the_details_hold_the_cards_disks_and_screens() {
        let root = made("details");
        let details = read(&root, Some(STATE)).details;
        let bare = read(&root.join("nothing"), None);
        std::fs::remove_dir_all(&root).unwrap();
        let group = |title: &str| &details.iter().find(|(t, _)| *t == title).unwrap().1;
        assert_eq!(
            *group("Graphics"),
            facts(&[
                ("Model", "Intel Iris Xe Graphics"),
                ("Model", "NVIDIA GeForce GTX 650"),
                ("Graphics memory", "1 GB"),
                ("Driver", "nouveau, for the screen, video and light 3D"),
                ("The desktop is drawn by", "NVIDIA GeForce GTX 650"),
            ])
        );
        assert_eq!(
            *group("Storage"),
            facts(&[
                ("Lexar SSD · 240 GB", "SSD"),
                ("ST500DM002 · 500 GB", "Hard disk"),
            ])
        );
        assert_eq!(
            *group("Screens"),
            facts(&[("SAM S19B150", "1366x768, 18.5 inches")])
        );
        // A machine that says nothing has no rows of that kind.
        assert!(bare.details.is_empty());
        assert!(bare.short.iter().all(|(title, _)| title == "Storage"));
    }

    #[test]
    fn the_processor_drawing_is_said() {
        assert_eq!(
            card_facts(&[], true),
            facts(&[("The desktop is drawn by", "The processor")])
        );
        assert_eq!(video_memory(512), "512 MB");
        assert_eq!(video_memory(1536), "1.5 GB");
    }

    #[test]
    fn memory_reads_as_the_size_on_the_box() {
        let mem = |kib: u64| memory_text(&format!("MemTotal:       {kib} kB\nMemFree: 1 kB\n"));
        assert_eq!(mem(16_167_248).as_deref(), Some("16 GB"));
        assert_eq!(mem(15_600_000).as_deref(), Some("16 GB"));
        assert_eq!(mem(1_990_000).as_deref(), Some("2 GB"));
        assert_eq!(mem(7_900_000).as_deref(), Some("8 GB"));
        assert_eq!(
            mem(5_200_000).as_deref(),
            Some("5 GB"),
            "no usual size near"
        );
        assert_eq!(memory_text("nothing"), None);
    }

    #[test]
    fn the_device_is_the_makers_name_not_a_placeholder() {
        assert_eq!(
            device_name(Some("HP"), Some("HP 250 G8 Notebook PC")).as_deref(),
            Some("HP 250 G8 Notebook PC")
        );
        assert_eq!(
            device_name(Some("QEMU"), Some("Standard PC (Q35 + ICH9, 2009)")).as_deref(),
            Some("QEMU Standard PC (Q35 + ICH9, 2009)")
        );
        assert_eq!(
            device_name(Some("To Be Filled By O.E.M."), Some("System Product Name")),
            None
        );
        assert_eq!(
            device_name(Some("Default string"), Some("ThinkPad X1")).as_deref(),
            Some("ThinkPad X1")
        );
        assert_eq!(device_name(None, None), None);
    }

    const PCI: &str = "# names\n10dd  Another\n\t0fc6  Not this one [Wrong]\n10de  NVIDIA Corporation\n\t0fc6  GK107 [GeForce GTX 650]\n\t\t1043 8428  GTX650-DC-1GD5 [Board]\n\t0fbc  GM107 High Definition Audio\n\t2520  GA106M [GeForce RTX 3060 Mobile]\n8086  Intel Corporation\n\t9a49  TigerLake-LP GT2 [Iris Xe Graphics]\n";

    #[test]
    fn a_card_reads_as_it_is_sold() {
        let name = |vendor, device| sold_as(PCI, vendor, device);
        assert_eq!(
            name("0x10de\n", "0x0fc6\n").as_deref(),
            Some("GeForce GTX 650")
        );
        assert_eq!(
            name("0x8086", "0x9a49").as_deref(),
            Some("Iris Xe Graphics")
        );
        assert_eq!(name("0x10de", "0x0fbc"), None, "no name in brackets");
        assert_eq!(name("0x10de", "0x9a49"), None, "another maker's");
        assert_eq!(name("0x10de", ""), None);
        assert_eq!(sold_as("", "0x10de", "0x0fc6"), None);
    }

    #[test]
    fn graphics_are_named_by_their_maker_or_their_driver() {
        assert_eq!(
            graphics_name(Some("0x8086\n"), Some("i915")).as_deref(),
            Some("Intel graphics")
        );
        assert_eq!(
            graphics_name(Some("0x1af4"), Some("virtio-pci")).as_deref(),
            Some("Virtual graphics")
        );
        assert_eq!(
            graphics_name(Some("0xabcd"), Some("xyz")).as_deref(),
            Some("Graphics driver xyz")
        );
        assert_eq!(graphics_name(None, None), None);
    }

    #[test]
    fn storage_says_what_is_free_of_the_whole() {
        assert_eq!(
            storage_text(128_000_000_000, 74_000_000_000),
            "74 GB free of 128 GB"
        );
        assert_eq!(storage_text(0, 0), "");
    }
}

//! A machine with two graphics chips (roadmap M8.39b), as most gaming
//! laptops are: the desktop draws on the one built into the processor, and
//! the strong one sleeps until an app starts on it. An app whose desktop
//! file says `PrefersNonDefaultGPU=true` (Steam, most games) opens on the
//! strong chip by itself, and an app's own menu offers it for any other.
//!
//! The desktop's chip is the one the firmware started with (`boot_vga`),
//! which the compositor draws on too. The other one counts as strong only
//! where its maker says so: an NVIDIA chip beside Intel's or AMD's, or an
//! AMD one beside Intel's. Two of one maker are left alone, as nothing in
//! `/sys` says which is the stronger, and the wrong guess would slow games.
//! Reading these files wakes no sleeping chip: the kernel answers them
//! from memory.
//!
//! What a card is called is here too, for About and the Task Manager.

use std::fs;
use std::path::Path;

use crate::i18n::{tr, trf};
use crate::nvidia;

pub const INTEL: &str = "0x8086";
pub const AMD: &str = "0x1002";

/// The words before an app's command that start it on the other chip:
/// Mesa reads the variable for OpenGL and Vulkan alike, and `flatpak run`
/// hands it on to the app.
const ON_OTHER: [&str; 2] = ["env", "DRI_PRIME=1"];

/// A machine's strong graphics chip, beside the one the desktop draws on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Strong {
    /// Its maker, as people know it: `NVIDIA`.
    pub maker: &'static str,
    /// Whether apps that ask for it open on it by themselves. An NVIDIA
    /// chip before Turing stays at its slowest clocks on the open driver
    /// (`nvidia::speed`), slower than the built-in one, so it is only
    /// offered.
    pub faster: bool,
}

/// This machine's strong chip.
pub fn strong() -> Option<Strong> {
    strong_in(Path::new("/sys"))
}

/// The strong chip under `sys` (`/sys`), from `class/drm/cardN`: a card is
/// there only once its driver runs it.
pub fn strong_in(sys: &Path) -> Option<Strong> {
    let mut desktop = None;
    let mut others = Vec::new();
    let cards = fs::read_dir(sys.join("class/drm")).ok()?;
    for card in cards.filter_map(|entry| entry.ok()) {
        // Not a screen of a card (`card0-eDP-1`) or its render node.
        let name = card.file_name();
        let number = name.to_str().and_then(|n| n.strip_prefix("card"));
        if !number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let read = |file: &str| {
            fs::read_to_string(card.path().join("device").join(file))
                .map(|text| text.trim().to_ascii_lowercase())
                .unwrap_or_default()
        };
        if read("boot_vga") == "1" {
            desktop = Some(read("vendor"));
        } else {
            others.push((read("vendor"), read("device")));
        }
    }
    let desktop = desktop?;
    if desktop != INTEL && desktop != AMD {
        return None;
    }
    others.iter().find_map(|(vendor, device)| match &**vendor {
        nvidia::VENDOR => Some(Strong {
            maker: "NVIDIA",
            faster: nvidia::speed(device) == Some(nvidia::Speed::Full),
        }),
        AMD if desktop == INTEL => Some(Strong {
            maker: "AMD",
            faster: true,
        }),
        _ => None,
    })
}

/// `argv` started on the chip the desktop does not draw on.
pub fn on_other(argv: &[String]) -> Vec<String> {
    let mut out: Vec<String> = ON_OTHER.map(str::to_string).into();
    out.extend_from_slice(argv);
    out
}

/// The names of PCI devices, which libdrm's own packages bring along.
pub const PCI_IDS: &str = "usr/share/hwdata/pci.ids";

/// A card as it is sold, `NVIDIA GeForce GTX 650`, where the PCI names
/// `ids` say, else its maker or its driver.
pub fn card_name(ids: &str, vendor: &str, device: &str, driver: Option<&str>) -> Option<String> {
    let sold = maker_word(vendor)
        .and_then(|maker| sold_as(ids, vendor, device).map(|name| format!("{maker} {name}")));
    sold.or_else(|| graphics_name(Some(vendor).filter(|v| !v.is_empty()), driver))
}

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

#[cfg(test)]
mod tests {
    use super::*;

    /// A `/sys` with these cards: each one's `boot_vga`, vendor and device.
    fn machine(name: &str, cards: &[(&str, &str, &str)]) -> std::path::PathBuf {
        let sys = std::env::temp_dir().join(format!("edel-graphics-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&sys);
        let drm = sys.join("class/drm");
        fs::create_dir_all(drm.join("card0-eDP-1")).unwrap();
        fs::create_dir_all(drm.join("renderD128/device")).unwrap();
        for (i, (boot, vendor, device)) in cards.iter().enumerate() {
            let dir = drm.join(format!("card{i}/device"));
            fs::create_dir_all(&dir).unwrap();
            for (file, text) in [("boot_vga", boot), ("vendor", vendor), ("device", device)] {
                fs::write(dir.join(file), format!("{text}\n")).unwrap();
            }
        }
        sys
    }

    #[test]
    fn the_strong_chip_is_found_only_where_its_maker_says_so() {
        let strong = |name: &str, cards: &[(&str, &str, &str)]| {
            let sys = machine(name, cards);
            let found = strong_in(&sys);
            fs::remove_dir_all(sys).unwrap();
            found.map(|s| (s.maker, s.faster))
        };
        let (iris, radeon) = (("1", INTEL, "0x9a49"), ("1", AMD, "0x1638"));
        let (rtx, gtx) = (
            ("0", nvidia::VENDOR, "0x2520"),
            ("0", nvidia::VENDOR, "0x1c8d"),
        );
        assert_eq!(strong("intel-rtx", &[iris, rtx]), Some(("NVIDIA", true)));
        assert_eq!(
            strong("rtx-first", &[rtx, radeon]),
            Some(("NVIDIA", true)),
            "whichever card the kernel numbered first"
        );
        assert_eq!(
            strong("intel-gtx", &[iris, gtx]),
            Some(("NVIDIA", false)),
            "a GTX 1050 is slower than the built-in chip on the open driver"
        );
        assert_eq!(
            strong("intel-radeon", &[iris, ("0", AMD, "0x73ff")]),
            Some(("AMD", true))
        );
        assert_eq!(
            strong("two-amd", &[radeon, ("0", AMD, "0x73ff")]),
            None,
            "nothing says which of two AMD chips is the stronger"
        );
        assert_eq!(strong("one", &[iris]), None);
        assert_eq!(
            strong(
                "desktop",
                &[("1", nvidia::VENDOR, "0x2520"), ("0", INTEL, "0x9a49")]
            ),
            None,
            "the desktop already draws on the strong one"
        );
        assert_eq!(strong("vm", &[("", "0x1af4", "0x1050")]), None);
        assert_eq!(strong_in(Path::new("/nonexistent")), None);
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
}

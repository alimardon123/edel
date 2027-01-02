//! The bootable A/B disk (ADR-006).
//!
//! Every VM image is a GPT disk with four partitions:
//!
//! | # | Name       | What                                            |
//! |---|------------|-------------------------------------------------|
//! | 1 | `EDEL-ESP` | EFI system partition: GRUB, its config and env  |
//! | 2 | `edel-a`   | Root slot A                                     |
//! | 3 | `edel-b`   | Root slot B, empty until the first update       |
//! | 4 | `edel-data`| Data that outlives every update; grows on first boot |
//!
//! A disk `edel install` writes has them in that order. A disk image, the
//! stick people download, holds only partitions 1, 2 and 4, each no bigger
//! than it needs, so it fits small sticks: on its first boot `edel boot
//! mount-data` makes slot B, the size of slot A, at the end of the disk
//! and grows the data partition up to it ([`slot_b_line`]). A disk too
//! small for slot B starts and keeps its files, but cannot update.
//!
//! Each slot is a complete root filesystem, kernel included. An update is
//! written to the slot that is not running; the running system is never
//! changed in place.
//!
//! GRUB keeps three kinds of variables in `EFI/edel/grubenv`: `ORDER`, the
//! slots in the order to try them, and for each slot `<slot>_OK` (1 when it
//! holds a complete system) and `<slot>_TRY` (boot attempts not confirmed
//! yet). These are the names RAUC's GRUB backend uses, so RAUC could manage
//! the slots later without changing the disk. On every boot GRUB picks the
//! first slot in `ORDER` that is OK and has tries left, and counts the
//! attempt. Once the system is up, `edel boot mark-good` resets the count.
//! A slot that fails [`TRIES`] times in a row is passed over, and the next
//! slot boots instead. GRUB's config only picks the slot: how to start it,
//! its kernel and command line, is the slot's own [`SLOT_CFG`].

use anyhow::{Result, bail};

use crate::grubenv::{Env, Slot};
use edel::places;

/// File system label of the EFI system partition.
pub const ESP_LABEL: &str = "EDEL-ESP";
/// GPT name and file system label of the data partition, partition 4, and
/// the name its unlocked device has when it is encrypted
/// (`/dev/mapper/edel-data`, M8.2).
pub const DATA_LABEL: &str = "edel-data";
/// The label of an encrypted data partition's LUKS2 header, apart from the
/// file system's inside it.
pub const CRYPT_LABEL: &str = "edel-crypt";
/// The EFI system partition's GPT partition number, before the slots
/// ([`Slot::partition`]).
pub const ESP_PARTITION: u32 = 1;
/// The data partition's GPT partition number.
pub const DATA_PARTITION: u32 = 4;
/// Size of the EFI system partition. Holds GRUB (about 1 MiB) with room to
/// grow; 64 MiB is close to the smallest FAT32 that firmware accepts.
pub const ESP_MIB: u64 = 64;
/// Where GRUB looks for its config and env, on the EFI system partition.
pub const GRUB_PREFIX: &str = edel::places::ESP_DIR;
/// Boot attempts a slot gets before GRUB moves on to the next one. More
/// than one, so a single power cut during boot does not undo an update.
pub const TRIES: u32 = 3;

/// GRUB modules built into the EFI binary. Nothing is loaded at boot time,
/// so the EFI system partition holds only three files.
pub const GRUB_MODULES: &[&str] = &[
    "part_gpt",
    "fat",
    "ext2",
    "normal",
    "linux",
    "loadenv",
    "test",
    "echo",
    "regexp",
    "probe",
    "serial",
    "terminal",
    "efi_gop",
    // The start picture (M8.97): the graphical screen, a picture on it.
    "gfxterm",
    "gfxterm_background",
    "png",
    "configfile",
];

/// The A/B slots: name and GPT partition number, owned by [`Slot`].
const SLOTS: [(&str, u32); 2] = [("A", Slot::A.partition()), ("B", Slot::B.partition())];

const ESP_TYPE: &str = "C12A7328-F81F-11D2-BA4B-00A0C93EC93B";
const LINUX_TYPE: &str = "0FC63DAF-8483-4772-8E79-3D69D8477DE4";
const SECTORS_PER_MIB: u64 = 2048;

/// GRUB's EFI target and the file name firmware looks for on removable
/// disks, for each CPU architecture we build.
pub fn efi_target(arch: &str) -> Result<(&'static str, &'static str)> {
    match arch {
        "x86_64" => Ok(("x86_64-efi", "BOOTX64.EFI")),
        "aarch64" => Ok(("arm64-efi", "BOOTAA64.EFI")),
        _ => bail!("no EFI boot support for arch {arch:?} yet"),
    }
}

/// Where each partition goes on the disk, in MiB. The first MiB holds the
/// partition table, and one MiB at the end holds its backup copy.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    pub slot_mib: u64,
    pub data_mib: u64,
}

impl Layout {
    pub fn esp_start_mib(&self) -> u64 {
        1
    }

    /// Start of slot `index` (0 for A, 1 for B).
    pub fn slot_start_mib(&self, index: u64) -> u64 {
        1 + ESP_MIB + index * self.slot_mib
    }

    /// Start of the data partition, right after slot B, so the slots stay
    /// partitions 2 and 3 and the data partition can grow to the end.
    pub fn data_start_mib(&self) -> u64 {
        self.slot_start_mib(SLOTS.len() as u64)
    }

    /// Start of the data partition on a disk image: right after slot A, as
    /// the image has no slot B yet.
    pub fn image_data_start_mib(&self) -> u64 {
        self.slot_start_mib(1)
    }

    /// Size of a disk image: the EFI system partition, slot A and the data
    /// partition, without slot B.
    pub fn image_mib(&self) -> u64 {
        self.image_data_start_mib() + self.data_mib + 1
    }

    /// The partition table of a disk `edel install` writes, as a script
    /// for `sfdisk`.
    pub fn sfdisk_script(&self) -> String {
        self.script(true)
    }

    /// The partition table of a disk image, without slot B, which its first
    /// boot makes.
    pub fn image_sfdisk_script(&self) -> String {
        self.script(false)
    }

    /// Each line names its partition's number (`partN : ...`), as `sfdisk`
    /// otherwise numbers them in order, and a disk image's data partition
    /// must stay partition 4 with no partition 3 before it.
    fn script(&self, with_b: bool) -> String {
        let mut script = String::from("label: gpt\nunit: sectors\n\n");
        script += &format!(
            "part{ESP_PARTITION} : start={}, size={}, type={ESP_TYPE}, name=\"{ESP_LABEL}\"\n",
            self.esp_start_mib() * SECTORS_PER_MIB,
            ESP_MIB * SECTORS_PER_MIB,
        );
        let slots = if with_b { SLOTS.len() } else { 1 };
        for (index, (name, number)) in SLOTS.iter().take(slots).enumerate() {
            script += &format!(
                "part{number} : {}",
                slot_line(
                    name,
                    self.slot_start_mib(index as u64) * SECTORS_PER_MIB,
                    self.slot_mib * SECTORS_PER_MIB,
                )
            );
        }
        let data_start = if with_b {
            self.data_start_mib()
        } else {
            self.image_data_start_mib()
        };
        script += &format!(
            "part{DATA_PARTITION} : start={}, size={}, type={LINUX_TYPE}, name=\"{DATA_LABEL}\"\n",
            data_start * SECTORS_PER_MIB,
            self.data_mib * SECTORS_PER_MIB,
        );
        script
    }
}

/// The partition of the slot `name` ("A" or "B").
pub fn slot_partition(name: &str) -> String {
    format!("edel-{}", name.to_lowercase())
}

fn slot_line(name: &str, start: u64, size: u64) -> String {
    format!(
        "start={start}, size={size}, type={LINUX_TYPE}, name=\"{}\"\n",
        slot_partition(name)
    )
}

/// The `sfdisk` line that makes slot B at `start` with `size` sectors, as
/// a disk image's first boot does.
pub fn slot_b_line(start: u64, size: u64) -> String {
    slot_line(SLOTS[1].0, start, size)
}

/// Sectors a partition starts on a multiple of, 1 MiB, as `sfdisk` aligns.
pub const ALIGN_SECTORS: u64 = SECTORS_PER_MIB;

/// Watchdog timeouts the guard relies on (roadmap M1.5): QEMU's, softdog,
/// and the hardware watchdogs of Intel and AMD laptops. The kernel's own
/// lockup detectors panic too, and `panic=10` restarts the machine, so a
/// kernel that locks up while the slot starts costs a try even before the
/// guard runs or where no hardware watchdog exists; the guard turns that
/// off once the slot is confirmed or it stands down (M6.17).
pub const WATCHDOG_ARGS: &str = "i6300esb.heartbeat=15 softdog.soft_margin=15 iTCO_wdt.heartbeat=15 sp5100_tco.heartbeat=15 softlockup_panic=1 nmi_watchdog=panic";

/// CPU microcode a slot may carry in `/boot` (intel-ucode, amd-ucode). GRUB
/// loads each one present before the initramfs, so the kernel applies it
/// at its very start.
pub const MICROCODE: &[&str] = &["intel-ucode.img", "amd-ucode.img"];

/// The file in each slot's [`places::SLOT_BOOT_DIR`] that says how to
/// start that slot: its kernel, command line and initramfs ([`slot_cfg`]).
/// GRUB reads it from the slot it starts, so a release that changes its
/// kernel or command line boots right the first time, long before its
/// `grub.cfg` reaches the EFI system partition (M6.17, the review of
/// 2026-10-13).
pub const SLOT_CFG: &str = "slot.cfg";

/// How to start one slot, which GRUB reads from it ([`SLOT_CFG`]): boots
/// `kernel` (an Alpine kernel flavor) with `modules=modules` (the image's
/// features' modules, which the initramfs loads before it looks for the
/// root), `WATCHDOG_ARGS` and `cmdline` added, loading the `microcode`
/// files (names in `/boot`, from `MICROCODE`) before the initramfs.
/// `$partuuid` is the slot's, set by `grub.cfg`'s entry, and
/// `$edel_safe` is [`SAFE_ARG`] when no slot had a try left, else empty;
/// `$edel_disks` is [`own_disks_later`] on a stick, else empty.
/// The screen is a console, [`SCREEN_CONSOLE`] before `cmdline`'s own,
/// on every start; a quiet one, which `grub.cfg` marks in `edel_quiet`
/// ([`grub_cfg`]), adds [`QUIET_ARGS`], and `serial` leaves the screen
/// out instead where GRUB found a serial console's port, so that port
/// gets every message. Without one the screen stays, as a machine needs
/// a console. Either way a quiet start adds [`SPLASH_ARGS`], which show
/// the start screen where the desktop is (M8.97). A `grub.cfg`
/// from before quiet starts sets neither, so it starts every slot
/// showing its messages, as before.
///
/// A serial console the command line names (`console=ttyS0,115200`) is
/// given to the kernel only when GRUB finds that port: on a machine
/// without it, most laptops and a VirtualBox machine with its serial port
/// off, the kernel would still make it the console that the boot's
/// services write to, and they would stall once its buffer was full
/// (2026-12-10: the data partition's service stopped there, so `/etc`
/// stayed read-only and nobody could be made).
pub fn slot_cfg(kernel: &str, modules: &str, cmdline: &str, microcode: &[&str]) -> String {
    start_cfg(
        "root=PARTUUID=$partuuid",
        kernel,
        modules,
        cmdline,
        microcode,
    )
}

/// How GRUB starts a system whose root is `root` (the words that name it
/// on the kernel's command line): [`slot_cfg`] for a slot, [`iso_cfg`] for
/// the ISO.
fn start_cfg(root: &str, kernel: &str, modules: &str, cmdline: &str, microcode: &[&str]) -> String {
    let mut found = String::new();
    let mut serial = String::new();
    let words: Vec<String> = cmdline
        .split_whitespace()
        .map(|word| match serial_console(word) {
            Some((unit, speed)) => {
                let var = format!("edel_console_{unit}");
                let speed = speed.map(|s| format!(" --speed={s}")).unwrap_or_default();
                let probe = format!("if serial --unit={unit}{speed}; then set {var}=\"{word}\"; fi");
                found += &if unit == 0 {
                    format!(
                        "set {var}=\"\"\nif [ \"$edel_serial\" != \"none\" ]; then {probe}; fi\n"
                    )
                } else {
                    format!("set {var}=\"\"\n{probe}\n")
                };
                serial += &format!(
                    "if [ \"$edel_quiet\" = \"serial\" ]; then if [ -n \"${var}\" ]; then set edel_screen=\"\"; fi; fi\n"
                );
                format!("${var}")
            }
            None => word.to_string(),
        })
        .collect();
    let cmdline = format!(
        "{root} rootfstype=ext4 panic=10 modules={modules} {WATCHDOG_ARGS} $edel_screen {}",
        words.join(" ")
    );
    let cmdline = format!("{} $edel_disks $edel_safe", cmdline.trim_end());
    let early: String = microcode.iter().map(|f| format!("/boot/{f} ")).collect();
    let picture = start_picture();
    format!(
        r#"{found}set edel_screen="{SCREEN_CONSOLE}"
if [ -n "$edel_quiet" ]; then set edel_screen="{SCREEN_CONSOLE} {QUIET_ARGS}"; fi
{serial}if [ -n "$edel_quiet" ]; then set edel_screen="$edel_screen {SPLASH_ARGS}"; fi
{picture}linux /boot/vmlinuz-{kernel} {cmdline}
initrd {early}/boot/initramfs-{kernel}
"#
    )
}

/// The header's lines that look for the first serial port, and let GRUB
/// talk on it where there is one, as on most laptops there is none. The
/// entries read the answer, `edel_serial`: a command that fails inside a
/// menu entry prints its error and has GRUB wait 10 s for a key before
/// the kernel starts, which a computer without the port did at every
/// start until 2026-12-22; in the header it waits for nothing. A loader
/// from before leaves `edel_serial` unset, and the slot looks itself.
const FIND_SERIAL: &str = r#"set edel_serial=none
if serial --unit=0 --speed=115200; then
	set edel_serial=found
	terminal_input console serial
	terminal_output console serial
fi
export edel_serial
"#;

/// The header's lines that try GRUB's graphical screen on a quiet start
/// (M8.97), here for the same reason as [`FIND_SERIAL`]: a machine with no
/// screen has none. The entries read `edel_graphics` ([`start_picture`]).
const FIND_GRAPHICS: &str = r#"set edel_graphics=""
if [ -n "$edel_quiet" ]; then
	set gfxmode=keep
	set gfxpayload=keep
	export gfxmode
	export gfxpayload
	if terminal_output gfxterm; then set edel_graphics=yes; fi
	terminal_output console
fi
export edel_graphics
"#;

/// GRUB's lines that show the start picture on a quiet start (M8.97),
/// while GRUB reads the kernel and the kernel starts, until the start
/// screen or the login draws: nothing between clears it, as the kernel
/// takes the screen over only once text arrives ([`SCREEN_CONSOLE`]). Only
/// where the header found a graphical screen ([`FIND_GRAPHICS`]; a loader
/// from before names none) and the slot has the picture
/// ([`places::BOOT_PICTURE`]), which an image without the desktop does
/// not. GRUB stretches it to the screen in the mode the firmware set, as
/// Plymouth does the same picture. An error after it is printed on top of
/// it, readable.
fn start_picture() -> String {
    format!(
        r#"if [ -n "$edel_quiet" ]; then if [ -n "$edel_graphics" ]; then if [ -f {picture} ]; then
	if [ "$edel_quiet" = "serial" ]; then terminal_output gfxterm serial; else terminal_output gfxterm; fi
	background_image {picture}
	clear
fi; fi; fi
"#,
        picture = places::BOOT_PICTURE
    )
}

/// The screen as a kernel console, which every start but a quiet one with
/// a serial port gets ([`slot_cfg`]). Left out, neither the kernel nor
/// anything that writes to `/dev/console` (the initramfs, OpenRC) puts a
/// line on the screen, and Alpine's kernel, which takes the screen over
/// only once text arrives, leaves it as GRUB left it, while the serial
/// port gets every line. An image's own `vm.cmdline` never names it
/// ([`names_a_screen_console`]).
pub const SCREEN_CONSOLE: &str = "console=tty0";

/// What a quiet start adds where the screen is the only console (no
/// serial port): the kernel and the initramfs print only what stops a
/// start, and OpenRC, started through `edel-rc` (the machine feature),
/// only its warnings and errors. A machine needs a console the kernel
/// can open, or the first programs start without their standard input
/// and output, so the screen stays one there.
pub const QUIET_ARGS: &str = "quiet loglevel=3";

/// What every quiet start adds, with or without a serial port (M8.97):
/// `splash`, which has the desktop's start screen show (Plymouth, the
/// splash feature), and Plymouth told to leave a serial port alone, so
/// that port and CI's logs keep every line. A start without it, a retry,
/// a safe start or GRUB's menu entries showing every message, shows its
/// messages and no start screen.
pub const SPLASH_ARGS: &str = "splash plymouth.ignore-serial-consoles";

/// Whether `cmdline` names the screen as a console, which only
/// [`slot_cfg`] may do.
pub fn names_a_screen_console(cmdline: &str) -> bool {
    cmdline.split_whitespace().any(|word| {
        word.strip_prefix("console=")
            .and_then(|rest| rest.split(',').next())
            .is_some_and(is_screen)
    })
}

/// Whether the terminal `name` (`tty0`, `ttyS0`) is the screen: a virtual
/// terminal, `ttyN`.
pub fn is_screen(name: &str) -> bool {
    name.strip_prefix("tty")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// The port and speed of a serial console word (`console=ttyS0,115200n8`
/// gives 0 and 115200), as GRUB's `serial --unit` and `--speed` take them.
fn serial_console(word: &str) -> Option<(u32, Option<u32>)> {
    let device = word.strip_prefix("console=ttyS")?;
    let (unit, options) = device.split_once(',').unwrap_or((device, ""));
    let unit = unit.parse().ok()?;
    let digits: String = options.chars().take_while(char::is_ascii_digit).collect();
    Some((unit, digits.parse().ok()))
}

/// GRUB's config: picks a slot as described at the top of this module and
/// starts it as the slot's own [`SLOT_CFG`] says. A slot built before
/// M6.17 has none, and is started as [`slot_cfg`] says for these
/// arguments, as every slot was before.
pub fn grub_cfg(kernel: &str, modules: &str, cmdline: &str, microcode: &[&str]) -> String {
    let mut cfg = String::from(
        r#"# Edel OS A/B boot, written by `edel image build`. GRUB starts the
# first slot in ORDER that is OK and has tries left, and counts the try;
# `edel boot mark-good` resets the count once the system is up.

# The serial port only where there is one, as on most laptops there is
# none (see slot_cfg).
FIND_SERIALset timeout_style=hidden
set timeout=1

# The slots are on the same disk as this partition.
regexp --set=1:disk '^(.*),' "$root"
export disk

set ORDER="A B"
set A_OK=0
set A_TRY=0
set B_OK=0
set B_TRY=0
set USB=0
load_env -f "$prefix/GRUBENV" ORDER A_OK A_TRY B_OK B_TRY USB

# On a USB disk the computer's own disks wait until the desktop is up.
set edel_disks=""
if [ "$USB" = "1" ]; then set edel_disks="OWN_DISKS_LATER"; fi
export edel_disks

# A start with no slot left with a try is a safe one (M7.1): the slot's
# command line gets edel.safe, and the developer layer stays off.
set edel_safe=""
export edel_safe

set slot=""
for s in $ORDER; do
	if [ -z "$slot" ]; then
		set ok=0
		set try=""
		if [ "$s" = "A" ]; then set ok="$A_OK"; set try="$A_TRY"; fi
		if [ "$s" = "B" ]; then set ok="$B_OK"; set try="$B_TRY"; fi
		set next=""
		if [ "$ok" = "1" ]; then
"#,
    );
    for tried in 0..TRIES {
        cfg += &format!(
            "\t\t\tif [ \"$try\" = \"{tried}\" ]; then set next=\"{}\"; fi\n",
            tried + 1
        );
    }
    cfg += r#"		fi
		if [ -n "$next" ]; then
			set slot="$s"
			if [ "$s" = "A" ]; then set A_TRY="$next"; fi
			if [ "$s" = "B" ]; then set B_TRY="$next"; fi
		fi
	fi
done
if [ -z "$slot" ]; then
	# Every slot used its tries. Starting something beats stopping here:
	# a slot that is OK first, then the first in ORDER.
	for s in $ORDER; do
		if [ -z "$slot" ]; then
			if [ "$s" = "A" ]; then if [ "$A_OK" = "1" ]; then set slot="A"; fi; fi
			if [ "$s" = "B" ]; then if [ "$B_OK" = "1" ]; then set slot="B"; fi; fi
		fi
	done
	for s in $ORDER; do
		if [ -z "$slot" ]; then set slot="$s"; fi
	done
	if [ -z "$slot" ]; then set slot="A"; fi
	set edel_safe="SAFE_ARG"
	echo "Edel OS: no slot has tries left; starting slot $slot anyway, safely"
fi
save_env -f "$prefix/GRUBENV" A_TRY B_TRY

# A slot's first try starts quietly: the screen shows no text from here
# until the login appears. With a serial port the slot's lines leave the
# screen out of the kernel's consoles, and the port gets every line
# (edel_quiet=serial); without one the screen stays the kernel's console,
# told to print only what stops a start (edel_quiet=screen). A retry, a
# safe start and the menu's "showing every message" entries (Esc at power
# on) show every line, so a start that goes wrong explains itself.
set edel_quiet=""
if [ -z "$edel_safe" ]; then
	if [ "$slot" = "A" ]; then if [ "$A_TRY" = "1" ]; then set edel_quiet=screen; fi; fi
	if [ "$slot" = "B" ]; then if [ "$B_TRY" = "1" ]; then set edel_quiet=screen; fi; fi
fi
FIND_GRAPHICSif [ -n "$edel_quiet" ]; then
	# Only the serial port, where there is one, hears which slot starts;
	# then the screen is wiped of GRUB's greeting, which it prints before
	# it reads this file, and of any error above (without a serial port,
	# the serial lines').
	if terminal_output serial; then
		set edel_quiet=serial
		echo "Edel OS: starting slot $slot (A ok=$A_OK try=$A_TRY, B ok=$B_OK try=$B_TRY)"
		terminal_output console serial
	fi
	clear
else
	echo "Edel OS: starting slot $slot (A ok=$A_OK try=$A_TRY, B ok=$B_OK try=$B_TRY)"
fi
export edel_quiet

# Menu entries by number: GRUB 2.12 ignores an entry id in fallback. If the
# slot's kernel cannot even be loaded, the other slot starts right away,
# but only when it is OK: a switched-off slot may be half written.
if [ "$slot" = "B" ]; then
	set default=1
	if [ "$A_OK" = "1" ]; then set fallback=0; fi
else
	set default=0
	if [ "$B_OK" = "1" ]; then set fallback=1; fi
fi
"#;
    let mut cfg = cfg
        .replace("FIND_SERIAL", FIND_SERIAL)
        .replace("FIND_GRAPHICS", FIND_GRAPHICS)
        .replace("SAFE_ARG", SAFE_ARG)
        .replace("OWN_DISKS_LATER", &own_disks_later())
        .replace("GRUBENV", places::GRUBENV);
    let own = format!("{}/{SLOT_CFG}", places::SLOT_BOOT_DIR);
    let before: String = slot_cfg(kernel, modules, cmdline, microcode)
        .lines()
        .map(|line| format!("\t\t{line}\n"))
        .collect();
    // The entries by number, the slots first, as `default` and `fallback`
    // count them; then each slot again, showing every message.
    for (every, (name, partition)) in [false, true]
        .into_iter()
        .flat_map(|every| SLOTS.map(|slot| (every, slot)))
    {
        let (title, quiet) = if every {
            (", showing every message", "\tset edel_quiet=\"\"\n")
        } else {
            ("", "")
        };
        cfg += &format!(
            r#"
menuentry "Edel OS, slot {name}{title}" {{
{quiet}	set root="$disk,gpt{partition}"
	set partuuid=""
	probe --set=partuuid --part-uuid "($disk,gpt{partition})"
	if [ -f {own} ]; then
		source {own}
	else
{before}	fi
}}
"#
        );
    }
    cfg
}

/// The modules of the ISO's own GRUB (M8.95): the disk's, which its
/// `grub.cfg` uses too, and what finds the ISO and reads it.
pub const ISO_GRUB_MODULES: &[&str] = &["iso9660", "search", "search_label"];

/// The size of the ISO's own EFI system partition (M8.95), which holds
/// only GRUB, as the ISO holds its config and the kernel.
pub const ISO_ESP_MIB: u64 = 8;

/// The label of the ISO's EFI system partition (M8.95), never the disk's
/// [`ESP_LABEL`], so nothing that looks for a disk's takes the ISO's.
pub const ISO_ESP_LABEL: &str = "EDEL-ISO";

/// Where the ISO keeps its `grub.cfg` (M8.95): `/boot/grub`, where
/// Ventoy reads a Linux ISO's `initrd` lines to add its own start files
/// in front of them; under the ESP's folder it found none, so its hook
/// never ran and the ISO was not found (tried 2026-12-22).
pub const ISO_GRUB_PREFIX: &str = "/boot/grub";

/// The config the ISO's GRUB has built in (M8.95): it finds the ISO by its
/// volume label, wherever it is (a DVD, a stick, a file on a Ventoy stick),
/// and reads [`iso_cfg`] from it.
pub fn iso_early_cfg() -> String {
    format!(
        "search --no-floppy --set=root --label {label}\nset prefix=($root){prefix}\nconfigfile $prefix/{cfg}\n",
        label = places::ISO_LABEL,
        prefix = ISO_GRUB_PREFIX,
        cfg = places::GRUB_CFG,
    )
}

/// The ISO's `grub.cfg` (M8.95): one system, so no slots, tries or GRUB
/// environment block; it starts quietly as a slot's first try does
/// ([`grub_cfg`]), and its second entry shows every message. The kernel
/// is told the ISO's label as its root and [`places::ISO_ARG`], with
/// which the initramfs opens slot A's image file on it.
pub fn iso_cfg(kernel: &str, modules: &str, cmdline: &str, microcode: &[&str]) -> String {
    let root = format!("root=LABEL={} {}", places::ISO_LABEL, places::ISO_ARG);
    let start: String = start_cfg(&root, kernel, modules, cmdline, microcode)
        .lines()
        .map(|line| format!("\t{line}\n"))
        .collect();
    format!(
        r#"# Edel OS started from its ISO (M8.95), written by `edel image build`.
{FIND_SERIAL}set timeout_style=hidden
set timeout=1
set edel_safe=""
export edel_safe
set edel_quiet=screen
{FIND_GRAPHICS}if terminal_output serial; then
	set edel_quiet=serial
	echo "Edel OS: starting from the ISO"
	terminal_output console serial
fi
clear
export edel_quiet

menuentry "Edel OS" {{
{start}}}

menuentry "Edel OS, showing every message" {{
	set edel_quiet=""
{start}}}
"#
    )
}

/// The word GRUB adds to the command line when no slot has a try left
/// (M7.1): `edel boot mount-data` then holds developer mode's layer back.
/// `grub.cfg` writes it in its own words, which a test holds to this.
pub const SAFE_ARG: &str = "edel.safe";

/// The drivers of a machine's own SATA disks, which a start from a USB
/// disk needs none of. Every driver the kernel loads after them waits
/// until each of their disks has answered (`async_synchronize_full` in
/// `do_init_module`), the graphics card's too, and udev waits for a disk's
/// reads: a broken disk in Alimardon's family PC kept a stick's start
/// picture still for half a minute and more (2027-01-02). So they are
/// loaded once the desktop is up ([`load_own_disks`]).
pub const OWN_DISKS: [&str; 2] = ["ahci", "ata_piix"];

/// The words that keep [`OWN_DISKS`] from loading by themselves, in the
/// initramfs and the system alike: kmod reads them on the kernel's command
/// line, and loads a driver asked for by its name all the same. GRUB adds
/// them where the disk it starts from was on USB last time (`USB` in its
/// environment block).
pub fn own_disks_later() -> String {
    format!("modprobe.blacklist={}", OWN_DISKS.join(","))
}

/// `edel boot own-disks`: loads the drivers a start from a stick left for
/// later, and returns when the disks have answered; nothing to do on any
/// other start.
pub fn load_own_disks() {
    let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
    if cmdline.split_whitespace().any(|w| w == own_disks_later()) {
        let _ = std::process::Command::new("modprobe")
            .arg("-a")
            .args(OWN_DISKS)
            .status();
        let _ = edel::base::wait_for_device_events().status();
    }
}

/// GRUB's environment block for a new disk, on USB or not: slot A boots, slot B is empty.
pub fn initial_grubenv(usb: bool) -> String {
    Env::initial(usb)
        .render()
        .expect("the initial variables fit in the block")
}

/// Whether `cmdline` can go into the GRUB config as it is: printable ASCII
/// and nothing GRUB's script would expand or end early.
pub fn is_safe_cmdline(cmdline: &str) -> bool {
    cmdline
        .chars()
        .all(|c| (c.is_ascii_graphic() || c == ' ') && !"\"'\\$;{}#`".contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_iso_starts_its_one_system_by_its_label() {
        let cfg = iso_cfg(
            "lts",
            "ext4,overlay",
            "console=ttyS0,115200",
            &["intel-ucode.img"],
        );
        assert!(cfg.contains("root=LABEL=EDEL_LIVE edel.iso rootfstype=ext4"));
        assert!(!cfg.contains("PARTUUID"), "no partition to name");
        assert!(
            !cfg.contains("GRUBENV") && !cfg.contains("save_env"),
            "nothing to count"
        );
        assert!(cfg.contains("linux /boot/vmlinuz-lts "));
        assert!(cfg.contains("initrd /boot/intel-ucode.img /boot/initramfs-lts"));
        assert_eq!(cfg.matches("menuentry").count(), 2);
        // The second entry shows every message, as the disk's do.
        let every = cfg.find("showing every message").unwrap();
        assert!(cfg[every..].contains("set edel_quiet=\"\""));
        let early = iso_early_cfg();
        assert!(early.starts_with("search --no-floppy --set=root --label EDEL_LIVE\n"));
        assert!(early.contains(&format!("configfile $prefix/{}", places::GRUB_CFG)));
    }

    #[test]
    fn lays_out_the_disk_without_overlaps() {
        let layout = Layout {
            slot_mib: 1024,
            data_mib: 64,
        };
        assert_eq!(layout.esp_start_mib(), 1);
        assert_eq!(layout.slot_start_mib(0), 65);
        assert_eq!(layout.slot_start_mib(1), 1089);
        assert_eq!(layout.data_start_mib(), 2113);
    }

    #[test]
    fn writes_the_partition_table() {
        let script = Layout {
            slot_mib: 512,
            data_mib: 64,
        }
        .sfdisk_script();
        assert_eq!(
            script,
            "label: gpt\nunit: sectors\n\n\
             part1 : start=2048, size=131072, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EDEL-ESP\"\n\
             part2 : start=133120, size=1048576, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-a\"\n\
             part3 : start=1181696, size=1048576, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-b\"\n\
             part4 : start=2230272, size=131072, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-data\"\n"
        );
        // Some phone bootloaders break on GPT names over 24 characters.
        for line in script.lines().filter(|l| l.contains("name=")) {
            let name = line.rsplit("name=").next().unwrap().trim_matches('"');
            assert!(name.len() <= 24, "{name} is too long");
        }
    }

    #[test]
    fn a_disk_image_leaves_slot_b_for_its_first_boot() {
        let layout = Layout {
            slot_mib: 512,
            data_mib: 64,
        };
        assert_eq!(layout.image_data_start_mib(), 577);
        assert_eq!(layout.image_mib(), 642);
        assert_eq!(
            layout.image_sfdisk_script(),
            "label: gpt\nunit: sectors\n\n\
             part1 : start=2048, size=131072, type=C12A7328-F81F-11D2-BA4B-00A0C93EC93B, name=\"EDEL-ESP\"\n\
             part2 : start=133120, size=1048576, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-a\"\n\
             part4 : start=1181696, size=131072, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-data\"\n"
        );
        assert_eq!(
            slot_b_line(4_000_000, 1_048_576),
            "start=4000000, size=1048576, type=0FC63DAF-8483-4772-8E79-3D69D8477DE4, name=\"edel-b\"\n"
        );
    }

    #[test]
    fn a_start_with_no_try_left_is_safe() {
        let cfg = grub_cfg("virt", "ext4", "quiet", &[]);
        assert!(cfg.contains("set edel_safe=\"\"\nexport edel_safe\n"));
        assert!(cfg.contains(&format!("\tset edel_safe=\"{SAFE_ARG}\"\n")));
        let own = slot_cfg("virt", "ext4", "quiet", &[]);
        assert!(
            own.lines()
                .any(|l| l.starts_with("linux ") && l.ends_with(" quiet $edel_disks $edel_safe"))
        );
        let bare = slot_cfg("virt", "ext4", "", &[]);
        assert!(!bare.contains("  $edel_safe"), "{bare}");
    }

    #[test]
    fn only_a_slots_first_try_starts_quietly() {
        let cfg = grub_cfg("lts", "ext4", "console=ttyS0,115200", &[]);
        // Decided after the try is counted, and never on a safe start.
        let quiet = cfg
            .find("set edel_quiet=\"\"\nif [ -z \"$edel_safe\" ]; then")
            .unwrap();
        assert!(cfg.find("save_env -f").unwrap() < quiet);
        assert!(cfg[quiet..].contains(
            "\tif [ \"$slot\" = \"A\" ]; then if [ \"$A_TRY\" = \"1\" ]; then set edel_quiet=screen; fi; fi\n"
        ));
        // Where a serial port is, it hears which slot starts (CI times the
        // firmware by it) and the screen leaves the consoles; then the
        // screen is wiped.
        assert!(cfg.contains(
            "\tif terminal_output serial; then\n\t\tset edel_quiet=serial\n\t\techo \"Edel OS: starting slot $slot (A ok=$A_OK try=$A_TRY, B ok=$B_OK try=$B_TRY)\"\n\t\tterminal_output console serial\n\tfi\n\tclear\n"
        ));
        assert!(cfg.find("\tclear\n").unwrap() < cfg.find("export edel_quiet\n").unwrap());
        assert!(GRUB_MODULES.contains(&"normal"), "clear is normal's");
        let slot = slot_cfg("lts", "ext4", "console=ttyS0,115200", &[]);
        // A quiet start is quiet on the screen; with a serial port GRUB
        // found, the screen leaves the consoles instead.
        assert!(slot.contains(&format!(
            "fi\nset edel_screen=\"{SCREEN_CONSOLE}\"\n\
             if [ -n \"$edel_quiet\" ]; then set edel_screen=\"{SCREEN_CONSOLE} {QUIET_ARGS}\"; fi\n\
             if [ \"$edel_quiet\" = \"serial\" ]; then if [ -n \"$edel_console_0\" ]; then set edel_screen=\"\"; fi; fi\n\
             if [ -n \"$edel_quiet\" ]; then set edel_screen=\"$edel_screen {SPLASH_ARGS}\"; fi\n{}linux ",
            start_picture()
        )));
        // The screen comes before the image's own consoles, so the serial
        // port stays /dev/console.
        assert!(slot.contains(" $edel_screen $edel_console_0 $edel_disks $edel_safe\n"));
        // Without a serial console the screen always stays one.
        let screen_only = slot_cfg("lts", "ext4", "", &[]);
        assert!(!screen_only.contains("set edel_screen=\"\""));
    }

    #[test]
    fn a_quiet_start_shows_the_picture_before_the_kernel_is_read() {
        let lines = start_picture();
        assert!(lines.starts_with(&format!(
            "if [ -n \"$edel_quiet\" ]; then if [ -n \"$edel_graphics\" ]; then if [ -f {} ]; then\n",
            places::BOOT_PICTURE
        )));
        // The graphical screen stays GRUB's output: put back to the
        // console, GRUB wipes it before the kernel starts.
        assert!(!lines.contains("console"));
        for module in ["gfxterm", "gfxterm_background", "png"] {
            assert!(GRUB_MODULES.contains(&module));
        }
        // The disk's slots and the ISO alike.
        assert!(slot_cfg("lts", "ext4", "", &[]).contains(&format!("{lines}linux ")));
        assert!(iso_cfg("lts", "ext4", "", &[]).contains("background_image /boot/start.png"));
    }

    #[test]
    fn missing_hardware_is_looked_for_before_the_menu() {
        // A command that fails inside an entry has GRUB wait 10 s.
        for cfg in [
            grub_cfg("lts", "ext4", "console=ttyS0,115200", &[]),
            iso_cfg("lts", "ext4", "console=ttyS0,115200", &[]),
        ] {
            let (header, entries) = cfg.split_once("\nmenuentry ").unwrap();
            assert!(header.contains(FIND_SERIAL) && header.contains(FIND_GRAPHICS));
            let quiet = header.find("set edel_quiet=screen").unwrap();
            assert!(quiet < header.find(FIND_GRAPHICS).unwrap());
            for line in entries.lines().filter(|l| l.contains("serial --unit")) {
                assert!(
                    line.trim_start()
                        .starts_with("if [ \"$edel_serial\" != \"none\" ]; then "),
                    "{line}"
                );
            }
            for line in entries.lines().filter(|l| l.contains("terminal_output")) {
                assert!(line.contains("gfxterm"), "{line}");
            }
        }
    }

    #[test]
    fn the_menu_offers_each_slot_showing_every_message() {
        let cfg = grub_cfg("lts", "ext4", "", &[]);
        let titles: Vec<&str> = cfg
            .lines()
            .filter_map(|l| l.strip_prefix("menuentry \""))
            .collect();
        // By number: default and fallback count only the first two.
        assert_eq!(
            titles,
            [
                "Edel OS, slot A\" {",
                "Edel OS, slot B\" {",
                "Edel OS, slot A, showing every message\" {",
                "Edel OS, slot B, showing every message\" {",
            ]
        );
        assert_eq!(
            cfg.matches("showing every message\" {\n\tset edel_quiet=\"\"\n\tset root=")
                .count(),
            2
        );
    }

    #[test]
    fn knows_a_screen_console() {
        assert!(names_a_screen_console("console=tty0 console=ttyS0,115200"));
        assert!(names_a_screen_console("quiet console=tty1"));
        assert!(!names_a_screen_console("console=ttyS0,115200"));
        assert!(!names_a_screen_console("console=ttyAMA0 video=Virtual-2:e"));
        assert!(!names_a_screen_console(""));
    }

    #[test]
    fn grub_counts_every_try() {
        let cfg = grub_cfg("virt", "ext4,overlay", "console=ttyS0", &[]);
        for (tried, next) in [(0, 1), (1, 2), (2, 3)] {
            assert!(cfg.contains(&format!(
                "if [ \"$try\" = \"{tried}\" ]; then set next=\"{next}\"; fi"
            )));
        }
        assert!(!cfg.contains("\"$try\" = \"3\""));
        assert!(cfg.contains("save_env -f \"$prefix/grubenv\" A_TRY B_TRY"));
        // GRUB falls back only to a slot that is OK, and when every slot
        // used its tries it starts one that is OK first.
        assert!(cfg.contains("if [ \"$A_OK\" = \"1\" ]; then set fallback=0; fi"));
        assert!(cfg.contains("if [ \"$B_OK\" = \"1\" ]; then set fallback=1; fi"));
        assert!(cfg.contains(
            "if [ \"$s\" = \"A\" ]; then if [ \"$A_OK\" = \"1\" ]; then set slot=\"A\"; fi; fi"
        ));
    }

    #[test]
    fn grub_boots_each_slot_by_its_own_partition() {
        let cfg = grub_cfg("virt", "ext4,overlay", "console=ttyS0", &[]);
        assert!(cfg.contains("menuentry \"Edel OS, slot B\" {"));
        // The partition's GPT id, never the file system's UUID, which a
        // slot keeps from the image it was written from (M1.12).
        assert!(cfg.contains("probe --set=partuuid --part-uuid \"($disk,gpt3)\""));
        assert!(!cfg.contains("UUID=$uuid"));
        assert!(cfg.contains(
            "linux /boot/vmlinuz-virt root=PARTUUID=$partuuid rootfstype=ext4 panic=10 modules=ext4,overlay i6300esb."
        ));
        assert!(cfg.contains(
            " sp5100_tco.heartbeat=15 softlockup_panic=1 nmi_watchdog=panic $edel_screen $edel_console_0 $edel_disks $edel_safe\n"
        ));
        assert!(cfg.contains("initrd /boot/initramfs-virt\n"));
        let laptop = grub_cfg("lts", "ext4", "", MICROCODE);
        assert!(
            laptop
                .contains("initrd /boot/intel-ucode.img /boot/amd-ucode.img /boot/initramfs-lts\n")
        );
    }

    #[test]
    fn each_slot_starts_by_its_own_lines() {
        // GRUB reads how to start a slot from the slot (M6.17), so an
        // update's new kernel or command line holds on its first boot.
        let cfg = grub_cfg("virt", "ext4,overlay", "console=ttyS0", &[]);
        let own = "/usr/lib/edel/boot/slot.cfg";
        // Four entries: each slot, quiet or showing every message.
        assert_eq!(cfg.matches(&format!("if [ -f {own} ]; then")).count(), 4);
        assert_eq!(cfg.matches(&format!("source {own}\n")).count(), 4);
        // A slot from before has no slot.cfg and starts as before.
        assert!(cfg.contains("\telse\n\t\tset edel_console_0=\"\"\n"));
        assert!(cfg.contains("\n\t\tlinux /boot/vmlinuz-virt root=PARTUUID=$partuuid "));
        let slot = slot_cfg("lts", "ext4", "console=ttyS0", &["intel-ucode.img"]);
        assert_eq!(
            slot,
            format!(
                "set edel_console_0=\"\"\nif [ \"$edel_serial\" != \"none\" ]; then if serial --unit=0; then set edel_console_0=\"console=ttyS0\"; fi; fi\nset edel_screen=\"console=tty0\"\nif [ -n \"$edel_quiet\" ]; then set edel_screen=\"console=tty0 quiet loglevel=3\"; fi\nif [ \"$edel_quiet\" = \"serial\" ]; then if [ -n \"$edel_console_0\" ]; then set edel_screen=\"\"; fi; fi\nif [ -n \"$edel_quiet\" ]; then set edel_screen=\"$edel_screen splash plymouth.ignore-serial-consoles\"; fi\n{picture}linux /boot/vmlinuz-lts root=PARTUUID=$partuuid rootfstype=ext4 panic=10 modules=ext4 {WATCHDOG_ARGS} $edel_screen $edel_console_0 $edel_disks $edel_safe\ninitrd /boot/intel-ucode.img /boot/initramfs-lts\n",
                picture = start_picture()
            )
        );
        assert!(GRUB_MODULES.contains(&"configfile"), "source needs it");
    }

    #[test]
    fn a_serial_console_is_named_only_where_grub_finds_the_port() {
        let slot = slot_cfg("lts", "ext4", "console=ttyS0,115200", &[]);
        assert!(slot.starts_with(
            "set edel_console_0=\"\"\nif [ \"$edel_serial\" != \"none\" ]; then if serial --unit=0 --speed=115200; then set edel_console_0=\"console=ttyS0,115200\"; fi; fi\nset edel_screen="
        ));
        assert!(slot.contains(" $edel_screen $edel_console_0 $edel_disks $edel_safe\n"));
        assert_eq!(serial_console("console=ttyS1"), Some((1, None)));
        assert_eq!(
            serial_console("console=ttyS0,9600n8"),
            Some((0, Some(9600)))
        );
        assert_eq!(serial_console("console=tty0"), None);
        assert_eq!(serial_console("console=ttySAC0"), None);
        // GRUB itself uses the port only where there is one.
        let cfg = grub_cfg("lts", "ext4", "console=ttyS0", &[]);
        assert!(cfg.contains(
            "if serial --unit=0 --speed=115200; then\n\tset edel_serial=found\n\tterminal_input console serial\n"
        ));
    }

    #[test]
    fn knows_the_efi_file_names() {
        assert_eq!(efi_target("x86_64").unwrap(), ("x86_64-efi", "BOOTX64.EFI"));
        assert!(efi_target("riscv64").is_err());
    }

    #[test]
    fn accepts_only_plain_kernel_arguments() {
        assert!(is_safe_cmdline(
            "console=ttyS0 modules=ext4,virtio_blk quiet"
        ));
        assert!(is_safe_cmdline(""));
        assert!(!is_safe_cmdline("init=$x"));
        assert!(!is_safe_cmdline("a\" b"));
        assert!(!is_safe_cmdline("a\nb"));
        assert!(!is_safe_cmdline("a; reboot"));
    }
}

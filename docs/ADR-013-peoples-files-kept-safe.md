# ADR-013: People's files kept safe: checksums, history and a backup disk

**Status:** Proposed
**Date:** 2026-12-19, amended the same day (ext4 stays the default, btrfs a switch at install, Alimardon's choice)
**Deciders:** Alimardon
**Related:** ADR-006 (the data partition outlives every update), ADR-007 (snapshots rejected for the system, kept for data here), ADR-011 (backups between paired devices, section 9), M8.2 (the encrypted data partition), M7.10h (your devices back each other up), M11.9 (ZFS for data disks; one line amended here), [design principles](DESIGN-PRINCIPLES.md), [roadmap](ROADMAP.md)

## Context

The system already never leaves anyone with a broken machine: two slots, a guard that falls back, a data partition (`/data`) that updates, rollbacks and a factory reset of the system never touch (ADR-006), encrypted on desktops and laptops (M8.2). The partition is made by itself at first boot, so nobody partitions anything.

For a person's own files the design stops there. `/data` is plain ext4: a file deleted or overwritten by mistake is gone, a bit that rots on an old disk is read back wrong without a word, and a dead disk takes everything, because backup is a later step (M7.10h, after the first public release, and only to a paired device). The review of 2026-12-19 against an ideal system put it plainly: "People forgive a system that rolls back. They do not forgive lost photos." It also noted that the data partition's format is the hardest thing to change once people have installed, so it must be chosen before the first public release, not at M11.9.

On 2026-12-19 Alimardon asked about "making a home folder ... safe", "risk-free and easy to use for new users", "so that personal things ... can be safe", and gave the go to plan and build backup and protection against silent damage.

## Decision

### 1. A switch at install puts `/data` on btrfs

**Default decision (2026-12-19):** after M8.80's numbers, Alimardon chose to keep ext4 as the default for now and to offer btrfs as a switch at install, "just in case if people want it, or maybe we can keep it as a default later", to stay "flexible, modular, extensible". So images and installs keep ext4 unless the person turns on **Protect your files** on the installer page (`edel install --protect-files`); everything below in this ADR applies to such a protected install, and an ext4 machine keeps working as today, with no history, no damage check and no backup disk. Flipping the default later is one line, `edel::install::PROTECTS_FILES_BY_DEFAULT`, which `datafs::DEFAULT` reads, and needs Alimardon's word.

With the switch on, the install formats the data partition as btrfs (in the kernel, packaged in Alpine's main as `btrfs-progs`, 1.6 MB installed), on top of LUKS2 where M8.2 encrypts. It gives, with no service of its own: a checksum on every block of data and metadata, so damage reads as an error instead of wrong bytes; metadata stored twice on one disk, so the filesystem's own structure heals itself; snapshots that cost nothing until files change; and `btrfs send`, which copies only what changed since the last snapshot. Only `/data` changes; the slots stay ext4 (the "Slot filesystem" default) and snapshots of the system stay rejected (ADR-007, option B).

M8.80 measured it, ext4 against btrfs on the same CI machine ([the spike](SPIKE-data-filesystem.md)): only btrfs reported a flipped byte, reading was as fast or faster, writing within 3.1 percent, and filling a disk to its last byte 24 percent slower, with 8 percent less room on a 4 GiB disk. The gates were: btrfs is taken only if it passes every gate: it detects a flipped byte that ext4 returns silently; idle memory, boot time, the first boot's grow and the desktop tests stay inside `ci/budgets.toml`; and writing and reading many small files and one large one is not visibly slower. If a gate fails, `/data` stays ext4, history (section 2) and damage checks (section 3) are dropped from the plan, and the backup disk (section 4) is built on plain file copies; the roadmap and this ADR are changed in M8.80's own PR.

Disks with ext4, the default and every disk installed before, keep working: `/data` is mounted by the type the disk reports, and readers are lenient (ADR-008). Nothing converts a disk in place, because a failed conversion could lose the files this ADR exists to protect (Reliable); no public release has shipped, so only preview disks stay on ext4.

Checksums and copy-on-write go together on btrfs: a file with copy-on-write off has no checksums either. M8.81 may turn it off only for the add-ons' `.ext4` images, if M8.80 measures a need, because those are signed and checked when mounted.

A factory reset (M8.38) deletes every snapshot and subvolume first: a sold machine keeps none of the previous owner's history.

### 2. History: every hour, kept like a calendar

People's homes live in one subvolume, `/data/home`, which `/home` is already bound to (M1.3). `edel backup` snapshots it read-only, at each start, every hour from the existing hourly periodic job (no new service: busybox's crond, which the updates feature owns, also runs on a protected install, whatever `updates.automatic` says), and before every `edel settings apply` (updates never touch `/data`, ADR-006). It keeps one an hour for a day, one a day for a month and one a week for six months, and the last one sent to each backup disk, so the next send stays incremental; before each snapshot it drops the oldest until free space is above a fixed share of the disk, so history never fills a disk. There is no setting to turn it off: it costs nothing until files change (Versatile through presets, not options). Two defaults came with M8.82 (2026-12-20), for Alimardon to overrule: `services.updates = false` stops the hourly point too, as crond is the updates feature's (the start's and the apply's points stay); and a protected machine with automatic updates off runs `edel-update` hourly as well, which then only follows the languages' translations.

A person gets a file or a folder back from any point in Settings, or with `edel backup restore PATH --from TIME`, which copies it back beside the current one, never over it, running as the person who asks and never as root. `edel backup forget PATH` takes a file out of history for good, for something deleted to be rid of it. Homes are `0700` and snapshots keep that, so nobody reads another person's history.

### 3. A backup disk: plug it in, and it is up to date

Settings' Backup page offers any removable disk plugged in, never the system disk or a mounted one, by name and size. Choosing one says in one sentence that the disk will be erased, asks for a passphrase to write down, and makes it LUKS2 and btrfs (cryptsetup is already in the base), with a second key slot holding a random key kept on the encrypted data partition, so the disk opens by itself on this machine and the passphrase is needed only on another one. From then on, whenever that disk is plugged in and once a day while it stays plugged in (checked by the hourly job, so a machine that was off catches up), the newest snapshot is sent to it with `btrfs send`, incrementally after the first, beside the machine's settings file from `edel settings export` and its accounts with their numeric ids and the keys that open the passwords their apps saved (only inside the encrypted disk), so the disk alone can rebuild the machine on a fresh install (ADR-006's one settings file). A snapshot half received when the disk was pulled is deleted before the next send. The disk keeps the same calendar as section 2, longer where it has room. The chosen disk is one key in the settings file, so Settings, `edel` and the file name it the same way (ADR-008).

A fresh install, or the welcome (M6.12), restores from such a disk: accounts with the same ids, then homes, then settings. The restored computer goes on with that disk, sending only what changed since (2026-12-22): losing the backups is the last thing people expect after a restore. A disk serves one computer, the last that took it. If the old computer still exists and meets the disk, it is told and writes nothing, as two computers sending in turn would let go of each other's points; only an Edel OS from before this rule does not check.

### 4. Damage is found, said once, and healed from the backup

Once a month, checked by the hourly job and on mains power only, `edel backup check` runs `btrfs scrub` with a speed limit (idle I/O priority is ignored by the schedulers most SSDs use), stopping on battery and before a sleep, and going on later. Metadata damage heals itself from its second copy. Damaged file data cannot heal on one disk: only when some is found does the check read the files, to know which. `edel status`, which everyone reads, says how many; the names are their owner's alone, in `edel backup list`, in Settings and in one notification. The next send heals each damaged file from the backup disk before it takes its point, when the disk holds the same version of it (same size and time, equal wherever the damaged one still reads, unchanged since that point), and never brings back an older version unasked. A send stops at a damaged block, so a send that fails that way finds the file and tells its owner. A file a program keeps without checksums (`chattr +C`, as some databases and disk images) cannot be checked. Storing data twice on one disk would halve the space, so it is not offered.

### 5. Backups to another device come later, on the same snapshots

M7.10h (a paired device keeps the backup) stays after the first public release. It sends the same snapshots; the stream is encrypted to the keeper with the devices' own keys (ADR-011), so the keeper holds only bytes it cannot read. Nothing here blocks it.

## Options Considered

| Option | Verdict |
|---|---|
| A. btrfs for `/data`, snapshots, scrub, `btrfs send` to a LUKS2 disk | **Recommended**, gated by M8.80: one reused filesystem gives checksums, history and incremental backup, 1.6 MB of tools, no service |
| B. ext4 with restic for backups | Rejected: restic is 56.6 MB installed (Alpine v3.25), about a fifth of today's whole server root, and ext4 still returns damaged data silently and has no history |
| C. ext4 under dm-integrity (LUKS2 with `--integrity`) | Rejected: it detects damage but gives no history and no backup, needs its own journal that slows every write, and cannot be added to an existing LUKS2 partition |
| D. ZFS for `/data` | Rejected for the default: its licence keeps it out of the kernel, so its module is rebuilt for every kernel and a failed rebuild stops the boot (Reliable), and its cache wants memory our budgets do not have. M11.9 still reviews it as an add-on for many-disk servers |
| E. bcachefs | Rejected: it is no longer maintained in the mainline kernel (externally maintained from 6.17, as far as I know) |
| F. Snapshots of the whole system too | Rejected again: the slots already give atomic updates and rollback (ADR-007, option B) |
| G. A cloud backup service | Not built: no account and no server of ours (ADR-011, option C stays rejected); a disk or a paired device first |

Deliberately not built: data stored twice on one disk, a scheduler of our own, a backup app, a setting to turn history off, converting old ext4 disks in place.

## Consequences

- **Easier:** a deleted or overwritten file comes back in two clicks; silent damage is named instead of spreading into backups; a new or repaired machine is rebuilt from one disk with settings and files.
- **Harder:** one more filesystem to know (btrfs's full-disk behaviour, which section 2's space rule and M8.80's fill test watch); the add-ons' `.ext4` images on `/data` are files that change in place, which M8.81 measures with and without copy-on-write.
- **Revisit:** btrfs if M8.80 fails a gate (then section 1's fallback); the calendar's lengths after people use it; ZFS for many-disk servers at M11.9; whether M7.20's copies of an app's data before its update can come from history instead, so one mechanism owns earlier versions of a person's data.
- **Cost:** six steps (M8.80 to M8.85), each one PR of a few hundred lines; `btrfs-progs` and `lzo`, about 1.9 MB in the base.
- **Amends M11.9:** the review of ZFS "for data disks" becomes a review of ZFS as an add-on for servers with many disks; the default data filesystem is chosen here.

## Action Items

1. [ ] Measure ext4 against btrfs for `/data` and record the verdict (M8.80).
2. [x] `/data` on btrfs with Protect your files, with `/data/home` as its own subvolume (M8.81, 2026-12-20; the installer page's switch is M8.81b).
3. [x] History: snapshots, the calendar, `edel backup`, restore and forget (M8.82, 2026-12-20; crond runs on a protected install through the updates feature's `while_protected`, and the VM proof is install-test's protected disk, as images stay ext4).
4. [x] History and restore in Settings (M8.83, 2026-12-20; the page shows the free space history shares, not a size of its own, and the VM proof is desktop-test's case `history`, on a protected install made in the run).
5. [x] The backup disk, and restoring a machine from it (M8.84, 2026-12-22; `edel backup restore-machine`, offered by the Welcome, the console and the installer).
6. [x] The monthly damage check, healed from the backup disk (M8.85).

## Principles check

- **Reliable:** the first principle now covers people's files, not only the system: deleted files come back, damage is found, a dead disk is survived. Old disks are never converted, because a conversion is the one step here that could lose files.
- **Instant:** a snapshot takes milliseconds and the check runs speed-limited on mains power only; M8.80 blocks btrfs if it is more than 10 percent slower than ext4 or frames suffer while a snapshot, a send or a check runs.
- **Simple and modular:** one reused filesystem does checksums, history and backup; no service, no app, no scheduler of ours; `edel backup` and one Settings page own it all.
- **Efficient:** 1.9 MB of tools, against 56.6 MB for restic; snapshots cost only changed blocks.
- **Beautiful:** one page, one sentence per state.
- **Functional:** restore always copies beside, never over; a backup disk catches up after a machine was off or the disk was pulled.
- **Traded off:** no protection against one disk's damaged data until a backup disk exists (Efficient over storing everything twice); disks installed before this get none of it until reinstalled (Reliable over a conversion).

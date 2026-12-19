# ADR-013: People's files kept safe: checksums, history and a backup disk

**Status:** Proposed
**Date:** 2026-12-19
**Deciders:** Alimardon
**Related:** ADR-006 (the data partition outlives every update), ADR-007 (snapshots rejected for the system, kept for data here), ADR-011 (backups between paired devices, section 9), M8.2 (the encrypted data partition), M7.10h (your devices back each other up), M11.9 (ZFS for data disks; one line amended here), [design principles](DESIGN-PRINCIPLES.md), [roadmap](ROADMAP.md)

## Context

The system already never leaves anyone with a broken machine: two slots, a guard that falls back, a data partition (`/data`) that updates, rollbacks and a factory reset of the system never touch (ADR-006), encrypted on desktops and laptops (M8.2). The partition is made by itself at first boot, so nobody partitions anything.

For a person's own files the design stops there. `/data` is plain ext4: a file deleted or overwritten by mistake is gone, a bit that rots on an old disk is read back wrong without a word, and a dead disk takes everything, because backup is a later step (M7.10h, after the first public release, and only to a paired device). The review of 2026-12-19 against an ideal system put it plainly: "People forgive a system that rolls back. They do not forgive lost photos." It also noted that the data partition's format is the hardest thing to change once people have installed, so it must be chosen before the first public release, not at M11.9.

On 2026-12-19 Alimardon asked about "making a home folder ... safe", "risk-free and easy to use for new users", "so that personal things ... can be safe", and gave the go to plan and build backup and protection against silent damage.

## Decision

### 1. `/data` becomes btrfs, if the measurement agrees

New installs and new images format the data partition as btrfs (in the kernel, packaged in Alpine's main as `btrfs-progs`, 1.6 MB installed), on top of LUKS2 where M8.2 encrypts. It gives, with no service of its own: a checksum on every block of data and metadata, so damage reads as an error instead of wrong bytes; metadata stored twice on one disk, so the filesystem's own structure heals itself; snapshots that cost nothing until files change; and `btrfs send`, which copies only what changed since the last snapshot. Only `/data` changes; the slots stay ext4 (the "Slot filesystem" default) and snapshots of the system stay rejected (ADR-007, option B).

M8.80 decides this by measurement, ext4 against btrfs on the same CI machine. btrfs is taken only if it passes every gate: it detects a flipped byte that ext4 returns silently; idle memory, boot time, the first boot's grow and the desktop tests stay inside `ci/budgets.toml`; and writing and reading many small files and one large one is not visibly slower. If a gate fails, `/data` stays ext4, history (section 2) and damage checks (section 3) are dropped from the plan, and the backup disk (section 4) is built on plain file copies; the roadmap and this ADR are changed in M8.80's own PR.

Disks installed before this change keep ext4 and keep working: readers are lenient (ADR-008). `edel status` and Settings say these protections need a fresh install; nothing converts a disk in place, because a failed conversion could lose the files this ADR exists to protect (Reliable).

### 2. History: every hour, kept like a calendar

People's homes live in one subvolume, `/data/home`, which `/home` is already bound to (M1.3). `edel backup` snapshots it read-only, at each start, every hour from the existing hourly periodic job (no new service), and before every `edel update` and `edel settings apply`. It keeps one an hour for a day, one a day for a month and one a week for six months, and drops the oldest first whenever free space falls under a fixed share of the disk, so history never fills a disk. There is no setting to turn it off: it costs nothing until files change (Versatile through presets, not options).

A person gets a file or a folder back from any point in Settings, or with `edel backup restore PATH --from TIME`, which copies it back beside the current one, never over it. Snapshots keep each home's permissions, so nobody reads another person's history.

### 3. Damage is found, said once, and healed from the backup

Once a month, on mains power, `edel backup check` runs `btrfs scrub` at idle I/O priority. Metadata damage heals itself from its second copy. Damaged file data cannot heal on one disk: the check names each damaged file in `edel status`, in Settings, and in one notification, and restores it from the backup disk when one holds a good copy. Storing data twice on one disk would halve the space, so it is not offered.

### 4. A backup disk: plug it in, and it is up to date

Settings' Backup page offers any USB disk plugged in. Choosing one says in one sentence that the disk will be erased, asks for a passphrase to write down, and makes it LUKS2 and btrfs (cryptsetup is already in the base). From then on, whenever that disk is plugged in and once a day while it stays plugged in, the newest snapshot is sent to it with `btrfs send`, incrementally after the first, beside the machine's settings file from `edel settings export`, so the disk alone can rebuild the machine on a fresh install (ADR-006's one settings file). The disk keeps the same calendar as section 2, longer where it has room. The chosen disk is one key in the settings file, so Settings, `edel` and the file name it the same way (ADR-008).

A fresh install, or the welcome (M6.12), restores from such a disk: settings applied, homes received.

### 5. Backups to another device come later, on the same snapshots

M7.10h (a paired device keeps the backup) stays after the first public release. It sends the same snapshots; the stream is encrypted to the keeper with the devices' own keys (ADR-011), so the keeper holds only bytes it cannot read. Nothing here blocks it.

## Options Considered

| Option | Verdict |
|---|---|
| A. btrfs for `/data`, snapshots, scrub, `btrfs send` to a LUKS2 disk | **Recommended**, gated by M8.80: one reused filesystem gives checksums, history and incremental backup, 1.6 MB of tools, no service |
| B. ext4 with restic for backups | Rejected: restic is 56.6 MB installed (Alpine v3.25), about a fifth of today's whole server root, and ext4 still returns damaged data silently and has no history |
| C. ext4 under dm-integrity (LUKS2 with `--integrity`) | Rejected: it detects damage but gives no history and no backup, needs its own journal that slows every write, and cannot be added to an existing LUKS2 partition |
| D. ZFS for `/data` | Rejected for the default: its licence keeps it out of the kernel, so its module is rebuilt for every kernel and a failed rebuild stops the boot (Reliable), and its cache wants memory our budgets do not have. M11.9 still reviews it as an add-on for many-disk servers |
| E. bcachefs | Rejected: it left the mainline kernel in 6.17 |
| F. Snapshots of the whole system too | Rejected again: the slots already give atomic updates and rollback (ADR-007, option B) |
| G. A cloud backup service | Not built: no account and no server of ours (ADR-011, option C stays rejected); a disk or a paired device first |

Deliberately not built: data stored twice on one disk, a scheduler of our own, a backup app, a setting to turn history off, converting old ext4 disks in place.

## Consequences

- **Easier:** a deleted or overwritten file comes back in two clicks; silent damage is named instead of spreading into backups; a new or repaired machine is rebuilt from one disk with settings and files.
- **Harder:** one more filesystem to know (btrfs's full-disk behaviour, which section 2's space rule and M8.80's fill test watch); the add-ons' `.ext4` images on `/data` are files that change in place, which M8.81 measures with and without copy-on-write.
- **Revisit:** btrfs if M8.80 fails a gate (then section 1's fallback); the calendar's lengths after people use it; ZFS for many-disk servers at M11.9.
- **Cost:** six steps (M8.80 to M8.85), each one PR of a few hundred lines; `btrfs-progs` and `lzo`, about 1.9 MB in the base.
- **Amends M11.9:** the review of ZFS "for data disks" becomes a review of ZFS as an add-on for servers with many disks; the default data filesystem is chosen here.

## Action Items

1. [ ] Measure ext4 against btrfs for `/data` and record the verdict (M8.80).
2. [ ] `/data` on btrfs for new images and installs, with `/data/home` as its own subvolume (M8.81).
3. [ ] History: snapshots, the calendar, `edel backup` and restore (M8.82).
4. [ ] History and restore in Settings (M8.83).
5. [ ] The monthly damage check (M8.84).
6. [ ] The backup disk, and restoring a machine from it (M8.85).

## Principles check

- **Reliable:** the first principle now covers people's files, not only the system: deleted files come back, damage is found, a dead disk is survived. Old disks are never converted, because a conversion is the one step here that could lose files.
- **Instant:** a snapshot takes milliseconds and the check runs at idle priority on mains power only; M8.80 blocks btrfs if files open visibly slower.
- **Simple and modular:** one reused filesystem does checksums, history and backup; no service, no app, no scheduler of ours; `edel backup` and one Settings page own it all.
- **Efficient:** 1.9 MB of tools, against 56.6 MB for restic; snapshots cost only changed blocks.
- **Beautiful:** one page, one sentence per state.
- **Functional:** restore always copies beside, never over.
- **Traded off:** no protection against one disk's damaged data until a backup disk exists (Efficient over storing everything twice); disks installed before this get none of it until reinstalled (Reliable over a conversion).

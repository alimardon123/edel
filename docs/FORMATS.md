# File formats

**Date:** 2026-10-02

Every file format Edel OS owns has a top-level integer `format`, from 1. Writers and checkers are strict; readers on a machine are lenient, because an old slot reads files a newer release wrote and cannot be patched afterwards (ADR-008). This page grows with each format; the disk layout, which no format number can change on a machine already installed, is at the end.

## `release.toml` (format 1, M1.6)

The manifest of one release, published next to its images, with `release.toml.sig` beside it.

```toml
format = 1
version = "2026.10.1"
channel = "stable"
date = "2026-10-02T18:00:00Z"
expires = "2026-12-01"           # the last day it may be used, set when signed (M3.8)

[[images]]
name = "edel-x86_64"        # matches EDEL_IMAGE in the image's os-release
file = "edel-x86_64.ext4.gz"  # beside release.toml; .gz is decompressed on the way
sha256 = "..."                     # of the image as it lands in the slot
size = 187695104

[[downloads]]                      # every other file of the release (M8.10b)
file = "edel-x86_64.img.gz"        # beside release.toml
sha256 = "..."                     # of the file as downloaded
size = 402653184
```

- **Downloads:** `[[downloads]]`, from `edel release make --download FILE`, gives the sum of each file of the release that is not an update image or an add-on (the disks, the container image, the package lists), so the one signature covers every file people download ([download.md](download.md)). Machines never read it; a reader that does not know it skips it.

- **Signature:** `release.toml.sig` holds an ed25519 signature over the exact bytes of `release.toml`, as hex. Public keys are 32 bytes as hex in `*.pub` files; every image carries two of them in `/usr/share/edel/keys/`, so one key can replace the other without stranding a machine. `edel release keygen`, `make`, `sign` and `verify` handle them.
- **Where from:** `edel update` and `edel update --check` take a path, a `file://` URL or an http(s) URL; the signature makes plain http as safe as https. The image streams into the slot and is hashed on the way (M1.7).
- **Images are shrunk:** `edel image build` cuts the update image to its file system (`resize2fs -M`), so it fits any slot at least that big; the slot keeps it at that size, unchanged (M1.12). `size` is that shrunk size, so it is also the smallest slot the image needs.
- **What `edel update` refuses:** a list past its `expires` date (`refused: expired`), a list that names no channel or another channel than the machine's (`refused: channel`; the machine follows `updates.channel`, else its image's own channel, and `--channel NAME` takes another once; with no release named, `edel update` takes the machine's channel's own list, `stable`'s on the docs site and `preview`'s from the preview pre-release, M5.8c), a plain `http://` location without `--allow-http`, which only CI's local server needs (`refused: http`), a manifest no carried key signed (`refused: signature`), an image whose sha256 or size differs (`refused: sha256`), a release with no image named like this machine's `EDEL_IMAGE`, and a version older than the running `VERSION_ID` unless `--allow-downgrade` is given; the running version itself is no refusal: `edel update` says `Edel OS VERSION is up to date; nothing to install` and ends well (M8.15). Versions compare number by number (`2026.10.2` is newer than `2026.9.9`), and a test build comes before its release (`1-rc1` before `1`, `1-rc2` before `1-rc10`).
- **Expiry (M3.8):** `edel release sign --expires-in DAYS` writes `expires` before it signs, so the date is the signer's; released lists get 60 days (a default row). Older updaters ignore the field, so this was no format bump. Since M6.17 a list with no `expires` is refused as well (`refused: expired`), as one could be replayed for ever, and `sign` refuses to sign one without `--expires-in`.
- **Reading:** unknown fields are ignored; the signature still covers them. Only an unknown `format` is refused, naming the format.
- **The stepping-stone rule:** a breaking change publishes the new format under a new file name and keeps `release.toml` pointing at a release whose `edel` reads both formats. A machine two formats behind installs that stepping stone, then the newer release at its next check, with no extra command from the person (AerynOS users rerun theirs by hand).
- **Keys today:** until the first preview (M3.4) no image carries a real key. CI makes two throwaway keys on every run and bakes them into its test images with `edel image build --public-key`. The real key goes into the `EDEL_RELEASE_KEY` secret, which waits for Alimardon.

## `settings.toml` (format 1, M2.1)

The file that describes a whole machine, `/data/edel/settings.toml`; [settings.md](settings.md) lists every key. `edel::settings` in `crates/edel` is its one parser, for `edel` and for every later part.

| Reader | Unknown key | Value of the wrong kind or an unknown value | Newer `format` |
|---|---|---|---|
| `edel settings check`, the installer, CI | Refused, naming the key | Refused, listing the allowed values | Refused |
| On a machine: boot apply, compositor, shell-ui, Settings | Left out and reported | Left out, so the default is used, and reported | `settings.toml.v<N>` beside it is read for the reader's own format N; without it nothing is applied, and the reader says so |

- **Absent means default:** every key is optional, and a file holds only what a person chose (ADR-008). A file with no `format` is refused.
- **Keys not acted on yet** are parsed, so adding them later is not a format bump. `edel settings check` refuses them with "not supported yet"; the boot apply skips them and says so.
- **A key is never removed or renamed within a format.** `crates/edel/tests/keys.txt` lists every key, append only; a cargo test fails when the key table lacks one, and `ci/keys-check.sh` fails a change that deletes a line without bumping `FORMAT`. A dropped key stays parsed and is reported as no longer used; an unavoidable rename reads both names.
- **Names this release lacks** (a preset, profile, add-on or feature) are values like any other: the checker refuses them, a reader on a machine uses the default and reports it, and boot never fails over one.
- **Writers** (`edel settings set` and `reset` since M2.3, Settings later) edit the file in place with `toml_edit`, so comments, order and keys this slot does not know survive.

## Feature files (format 1) and image definitions (format 2), M4.0

`features/NAME.toml` and `images/*.toml` are described in [FEATURES.md](FEATURES.md). Both live in this repository, so a format bump converts every file in the same PR, and `edel image build` and `image check` refuse an unknown field or format. Feature files also ship in every image as `/usr/share/edel/features/NAME.toml`, and readers on a machine read those leniently: an unknown field is skipped and noted (`edel report` lists the notes), and a newer `format` is read for what it holds and noted.

## `loader.toml` (format 1, M1.8)

`format = 1` and `version`, a hash of the GRUB binary and `grub.cfg`. A `loader.toml` in another format counts as no version: the slot's loader is then not installed, and the partition's is replaced. Each slot carries one in `/usr/lib/edel/boot/` beside its loader, and the EFI system partition keeps the installed one in `/EFI/edel/`. Once a slot is confirmed, `edel boot mark-good` installs that slot's loader when the loader on the partition differs from it, hashing the GRUB binary and `grub.cfg` there rather than trusting the partition's `loader.toml`, so a loader changed or damaged there is put back (M8.88). The loader only picks a slot: how to start it, its kernel and command line, is the slot's own `slot.cfg` beside its loader, two lines GRUB reads from that slot (`linux` and `initrd`), so an update that changes them starts right the first time, under the loader before it (M6.17); a slot without one is started by the loader's own lines.

## The disk layout (M1.2, slot size M3.3b)

A machine's disk is GPT: partition 1 is the EFI system partition (64 MiB, label `EDEL-ESP`), 2 and 3 are slot A and slot B, and 4 is the data partition (label `edel-data`), which takes the rest. An update can replace everything inside a slot, but never the layout, so it is decided once:

- A disk `edel install` writes holds them in that order. The disk image people download, the stick and the VM disk, holds only partitions 1, 2 and 4, the data partition with 64 MiB of room past its files, so it fits small sticks (2026-12-10 and 2026-12-11, asked by Alimardon). Its first boot, in `edel boot mount-data`, makes slot B as big as slot A at the end of the disk, then grows the data partition up to it, so on a stick or VM disk partition 3 lies after partition 4; everything finds a partition by its number, never its place. A disk just the image's size starts and keeps files but has no slot B, so it cannot update: `edel status` says so, and `edel update` says to write Edel OS to a bigger stick or disk. Such a disk's data partition grows only on that first boot, so a VM disk is given its size before it first starts; the `.qcow2` already looks 32 GiB to its VM, which costs nothing to download.

- Every slot of an installed machine is 4096 MiB (`edel::install::SLOT_MIB`), whatever it was installed from, and the image's slots are too, because a VM runs from that disk as it is. A machine installed from the first preview must be able to take every later update.
- An update image is the slot's file system, made without a journal (a read-only root has nothing to replay, and Linux writes a journal's superblock at every mount, read-only ones too) and shrunk to its contents (`resize2fs -M`); `edel update` writes it into the other slot as it is, never grown and with its own file system UUID, so a slot's bytes stay those that were signed for its whole life. Since M8.88 the file system is followed by the slot's seal, one 4096-byte block of text (`edel-verity 1`, then `data_blocks=`, `hash_offset=` and `root_hash=` lines, padded with zeros), and then dm-verity's hash tree of the file system (SHA-256, 4096-byte blocks, no salt and no superblock, so a build makes the same bytes every time); the seal lies outside what the tree covers, as a file inside the slot cannot hold the hash of the slot itself. The initramfs opens the slot through it (`/dev/mapper/edel-root`), the kernel checks each block as it is read, and a slot whose seal is missing or does not match never starts. `edel-verity` in the `ab-boot` feature is the one owner of this format. The rest of the slot stays unused, as a read-only root needs no room. A release may grow until its files fill 4096 MiB, and no release may need more.
- GRUB finds a slot by its partition: `probe --part-uuid` gives the slot's GPT partition id, and the kernel gets `root=PARTUUID=...`. Alpine's initramfs would find that partition with nlplug-findfs, which reads every disk to do it, and hands the same text to busybox `mount`, which knows only `UUID=` and `LABEL=`, so the image builder gives `mkinitfs` Alpine's own `init` with our changes (`/usr/share/edel/initramfs-init`): nlplug-findfs only loads drivers, in the background, while the partition is looked for in the kernel's events, so a disk that does not answer cannot hold the start (2026-12-21), and `PARTUUID=` becomes the device whose kernel event carries it (M1.12). So two slots may hold the same file system, and nothing finds a root by its file system UUID. Before M1.12, GRUB passed `root=UUID=` and every write gave the slot a fresh UUID (`tune2fs -U random`); a machine's old boot loader, which an update replaces once the new slot is confirmed (M1.8), still starts a new slot, whose UUID differs from the other slot's unless both hold the same build.
- The image, a stick to try Edel OS and install it from, keeps 512 MiB slots so it fits small sticks (1536 MiB until 2026-12-10, 1024 MiB until 2026-12-11), as its root holds about 300 MiB with the desktop an add-on and CI keeps it under `headless_root_mib`; `edel install` copies its running slot into a 4096 MiB slot byte for byte and checks the copy against it (M1.12). (The laptop image, a text console with 1024 MiB slots, did this until 2026-10-06.)
- Changing the slot size later means moving every installed machine's data partition, so it waits for a format change of the disk itself, with a migration in `edel update`.

## The backup disk (M8.84, ADR-013)

A backup disk is a USB disk `edel backup disk make` erases. Its layout:

```
GPT, one partition "Edel OS backup"
  LUKS2: key slot 0 the passphrase, slot 1 /data/edel/backup-keys/UUID.key
    btrfs "Edel OS backup"
      edel-backup.toml        format = 1, machine, made (a point's name)
      points/NAME             read-only received snapshots of /data/home
      extras/NAME/settings.toml, accounts.toml   0600
```

`edel-backup.toml` has the format number and two texts: the machine's name and the point the disk was made with. `accounts.toml` holds, per person, `name`, `uid`, `gid`, the other group ids in `groups` and the password hash in `hash` (from `/etc/shadow`, `!` when locked); admin, shell and ssh keys stay in `settings.toml`. The key file is 64 random bytes, 0400, and never leaves the machine. The disk's key slot uses PBKDF2 with 1000 iterations, as a key file needs no slow hash.

`edel backup restore-machine DEVICE` reads such a disk on a protected machine nobody has an account on. The homes are received in `/data/home-restore/` and swapped with `/data/home` in one step; the settings wait in `/data/edel/settings-restored.toml` (0600) until `/etc/group`, `/etc/shadow` and last `/etc/passwd` hold the people. `[users]` keeps only the people in `accounts.toml`, never root. The next start finishes a cut restore, deletes `/data/home-restore/` with the old homes, and applies the settings.

## What `edel` prints for scripts (`--toml`, format 1, M8.91)

A script, a fleet tool or an agent asks a command for its state with `--toml` and gets TOML on standard output, with nothing else there; warnings go to standard error, and the exit status is one of [the commands page's](guide/commands.md#exit-statuses). The lines a command prints without it are for people: they are translated and may be reworded.

```sh
edel status --toml
```

- The first line is `format = 1`. A later release may add keys, so a reader skips the ones it does not know. A key that goes or changes its meaning raises the number.
- What a machine does not have, or you may not see, is absent, never an empty text.
- Words such as `up-to-date` are fixed and English. Only titles and summaries, which are for people, follow the machine's language or the feature's own words.
- `edel settings get --toml` prints settings in the settings file's own keys, and `edel report` writes a file of its own.

### `edel status --toml`

Everyone sees the keys down to `slower.item.now`. The rest are there for an administrator (`doas edel status --toml`). On a machine without slots, such as a container, an administrator gets the first part and the command ends with 1.

| Key | Means |
|---|---|
| `version` | The version running |
| `channel` | The channel this machine follows |
| `updates` | `up-to-date`, `available`, `restart-pending` or `not-checked` |
| `available` | The newer version, when `updates` is `available` |
| `checked` | The day of the last check, when `updates` is `up-to-date` |
| `data` | `encrypted`, `not-encrypted` or `no-data-partition` |
| `firewall` | `on`, `off` or `not-in-system` |
| `fixes_until` | The last day this version gets fixes |
| `slower.since` | The version before, when this one is clearly slower on this machine |
| `slower.item.measure` | `start-seconds`, `memory-mib` or `frame-p99-ms` |
| `slower.item.before` | The version before's median, in the unit `measure` names |
| `slower.item.now` | This version's median |
| `running` | The slot running, `A` or `B` |
| `order` | The slots in the order the next start tries them |
| `no_healthy_slot` | True when no slot had a start left and the machine kept an unhealthy one running |
| `fell_back` | True when the last update did not start and the machine went back |
| `developer_mode` | `off`, `on`, `held`, `on-after-restart`, `off-after-restart` or `reset-at-restart` |
| `effects` | The desktop's effect tier, while a session runs |
| `slot.name` | `A` or `B`; one `[[slot]]` each |
| `slot.ok` | Whether the slot has started well |
| `slot.tries` | The starts counted since it last did |
| `slot.device` | Its partition; absent when this disk has no room for it |
| `slot.version` | The version in it; absent when it is empty |

### `edel update --check --toml`

| Key | Means |
|---|---|
| `running` | The version running |
| `available` | The version the channel or the release named offers |
| `newer` | Whether `edel update` would install it |
| `held` | What `updates.version` holds this machine at, when it holds the release back |
| `released` | When it was released |
| `size` | The bytes it takes in a slot, when the release has this machine's image |

### `edel addon list --toml`

| Key | Means |
|---|---|
| `addon.name` | The name `addons.installed` takes; one `[[addon]]` each |
| `addon.state` | `off`, `chosen`, `pending`, `installed`, `built-in`, `leaving` or `failed` |
| `addon.summary` | What it is, for people |
| `addon.caution` | What to know before it is turned on, when it has such a line |

### `edel platform status --toml`

| Key | Means |
|---|---|
| `level` | The platform level; absent when this system promises none |
| `runtimes` | The Flatpak runtimes apps of the level run on |
| `part.name` | `kernel` or a package; one `[[part]]` each |
| `part.at_least` | The oldest version the level promises |
| `part.version` | The version here; absent when it is not on this system |

### `edel power profile --toml`

| Key | Means |
|---|---|
| `profile.now` | The power profile in use; absent on a computer without them |
| `profile.offered` | The profiles this computer has |
| `processor.hint` | The kernel's name for the processor's hint; absent on a computer without one |
| `processor.now` | Its value |
| `processor.offered` | The values it takes |

### `edel preset list --toml`

| Key | Means |
|---|---|
| `preset.name` | The name `layout.preset` takes; one `[[preset]]` each |
| `preset.title` | Its name for people |
| `preset.built_in` | False for one of your own |
| `preset.in_use` | True for one of them |
| `preset.base` | The built-in preset it lays out from |

### `edel theme list --toml`

| Key | Means |
|---|---|
| `theme.name` | The name `appearance.theme` takes; one `[[theme]]` each |
| `theme.title` | Its name for people |
| `theme.built_in` | False for one of your own |
| `theme.in_use` | True for one of them |

### `edel web-app list --toml`

| Key | Means |
|---|---|
| `web_app.id` | The app's id, as the launcher and its files have it; one `[[web_app]]` each |
| `web_app.name` | The name `edel web-app remove` takes |
| `web_app.url` | Its website |

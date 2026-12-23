# Spike: Edel OS on Debian

**Date:** 2026-12-22
**Asked by:** Alimardon, who chose Alpine because it was light, small and fast, and asked on 2026-12-22 whether Debian or Ubuntu would serve better, as most ready-made programs are built for those. They said "you can test it" to a short, limited comparison before the first public release.

## Verdict

**Stay on Alpine, and bring the glibc files (M10.23) forward.** A switch is possible: our desktop, Settings and `edel` compiled for Debian unchanged and ran there on a sealed, checked root. But on Alpine the same system starts faster, holds less memory and carries fewer packages, and the biggest reason to switch has a much cheaper answer. With 6 MB of glibc files, today's Edel OS ran all 11 command-line tools and all 8 Python packages on our list, PyTorch included, as Debian did. Alimardon chose this on 2026-12-23, and [the add-on's own test](SPIKE-glibc-add-on.md) followed that day.

Two things Debian would still do better: NVIDIA's own driver with CUDA, which has no version for Alpine's C library, and `.deb` desktop apps, which would need only a few more libraries there.

## What was built

A throwaway image, not in the repository: Debian 13 with the kernel from its backports, the same disk layout, GRUB, sealed root (dm-verity), read-only system, data partition and boot guard as ours, the same graphics firmware and kernel module choice, and our programs compiled there. systemd started our services through a small translation script. Timers and helpers a sealed system does not need were off, so this is a trimmed Debian, not its stock image. Alpine's side is `main` of that day.

Both ran on the same cloud machine in QEMU without KVM, side by side, so the seconds are many times slower than a real computer's: compare the columns, not the numbers with a stopwatch. There was no graphics card, sound card or Wi-Fi.

## Size, memory and start

| | Alpine (today) | Debian | Debian against Alpine |
|---|---|---|---|
| **No screen (server, cloud)** | | | |
| System on disk | 305 MiB | 407 MiB | a third more |
| The same, compressed | 233 MiB | 252 MiB | 8% more |
| Packages to keep safe | 136 | 204 | half more |
| Memory in use, 512 MiB machine | 67 MiB | 82 MiB | 23% more |
| Memory held | 29 MiB | 41 MiB | 12 MiB more |
| Start, middle of three | 71 s | 84 s | 18% longer |
| Processor work to start | 89 s | 122 s | 37% more |
| **With our desktop** | | | |
| System on disk | about 1,005 MiB | about 1,003 MiB | the same |
| Memory in use, 2 GiB machine | 360 MiB | 404 to 423 MiB | about 12 to 17% more |
| Start to the desktop, mean of two | 96 s | 131 s | 36% longer |

- **It is not the number of background programs.** Both run about the same ones. Debian's are bigger: systemd with its journal, login and device services holds about 18 MiB where OpenRC, the log and the device service hold about 2.
- **Debian's desktop figures are a little unfair both ways.** Sound's helper and Bluetooth did not start there, which flatters it; ssh ran there and not on ours, and the translation script costs time at the start. A real port would win some of that back. The Debian fonts we would not ship (56 MiB) are taken out of its size.
- On a real machine CI measures our server start at 3 to 4 seconds, so 18% is about half a second.

**Alpine is not faster at everything.** In the same container on the same processor, Alpine started small programs three times faster (1,000 in 0.21 s against 0.64 s), and Debian ran heavy work faster: Python 20%, our own `edel` about 20%, and a test of four threads asking for memory at once took 6.9 s on Alpine and 0.06 s on Debian. That last one is musl's known weak spot, an extreme case, and it touches only programs built for Alpine: Flatpak apps, containers and anything run with the glibc files use glibc's memory code.

## The same programs on both

Run as downloaded from their makers. "Alpine and glibc files" is 15 files copied from Debian (6 MB) and one link, `/lib64`.

| | Alpine | Alpine and glibc files | Dev box | Debian |
|---|---|---|---|---|
| 11 command-line tools: Node.js, npm, Deno, Bun, AWS CLI, DuckDB, Ruff, uv, esbuild, Terraform, kubectl | 3 | **11** | 11 | 11 |
| 8 Python packages: Pondra, PyTorch, TensorFlow, DuckDB, pandas, Polars, scikit-learn, OpenCV | 2 | **8** | 8 | 8 |
| Flatpak: Chrome and Calculator | both | both | not needed | both |
| `.deb`: Chrome and VS Code | no | no | both run | both run, with 3 to 4 more packages |
| `.deb`: Zoom and Discord (installed only, no window opened) | no | no | install | install, with 14 and 2 more packages |

- **A correction to M10.23.** The first try found that the glibc files do not change what `pip` installs. That holds for Alpine's own Python, which asks for musl packages. A glibc Python, here Miniconda's, runs on the same files and gets everything `pip` offers on Debian. Neither sealed system ships Python, so on both the person brings one.
- **Tried in our real root, not only a plain container:** as an ordinary person, on a read-only copy of that day's root with the glibc files, PyTorch trained a small network in 3.5 s and gave the same result as on Debian in 3.5 s; DuckDB, scikit-learn, Pondra and JupyterLab ran too.
- **`.deb` apps do not simply install on a sealed Debian either.** The Debian column above is from a copy of the root that could be written to. `apt` writes into the system, which is read-only so that updates can be undone. We would still need a place for them (M10.22). What Debian saves is most of the libraries: Chrome and VS Code lacked four, against 83 packages in a fresh dev box.
- Graphics cards were not tried. **CUDA needs NVIDIA's own kernel driver**, which Debian packages and Alpine does not; the glibc files do not change that. Today that means a container on another machine (M8.39).

## How new the parts are

| | Alpine 3.25 | Debian 13 | Debian's backports |
|---|---|---|---|
| Linux | 7.3.10 | 6.12 | 7.3.4 |
| Mesa (graphics) | 26.3 | 25.0 | 26.1 |
| PipeWire (sound) | 1.6 | 1.4 | 1.6 |
| GTK 4 | 4.24 | 4.18 | none |
| Flatpak | 1.18 | 1.16 | none |
| Keyring (oo7), `xwayland-satellite` | yes | not packaged | not packaged |

Debian brings a new version about every two years, Alpine every six months. New laptops need new graphics parts, so on Debian we would live on backports or on our own builds. Debian's gain is time: security fixes until mid 2030 with its long-term team, against 2028-11 for Alpine's main packages and 2027-05 for the community ones, where most of the desktop is.

## What a switch would redo

| Part | What it means | Size |
|---|---|---|
| Image builder | `apk`, its package database, the list of system accounts, `mkinitfs` and the vulnerability list become `apt`'s and Debian's | Large |
| Start and services | 19 service scripts, their order, logging, consoles and sessions move to systemd; 37 files of `features/` name OpenRC. The plan rules systemd out of the base, so that decision would be reopened | Large |
| Features and hardware packs | 206 package names found again, the trimming lists and firmware packs measured again | Large |
| Tests and budgets | 59 files in `ci/` name Alpine or its tools; every budget is set again | Large |
| Our own apps | 19 published apps are made from Alpine's packages; made again, or left on Flathub | Large |
| Updates and rollback | The disk layout, GRUB, the guard, the seal and `edel update` ran as they are; the upgrade from Alpine to Debian needs its own test | Small |
| Installer | Not tried; the same disk code, so mostly tests | Small |
| `edel` | 36 of 121 files name the base's tools, most of them behind `base.rs` | Medium |
| Compositor, shell-ui, Settings | Compiled and ran unchanged; one file each in the last two mentions the base | None |
| The settings file, presets, look, Flatpak | Unchanged | None |

The parts rule (ADR-010) held: nothing a person sees is tied to Alpine. A later switch stays possible at about today's price, except that people's machines would then have to cross over too.

## Server, cloud and container editions

- **Server and cloud:** stay on Alpine. This is where the difference shows most: a quarter less disk, about a fifth less memory and a third fewer packages to patch, on machines that are often rented by size. What runs there comes in containers that bring their own system, so a Debian or Ubuntu container runs the same on both.
- **Container image:** stay on Alpine, and say plainly what it is for. Ours is 3.6 MiB to download; Debian's smallest is 28.6 and Ubuntu's 40.2. Programs inside it use Alpine's library directly, so for Python and AI work people should start from Debian's or Ubuntu's own image, which already exist and are kept safe by their makers. A Debian edition of ours would add nothing to them.
- **Ubuntu as the base:** not tried. It is built from Debian and its container image is the largest of the three.

## When to ask again

- People need CUDA on the machine itself, and NVK (the open driver) does not serve them.
- M10.23 fails its own checks: tools break in real use, or its security fixes come late.
- Alpine stops being able to give two years of fixes for what we use.

## What this check does not show

Real hardware, graphics cards, sound, Wi-Fi, battery, suspend, months of updates, or how the glibc files behave with tools beyond this list. Timing without KVM exaggerates processor work. Each program did one small task.

## Principles check

- **Reliable:** both can be sealed and rolled back; fewer packages means fewer holes to close, while Debian's longer support is a real point for it.
- **Instant:** Alpine starts sooner in every run.
- **Simple and modular:** 6 MB of files in an add-on answers most of what a new base would, and can be removed alone; a switch redoes most of the system under the desktop and brings systemd in.
- **Efficient:** less memory everywhere and less disk on servers.
- **Functional:** decides for the glibc files coming sooner, as downloaded tools and Python packages are where people get stuck.
- **Traded off:** CUDA, the shorter support of Alpine's community packages, and slower memory handling in Alpine's own programs.

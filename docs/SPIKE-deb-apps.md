# Spike: opening a .deb app with a double click

**Date:** 2026-12-22 (roadmap M10.22)
**Asked by:** Alimardon, who asked whether an edition of Edel OS on Debian would let people run `.deb` apps, and said "Yes" to checking how close the dev box is to a double click instead.

## Verdict

**The hard part works: real `.deb` apps from their makers run on our base today. Nothing around it exists yet, and today's shared dev box is the wrong place for a double click, because it gives an app everything the person has.** An app opened from a file needs a box of its own, as an agent has (`edel-agent-box`, M8.89), and often needs no box at all: 15 of 17 well-known apps that also come as a `.deb` are on Flathub, where they are updated and sandboxed. So the first thing a double click should do is offer the store's version (M10.22, part a), and the box is for the rest (part b).

## What happens today

| Moment | Today | Missing |
|---|---|---|
| Double click on a `.deb`, `.rpm` or AppImage | No program of ours says it opens these files | A window that opens them |
| The dev box is not there yet | It is in the `containers` add-on, which an administrator adds and which starts at the next restart; the box is made when Dev box is first opened | One flow that says so at the start and goes on after the restart |
| Install | A command typed in the box | A button |
| In the launcher | Only after `distrobox-export --app NAME`, typed in the box; the name shown gets "(on dev)" behind it | Done by itself |
| What the app reaches | The whole home folder, every program running as the person, the session and the machine's files, read as the person | A box of its own |
| Updates | None by themselves, except for our VSCodium entry | Updates of the app and of the box's system |
| Removal | Commands; Settings' Apps page has no way to remove any app | Remove, on the app's page |

## What was measured

In a cloud session on 2026-12-22: Alpine 3.25 with its own Podman, crun and distrobox, run as an ordinary person, with the `containers` add-on's `distrobox.conf` and `edel-dev-box`, inside Docker, and a headless Wayland compositor (sway, not ours). The connection was a data centre's, so downloads at home take longer. No Edel OS image was started, and there was no graphics card and no sound.

| What | Result |
|---|---|
| The box's image (`ubuntu-toolbox:26.04`) | 226 MB to download, 638 MiB on disk, 9 s |
| First open of the dev box after that | 74 s: distrobox installs or upgrades about 170 packages |
| Later opens | 0.25 s |
| Everything on disk with Discord in the box | 1995 MiB, of which 552 MiB is a second copy of the image, made because Podman changes the owner of its files here |
| Discord's `.deb` in the dev box | Installed in 4 s, 121 MiB more; its window opened |
| Discord's `.deb` in a box of its own | Installed in 34 s with 104 packages it needs; its window opened |
| Chrome's `.deb` in a box of its own, from a base that has the common libraries | Installed in 17 s; a page drew, with Chrome's own sandbox on |
| The common libraries for desktop apps, once | 98 MB to download, 473 MiB on disk, 23 s |
| A second box from the same base | 0 MiB and 0.04 s before anything is installed in it |
| Removing Chrome's box | 0.3 s, 629 MiB back |

**What each box reaches.** A file in the home folder was read from the dev box and not from Chrome's own box, which was given only its own folder, the network and the Wayland socket. The dev box also saw the machine's files, the session's sockets and its running programs.

**Updates.** Chrome's and VS Code's packages add their maker's own update source, and Chrome's answered from the box. Zoom's, Discord's and Mullvad's packages add none: `apt` never updates them. The box's own system was 113 packages behind on a two-month-old image.

**A failure that looks like success.** Mullvad's VPN installs without an error and then cannot work: it needs a system service, and a box has none. So a file must be looked at before it is installed.

**The two other kinds of file.** An `.rpm` needs Fedora's image beside Ubuntu's, 365 MB more to download (the image was only started, no `.rpm` was installed). A small AppImage of our own already runs in the dev box in CI (M7.17); a maker's own AppImage was not tried.

**Fuse-overlayfs** avoids the second copy of the image (0 MiB more), but reading many small files took 2.0 s against 0.2 s, so it is not a plain gain.

## Apps that cannot work in a box

- VPNs, antivirus and anything that installs a system service.
- Drivers, virtual machines with their own kernel module (VirtualBox), disk and firmware tools.
- Apps that must reach other apps, such as a password manager filling in the browser.
- Apps for another kind of processor.

## The store first

Looked up on Flathub's own list on 2026-12-22. There: Discord, Chrome, Zoom, Steam, VS Code, Slack, Spotify, Edge, Brave, Signal, Obsidian, AnyDesk, Dropbox, ONLYOFFICE, Bitwarden. Not there: Mullvad VPN, TeamViewer. The 17 were picked by hand as apps people look for, so this is not a survey. Some of Flathub's are packaged by volunteers, not by the maker, and the window should say which.

## glibc beside musl

Added the same day for M10.23, after Alimardon asked whether Edel OS could simply carry glibc. Makers' own downloads, run in plain Alpine 3.25, with Alpine's `gcompat`, and with glibc's loader and 13 libraries copied from Ubuntu 26.04 (7 MB in all). Each tool was only started with a small task, not used for real work.

| Tool | Plain Alpine | `gcompat` | glibc beside musl |
|---|---|---|---|
| Node.js | no | no | runs |
| Deno | no | no | runs |
| Bun | no | no | runs |
| AWS CLI | no | no | runs |
| DuckDB | no | no | runs |
| Ruff | no | runs | runs |
| esbuild | runs (needs no C library) | runs | runs |

Chrome did not start with these libraries: the first one it lacks is GLib, with many more behind it. Alpine's Python, with glibc there, still accepted only musl packages (141 kinds, none for glibc), so `pip install` finds nothing new there. A glibc Python (Miniconda's) on the same files does get them, as [the comparison with Debian](SPIKE-debian-base.md#the-same-programs-on-both) found later that day. Alpine has no package named `glibc`. The add-on's own, longer test is [SPIKE-glibc-add-on.md](SPIKE-glibc-add-on.md).

## Corrections this check makes

- The dev box's first open does not "install nothing": it works offline, as CI shows, but online distrobox fetches about 170 packages. The row in "Decisions taken by default" is corrected; the comment in the add-on's `distrobox.conf` follows with the next change there.
- Saying today that an app "runs in its own box" would be wrong: the dev box is shared and open.

## Principles check

- **Reliable:** a file is read before anything of it runs, and one that cannot work is refused with the reason, instead of installing and failing.
- **Simple and modular:** the box is `edel-agent-box`'s, the store is Flathub, and no second edition of the system is kept.
- **Efficient:** the store's version needs no box; the box's base is paid for once.
- **Functional:** an app that exists only as a `.deb` has a way in without a terminal.
- **Traded off:** about 2 GB of disk for the first boxed app, and a restart when the add-on is not there yet.

# Spike: a files app of our own

**Date:** 2026-12-27 (roadmap M10.29)
**Asked by:** Alimardon, who asked for other fast and rich files apps in Rust, and whether we could build one ourselves "from scratch or by studying others", on CPUI.

## Verdict

**Yes for the window, not yet for the files.** A small window of ours on CPUI opened a folder of 100,000 files in about 0.1 s with 21 MiB, without a graphics card, which none of the others came near. It only lists and previews, so it says that the toolkit is fast enough, not that the app is done. Copying, moving and undo are the long part. Nemo ships and stays until ours is as safe. Neither Flea nor Strata replaces it now: both are rich and quick, but Flea is four months old and still mends undo and copying in most releases, and without a graphics card each holds more memory than Nemo in an ordinary folder (Strata 85 MiB, Flea 113, Nemo 52). In a huge folder it is the other way round.

## Measured

A cloud machine with four processor cores and no graphics card: Alpine 3.25, each app built for it, run in our desktop nested under Xvfb at 1280 by 800, three starts each, the last start shown. Memory is the share of the app and its helpers (PSS); "ready" is when the processor went quiet. **No number here is from a real graphics card**, where Flea and Strata should hold less: Flea's makers measured 40 MiB on theirs.

| App | 13 photos: window, memory | 10,000 files: ready, memory | 100,000 files: ready, memory |
|---|---|---|---|
| Our trial window on CPUI (lists and previews only) | 0.04 s, 23 MiB | 0.04 s, 16 MiB | 0.09 s, 21 MiB |
| Files (Nemo 6.8.1 in our look, icons) | 0.40 s, 52 MiB | 2.4 s, 97 MiB | 13.6 s, 503 MiB |
| COSMIC Files 1.12.0 (drawn by the processor) | 0.13 s, 41 MiB | 1.1 s, 52 MiB | 8.7 s, 235 MiB |
| Flea 0.6.1 (software Vulkan) | 0.14 s, 119 MiB | 0.7 s, 114 MiB | 0.7 s, 117 MiB |
| Flea (no Vulkan, software OpenGL) | 0.14 s, 113 MiB | not measured | 0.7 s, 109 MiB |
| Strata 1.5.1 (software Vulkan) | 0.20 s, 166 MiB | 0.7 s, 177 MiB | 0.7 s, 247 MiB |
| Strata (no Vulkan, its own drawing) | 0.05 s, 85 MiB | not measured | 0.6 s, 161 MiB |

A hundred wheel steps down the 10,000 files cost the processor 0.2 s in ours, 0.4 s in Files, and 2 to 5 s in the other three; each app scrolls a different distance per step, so this shows the size of the difference only.

The programs: Flea 61 MB in two files, Strata 113 MB, our trial window 13 MB.

## On Alpine

Neither builds as it is, both do after small changes, and Alpine 3.25's own Rust is new enough. Flea calls six functions it could not find there (`close_range`, `pidfd_open`, `getdents64`, `tgkill`, `malloc_trim` and `mallopt`); Strata has one number of the wrong type. Strata's last build step took over 20 minutes and nearly 8 GB of memory.

## What to learn

- **Strata: file work apart from the window.** Its crate `strata-fs` lists, copies, moves, trashes and undoes with no window in it. `docs/filesystem-compatibility.md` states what it promises, such as never to replace a file that arrived meanwhile and never to delete a source its copy does not hold.
- **Strata: disks that lie.** Its tests put a layer between the program and the disk that refuses safe renames, loses an answer or changes a file in between. The 239 that ran of its tests for local files passed on Alpine (six are switched off by default), three of them only as an ordinary person, since as root nothing is refused.
- **Flea: a folder is read twice.** First only the names, so a huge folder shows at once; sizes and dates come for the rows in view.
- **Flea: names in one block of memory**, not 100,000 small ones.
- **Both: pictures and documents are opened in a closed helper**, without the network, since they come from strangers.
- **Both: a full keyboard, and a preview on the space key.**
- **Not to take:** dozens of settings, 96 themes, plugins and an updater of its own.

## What CPUI lacks

CPUI 0.4.3 can take files dropped on its window, but cannot start a drag into another app on Linux ("on Windows and macOS only"). A files app needs it, so it is a part of the step. Its lists build only the rows in view, which is why 100,000 files cost it nothing.

## Not tried

A real graphics card, copying and moving in Flea and Strata, servers, the screen reader, touch.

## Added later

Parts a to c were built on 2026-12-27, the day of this spike, on Alimardon's word; what they hold and what is still to be measured is in the roadmap's M10.29. CPUI's missing drag into other apps was written beside it, on the window's own Wayland connection (`crates/files/src/ui/exchange.rs`).

**Principles check:** Reliable decides that Nemo stays until ours is proven, and that proven rules for file work come before our own; Instant and Efficient decide for CPUI over GPUI and Rune, whose apps held several times the memory where there is no graphics card; Simple is traded off, since an app of our own is ours to look after for years.

# The Task Manager (`edel-task-manager`)

The Task Manager (roadmap M8.109): what the computer is busy with, and which app does it, with a button to end an app that hangs. It is a small app of ours on CPUI, the toolkit ADR-004 chose for small apps, drawn in our own look from the design tokens and `design/icons/`, with the compositor's title bar. Edition 2024, `rust-version = "1.89"`, GPL-3.0-or-later, `publish = false`; a workspace member, built with the rest by `cargo build --workspace` and copied into the desktop add-on by `features/task-manager.toml`.

## What belongs here

- Reads only what the person who opened it may read: `/proc`, `/sys` and the kernel's connection list, as that account. No service, no setuid, no privilege, and no action on the system's own parts (the base, the updater, the services): it ends only processes of its own account, and says so for the rest.
- Nothing is read while the window is hidden, minimized or on another workspace; closing it ends its reading thread. The Task Manager must never be what keeps a computer busy.
- Every toolkit call is in `src/ui/`, so another toolkit replaces that folder alone. Every word a person reads goes through `edel::i18n` (`tr`, `trf`, `n_`), and `po/task-manager.pot` is written afresh with `EDEL_WRITE_DOCS=1 cargo test -p edel i18n` in the same commit.
- Colours, radii and fonts come from `edel::tokens` only, through `crates/look`. Sizes follow the size class: Compact under 600 px, as a phone's window, nothing cut off and nothing scrolling sideways.
- A feature that needs a background service, such as app history over days, is refused: it would run while nobody uses the app.

## Stands alone (M8.13)

- It needs the `edel` library without its `cli` and `os` features (the settings format, the tokens, the icons, the words and the apps people have), and nothing of the other parts at build time: `ci/seams.sh` checks it.
- Its dependencies are CPUI, pinned to one version (`=0.4.3`, before 1.0, so a bump is a reviewed change), libc, the Wayland client crates and the wlr foreign toplevel protocol. Wayland and fontconfig are loaded at run time (`dlopen`), so the build needs no `-dev` package.
- The protocol is the compositor's: without `zwlr_foreign_toplevel_manager_v1` there is no Show window, and quitting an app is by signal alone.
- It runs no program at all; `ci/seams.sh` holds it to that.

## Checks

- Its tests need no display: `cpui-test` finds things by role and name, as a screen reader does, and the window is driven by keyboard and pointer there.
- `sh ci/look.sh NAME edel-task-manager` (Docker) draws the window inside the release's Alpine with the image's fonts and tokens, and keeps `out/look/NAME.png`; send that picture while coding the window.
- The root AGENTS.md's Rust checks cover the crate. Its feature's programs are built by `ci/build.sh` with the workspace.

## Layout

What each module holds is in [LAYOUT.md](LAYOUT.md), one bullet per module. Read the bullets of the modules you change before editing them, and keep them true in the same PR (a new module adds its bullet there).

# The terminal (`edel-terminal`)

Our own terminal (roadmap M8.117), shown to people as Terminal: a place to type commands, with tabs, panes side by side and search, that knows where each command began and ended. It is a small app of ours on CPUI (ADR-004's small apps decision), and Ghostty's engine understands what the programs print. Drawn in our own look from the design tokens and `design/icons/` through `crates/look`, with the compositor's title bar. Edition 2024, `rust-version = "1.89"`, GPL-3.0-or-later, `publish = false`; a workspace member, copied into the desktop add-on by `features/terminal.toml`. foot stays beside it as the fallback that needs nothing of ours.

## What belongs here

- Rich, yet calm: the tools a person uses every day are in sight or one click away, and each has its key in the menu. New settings are refused unless the `[terminal]` keys cannot carry the need (`crates/edel/src/settings.rs` owns the list).
- Nothing runs while nothing happens: the shells wake the window when they print, and only a command whose time is shown is looked at once a second.
- Closing never loses work without a question: a tab, a pane or the window with a program running in it asks first.
- What the shell prints is untrusted. It may set a title and the marks, and nothing it prints may run a command, read the clipboard or change a setting.
- Every toolkit call is in `src/ui/` and `src/session.rs`, and every engine call in `src/session.rs`, so another toolkit or engine replaces those alone. Every word a person reads goes through `edel::i18n`, and `po/terminal.pot` is written afresh with `EDEL_WRITE_DOCS=1 cargo test -p edel i18n` in the same commit.
- Colours, radii, fonts and icons come from `crates/look`; the sixteen colours programs ask for by number come from the same tokens, or from the theme named in `terminal.colours`.

## The prompt

`features/terminal/etc/bash/edel-prompt.sh` is the coloured bar (user name, folder, Git branch), with what is typed on the line under it, and the marks. It has no clock: a prompt's time is when the last command ended, so the terminal itself writes when each command started. The rules of Alimardon, 2026-12-26: the bar is on from the start, `terminal.coloured_prompt` turns it into a plain line (`ann:~/garden (main) ❯`, colour on the branch and the sign only), and a prompt a person made themselves is never touched. It is plain by itself on the text console, over SSH and in a language setting without UTF-8. Its colours are `[prompt]` of the tokens, one set for light and dark, chosen to match Alimardon's own terminal on 2026-12-27; an app without true colour gets the nearest of its sixteen. Its icons are in the desktop's own Noto Sans Mono (`packages/font-noto-mono-symbols`), so every app that shows a terminal has them with nothing to set. A separate symbols font does not do: a code editor's terminal showed empty boxes. A tool that wraps the prompt or writes beside it, as code editors and Python's environments do, does not make it the person's own.

## Stands alone (M8.13)

- It needs the `edel` library without its `cli` and `os` features, `crates/look`, and nothing of the other parts at build time: `ci/seams.sh` checks it.
- CPUI is pinned to one version for all our small apps. `cpui-ghostty` and `ghostty-vt-sys` are carried in `third-party/`, whose README says what is changed and when each copy goes.
- The engine is built with Zig 0.17: Alpine's `zig` in the image build, and `export ZIG=$(sh ci/zig.sh)` anywhere else, once per shell, before any cargo command on the workspace.
- It runs the person's shell and nothing else, but `gio open` for a link that was clicked.

## Checks

- Its tests need no display: `cpui-test` finds things by role and name, as a screen reader does, with real programs in the panes.
- `cargo test -p edel-terminal pictures -- --ignored` draws the window with made-up work into `out/look/`, light, dark and restyled; `sh ci/look.sh NAME edel-terminal` (Docker) draws it inside the release's Alpine.
- desktop-test's `own-terminal` types in it, splits it, finds its buttons as a screen reader does and holds it to its budgets. The other desktop cases use foot, by two desktop files in `ci/desktop/features/desktop-test/`.

## Layout

What each module holds is in [LAYOUT.md](LAYOUT.md), one bullet per module. Read the bullets of the modules you change before editing them, and keep them true in the same PR.

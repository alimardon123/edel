# What our small apps share (`edel-look`)

The small toolkit of our own apps on CPUI (ADR-004's small apps decision): the design tokens as the toolkit's theme, our icons, and the parts more than one app is made of. The Terminal, the files app and the Task Manager are built from it, and so is every later app of ours, so one change here restyles them all. Edition 2024, `rust-version = "1.89"`, GPL-3.0-or-later, `publish = false`. Each app has it built in; nothing of it is installed beside them, so apps come, go and update each on its own.

## What belongs here

- A part comes in once two apps need it, and never before; what one app needs stays in that app. Where an app really differs it keeps its own.
- Nothing here knows an app: no app's words, no list of what its keys do. An app passes those in.
- Each part is a module of its own, usable without the others. One that is large, or brings a dependency no other part has, is behind a cargo feature that an app asks for (`files` today); what only tests need is behind `pictures`.
- Colours, corners and sizes come from the tokens alone. A part draws light and dark with the same shapes, grows with the person's text size (`grown`), and is named for a screen reader.
- Nothing runs while nothing happens: a thread of a part sleeps until the system has news, and ends with its window.
- A part that makes an app clearly larger, slower to open or heavier in memory is mended or stays out: measure the three apps before and after.
- It calls CPUI and `edel`, never a part of the desktop or an app (`ci/seams.sh`).

## On its own later

Alimardon wants it to be able to become a project of its own (2027-01-02), for other apps and other systems. Until then these are its ties to Edel OS, and a change adds none without a reason here:

- `edel`: the tokens (`edel::tokens`), our icons (`edel::icons`), the apps' icons (`edel::app_icons`, `edel::apps`), and where the settings files are (`edel::places`, `edel::settings`), all in `src/lib.rs` but for the colours' type and `Scheme`.
- The licence, GPL-3.0-or-later as all of Edel OS; another is Alimardon's to choose.
- CPUI pinned to one version for all our apps, with one file of it changed in `third-party/cpui-render`.

## The parts

- `lib.rs`: `Look`, the tokens of light and dark with the icons drawn so far: `themes`, `options` (a window's options in the look), `icon` and `bitmap` (ours), `file_icon` and `app_icon` (an app's own); `grown`, `colour`, `danger` and `drawn`.
- `buttons.rs`: `Shades`, the colours controls are drawn in; `Round`, the round button with an icon; `pill`, the ground a few of them lie on.
- `menu.rs`: `Item`, a menu's item with an icon, its key, a tick or in red; `aside`, one that opens more to the side; `wide`.
- `keys.rs`: keys every app takes the same way.
- `exchange.rs` (feature `files`): files dropped on a window, dragged out of it and on the clipboard, on a Wayland queue of its own, as CPUI exchanges only text on Linux. `Exchange::drops` only takes drops, `Exchange::start` does all three.
- `board.rs` (feature `files`): what lies on the clipboard as files apps write and read it, and `file://` addresses.
- `pictures.rs` (feature `pictures`, for tests): a window drawn without a screen and kept in `out/look/`.
- `tests.rs`: the parts without a screen, found by role and name.

## Checks

`cargo test -p edel-look --all-features`, and the three apps' own tests. Before and after a change that should not be seen, draw every app's pictures (each app's `ui/pictures.rs`) and compare them.

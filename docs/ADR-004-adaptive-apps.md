# ADR-004: One app on every device (adaptive apps)

**Status:** Proposed
**Date:** 2026-10-01, amended 2026-10-06 (our own look; an own toolkit later, if it measures better), amended 2026-12-24 (CPUI for small apps, the Task Manager first), amended 2026-12-26 (our own terminal), amended 2027-01-02 (the parts our small apps share)
**Deciders:** Alimardon
**Extends:** ADR-002 (which covers how *windows* adapt; this covers how *apps* adapt)

## Context

The same app should run on a phone, a tablet, a foldable and a laptop, with a layout that fits each screen, so nothing looks crowded or awkward. ADR-002 handles the compositor side (form factors, window policies, switchers). That is only half of it: the compositor can resize a window, but only the app can rearrange its own buttons, sidebars and menus.

Three things are needed:

1. **The same app package** must run on both phone and laptop chips.
2. **The app** must change its layout by size and input type.
3. **The system** must tell the app what it needs to know (size, touch or mouse, posture) and keep the app running while that changes.

## Decision

### 1. One package, both chip types

Apps ship for both x86_64 (most laptops today) and arm64 (phones, tablets and the newer ARM laptops). Flathub already builds both. The user installs "the app", not "the phone version". Settings and data are the same on every device.

### 2. Apps adapt by size class

We publish a short layout guide with three size classes:

| Size class | Typical device | Typical layout |
|------------|----------------|----------------|
| Compact | Phone, folded foldable | One pane, bottom navigation, full-screen pages |
| Medium | Tablet, unfolded foldable, small window | Two panes or a collapsible sidebar |
| Expanded | Laptop, desktop, docked phone | Sidebar, content and details side by side, toolbars |

The exact width cutoffs are tuned during development; Android's window size classes use the same three-step idea and are a good starting point. The cutoffs, touch sizes and the touch mode key are in the [layout guide](layout-guide.md) (M5.6c).

**Recommended toolkit: GTK4 with libadwaita.** It already has breakpoints and adaptive building blocks (split views that collapse, bottom sheets, view switchers that move from the header to the bottom bar). Qt with Kirigami works too. Our own app (settings) and any default tools we add use GTK4, which matches the shell-ui choice in ADR-002 and gives one look across the system.

**Own look decision (2026-10-06):** Alimardon reviewed the first screenshots of Settings and asked for "our own design language", not GNOME's ("I don't need GNOME style at all"), "polished and kind of luxury feel", with everything changeable. Our apps keep GTK4, and libadwaita only for its adaptive pieces (the split view and breakpoints); everything people see is drawn from our design tokens and our own icons, and the window takes the compositor's title bar, so it has the buttons and their side the person chose. Every toolkit call sits in one module of each app, and an own Rust toolkit grown from shell-ui's drawing code is a later option, swapped in only if it measures lighter and as smooth, with screen readers and input methods working (M10.8). Settings' small windows are one sheet of ours over the dimmed page (`sheet.rs`, M8.112), as libadwaita's dialog needs its own window with its own title bar.

**Small apps decision (2026-12-24):** Alimardon asked for a task manager before the first public release that takes the best of the well-known ones and is "lightweight and efficient and easy to use and elegantly designed at the same time", and to "try to make use of the CPUI toolkit". The Task Manager (M8.109) is therefore a small app of its own, `edel-task-manager`, drawn with [CPUI](https://github.com/DEEIX-AI/cpui) (Apache-2.0, in Rust, drawn on the processor), pinned to one exact version.

- **Why an app of its own and not a page of Settings:** it is opened when something hangs or slows the computer, so it must open at once, hold little and not depend on another app that may be the one that hangs. It is no fifth long-running process: nothing of it runs until a person opens it, and nothing is read while its window is hidden.
- **Why CPUI and not GTK4:** in a trial of the same window on 2026-12-22 it opened in 40 ms against 235 ms and held 5 MiB of its own against 16, with Chinese typing, fractional scale, our tokens and icons, and a screen reader's tree all working. The Task Manager's own numbers are in M8.109.
- **What CPUI lacks today:** it is very young and mostly one author's work, its makers do not test Alpine, it has no layer shell (so nothing for shell-ui), and a clickable group of things takes neither the keyboard nor a role for the screen reader (our tiles are drawn as one button each instead). Its table draws its own header, always bold and as high as a row, one frame around all rows, and gives headings no height of their own; the header's words, each category's card and the colours of a row are drawn by us. So Settings stays on GTK4, no other app moves, and M10.8 still compares the toolkits by measurement. Every toolkit call of the Task Manager is in `src/ui/`, so another toolkit replaces that folder alone.
- **Principles check:** Instant and Efficient chose the toolkit; Simple is traded off, one dependency and one small crate more, kept apart so that it can be taken out in one PR; Reliable keeps it away from everything the desktop needs to start.

**The terminal (2026-12-26):** Alimardon asked for a terminal that is "much more elegant and beautiful and easier to use", in Rust and light yet powerful, and chose on a card to have our own built before the first public release, with the text editor and the store after it. `edel-terminal` (M8.117) is the second small app on CPUI.

- **The engine is Ghostty's, the window is ours.** What programs print is understood by libghostty-vt, the engine of a terminal many people use every day; writing one ourselves would be years of small faults. The thin layer that draws it (`cpui-ghostty`) is very young, so we carry it in `third-party/` and plan to look after it. One file, `session.rs`, knows the engine.
- **Measured on 2026-12-26**, nested on our desktop without a graphics card, memory and time to the first window: foot 8 MiB and 0.05 s, this engine on CPUI 17 and 0.05, COSMIC Terminal 29 and 0.11, Ptyxis 57 and 0.31, Alacritty 77 and 0.12, Kitty 125 and 0.21, Ghostty itself 157 and 0.29.
- **foot stays** in the image as the fallback: small, with no part of ours, there if ours cannot start (Reliable).
- **One look for all small apps:** the theme and the icons moved out of the Task Manager into `crates/look`, made of the design tokens, so one later change of the tokens restyles every one (Simple and modular, Beautiful). Since 2027-01-02 it also holds the parts more than one app is made of (M10.38), on Alimardon's ask: buttons, menus, and files dropped or on the clipboard. It is built into each app, stays small, and can become a project of its own later.
- **Traded away:** Zig as a second compiler in the build, for this engine alone, and two carried copies until their makers release what we need.
- **Principles check:** Reliable (a proven engine, foot beside it), Instant and Efficient (as quick to open as foot, a tenth of Ghostty's memory), Simple (no new service, one look for every app), Beautiful (built like its sketch, from the tokens).

### 3. The system provides the signals

- **Size class:** apps get it from their window size, which the compositor sets per form factor.
- **Touch mode:** a system setting, published through the standard settings portal under our own name, that apps read to enlarge touch targets and spacing. It switches automatically when a keyboard is detached or a 2-in-1 folds into tablet mode.
- **Posture (later):** folded, unfolded or tent, for foldables.
- **Live resize, never restart:** when a foldable opens or a phone is docked to a monitor, the window just gets a new size. Apps must keep their state through that. This is a rule in the layout guide.

### 4. Apps that don't adapt

Many existing Linux desktop apps (for example GIMP or LibreOffice) were never designed for a phone screen. They still install and run everywhere, but:

- on a compact screen they open in a zoomable "desktop window" instead of being cut off,
- the store labels them so people know what to expect (next point),
- they shine when a foldable is open or the phone is docked.

### 5. The store shows where each app works well

App metadata already has a standard way (AppStream) to declare the screen sizes and input types an app supports. The app store (an existing Flatpak store front at first, per the fewest-parts map) reads it and shows simple badges: **Phone**, **Tablet**, **Desktop**. No new format to invent.

### 6. Web apps are first-class

Many everyday services are web-based and already adaptive. Users can install a web app so it gets its own icon, window and switcher entry like any other app.

## About "laptop power on the phone"

The phone runs the *same* app, with the same features. It does not get laptop *speed*: a phone chip is slower and has less room to stay cool. Light work feels the same; heavy work (video export, big games) is slower on the phone. That limit is hardware, not software.

A later idea that softens this: **handoff**, where you start something on the phone and continue it on the laptop with the same state.

## Options Considered

| Option | Verdict |
|--------|---------|
| A. Adaptive apps on an adaptive toolkit | **Recommended.** One app, one codebase, every device. |
| B. Separate phone and desktop apps (the Android vs macOS model) | Rejected. Double the work for every developer. |
| C. Compositor scales desktop apps, apps unchanged | Kept only as the fallback in section 4. Scaling a desktop UI onto a phone is exactly the "crowded" result to avoid. |
| D. Web apps only | A complement, not the base. |

## Consequences

- **Easier:** one app everywhere, one look, a store that tells the truth about each app.
- **Harder:** app developers must follow the layout guide; older apps stay desktop-first.
- **Revisit:** posture signals once a foldable is on the hardware list; handoff after the phone image exists.

## Action Items

1. [x] Write the layout guide (size classes, touch targets, live resize rule): `docs/layout-guide.md` (done 2026-10-06, M5.6c).
2. [ ] Define the touch-mode setting and publish it through the settings portal.
3. [x] Build the settings app as the first adaptive reference app (done 2026-10-06, M5.6: it folds its sidebar below the Compact cutoff).
4. [ ] Make sure the chosen store front shows AppStream-based device badges.
5. [ ] An own toolkit for our apps, only if it measures better than GTK4 (M10.8).

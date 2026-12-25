# Design principles

**Status:** Order of principles 1 to 5 confirmed by Alimardon on 2026-10-01; principles 6 to 9 (the split of "Capable") proposed.
**Date:** 2026-10-01, amended 2026-10-06 (what each part could stand alone as, ADR-010)

These are Alimardon's general principles, and they are the rules for **every decision** in the project, not only visual design: architecture, technology and tool choices, process, and what to build or cut, from the kernel configuration to the corner radius of a button. Each principle comes with a rule that can be checked, so it isn't just a nice word.

Every ADR and design write-up ends with a short **Principles check** naming which principles drove the choice and what was traded off.

When two principles conflict, **the one higher in the list wins.**

| # | Principle | In one line |
|---|-----------|-------------|
| 1 | Reliable | Never leaves anyone with a broken machine |
| 2 | Instant | Reacts on the next frame, on old hardware too |
| 3 | Simple and modular | Fewest parts, plain files, one way to do each thing; each fact and each piece of code in one place, reused, never copied; every feature added, changed, swapped or removed alone |
| 4 | Efficient | Light and small, no waste |
| 5 | Beautiful | One coherent, pleasant look and feel |
| 6 | Functional | The basics all work, every time |
| 7 | Powerful | Uses the full hardware when asked |
| 8 | Scalable | One base from a container to a fleet |
| 9 | Versatile | Fits many people and styles through presets, not options |

## The principles

### 1. Reliable
The system never leaves anyone with a broken machine.
- Every change (update, add-on, configuration) is atomic and rolls back on failure (ADR-006).
- No release ships without CI passing **both a fresh install and an update-plus-rollback** on every image and on the reference hardware. (Lesson from AerynOS, whose fresh installs broke once while updates were fine.)

### 2. Instant
Everything reacts on the next frame, on old hardware as well as new.
- Every frame arrives in time at the display's refresh rate on the old reference laptop (about 2016, integrated graphics). Measured in CI; a change that misses frames does not merge.
- Opening the launcher, switching apps and moving windows have no visible delay.
- Complexity added for speed is allowed **only** when a measurement shows a gain people can actually see.

### 3. Simple and modular
As few parts as possible, plain files, one way to do each thing. Modular and reusable joined this principle on 2026-10-16, Alimardon's choice: they are how things stay simple, so they rank with it. The same day they added that code and features stay "flexible to change/add/remove/swap".
- The whole project is built from the four parts in the map below. A fifth part needs a written reason.
- Every new service, setting or dependency needs a one-paragraph written reason. Deleting beats adding.
- Every fact has one owner file and every piece of code one module; everything else reads it or calls it, never a copy (ADR-010, checked by `ci/one-place.sh`).
- Each part is a module with a small, plain boundary (files, standard protocols, a function), so it can be changed, reused, dropped or replaced alone (ADR-010, checked by `ci/seams.sh`).
- Every feature can be added, changed, swapped for another or removed alone, in one PR, without editing the parts around it: a feature is its own `features/NAME.toml` and one module per part (ADR-008), reached only through the doors that exist (ADR-010).
- Before writing something, look for the module that already does it; when a second place needs it, move it into a module both call, in the same change.

### 4. Efficient (light and small)
- Budgets for base image size, idle memory, boot time and idle battery drain, set from measurements on the reference hardware and checked in CI on every change.
- No background service runs unless the user is using what it serves.

### 5. Beautiful and pleasant
- One set of design tokens (colors, spacing, corner radius, type, motion) generates the shell theme, the GTK theme and the icon palette, so everything looks like one system in every preset and every effect tier.
- The same core keyboard shortcuts work in every preset.
- Everything works with keyboard and screen reader; normal use never needs a terminal.

### 6. Functional
The everyday basics work completely before anything new is added.
- A **basics checklist** must pass on every reference device before each release: Wi-Fi, Bluetooth audio, sleep and wake, external displays, printing, camera, battery reporting, input methods for non-Latin languages and accessibility.
- A release with a broken basic does not ship, whatever new features it has.

### 7. Powerful
When the user asks for it, the system uses the hardware to its limit.
- Current kernel and graphics drivers, hardware video decoding in the browser, game mode (variable refresh rate, direct scanout), and full performance on AC power.
- Hot libraries are also built for newer CPUs, alongside the baseline builds, so new machines run faster without dropping old ones.
- A benchmark suite (games, video export, code compiles) runs on the reference hardware; a regression blocks the change.

### 8. Scalable
One base serves everything from a tiny container to a fleet of thousands.
- Every base change builds and boots **all** images (container, server/VM, desktop, phone) in CI.
- Nothing in the base may assume a screen, a GPU or a person in front of it; anything that does belongs in the desktop or phone image.
- The same settings file (ADR-006) deploys one machine or ten thousand.

### 9. Versatile
Developers, creative workers, gamers, office users and servers each get a setup that fits them.
- New needs are met with a **preset**, an **add-on** or an **app**, never by growing the base or adding options to it.
- Presets cover layouts (Classic, Mac-like, Windows-like, Hive, Zen, Tablet, Phone) and, later, user profiles (for example a gaming profile that turns on game mode and installs Steam).

## Why this order

- **Reliable first:** a beautiful, fast system that breaks loses people's trust for good.
- **Instant before simple:** speed is what people feel every second. But the "only with a visible measured gain" rule stops speed from becoming an excuse for complexity.
- **Simple before efficient:** simple systems are easy to make efficient later; clever optimizations make systems hard to maintain.
- **Beautiful before the capability group:** a coherent look is what people notice every day, and every extra capability is something more to design, test and keep beautiful.
- **Functional before powerful:** half-working Bluetooth drives people away faster than a missing benchmark win.
- **Powerful before scalable:** gamers, creative workers and developers judge the system on what their own machine can do. Scalability is mostly protected by the architecture itself (one base, several images), so it rarely needs to win a conflict.
- **Scalable before versatile:** the one-base design is hard to repair once broken, while presets are easy to add later.

## Tie-break examples

| Situation | Winner | Result |
|-----------|--------|--------|
| Live blur drops frames on an old laptop | Instant over Beautiful | The compositor drops to the Balanced effect tier; same look, no live blur |
| A new background service would make apps launch faster | Simple vs Instant | Allowed only if the launch is visibly faster in a measurement and it can't live inside an existing part |
| A custom updater would be faster than an established one | Reliable over Instant | Use the established updater |
| A gaming tweak speeds up desktops but drains phone batteries | Efficient over Powerful | It turns on only in game mode or on AC power |
| A new feature is ready but sleep and wake broke on one device | Functional over everything below it | The release waits for the fix |
| A server-only service would make the base bigger for everyone | Efficient and Scalable over Versatile | It goes in an add-on |
| Someone asks for 15 new panel options | Simple over Versatile | Make it a preset instead |
| A newer slot wrote a key the rollback slot does not know | Reliable over Simple | The boot reader keeps it, applies the rest and reports it; only checkers and writers refuse unknown keys (ADR-008) |

## The fewest-parts map

**We write four parts.** All in Rust, all configured with plain TOML files.

| Part | What it does | Could stand alone as (ADR-010) |
|------|--------------|------|
| **compositor** | Windows, floating and tiling, form factors, effects, title bars | With shell-ui, a desktop for other distributions (M5.15) |
| **shell-ui** | Panel, dock, launcher, switcher, notifications, quick settings, lock screen | Part of that desktop |
| **settings** | The settings app, including layout presets, appearance, shortcuts, behaviour, add-ons, developer mode and one-button export/apply of the whole system | The desktop's settings app |
| **edel** (command-line tool) | Updates and rollback, add-ons, settings file export/diff/apply, format migrations, and building images in CI | A/B updates for other small systems; images from feature files; a library for one-file machine descriptions |

Beside them, small apps that nothing else needs, each its own crate and feature: the Task Manager (M8.109, reason in [ADR-004](ADR-004-adaptive-apps.md)).

Parts meet only through plain files with a format number and standard protocols, name Edel OS's places through one module (`edel::places`), and grow through doors that exist (features, add-ons, keys, presets, tokens, modules behind an interface), so any part can be changed, dropped or lifted out; CI checks the seams (ADR-010, M8.13).

**One of each, everywhere:**

| Concern | The one choice |
|---------|----------------|
| Language for our code | Rust |
| Configuration format | TOML (presets, settings file, shell settings), versioned from version 1 |
| How users get apps | Flatpak, plus installable web apps |
| How servers get apps | Containers |
| Base packages | apk, used to build images; people meet it only inside the container image and in developer mode (ADR-007); `app` runs it for them, as themselves, for terminal tools (M8.108) |
| How the system changes | New deployment with automatic rollback |
| How the base is extended | Signed add-ons (ADR-007) |
| UI toolkit for our apps | GTK4; CPUI for the Task Manager, a trial M10.8 judges ([ADR-004](ADR-004-adaptive-apps.md)) |
| Look | One design token set |

**Everything else is reused, not written:** Linux kernel, Alpine's musl and OpenRC base, Mesa graphics drivers, PipeWire (audio), NetworkManager, BlueZ (Bluetooth), UPower (battery), greetd (login), Flatpak, and desktop portals. The A/B updater is our own `edel update`, because no established one is packaged for Alpine stable (ADR-006).

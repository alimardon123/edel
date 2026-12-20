# ADR-005: The long-term compatibility promise (platform levels)

**Status:** Proposed
**Date:** 2026-10-01, amended 2026-10-06 (the long channel's goal, ADR-009), amended 2026-11-03 (the long support design: kept years, dates shown, no module store), amended 2026-12-19 (Alpine's own apps, each with its own libraries)
**Deciders:** Alimardon
**Extends:** ADR-003 (which decouples apps from the base)

## Context

Releases should come often (every six or twelve months), yet systems from 10 to 20 years ago should stay compatible, including installing an app released yesterday on a system that is ten years old.

There are two directions, and they are very different in difficulty:

| Direction | Example | Difficulty |
|-----------|---------|------------|
| Backward | A 2026 app on a 2040 system | Achievable. The kernel never breaks existing programs, and ADR-003 keeps old runtimes installable. |
| Forward | A 2036 app on a 2026 system | Hard. The old system must understand the new app's package, fetch its runtime, and have a kernel with the features that runtime uses. |

A reality check: Windows 7 (2009) got new Chrome versions until early 2023 (Chrome 109), roughly 13 years, and Steam dropped it at the start of 2024. Even Windows' forward compatibility ends after a decade or so, and it usually ends because app makers stop testing old systems, not because the OS can't.

## Decision

### 1. Split the system into three layers with different update rules

| Layer | Contents | Update rule |
|-------|----------|-------------|
| Base | Kernel, drivers, musl user-space, shell | Yearly release, two years of fixes (ADR-003) |
| **App platform** | App installer (Flatpak), portals, runtimes, graphics drivers for runtimes | **Updated on every base back to the oldest supported level, independently of the base** |
| Apps | Everything the user installs | Any time |

The middle layer is the key. Because the app platform is self-contained and updates on its own, a ten-year-old base still runs today's installer and can download today's runtimes. That is what makes "yesterday's app on a ten-year-old system" possible.

### 2. Platform levels (the same idea as Android API levels)

Each yearly release defines a **platform level**: a numbered, published contract listing the minimum kernel features, the portal versions and the runtimes available.

- Apps declare the **minimum level** they need. A store on an old system only offers apps it can run, so nothing installs and then fails.
- New runtimes are built to work on the kernel of the oldest supported level, falling back gracefully when a newer kernel feature is missing.
- Portals (the system APIs apps call for files, screenshots, notifications) only ever **add** versions; nothing is removed.
- Old runtimes stay downloadable **forever** from an archive, even after their security fixes end.
- Graphics drivers for old runtimes keep being rebuilt for the promised window (ADR-003, section 5).

This puts the choice where it belongs: an app that wants to reach old systems targets an old level; an app that needs brand-new features targets a new level, exactly as Android developers do today.

### 3. The promise, in plain words

| Promise | Commitment | Design target |
|---------|-----------|---------------|
| Old apps keep working on new systems | 10 years guaranteed | 20 years |
| New apps can install on old systems | 10 years for apps that target the oldest supported level | Not promised beyond 10 |

Why not promise 20 years forward: no operating system has done it, and over 20 years the hardware itself changes (new CPU types, new graphics APIs). Promise what can be kept, and design for more.

### 4. Old *apps* yes, old *bases* only with care

A base past its two years of fixes still runs apps, but it no longer gets security fixes, and the system says so clearly. The real goal is that nobody *needs* to stay on an old base: because every update is atomic and can be rolled back (ADR-006), updating is safe, and because apps don't depend on the base (ADR-003), updating doesn't break them. The 10-year forward promise is a safety net for frozen fleets and for devices that can no longer get new kernels, such as some phones.

A longer-support base channel for enterprises, servers and fleets, with ten years as its goal, can be added later. It costs real maintenance, so it waits until someone can carry it (ADR-009, roadmap M11.5).

**Long support decision (2026-11-03):** Alimardon asked for a system and apps that last 10 to 20 years, with "one fix ... applied to every other version", apps "backward and forward compatible" yet light and native, and Alpine's or another distribution's packages usable as apps. Two designs, web research and three reviews (`/mnt/project-files/reviews/2026-11-03-*`) ended where this ADR already stands, made concrete: machines and apps live long, versions do not. Every machine follows the newest version by default, updated whole and rolled back on its own (ADR-006); a kept year (M8.5) gives servers, appliances and fleets only fixes for two years, while desktops and laptops always take the newest (Alimardon, 2026-11-03, as the desktop's community packages get fixes for about six months), its channel named by its year, its machines staying on it until its date (Alimardon, 2026-11-03, 1A and 2A); `updates.version` holds one version within its dates (M8.41); every version shows the date its fixes end (M8.44); a daily watch and the monthly rebuild bring one fix to every live version (M8.43). Apps stay Flatpaks: their runtime travels with them, so old apps run on new systems and new apps on old ones as far as the app platform, kept current on every live version (section 1, M10.1), allows. Apps built from Alpine's or another distribution's packages come as Flatpaks too, once M10.10's measurement says so, never as a second format.

**Alpine's own apps decision (2026-12-19):** Alimardon asked again for Alpine's own small apps, and after the tests of M10.10 (#716, #723, #730) gave the go to plan them: each app is a Flatpak whose runtime is only its own libraries, Alpine's packages left where Alpine put them, rebuilt every month from the newest Alpine stable and never patched by us. Twenty apps were 433 MB to download, ran the same on Alpine 3.19 to 3.25, Debian and Fedora, kept their data across three Alpine branches and a move to another machine, and went back one by one on newer data. The years belong to each app's ID, its data and the doors of section 2, not its binaries; a monthly run of the oldest builds guards them (M10.12 to M10.16). Not built: a store of system modules, a frozen core kept for ten years, frozen drivers, apps loading the machine's graphics drivers. They cost more mechanisms than the gain, and the reviews found each breaks rollback, the add-ons' rule of never laying files over the slot, or ADR-003. A ten-year kernel for the long channel is M11.5's seam.

### 5. Other CPU types

Over long periods apps meet new CPU types. On arm64 devices, x86_64-only apps (many games, some commercial apps) need an emulation layer such as FEX-Emu or box64. This belongs in the app platform layer too, so it can improve without a base release.

## Options Considered

| Option | Verdict |
|--------|---------|
| A. Three layers with an independent app platform and platform levels | **Recommended** |
| B. Freeze the base for 10 years (classic long-term support) | Rejected. Very expensive, and users are stuck with old features, which is the opposite of "fresh". |
| C. Ship every library version side by side in the base (the Windows side-by-side model) | Rejected for the base. Flatpak runtimes already do this, outside the base. |

## Consequences

- **Easier:** frequent releases without breaking anyone; a clear, checkable promise for developers and companies.
- **Harder:** the app platform must be tested on every supported base level, so CI needs one test machine image per level; the runtime archive and driver rebuilds grow over time.
- **Revisit:** whether to extend the forward window once there is data on how many users sit on old levels.

## Action Items

1. [x] Write the platform level 1 contract (kernel floor, portals, runtimes) (M8.8, 2026-10-17: `platform/level-1.toml`, explained in [platform-levels.md](platform-levels.md), kept by `edel image build`).
2. [ ] Make the app platform installable and updatable separately from the base.
3. [ ] Add CI that installs the newest apps on the oldest supported base image.
4. [ ] Set up the permanent runtime archive.
5. [ ] Build Alpine's own apps as Flatpaks of our own, each with its own libraries, monthly, tested before each is published, and run the oldest builds every month (M10.12 to M10.16).

## Sources

- [Chrome support for Windows 7 ending with Chrome 109 (gHacks)](https://www.ghacks.net/2023/01/18/here-is-what-happens-when-you-try-to-install-and-run-unsupported-browsers-on-windows-7/)
- [Steam ending Windows 7 support on 1 January 2024 (Steam community)](https://steamcommunity.com/discussions/forum/0/4030224296643120864)

The kernel compatibility rule, Android API levels and FEX-Emu/box64 come from general knowledge.

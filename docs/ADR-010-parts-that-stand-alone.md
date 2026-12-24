# ADR-010: Every part can be changed, dropped or stand on its own

**Status:** Proposed
**Date:** 2026-10-06, amended 2026-10-06 (one owner for every fact)
**Deciders:** Alimardon
**Extends:** ADR-002 (its separable desktop decision becomes the rule for every part; one line amended here)
**Related:** ADR-007 (add-ons), ADR-008 (features, keys and presets as the ways to change things), [ADR-009](ADR-009-enterprise-the-same-system-at-work.md) (enterprise pieces added later), [design principles](DESIGN-PRINCIPLES.md), [roadmap](ROADMAP.md)

## Context

On 2026-10-06 Alimardon asked that "overall our code, our system ... the architecture ... everything is flexible and modular to be changed, easy to be changed later. So that in the future we can change, add, modify, drop and do some extra things without a headache." They added: "if some of the things that we are building is really good and can be used for other projects, then if it's modular, then that means it can those can be a separate project that can be run on its own", recalled that they had asked the same of the desktop, and asked that the "same philosophy, same goal should be applied to any other places that we are building".

Much of this exists. ADR-008 made features, presets and settings things we add, swap or drop as files. ADR-002's separable desktop decision (2026-10-04) keeps the compositor and shell-ui able to ship on their own, and M5.15 checks it. But the rule covers only the desktop, and nothing checks it yet for the other parts we write: the updater and boot guard, the image builder, the settings file library, the design tokens and the CI harness. ADR-009 also leaves doors open for later (a long channel, a systemd adapter add-on, enterprise security), and those doors are only cheap if the parts stay apart.

## Decision

### 1. The parts, and what each could become

| Part | Where it lives | Could stand alone as | Its seam |
|---|---|---|---|
| The desktop: compositor, shell-ui, design tokens and icons | `crates/compositor`, `crates/shell-ui`, `design/` | A desktop for other distributions (M5.15) | Wayland and D-Bus protocols; the files `edel::places` names |
| Settings | `crates/settings` (M5.6) | The desktop's settings app | The settings file, through `edel::settings` |
| The settings file library: `edel::settings`, `features`, `presets`, `shortcuts`, `tokens` | `crates/edel` (library target) | A library for one-file machine descriptions | TOML files with a format number |
| The updater and the boot guard: `edel update`, `rollback`, `status`, `boot guard`, the GRUB environment | `crates/edel` | A/B updates for other small distributions and devices | GPT partition labels, GRUB's environment block with RAUC's names, `release.toml` |
| The image builder: `edel image build` and feature files | `crates/edel`, `features/`, `images/` | Images from feature files on Alpine | Feature and image TOML files, apk |
| The test harness: `ci/qmp.py`, `desktop-test`, `edel-testclient` | `ci/`, `crates/testclient` | Testing a Wayland desktop in QEMU | QMP, the session's state file |

### 2. The rules every part keeps

1. **Parts meet only through plain files and standard protocols.** Each file has a format number (TOML); the protocols are Wayland, D-Bus and the portals. No part reaches into another part's code or internal state.
2. **Edel OS's places are named in one module.** A part reads or writes Edel OS's paths only through `edel::places`, which falls back to the standard places (the XDG base directories) where Edel OS's own are absent. M5.15a does this for the desktop, and M8.13 for the other parts.
3. **Dependencies go one way.** The library never depends on the binaries; the compositor and shell-ui never depend on each other; nothing depends on the test harness; the desktop uses the `edel` library without its command-line feature (no network or signing code).
4. **Each part is tested on its own**, and its AGENTS.md says in one line what it needs from outside ("Stands alone: ...").
5. **New things come in through doors that already exist:**
   - a feature or an add-on for the system (ADR-007, ADR-008);
   - a key for a setting, added within its format (ADR-008);
   - a preset for a layout, and a token for a look;
   - a module behind an interface we already have: a window policy, a panel widget, a Settings page, a tiling style;
   - a new format version for a file, with its stepping stone (ADR-008).

   Never a plugin API or runtime-loaded code (ADR-002, ADR-008).
6. **Dropping something is deleting its file, its module and its line.** Readers report a name that is gone and carry on (ADR-008).

### 3. Becoming a separate project waits for Alimardon

Code stays in this one repository with one CI until a part has a user outside Edel OS (Simple). Then it gets its own name, package or repository, on Alimardon's word, since new repositories, packages and names wait for them. A part is ready to leave when CI shows it builds and runs without the rest: M5.15a for the desktop, M8.13 for the others.

### 4. Checked, not remembered

CI checks the seams (M8.13): the dependency rules above with `cargo tree`, no Edel OS path outside `edel::places`, and each library building on its own. A PR that adds a part, a file format or a dependency names the seam it uses in its Principles check.


### 5. One owner for every fact

**One owner decision (2026-10-06):** Alimardon added that "everything in the whole repo, everything in this whole project should be modular, traceable, easily flexible and fixable and changeable, droppable from one place", so that "we will develop rapidly even with some changes even with big changes". So every fact has one owner: a name, a path, a value, a version, a list, a budget, a key, a page, a command, a feature, an image, a preset, a token, an icon or a shortcut is written in exactly one file, and everything else reads it from there or is generated from it. Code reads the owner; shell scripts read it through `edel` or one shared file a test holds equal; docs link to the owner or are generated from it, and say "the settings file", not its name, in prose. Changing a fact is one edit at its owner, dropping it is deleting it there (readers report a name that is gone, ADR-008), and a test catches anything left behind. Each owner file begins with a line saying what it owns and who reads it, and each generated file says what generated it, so every fact can be traced.

| Fact | Owner | Read by |
|---|---|---|
| Colours, sizes, radii, fonts, motion | `design/tokens.toml` | the compositor, shell-ui, Settings, GTK's colour file (generated) |
| The shell's own icons | `design/icons/` | `edel::icons` |
| Layouts | `presets/*.toml` | `edel::presets` |
| Platform levels (M8.8) | `platform/level-*.toml` | `edel::platform`: `edel image build`, `edel platform status`, os-release |
| Profiles (M7.6) | `profiles/*.toml` | `edel::profiles` |
| Built-in themes (M5.12b6a) | `themes/*.toml` | `edel::themes` |
| What an image contains | `features/*.toml` | `edel image build` |
| An image's facts (name, kernel, slot size) | `images/*.toml` | `edel image build`, CI |
| Budgets | `ci/budgets.toml` | `ci/sizes.sh`, desktop-test |
| Settings keys, defaults, values, pages | `edel::settings` (`tests/keys.txt` its append-only record) | `edel`, the compositor, shell-ui, Settings, the settings reference (generated, M6.11) |
| How the person's settings file lays over the machine's: profiles, own presets and themes in use, then key by key, and where each value comes from | `edel::settings::Layers` (the architecture review of 2026-10-31) | the compositor, shell-ui, Settings, `edel settings get`, the tokens |
| Shortcuts | `edel::shortcuts` | the compositor, Settings, `docs/SHORTCUTS.md` (generated) |
| The commands and what each changes (M8.91) | the command table in `crates/edel/src/main.rs`, with `effects.rs` | tab completion, the commands page, the guide on the machine |
| What an AI agent is told about working on Edel OS (M8.91) | `RULES` in `crates/edel/src/guide.rs` | the machine's `AGENTS.md` and its skill |
| Paths and file names, the settings file's name included | `edel::places` | every part; `ci/names.sh`, held equal by a test (M5.25, M5.27) |
| How the desktop draws a corner, a shadow and a colour mix | `edel::draw` (and `edel::tokens::Colour::towards`) | the compositor and shell-ui (M6.17) |
| The base's tools (`rc-update`, `rc-service`, `adduser`, `cryptpw`, `chpasswd`, `mdev`, `zzz` and the like) and their arguments | `edel::base` | the tool's modules; `ci/seams.sh` fails another that names one (M6.17) |
| Words people read, in English | the code that shows them, marked with `edel::i18n`'s `tr` (M5.24a) | `po/PART.pot` (generated), which translators' `LANG/PART.po` follow |
| The channels and where each one's release list is served | `edel::settings::CHANNELS`, `edel::release::channel_list` (M5.8c) | `edel update`, Settings' Channel row |
| Commands and their help | `edel`'s command table (`crates/edel/src/main.rs`) | a command reference (generated, M5.27) |
| What each setting means, its default and who decides it (M6.11) | each key's entry in `edel::settings::KEYS`, read through `edel::key_help` | `edel settings get`, `docs/settings.md` and `docs/defaults.md` (generated) |
| The `edel` command each Settings button runs, and its page (M6.11) | `crates/settings/src/actions.rs` | the Settings pages; a test holds it to the command reference |
| Which key a Settings row shows, and why a key has none (M6.11) | `edel::settings_rows` (its reasons in `crates/settings/src/rows.rs`) | the Settings pages and search, the search of the app menu and the search bar (M8.110b); a test holds it to the key table |
| The Alpine branch and the build container, and the branch's last days of fixes (M8.44) | one owner M5.27 names (today written in 24 files) | the image definitions, CI, docs; the days, through os-release's `SUPPORT_END` (`edel::version::fixes_until`) and `release.toml`'s `fixes_until` |
| Decisions | the ADRs | everything |
| The plan | `docs/ROADMAP.md` | every session |
| What changed in the plan, and why | `docs/plan-log/`, one file per change (up to 2026-12-22, the closed list in `docs/ROADMAP.md`) | every session |
| How we work | the `AGENTS.md` files (each folder's `CLAUDE.md` only imports its own) | every session |

M5.27 moves what is written twice today to its owner and adds the check, `ci/one-place.sh`, for the kinds of fact with a cheap pattern (Edel OS's places, colours and the Alpine branch); the other owners hold by their readers' tests, and a new kind with a cheap pattern gets its line in the check in the PR that adds it; M5.25 does it first for the settings file and the names. A fact with no owner gets one before anyone writes it a second time.

## Options Considered

| Option | Verdict |
|---|---|
| A. The rules above, checked in CI, in one repository | **Recommended**: modular now, with no new parts and no extra releases to run |
| B. Split each part into its own repository now | Rejected: more CI, versions and releases for one person (Simple); done later, part by part, when a part has a user outside Edel OS |
| C. A plugin or module system loaded at run time | Rejected (ADR-002, ADR-008): a fifth part in all but name, and a security and compatibility surface |
| D. Leave it to good habits | Rejected: the desktop's rule needed a CI check (M5.15a) to stay true, and so will the others |

Not built, and defended: a plugin API, runtime-loaded modules, a component registry, a separate repository per crate before anyone outside uses one.

## Consequences

- **Easier:**
  - lifting a part out for another project;
  - replacing a part, such as another updater or another compositor, by touching one seam;
  - enterprise pieces (ADR-009) arriving later as add-ons and features;
  - a maintainer finding where a change belongs.
- **Harder:** a few paths move behind `edel::places`; each PR keeps a little discipline about its seams.
- **Revisit:** when a part gets a user outside Edel OS (its own repository and package), and when a seam check proves too strict for a real need.
- **Amends ADR-002:** the separable desktop decision becomes the first case of this rule.
- **Cost:** one CI script, one module grown and one line in each crate's CLAUDE.md, now its AGENTS.md (M8.13); M5.15a already planned the rest for the desktop. One owner for every fact is one more step (M5.27) and one more check, and saves every later rename from a search through the repository.

## Action Items

1. [ ] `edel::places` for the desktop (M5.15a), then for the updater, the image builder and the library (M8.13).
2. [ ] `ci/seams.sh` in the Rust checks job (M8.13).
3. [ ] A "Stands alone" line in each crate's AGENTS.md (M8.13).
4. [x] The fewest-parts map in DESIGN-PRINCIPLES.md shows what each part could stand alone as (done 2026-10-06 in this ADR's PR).
5. [x] One owner for every fact (done 2026-10-06, M5.27): what is written twice today moved to its owner, owner and generated-file headers, and `ci/one-place.sh` (M5.27).

## Principles check

- **Reliable:** a seam that CI checks keeps a change in one part from breaking another, and a fact with one owner cannot drift out of step with its copies.
- **Simple:** one repository, the doors we already have, no plugin API; a part's whole boundary is files and protocols; one place to change each fact.
- **Efficient:** places are found once at start, and there is no run-time layer between parts.
- **Scalable:** parts can serve other projects and devices, and enterprise pieces arrive as add-ons.
- **Versatile:** things change by swapping or adding a part through a door that exists, not by adding options.
- **Traded off:** Simple pays a little ceremony in each PR and one more CI check.

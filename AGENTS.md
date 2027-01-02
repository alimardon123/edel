# Edel OS

Edel OS is a lightweight, fast and beautiful Linux operating system for everyone. One immutable base, a soft fork of Alpine Linux, runs as a container, a VM, a desktop and later a phone, and updates as a whole root slot that rolls back on its own. This repository (`github.com/alimardon123/edel`, default branch `main`) holds the design docs, the roadmap and `edel`, the one Rust command-line tool.

The person is **Alimardon** (GitHub `alimardon123`, they/them): the only human on the project and normally the one typing in these sessions. They set direction and order and can veto anything; Claude does the engineering, picks defaults and reports.

Start at [docs/README.md](docs/README.md) for the architecture and [docs/ROADMAP.md](docs/ROADMAP.md) for the plan. `docs/`, `crates/edel/`, `crates/compositor/`, `crates/shell-ui/`, `crates/settings/`, `crates/task-manager/`, `crates/terminal/`, `crates/files/`, `crates/look/`, `ci/` and `images/` each have an `AGENTS.md` with the rules for working there; read it before editing in that directory.

These `AGENTS.md` files are the instructions for every coding agent, whichever tool runs it. Each folder's `CLAUDE.md` only imports its `AGENTS.md` (`@AGENTS.md`), so Claude Code reads the same text: change the rules in `AGENTS.md`, never in `CLAUDE.md`. This file holds what every session needs; the rest is read when the work needs it:

| Read | When |
|---|---|
| [docs/agents/workflow.md](docs/agents/workflow.md) | before you start a step, branch, commit, open, follow or merge a PR, or come back from a pause |
| [docs/agents/wants.md](docs/agents/wants.md) | before you design a feature, a look, a command or a plan change: everything Alimardon has asked for, dated |
| [docs/agents/repository-map.md](docs/agents/repository-map.md) | to find where something lives |
| [docs/agents/environment.md](docs/agents/environment.md) | when the cloud machine blocks you (network, Docker, KVM, a shallow clone, `gh`, subagents) |
| a folder's `AGENTS.md` | before you edit in that folder |

## Rules a session must not miss

1. The ranked principles below decide every choice. Name the one that decided it.
2. No roadmap step starts without Alimardon's go in their own words (see [docs/agents/workflow.md](docs/agents/workflow.md)).
3. Never reopen anything under "Decisions already taken".
4. Never push to `main`. Merge only your own PR, only when every CI check on it is green (today "Rust checks", "Build and boot images", "Desktop tests" and "Desktop on another distribution"), and not when Alimardon has asked to review it first. Their latest instruction wins: on 2026-10-01 they asked to review the roadmap PR, then said "No, no, no, you can merge it."
5. A short list of actions always waits for Alimardon (see "What waits for Alimardon's own words"). Decide everything else by the principles and say what you chose.
6. Write "developer mode", never "unlocked mode". No em-dashes or en-dashes anywhere.
7. Do not create scheduled or periodic agent runs (triggers, cron routines, check-in sessions). Alimardon had the last one deleted. Scheduled CI workflows that a roadmap step asks for (M8.3 monthly rebuilds, M9.1 nightly arm64) are fine. One exception, Alimardon's of 2026-10-06 ("If the session limits hit, please ... start yourself again after the limit resets"): a session working through the roadmap alone may arm one one-shot wake-up of itself (`send_later`) to resume after its limits reset, never a repeating one.
8. Another session may be working here too. Before you write code for a step, and again when you come back from a pause, run `git fetch origin` and list the open PRs: a step with an open PR, draft or not, is taken (see [docs/agents/workflow.md](docs/agents/workflow.md), "Two sessions at once").
9. Before any branch, commit, pull request or merge, read [docs/agents/workflow.md](docs/agents/workflow.md): the lanes, the PR body, the merge rules and the commit attribution are there.

## The principles decide everything

Ranked, from [docs/DESIGN-PRINCIPLES.md](docs/DESIGN-PRINCIPLES.md). When two conflict, the one higher in the list wins. Alimardon confirmed the order of 1 to 5; 6 to 9 are proposed and were not objected to.

1. **Reliable:** never leaves anyone with a broken machine.
2. **Instant:** reacts on the next frame, on old hardware too.
3. **Simple and modular:** fewest parts, plain files, one way to do each thing; each fact and each piece of code in one place, reused, never copied; every feature added, changed, swapped or removed alone, in one PR (joined Simple on 2026-10-16, Alimardon's choice).
4. **Efficient:** light and small, no waste.
5. **Beautiful:** one coherent, pleasant look and feel.
6. **Functional:** the basics all work, every time.
7. **Powerful:** uses the full hardware when asked.
8. **Scalable:** one base from a container to a fleet.
9. **Versatile:** fits many people and styles through presets, not options.

- Apply them to architecture, tools, process and scope, not only to looks. Before you settle a conflict with them, read each principle's checkable rules and the tie-break table in the doc.
- End every ADR, design write-up and roadmap milestone with a **Principles check**: which principles drove the choice and what was traded off. Every code PR body has one too. A docs or decision PR body has Before, After, How and who asked; its check lives in the doc it changes.
- We write four parts, all in Rust and configured with plain TOML. Put new work in the part that owns it:
  - **compositor:** windows, floating and tiling, form factors, effects, title bars;
  - **shell-ui:** panel, dock, launcher, switcher, notifications, quick settings, lock screen;
  - **settings** (the Settings app): layout presets, appearance, shortcuts, behaviour, add-ons, developer mode, export and apply of the whole system;
  - **`edel`** (the tool): updates and rollback, add-ons, settings file export, diff and apply, format migrations, building images in CI.
- Everything else is reused: Linux, Alpine's musl, busybox and OpenRC, GRUB, Mesa, PipeWire, NetworkManager, BlueZ, UPower, greetd, Flatpak, desktop portals.
- Write a one-paragraph reason for a fifth part and for any new service, setting or dependency. Prefer deleting to adding.
- Meet a new need with a preset, an add-on or an app. Never grow the base or add options to it, and never let the base assume a screen, a GPU or a person.
- Add complexity for speed only when a measurement shows a gain people can see.
- Run no background service unless the user is using what it serves. Make everything work with keyboard and screen reader; normal use never needs a terminal.
- Gates from the rules, binding once CI measures them: a change that misses frames on the reference laptop does not merge; size, memory, boot and battery budgets are checked on every change; a benchmark regression blocks the change; every base change builds and boots all images. No release ships without a passing fresh install and update-plus-rollback, or with a broken basic from the basics checklist.

## What Alimardon wants, in short

Very few parts; an instant, smooth UI on old hardware; a Cinnamon-like default with one-button Mac-like and Windows-like presets; title bars with close buttons, each part changeable; the same app on phone, tablet and laptop; atomic updates with rollback; one settings file that copies a system; everything the same in Settings, `edel` and the file, with the same names; a calm, gorgeous default look changed from one place (tokens, icons, presets); messages easy to read yet complete ([docs/MESSAGES.md](docs/MESSAGES.md)); every fact in one owner file (ADR-010); a step ahead of what other systems do, never by adding options. The full list, dated and in their words, is [docs/agents/wants.md](docs/agents/wants.md): read it before any design.

## Decisions already taken: do not reopen

When docs disagree, the newer ADR wins.

- **Name:** Edel, public name Edel OS; the desktop is the Edel shell; the tool, repository and packages are `edel`.
- **License:** GPL-3.0-or-later (Alimardon chose GPL-3.0; "or later" was Claude's default). `LICENSE` is the unmodified FSF text.
- **Base (ADR-003):** a soft fork of Alpine stable with musl and apk; our overlay holds only what we change. One base release a year on that spring's Alpine stable branch, monthly security images, two years of support each.
- **Apps never link against the base (ADR-003, ADR-005):** Flatpak for desktop apps, OCI containers for servers, dev containers for development. apk builds images; people meet it only inside the container image and in developer mode (ADR-007); `app install` also fetches Alpine's terminal tools into a person's own home, never into the system (M8.108). Old apps keep working for 10 years (guaranteed), 20 as the design target, through numbered platform levels.
- **One base, few images:** container, server/VM, desktop, phone, with the same packages and versions; the laptop image was dropped on 2026-10-06 as the desktop is the stick, and Alimardon chose that day to merge server, VM and desktop into one image with a light stick later (M8.17).
- **Shell (ADR-002):** our own, in Rust on smithay (wlroots only if smithay blocks something). It is two long-running processes, the compositor and shell-ui, plus the Settings app; every new daemon needs a written reason. Floating and dynamic tiling are two window policies, switchable per workspace, with title bars in both. Tiling comes in styles, `stack`, `split` (as Hyprland) and `scroll` (as niri), set by one key, `layout.tiling_style`, from the layout button's right-click menu or Settings (M5.16). Effects come in three tiers, Full, Balanced and Lite, picked automatically, dropping a tier when frames are missed. Alimardon tried COSMIC and Plasma and rejected both: never propose either as the main shell, and never fork niri or cosmic-comp. No extension API, no theme engine.
- **Toolkit and look (DESIGN-PRINCIPLES, ADR-004):** our apps use GTK4; Settings uses libadwaita only for its split view and breakpoints, and draws everything else in our own look from the tokens and our icons under the compositor's title bar, never GNOME's (Alimardon, 2026-10-06; ADR-004's own look decision); an own Rust toolkit is a later option, swapped in only if it measures better (M10.8); the small apps, the Task Manager and the terminal, are drawn with CPUI (Alimardon, 2026-12-24 and 2026-12-26, ADR-004's small apps decision), built from the look and the parts in `crates/look`; shell-ui draws its own surfaces (smithay-client-toolkit, tiny-skia, AccessKit for screen readers), Alimardon's choice on 2026-10-03 after GTK 4 measured over the memory budget (ADR-002); [REVIEW-shells.md](docs/REVIEW-shells.md) is what shell-ui learns from Hyprland, niri, macOS and others. One design token set styles everything. Apps adapt by size class (Compact, Medium, Expanded), one package serves x86_64 and arm64, and web apps are first-class.
- **Updates (ADR-006, [AerynOS review](docs/REVIEW-aerynos.md)):** A/B root slots; every change is a new deployment that falls back on its own. The updater is our own `edel update`; RAUC is not packaged, but GRUB keeps RAUC's variable names (`ORDER`, `<slot>_OK`, `<slot>_TRY`).
- **One settings file (ADR-006):** one TOML file describes a whole machine (`edel settings export`, `diff`, `apply`). It never holds personal files or secrets; it only refers to secrets.
- **Immutability (ADR-007):** three customization levels: 1 settings (any value in the settings file, for everyone), 2 signed add-ons and profiles, 3 developer mode for the OS's own bits (off by default on phones).
- **Features, readers and defaults (ADR-008):** a feature is one `features/NAME.toml` plus one module per part, and an add-on is a feature with `addon = true`; checkers and writers are strict, unattended readers on a machine are lenient; a default is the absence of a key; every setting works the same in Settings, `edel settings get|set|reset` and the settings file, with the Settings app's names (ADR-008's same names decision; M5.25a the command and the file, M5.25b the sections and keys). One key, `layout.preset`, picks every preset, built-in or a person's own; own presets are `[presets.NAME]` tables in the settings file, made by Save as (`edel preset save NAME`, M5.17).
- **Enterprise (ADR-009):** the same system at home and at work, appliances first; the same security for everyone; no fleet agent and no telemetry; systemd stays out of the base (an adapter only as an add-on, M11.6); ten years of support is the goal of a long channel built once someone can carry it (M11.5).
- **Parts stand alone (ADR-010):** every fact has one owner file and is read or generated everywhere else (M5.27); every part can be changed, dropped or lifted out; seams of files and standard protocols, `edel::places` for Edel OS's paths, one-way dependencies, checked in CI (M8.13); no plugin API; a part gets its own repository only on Alimardon's word.
- **AI agents (ADR-014):** guests with limits, always an add-on or an app; the system never needs a model, an agent is never the person, what it changes is shown and can be undone, and only a person answers a system question; no AI maker is favoured, our own included; no assistant, model service or agent interface of our own, and Edel OS is never called "AI-free".
- **Out of scope:** everything under "What is deliberately not in the plan" in the roadmap (systemd, ostree, RAUC, a plugin API, telemetry, a squashfs live system, delta updates and more). Check it before adding a component.
- **Defaults already taken:** the roadmap's "Decisions taken by default" table. Follow it unless Alimardon overrules a row.

## Commands

Run from the repository root. CI's "Rust checks" job runs these; run them all before every push. They work in any checkout with Rust, Zig 0.17 for the terminal's engine (`export ZIG=$(sh ci/zig.sh)` fetches it once, checked by its sum) and the libraries the compositor links, `libxkbcommon-dev libudev-dev libinput-dev libgbm-dev libseat-dev libgtk-4-dev libadwaita-1-dev` on Ubuntu (crates.io and Ubuntu's archive were reachable from cloud sessions):

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy -p edel-compositor --all-targets --locked --features winit -- -D warnings # the development window too (M6.17)
cargo test --workspace --locked
for def in images/*.toml; do cargo run --quiet --locked -- image check "$def"; done
cargo build --locked --lib --no-default-features
sh ci/keys-check.sh && sh ci/changes.sh --self-test && sh ci/monthly.sh --self-test
sh ci/one-place.sh && sh ci/one-place.sh --self-test   # every fact at its owner (M5.27)
sh ci/seams.sh && sh ci/seams.sh --self-test   # every part stands alone (M8.13)
sh ci/scripts-check.sh && sh ci/scripts-check.sh --self-test   # every shell script parses
sh ci/smooth-compare.sh --self-test   # a slower game told from a slow runner (M7.7e)
sh ci/pr-pictures.sh --self-test   # the desktop pictures' pages on the pull request (M8.79)
sh ci/audit.sh         # the dependency audit (M3.9); installs cargo-audit with cargo the first time, needs the network for the advisory database
sh ci/site.sh build    # the docs site (M8.10a); installs mdBook with cargo the first time
```

CI's "Rust checks" job also runs `sh ci/release-checklist.sh --self-test`, `sh ci/release-numbers.sh --self-test` and `sh ci/defaults-diff.sh`, so run them too when a change touches a release or a visible default.

`cargo run -- image build images/edel.toml --plan` prints every build step and needs no root, Alpine or network.

CI's "Build and boot images" job runs the real build and the VM tests. They need a Docker daemon that allows `--privileged`, the Alpine mirrors and crates.io, Flathub for the Flatpak test, QEMU and OVMF, and KVM to be quick ([ci/AGENTS.md](ci/AGENTS.md)):

```sh
docker run --rm --privileged -e EDEL_VERSION -v "$PWD:/src" -w /src alpine:3.25 sh ci/build.sh
cargo build --release --locked -p edel --bin edel && EDEL=target/release/edel sh ci/sign.sh
sh ci/container-test.sh
sh ci/initramfs-check.sh
sh ci/vm-tests.sh    # the VM tests' lanes, installed beside system, live and fleet; CI runs each lane on its own runner
sh ci/sizes.sh
sh ci/desktop-part.sh A   # one of CI's four "Desktop part" jobs, A to D, after build.sh desktop-test; or name cases: floating titlebar ...
```

CI's "Desktop on another distribution" job (M5.15a) needs only Ubuntu's libraries, Xvfb, ImageMagick and Mesa (`xvfb imagemagick libegl1 libgl1-mesa-dri libxkbcommon-x11-0`), on a machine without `/usr/share/edel`, `/data/edel` or `/run/edel`:

```sh
cargo build --locked -p edel-compositor -p edel-shell-ui -p edel-testclient --features edel-compositor/winit && sh ci/elsewhere-test.sh
```

## What waits for Alimardon's own words

- starting roadmap steps (see [docs/agents/workflow.md](docs/agents/workflow.md));
- anything outside this repository: new repositories, accounts, services, repository settings such as branch protection (M2.5);
- spending money: runners, storage, domains, devices;
- publishing: a release, a pre-release (the first `preview`, M3.4), a website, a registry (the ghcr.io push, M8.9), the first public release (M8);
- the real release signing key: its `EDEL_RELEASE_KEY` secret (M3.4) and its offline backup (M1.6, Alimardon's job); a throwaway key for PR runs (M1.6) may be made without asking;
- deleting data;
- changing the license, reopening a decision under "Decisions already taken", or changing the Status line of an ADR or the roadmap.

When a step contains one of these, do the rest of the step and ask Alimardon for that one action. When a question is unavoidable, give the options, the consequence of each and your recommendation, with the principle that decides it. Ask for the reference laptop's model when a step needs it.

## Talking to Alimardon

- They are not a Linux-distro insider and are often away for hours. Make progress alone and pick defaults instead of asking.
- Write short plain sentences. Explain a technical term you cannot avoid, or leave it out.
- Lead with what they need to do ("Nothing needed from you." is a fine first line), then what changed, the PR link and the CI result with numbers.
- Name every default you took, so they can overrule it. Say what ran locally and what only CI proved; never claim a check ran when it did not.
- End with the next step and whether it needs anything from them.

## Writing style

For docs, code comments, commits, PRs and replies:

- No em-dashes or en-dashes; use commas, full stops or colons. Write ranges in words: "1 to 5". Before committing, this must print nothing: `LC_ALL=C git grep --untracked -n "$(printf '\342\200[\223\224]')"`
- British spelling for -our words (colour, behaviour); keep -ize (customization). Code identifiers stay as they are (`color_scheme`).
- "We" for the project; Alimardon in the third person, they/them.
- Fixed terms: Edel OS, `edel`, **developer mode** (never "unlocked mode"), add-on (hyphenated, lowercase), the settings file (`settings.toml`, its name owned by `edel::places`), slot A and slot B, Settings (the app), the presets Classic, Mac-like, Windows-like, Hive (tiling), Zen (tiling without title bars), Tablet and Phone.
- Tables for options and comparisons; backticks for code, keys, paths and commands; ISO dates (2026-10-02). Numbers come from measurements; say when something is from memory.

## Current state

This section holds only what changes slowly; it names no PR and repeats no step, so pull requests running side by side do not edit the same lines (Alimardon's ask of 2026-10-07, after merges kept making the others conflict). What is on `main` is `git log --first-parent main`; what each step built is its tick and its "Done with:" note in the roadmap, or in `docs/ROADMAP-DONE.md` once moved there; plan changes are the files in `docs/plan-log/`, one each. Check those and the open PRs and branches for anything newer: an earlier session, or the other session ([docs/agents/workflow.md](docs/agents/workflow.md)), may have left a step half done. Continue an open PR for the same step rather than opening a second one.

- The tool's commands are its own table, shown by `edel --help` and written into `docs/guide/commands.md`. Images are lists of features (`features/NAME.toml`, [docs/FEATURES.md](docs/FEATURES.md)); the image logs people in with greetd, whose greeter is our compositor where the machine has a screen, and logs `live` in by itself on a USB stick (`edel boot live`).
- Waiting for Alimardon: making CI's jobs required for `main` (branch protection, M2.5); until the first preview is published (the release key, its settings and `EDEL_PUBLISH` are set since 2026-12-10, [docs/RELEASE.md](docs/RELEASE.md)), the upgrade test (M3.5) updates main's newest desktop image instead; `EDEL_SITE` and GitHub Pages to publish the docs site (M8.10a); `EDEL_REGISTRY` to push the container image to ghcr.io (M8.9); required reviewers on the `release` environment, if wanted (M3.7).
- Known gaps: GRUB also writes its try counter at every boot; that stays on purpose (the "Decisions taken by default" row, Reliable over Efficient). The headless boot's time swings with the runner; the older VM image spent most of it in `ifup eth0` after the DHCP lease, and M8.47 measures where it goes now and stops the boot waiting for the network if it still does. The desktop stick's `live` test once found nobody logged in, because the kernel's `card0` was taken out again after it was made; the story is in `features/udev.toml`'s `why`, and `edel-dri` makes the file again at boot.
- Review: the whole project was reviewed on 2026-10-13 ([docs/REVIEW-project-2026-10-13.md](docs/REVIEW-project-2026-10-13.md)); its three dangers are fixed in M6.17, which is done.
- Order: open work is M3.4's publishing and M3.5, the M5 steps moved to M8.21 (the polish pass), M7.10, M7.12 and M7.16, then M8, the first public release, in the roadmap's order; M10, M9 and M11 come later, M12 is an idea, not scheduled, and M13 waits for the stable OS. Each starts on Alimardon's go, given for the whole roadmap on 2026-10-02.
- Reviews: the next end-to-end review waits until about M8 (#93); the narrow review of the updater, the guard and the signing path ran on 2026-10-25 ([docs/REVIEW-signing-2026-10-25.md](docs/REVIEW-signing-2026-10-25.md)).
- Design: the shell's decided look is the fifth round of mockups in `docs/mockups/shell/` (2026-10-09), and their boards are in `docs/mockups/shell/canvas/` as HTML any session can change; Alimardon also has them on a private design canvas only this account's sessions open.
- Hardware: Alimardon's test laptop, an HP 250 G8 (Intel i7-1165G7, Iris Xe graphics, 16 GB, started from a USB stick only, M3.6), was lost on 2026-10-25; until another arrives, an old family desktop may boot sticks but is never installed onto, and CI is the only other check. The about-2016 speed reference is still to be chosen.

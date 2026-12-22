# Image definitions

An image definition is a TOML file here; `edel image build` turns it into an image. Since M4.0 a definition lists features (`features/NAME.toml` at the repository root, [docs/FEATURES.md](../docs/FEATURES.md)) and holds only image facts; packages, services, kernel modules, mkinitfs features, health files and files come only from the features. The schema, the feature lookup and the merge are in `crates/edel/src/def.rs`, the feature file reader in `features.rs`, the build steps in `image.rs`. Two exist for release, both format 2, Alpine `v3.24` (`main` and `community`), `x86_64`:

What each definition holds, every key of the schema and what the main features' folders carry are in [DEFINITIONS.md](DEFINITIONS.md); read the lines of what you change before editing it.

Check a definition with `cargo run --quiet --locked -- image check images/edel.toml` (it prints `<name>-<arch>: ok (<n> features, <m> packages)` and checks every feature file strictly); list its build steps with `cargo run -- image build images/edel.toml --plan`.

## Schema (strict: an unknown key fails)

The schema is strict: an unknown key fails. Its keys are in [DEFINITIONS.md](DEFINITIONS.md#schema-strict-an-unknown-key-fails).

## Rules

- A new package or service goes into a feature, with its reason in the feature's `why` (principle 3; the build refuses a feature without one). Keep `e2fsprogs-extra` in `ab-boot`: it gives `edel update` its `tune2fs`, and the A/B test failed without it. Keep `libgcc` there too: the `edel` that Alpine's cargo builds links against `libgcc_s.so.1`.
- A program of ours (`edel-compositor`, later shell-ui and Settings) goes into a feature's `programs`; `edel image build` copies it from beside itself, so `ci/build.sh` builds the whole workspace first, and the feature lists the libraries it links in `packages` (`readelf -d` shows them), because apk does not see a copied program.
- A service in a feature's `[services]` is linked into its runlevel and needs `/etc/init.d/NAME` from a package or a feature's directory, or the build fails. Release images enable services only through features, never through committed runlevel links.
- Each feature's `features/NAME/` is copied over the image with `cp -R` in the order the definition lists the features, after packages and before services; no file may be shipped by two features. Copies are owned by root and keep their git mode, so commit scripts and init scripts as executable (100755; `git ls-files -s` shows it).
- ADR-006 aims for OS defaults under `/usr` and an `/etc` that holds only what an administrator changed. Today only `os-release` follows it; `etc/issue`, `motd`, `fstab`, `inittab`, `network/interfaces` and the init scripts still live in `/etc`. They move only in a roadmap step (M1.4 notes: "later, our own defaults move to `/usr`"), never as a side change.
- Lessons from the one image (M8.17a): a kernel package may pull in a whole class of packages through a virtual need (`linux-lts` takes every `linux-firmware-*`, over 1 GiB, unless one is listed, so the `kernel` feature lists `linux-firmware-none`); check a new package with `apk add --simulate` in the build container before CI. A boot with no settings file must still switch the services (`machine::boot_services`), or a machine with no screen starts the desktop. The watchdog module sits in `slot.cfg`'s `modules=` and its margin in the watchdog arguments, so a test that removes it edits `modules=` only.
- The build locks root's password (`*`); access comes later from keys or the settings file. Never ship a user or a default password (ADR-008).
- CI greps text from the features: `Welcome to Edel OS` (`base/etc/issue`), a `PRETTY_NAME` starting `Edel OS `, the hostname `edel` (`edel login:`), `Starting sshd` (only once the settings file turns `services.ssh` on, as the boot test's console key does) and the `edel update` output. Change them only together with the `ci/` scripts.
- Test-only files and CI-only definitions and features never go here or in `features/`: they live under `ci/` and reach a test image through `--files` or a definition under `ci/` with its own `features/` beside it.
- Shell code in the features is busybox POSIX sh: `#!/bin/sh` (or `#!/sbin/openrc-run`), `set -eu` in scripts, tabs.

## Coming changes (roadmap)

Make each change only in its step, and take the details from the step itself, not from here. Steps that touch this directory:

- The image's health with a screen is `default-runlevel compositor` (M4.8: `health = ["compositor"]` in `features/compositor.toml`): its guard waits for `/run/edel/session/ready`, which the greeter's compositor writes. With no graphics card the guard waits for `EDEL_HEALTH_SCREEN` instead of that file (M8.17), which is the health of the `screen` features no other feature lists.
- Definitions stay strict in every format.

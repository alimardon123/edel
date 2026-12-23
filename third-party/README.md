# Code of other projects, with a fix of theirs we cannot wait for

One folder per project, exactly as its release was published but for the fix named here, and nothing of our own. A folder goes as soon as a release holds its fix. Cargo reads it through `[patch.crates-io]` in the root `Cargo.toml`; it is not part of our workspace, so our formatting and lints leave it alone.

## `smithay/`

smithay 0.7.0 from crates.io (MIT, `LICENSE.txt`), without its examples, benchmarks and lock file.

- **The fix:** upstream's commit [`298ebc9a`](https://github.com/Smithay/smithay/commit/298ebc9aafd3894e1ff819af224da4902d5a6e0c) (2026-06-01, smithay issue 1651), whole and unchanged, in `src/backend/drm/compositor/mod.rs`, `src/backend/drm/surface/mod.rs` and `src/backend/drm/surface/gbm.rs`.
- **Why:** with each frame smithay names the areas that changed (`FB_DAMAGE_CLIPS`), and on a turned screen it named them unturned. A driver that copies only those areas, as the firmware's framebuffer, plain virtual cards and laptop panels that refresh themselves do, then left part of the glass showing the old picture (Alimardon's family PC, 2026-12-23). No public call of smithay corrects or leaves out the areas.
- **Why a copy:** 0.7.1 does not hold the fix, and upstream's own branch is more than 300 commits past 0.7.0, too much untried change for six lines (Reliable over Simple).
- **Beyond the fix, in `Cargo.toml` only:** the examples and benchmarks are not named, and its warnings are off.
- **It goes when:** a smithay release later than 0.7.1 holds the fix: move `crates/compositor/Cargo.toml` to it, and delete this folder and the `[patch.crates-io]` table.
- **CI's proof:** the `rotation` case of `ci/desktop-test.sh` changes the mode on a turned screen and looks at the edge that stayed old.

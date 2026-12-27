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

## `cpui-ghostty/`

cpui-ghostty 0.2.0 from crates.io (Apache-2.0, `LICENSE`): Ghostty's terminal as a widget of CPUI, for our terminal (M8.117), without its examples, tests and lock file.

- **The change:** in `Cargo.toml` it takes CPUI 0.4.3, the version our small apps pin, where the release asks for 0.2; the examples and tests are not named, and its warnings are off. In `src/input.rs` and `src/widget.rs`, what a slow frame collected (`TypedOrder`) reaches the shell in the order it was typed: Enter overtook the last letters before. In its sources, four small functions more: `track_cursor` and `text_between` (`src/engine.rs`), and `child_id` and `foreground` (`src/pty.rs`). Each row says by itself that it changed (`row_revisions` in `src/widget.rs`), so a typed letter has one row drawn anew by us and by the compositor, where it was the whole terminal; `set_inks` draws single runs in another colour, and `set_ghost` faint words after the cursor.
- **Why a copy:** two versions of CPUI in one program do not fit together, and no release takes 0.4 yet.
- **It goes when:** a release takes the CPUI our apps pin and has those four, the order, the rows and the colours.

## `cpui-render/`

cpui-render 0.4.3 from crates.io (Apache-2.0, `LICENSE`): the part of CPUI that draws our small apps and hands the picture to the compositor, without its lock file.

- **The change:** in `src/present/wayland.rs` alone. A window made to be seen through (`Options::transparent`) tells the compositor so with every frame, even when every pixel is solid, and the desktop then draws all that lies under it and blends the window over that. Now the painted part of each frame is looked at, and a window with nothing to see through says it is opaque. In `Cargo.toml` its warnings are off.
- **Why:** the Terminal's opacity changes while it is open, so its window has to be made for it; at 100 percent, as it starts, typing cost the compositor twice the processor time of a solid window.
- **It goes when:** a release says it by itself.

## `ghostty-vt-sys/`

ghostty-vt-sys 0.9.0+ghostty-vt.1.0.1 from crates.io (Apache-2.0, `LICENSE`; Ghostty itself is MIT, `LICENSE-GHOSTTY`): builds Ghostty's terminal engine, libghostty-vt, with Zig from the maker's own release, whose sums `GHOSTTY.lock` pins, and links it in. Without its binding generator and lock file.

- **The change:** `zig_target` in `build.rs` also knows Alpine's own Rust targets, `x86_64-alpine-linux-musl` and `aarch64-alpine-linux-musl`. In `Cargo.toml` the generator is not named, and its warnings are off.
- **It goes when:** a release knows them.

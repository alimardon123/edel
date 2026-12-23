# Spike: glibc beside musl, as an add-on

**Date:** 2026-12-23 (roadmap M10.23)
**Asked by:** Alimardon, who asked on 2026-12-22 whether Edel OS could carry glibc, as most downloaded programs need it, and chose on 2026-12-23, after [the comparison with Debian](SPIKE-debian-base.md), to have it before the first public release.

## Verdict

**Keep it.** With the add-on, 16 of the 17 downloaded tools that Edel OS alone could not start ran, and so did all 16 Python packages. It takes 4.2 MiB on disk, and none of the system's own programs loads a file of it.

| The step's limit | Found |
|---|---|
| At least three in four of the listed tools run without libraries added for single tools | 16 of 17. .NET wants ICU, a large language library, and runs once told to do without it |
| No more than 30 MB | 4.2 MiB on disk, 3.5 MiB to download |
| No musl program loads one of its files | None: 492 programs and libraries of a test image load exactly the same files with it on and off, and CI checks the programs on every full run |
| Its fixes reach people as fast as the base's | The same path: the daily security watch compares it with Ubuntu's signed index and starts the rebuild. See "Security fixes" |

## What it is

`features/glibc.toml`: six packages of Ubuntu 26.04 LTS (glibc, GCC's three run-time libraries, libcrypt and zlib) in Ubuntu's own folder, `/usr/lib/x86_64-linux-gnu`, where musl does not look. `ci/ubuntu.sh` checks each against Ubuntu's signature and repacks it for apk, so the add-on is built, listed and signed as every other one is.

**One change to the base:** a link, `/lib64`, in the `machine` feature. Downloaded programs name their loader as `/lib64/ld-linux-x86-64.so.2`, and an add-on may only add files under `/usr`. Without the add-on the link leads nowhere, and such a program fails as it did before. The container image does not have it.

Turn it on with `edel settings set addons.installed+=glibc` or on Settings' Add-ons page, and restart.

## What ran

Each tool is its maker's own Linux download, given one small task with no network, as an ordinary person, in Alpine 3.25's container image with and without the add-on's packages (`ci/glibc-tools.sh`, the workflow "Downloaded tools"). Tools were tried, not used for a day's work.

| Downloaded | Edel OS alone | With the add-on |
|---|---|---|
| Node.js, Deno, Bun, pnpm | no | run |
| uv, Ruff, Biome | no | run |
| Claude Code | no | runs |
| AWS CLI, DuckDB, SQLite, Neovim | no | run |
| Java (Temurin), Julia, the Rust installer | no | run |
| Miniconda's Python | no | runs |
| .NET SDK | no | no: it stops without ICU. Runs with `DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1` |
| esbuild, Codex, Terraform, kubectl, GitHub CLI, Go, Hugo | run | run |

In Miniconda's Python, `pip` installed these from their makers' ordinary Linux builds, and each was imported: NumPy, pandas, Polars, PyArrow, DuckDB, SciPy, scikit-learn, Matplotlib, OpenCV, Pillow, cryptography, pydantic, lxml, PyTorch, TensorFlow and Pondra. PyTorch and DuckDB also did real work in [the comparison with Debian](SPIKE-debian-base.md#the-same-programs-on-both).

**Memory:** nothing while no such program runs. While one does, the add-on's files hold 2.7 MiB (SQLite) to 4.1 MiB (Node.js), almost all of it shared between programs.

## Security fixes

Ubuntu fixed glibc four times between July and December 2026. Of the flaws in the newest fix, of 2 December, two of medium weight had been public for 21 days and one for 15; one of high weight was fixed before it was made public. From there our part is the same as for Alpine's packages: the daily watch sees it, starts the rebuild, and the release goes out after its full run.

## What it is not

- **Not for desktop apps.** They need many more libraries, graphics included; they come from Flathub.
- **Not a wall.** A tool run this way has all the person's rights, as any command has. A stranger's file belongs in the dev box's or an agent's box.
- **Not for Alpine's own Python.** Its `pip` still asks for musl builds; the packages above need a downloaded Python.
- **Not CUDA.** NVIDIA's own driver has no musl version, and this does not change that.
- **A library that is missing** can give a confusing error: glibc's loader also looks in `/usr/lib`, and may find Alpine's file of the same name, built for musl.

## Beside the dev box

The dev box has a whole Ubuntu with `apt`; the add-on is for a tool that only needs to start. Both can be on at once.

## What this check does not show

A graphics card, arm64 (its loader has another name and place), long use, and tools beyond this list.

## Principles check

- **Functional:** decides. The first thing many people do on a new system is download a tool, and it now starts.
- **Reliable:** the files are in a folder of their own, signed, and roll back with the system; the base gains one link and no library.
- **Simple and modular:** one feature file and one script; dropping it is one PR.
- **Efficient:** 4.2 MiB, only for those who turn it on, and nothing in memory until used.
- **Traded off:** a second maker to follow for fixes, and Ubuntu's archive must answer for an image to be built.

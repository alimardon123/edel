# Download

Every Edel OS release is a GitHub release of this repository, with only the files a person downloads and the signed list; [Try it](TRY-IT.md) says which file to take and how to start it on a USB stick, VirtualBox or QEMU. The update images and add-ons machines take by themselves, and the package lists, bills of materials and security notes, are in a second release beside it, named after it with `-parts` (`preview-parts` for the preview), which the list names by URL (2026-12-10, so a release page shows a few files rather than 82).

Each published version's page also carries its own measured numbers, size, start time and memory beside other systems', with a link to the run that read them.

| Release | Its page | Its signed list |
|---|---|---|
| The newest stable release | [Latest release](https://github.com/alimardon123/edel/releases/latest) | [`release.toml`](https://github.com/alimardon123/edel/releases/latest/download/release.toml) and [its signature](https://github.com/alimardon123/edel/releases/latest/download/release.toml.sig) |
| The preview, replaced by every merge to `main`, for testing only | [Preview](https://github.com/alimardon123/edel/releases/tag/preview) | [`release.toml`](https://github.com/alimardon123/edel/releases/download/preview/release.toml) and [its signature](https://github.com/alimardon123/edel/releases/download/preview/release.toml.sig) |
| Every release ever made, kept for good | [All releases](https://github.com/alimardon123/edel/releases) | On each release's page |

Until the first preview is published (roadmap M3.4), these pages are empty, and the newest images come from CI, as [Try it](TRY-IT.md#get-the-images) says.

## NVIDIA graphics

NVIDIA cards run on the open driver (the kernel's nouveau and Mesa's NVK) that the stick, the ISO and the virtual machine disk carry and a machine with such a card takes by itself, not on NVIDIA's own driver, which is built for another C library than ours. Cards from the GeForce GTX 16 and RTX 20 series on run at full speed with it. Older cards (GTX 10 series and before) start and show the desktop, but the open driver cannot raise their clock, so games run slowly on them. Intel and AMD graphics need nothing extra.

On a laptop with two graphics chips, Steam and the games that ask for the strong one open on it by themselves, and a right click on any other app that is not open offers Open on NVIDIA graphics.

## Check what you downloaded

Each release's `release.toml` lists every file of the release with its sha256 sum: the update images and add-ons, in its parts release, under `[[images]]` and `[[addons]]`, and the disks, the container image and the package lists under `[[downloads]]`, each by its bytes as downloaded. `release.toml.sig` is the list's signature, made with the release key in CI ([Releases](RELEASE.md)), so one signature covers every file.

1. **The list.** With `edel` on any Linux machine, `edel release verify --keys KEYS release.toml` checks `release.toml.sig` against the public keys in `KEYS`, a folder holding the `.pub` files of `images/keys/` in this repository, and says which key signed it or why it refuses it.
2. **The file.** `sha256sum edel-x86_64.img.gz` (on Windows, `certutil -hashfile edel-x86_64.img.gz SHA256`) prints the file's sum; it must be the `sha256` of its `[[downloads]]` entry in that list.

A list signed with CI's throwaway key, which pull requests use, is never published, so a release's signature is always the release key's.

## Security fixes

The monthly rebuild makes a new release from Alpine's fixes on the first of each month ([Security fixes](SECURITY.md)), and [Backports](backports.md) lists the base packages whose fixes we carry ourselves.

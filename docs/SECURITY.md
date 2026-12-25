# Security fixes

How Edel OS takes Alpine's security fixes, and how to read what every image is made of. For what CI publishes and the release key, see [RELEASE.md](RELEASE.md).

## Where fixes come from

Every image is built from the Alpine branch `features/base.toml` names (ADR-003), and a build takes the newest packages that branch has that day. So a fix reaches people as soon as an image is built after Alpine ships it: there is no lock file to bump, only a build to run. Two things make sure one runs:

- **Every change** builds every image again, and the build fails when an image lacks a fix Alpine already ships (`ci/bom.sh advisories`, M8.12).
- **The monthly rebuild** (M8.3) builds everything once a month even when nothing else changed, and turns it into a release.

## The monthly rebuild

The workflow "Monthly rebuild" (`.github/workflows/monthly.yml`) runs at 03:17 UTC on the 1st of each month, and from the Actions tab whenever someone starts it by hand (Run workflow), say after a serious advisory.

| Step | What happens |
|---|---|
| The rebuild starts | `ci/monthly.sh prepare` reads the newest digest of Alpine's container for the branch and writes it, with the date, into `features/base.toml`; it compares the newest published release's package lists (or the preview's) with the versions on the branch today |
| A pull request opens | The branch `monthly/YYYY-MM` and a pull request into `main`, whose body lists every package that changed, image by image, as `-` old and `+` new lines |
| CI runs | The workflow starts the full "CI" run on that branch: every image is built from the branch as it is that day and every test runs, as for any change. The run's summary also shows each image's packages against the preview (`ci/package-report.sh`) and its open advisories |
| It merges | Once all four checks are green, the pull request is merged like any other. Merging tags the merge `vYYYY.MM.0` (the month's first release; a second fix release that month is `.1`) and starts "CI" on the tag |
| A draft release | The tag's run builds, tests, signs and, when publishing is on (`EDEL_PUBLISH`, [RELEASE.md](RELEASE.md)), makes the draft release with its checklist; it is published as every release is |

The rebuild changes no look and no default: only the build container's digest and the packages move. Its lists are signed afresh, so a machine's release list never runs out (lists expire 60 days after signing).

**A kept release (M8.5)** is rebuilt the same way: the workflow does each of `main` and every `release/YYYY` branch in turn, with the branch `monthly/release-YYYY/YYYY-MM` and a pull request into that release's branch, tested by the full run. Its merge tags nothing yet: which channel a kept release's machines follow, so a newer base never reaches them as an update and an older one never reaches the newer base's, is Alimardon's to decide when the first release is cut. CI on `release/*` refuses a commit changing `design/` or `presets/` unless its subject starts `look-fix:` (`ci/look-fix.sh`), and never gives a `release/*` push the release key.

## The daily security watch

The workflow "Security watch" (`.github/workflows/watch.yml`, M8.43) runs at 05:41 UTC every day. For `main` it downloads the bills of materials of the newest published release (the preview's while none is published), images and add-ons, with `ci/monthly.sh fetch`, and checks them with `ci/bom.sh advisories` against Alpine's security database. The `glibc` add-on's packages, repacked from Ubuntu's (M10.23), it compares with Ubuntu's own signed index, where any newer one is a missing fix. When Alpine or Ubuntu ships a fix that release lacks, it starts "Monthly rebuild" for that base at once, with a branch of its own day, `monthly/YYYY-MM-DD`, whose merge tags `vYYYY.MM.D`; the rebuild then goes through the full run and the checklist as the month's does. When nothing is missing it starts nothing. A kept `release/YYYY` publishes no release of its own yet, so the watch has nothing to check there until it does. Started by hand with `dry_run` set to `yes`, it only says which rebuilds it would start.

So one fix, once Alpine ships it, reaches every live version within a day, through a full tested rebuild, and the monthly rebuild still catches everything else.

A pull request or tag made by a workflow's own token starts no workflow, so the monthly workflow starts "CI" itself (`workflow_dispatch`), on the branch and on the tag. A dispatched run on a tag is signed and published as a pushed tag is; a dispatched run on a branch is a dry run, as a pull request's is.

**One switch for Alimardon:** GitHub lets a workflow open pull requests only once the repository allows it (Settings, Actions, General, Workflow permissions, "Allow GitHub Actions to create and approve pull requests"). Until then the rebuild still pushes its branch and runs CI, and its run summary links the page where the pull request is opened by hand with one button.

## Reading the package lists and the bills of materials

Every image comes with three files, in the release and in each CI run's artefact `edel-images`, and so does every add-on, as `IMAGE.ADDON.packages`, `IMAGE.ADDON.cdx.json` and `IMAGE.ADDON.vex.json`, holding only the packages the add-on adds to its image (M8.42); CI checks every one of them against Alpine's advisories:

| File | What it holds | Use it to |
|---|---|---|
| `IMAGE.packages` | One installed package a line, `name-version`, for example `musl-1.2.5-r10` | Compare two releases with `diff`, or check one package with `grep '^openssl-' IMAGE.packages` |
| `IMAGE.cdx.json` | The same packages as a CycloneDX 1.6 bill of materials: each one's version, licence (an SPDX id or expression where apk's words are SPDX's), `purl` (`pkg:apk/alpine/NAME@VERSION`) and apk origin (its source package) | Feed a scanner that reads CycloneDX, or find which source package an installed one comes from |
| `IMAGE.vex.json` | Its security status (CycloneDX VEX), made from Alpine's security database when the image was built: each known CVE of its packages as `resolved` (the image has the fix), `in_triage` (a fix the image lacks, with the response `update` when Alpine already ships it, which the next rebuild takes) or `not_affected` (Alpine lists it as never affecting its package) | Give a scanner the statuses with the bill of materials, so it stops flagging what is fixed |

Alpine's advisories name source packages (`openssl`), while images install the packages built from them (`libcrypto3`, `libssl3`); the bill of materials' origin joins the two. An apk version ends in `-rN`, the package's own build number: `openssl-3.5.8-r0` is newer than `openssl-3.5.1-r0`, and `-r1` is a rebuild of the same version, often for a fix.

## A changed system never starts

Since M8.88 every slot carries a seal and dm-verity's hash tree after its file system (`docs/FORMATS.md`). The initramfs opens the slot through it, so the kernel checks every block it reads: a slot whose seal is missing or wrong stops at its start, and one damaged or changed later stops the machine when the changed block is read. Either way the machine starts again, and GRUB's tries bring it back on the other slot (ADR-006).

What it does not do yet: the loader, the kernel and the initramfs are read before the seal is checked, so someone with the disk in their hands who changes the system and also writes a new seal can still start it. Secure Boot with our own key (M10.6) closes that, by signing what GRUB reads.

## AI agents start closed

Since M8.89's part a, each agent app of the AI agents add-on starts with no home folder, none of the keys the SSH and GPG agents hold, none of the saved logins and no way to run the host's commands, and it reaches the session and system buses only through Flatpak's filter (ADR-014). The person opens one thing at a time for one agent, on its page under Settings' Apps, with `edel settings set` or in the settings file: one folder in the home (`apps.folder`), the keys (`apps.keys`) or the logins (`apps.logins`). All of it is lines of the agent's own Flatpak override, which shell-ui writes in the person's session, so nothing new runs.

An allowed folder reaches the agent only as its own copy (part b): what it changes there stays there until the person runs `edel app accept`, which refuses a file they changed meanwhile, and `edel app discard` drops it. Settings lists the changes on the agent's page with Accept and Discard, and a notification says when an agent that ended left changes (part b2). An agent cannot run the host's commands, so it changes the system only by proposing settings (part c1): it writes `KEY=VALUE` lines, as `edel settings set` takes them, to `$XDG_CONFIG_HOME/edel/proposal` in its sandbox; `edel app proposal ID` and the agent's page in Settings show them with the value each has now, and they are made only when the person confirms with their own password, for exactly the text shown (its digest). A proposal never touches an agent's own reach, accounts or developer mode. A command-line agent runs in a box of its own (`edel-agent-box NAME`, part c2): a rootless podman container whose home is the agent's own folder, with no socket, key, folder or command of the machine, under the same rules for its copy and its proposals; the person's own dev box, which has their whole home, is not for agents. What it does not do: an agent still has the network, so what it reads it can send away, and it reaches the services of the machine that listen on the local network, as any machine there does.

## Trying it from a stick

The stick's account, `live`, has no password, as there is nobody to ask for one. It may install Edel OS, which `edel` asks about on a screen of its own: it names the disk and what is on it, and only the number it shows, typed or pressed at the computer itself, starts the install (M8.114). It may also change the few settings of the stick that `edel::stick_rights` names; `edel` refuses it everything else, making an administrator of the stick included.

While you try Edel OS from a stick, a harmful program could change the computer's disks, as on other systems' live sticks. So run only programs you trust there, as you would on a computer of your own. An installed computer has no `live` once a person has an account.

## Principles check

- **Reliable:** fixes are built and tested by the same full run as any change before they reach a release, and a release goes out only through its usual checklist; nothing reaches a machine untested.
- **Simple:** one small workflow and one script reuse the build, the tests and the release path that exist; the package diff is plain text in the pull request.
- **Efficient:** one light job a month, and the one full run a change gets anyway, within the shared limit of CI jobs at once.
- Traded off: a fix lands in a release once a month unless someone starts the rebuild sooner; a daily rebuild would cost a full CI run each day for little gain.

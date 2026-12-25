<!-- Written by a cargo test from edel's own command table,
     crates/edel/src/main.rs; never edit it by hand: change the
     table and run EDEL_WRITE_DOCS=1 cargo test -p edel command_reference. -->

# Commands

`edel` is the one tool of Edel OS: it updates and rolls back the system, applies and describes the settings file, installs Edel OS on a disk and reports on the hardware. Each command below says what `edel COMMAND --help` says. Commands that change the machine need root: an administrator runs them with `doas edel COMMAND`, and some ask the administrator's password first, as `edel rollback` does (roadmap M6.5). Each says whether it changes anything; `--plan` shows a change without making it.

| Command | What it does |
|---|---|
| `edel update` | Install a newer Edel OS into the other slot from RELEASE, or from this machine's channel when none is named; it starts at the next restart, and falls back on its own if it fails |
| `edel rollback` | Go back to the version in the other slot, the one before the last update; it starts at the next restart |
| `edel factory-reset` | Erase every account, every person's files and this machine's settings, keeping the default apps and the version of Edel OS, and restart into a first start: the machine as new; encrypted data keeps its passphrase, so to give the computer away, install Edel OS on it from a stick instead |
| `edel backup` | backup: your files' history on a protected install, a point of the homes every hour kept like a calendar; a file comes back beside the current one |
| `edel status` | Show whether the machine is up to date, its data encrypted and its firewall on, then the version running now and the one in the other slot, the desktop's effect tier while a session runs, and which log to read when the last boot or desktop session went wrong |
| `edel platform` | platform: what apps can count on from this system, its platform level, kept by every later release |
| `edel restart` | Restart this machine now: the system's own reboot, through doas when you are not root |
| `edel shutdown` | Shut this machine down now: the system's own poweroff, through doas when you are not root |
| `edel suspend` | Suspend this machine to memory now; a key or the power button wakes it |
| `edel power` | power: how hard the machine works, its power profile; shell-ui sets it on battery and on the charger, as power.on_battery says |
| `edel install` | Install Edel OS on another disk, erasing it: the running system becomes slot A, and FILE the new machine's settings |
| `edel report` | Print what an issue about this machine needs, as TOML: the release, kernel, boot time, memory in use, PCI devices, the kernel log, and the last lines of the system log and of the desktop sessions' logs |
| `edel settings` | settings: this machine's settings (its configuration), the same as in the Settings app; alone, it lists the pages |
| `edel image` | Build and inspect Edel OS images |
| `edel theme` | theme: a look as a set of pictures and appearance values, built in or your own; the Appearance page of Settings shows the same ones |
| `edel preset` | preset: a layout, built in or your own, kept as the layout in use; the Layout page of Settings shows the same ones |
| `edel addon` | addon: software beside the system, such as more fonts or printing, that comes at the next restart and goes as easily; the same as in the settings file's addons.installed |
| `edel desktop` | desktop: turn the desktop off, leaving a text screen from the next restart, or bring it back; your files and settings stay |
| `edel web-app` | web-app: a website made an app, with its own window, name and icon in the launcher; it runs in Firefox with a profile of its own |
| `edel app` | app: find, install, remove, list and update apps, or put one back on its version before its last update; the short form, app, is the same command (your own apps; doas for the default apps) |

## Exit statuses

What a command ends with, for scripts (`echo $?`).

| Status | Means |
|---|---|
| 0 | Done, or nothing to do |
| 1 | Failed; the line on standard error says what, why and what to do. `edel settings diff` also ends so when apply would change something, and `edel settings check` when it finds a mistake |
| 2 | The command line was wrong: an unknown command or option, or a value missing |
| 3 | The command needs a yes and got none, or there was no terminal to ask on; nothing was changed. Without a terminal, add `--yes` once you have read the plan |
| 67 | The password was wrong; nothing was changed |
| 69 | A download failed: the network or the server could not be reached |
| 77 | Refused, and nothing was changed: most often only an administrator may do it; the line on standard error says why |
| 141 | The program reading the output stopped reading, as `head` does |

## `edel update [RELEASE] [OPTIONS]`

Install a newer Edel OS into the other slot from RELEASE, or from this machine's channel when none is named; it starts at the next restart, and falls back on its own if it fails.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `RELEASE` | The release: its release.toml, a path or an http(s) URL (its .sig and image beside it), or with --unsigned a slot image or a block device holding one; without it, the list of the channel this machine follows (updates.channel), or of --channel |
| `--check` | Only check the version RELEASE holds against this one; change nothing |
| `--toml` | With --check, print it as TOML, for scripts; the guide's scripts.md lists the keys |
| `--plan` | Only show what the update would do here, having checked the release and this machine; change nothing |
| `--allow-downgrade` | Install even when the release is not newer than this system |
| `--channel CHANNEL` | Take a release list for this channel once, rather than the one this machine follows (updates.channel) |
| `--allow-http` | Read RELEASE over plain http (for a local test server) |
| `--unsigned` | Install a slot image without a signed release.toml (for testing) |
| `--automatic` | Do what updates.automatic says: nothing, check, install, or install and restart inside updates.restart_window, as the hourly timer does |

## `edel rollback [OPTIONS]`

Go back to the version in the other slot, the one before the last update; it starts at the next restart.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `--plan` | Only show which version would start next, changing nothing |

## `edel factory-reset [OPTIONS]`

Erase every account, every person's files and this machine's settings, keeping the default apps and the version of Edel OS, and restart into a first start: the machine as new; encrypted data keeps its passphrase, so to give the computer away, install Edel OS on it from a stick instead.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `--yes` | Erase without asking for the machine's name, for scripts |
| `--plan` | Only show what goes and what stays, changing nothing |

## `edel backup`

backup: your files' history on a protected install, a point of the homes every hour kept like a calendar; a file comes back beside the current one.

### `edel backup now`

Take a point of the homes' history now, letting go of the points the calendar no longer keeps and, while the disk is nearly full, of the oldest; each start, the hourly job and edel settings apply run it.

It changes something. It adds a point to your files' history and touches no file of yours.

### `edel backup list`

List the points of your files' history, newest first, and the subvolumes in your home that history leaves out.

It only reads and changes nothing.

### `edel backup restore PATH [OPTIONS]`

Copy a file or folder back from a point of the history, beside the current one and never over it, as yourself.

It changes something. The file comes back beside the current one, never over it.

| | What it does |
|---|---|
| `PATH` | The file or folder, such as ~/notes.txt; it may be gone now |
| `--from TIME` | The point, as edel backup list shows it, or its start in UTC, such as 2026-12-20 for that day's last point |

### `edel backup forget PATH`

Take a file or folder out of every point of the history for good, once it is deleted from the home.

It changes something. It refuses a file that is still in the home, so it takes out only what you deleted already; that cannot be undone.

| | What it does |
|---|---|
| `PATH` | The file or folder, such as /home/ali/old-letter.txt |

### `edel backup disk`

The backup disk: a USB disk the history is sent to, encrypted, so a lost computer's files are kept and a point can be sent to it again.

#### `edel backup disk list`

List the disks a backup can go to: removable disks that are not this system's and have nothing mounted, and which one is this machine's.

It only reads and changes nothing.

#### `edel backup disk make DEVICE [OPTIONS]`

Erase DEVICE and make it this machine's backup disk: encrypted, with the passphrase you type and a key this machine keeps; sends the history to it at once.

It changes something. It names the disk it erases and asks you to type that name first.

| | What it does |
|---|---|
| `DEVICE` | The disk, such as /dev/sdb (edel backup disk list shows them) |
| `--yes` | Erase it without asking to type its name first |

#### `edel backup disk forget`

Stop using this machine's backup disk: the disk keeps everything and opens with its passphrase, but this machine no longer sends to it.

It changes something. The disk keeps everything and still opens with its passphrase.

### `edel backup send [OPTIONS]`

Send the newest point of the history to the backup disk, the part it lacks only; the hourly job sends with --if-due, which waits for a day to pass since the last send.

It changes something. It writes only to the backup disk, your files' newest point.

| | What it does |
|---|---|
| `--if-due` | Send only when the last send is a day old or more, and say nothing otherwise (the hourly job uses it) |

### `edel backup check [OPTIONS]`

Check every file for damage: disks can change what they hold without a word, and this finds it. Damaged files are named by edel backup list to their owner, and come back from the backup disk when it has them.

It changes something. It only writes down what it found; your files stay as they are.

| | What it does |
|---|---|
| `--if-due` | Check only once a month, gently and on mains power, and go on with a check that was stopped (the hourly job uses it) |

### `edel backup restore-machine DEVICE`

Bring everyone's files, accounts and settings back from the backup disk DEVICE, on a computer nobody has an account on yet, such as a new one; asks the disk's passphrase, and the disk goes on as this computer's backup disk.

It changes something. The computer it is for has no account yet; another computer that used the disk stops backing up to it.

| | What it does |
|---|---|
| `DEVICE` | The disk, such as /dev/sdb |

## `edel status [OPTIONS]`

Show whether the machine is up to date, its data encrypted and its firewall on, then the version running now and the one in the other slot, the desktop's effect tier while a session runs, and which log to read when the last boot or desktop session went wrong.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

## `edel platform`

platform: what apps can count on from this system, its platform level, kept by every later release.

### `edel platform status [OPTIONS]`

Show this system's platform level: its kernel, Flatpak and portal versions against the level's floors, and its runtimes.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

## `edel restart`

Restart this machine now: the system's own reboot, through doas when you are not root.

It changes something. Its name says all it does.

## `edel shutdown`

Shut this machine down now: the system's own poweroff, through doas when you are not root.

It changes something. Its name says all it does.

## `edel suspend`

Suspend this machine to memory now; a key or the power button wakes it.

It changes something. Its name says all it does.

## `edel power`

power: how hard the machine works, its power profile; shell-ui sets it on battery and on the charger, as power.on_battery says.

### `edel power profile [NAME] [OPTIONS]`

Show the power profile and the processor's hint, or set both: power-saver, balanced or performance.

It changes something. Without NAME it only shows; with one it sets just that, and the old name sets it back.

| | What it does |
|---|---|
| `NAME` | The profile to set, as power.on_battery names them |
| `--toml` | Print them as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel power charge-full`

Charge to 100 percent once, for a trip: the charge limit comes back once it is unplugged, or at the next start.

It changes something. It ends by itself once the charger is unplugged.

## `edel install [DISK] [OPTIONS]`

Install Edel OS on another disk, erasing it: the running system becomes slot A, and FILE the new machine's settings.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `DISK` | The disk, such as /dev/sda; without it, the disks are listed and one is asked for |
| `--settings FILE` | The settings file the new machine starts with, a path or an https:// address; without it, a few questions are asked on the terminal and their answers become it |
| `--list` | List the disks Edel OS could install on, and change nothing |
| `--find-settings` | Look on every other disk, or on the Edel OS stick's own EDEL-ESP drive, for a settings file to install with (the settings file, at its top or in EFI/edel) and print it, changing nothing |
| `--plan` | Only show the plan: what would be erased and written; change nothing |
| `--yes` | Erase the disk without asking, for unattended installs; without it and without a terminal, install shows its plan and exits 3 |
| `--new-password-stdin` | Read the password of the settings file's one person from the first line of standard input (after the administrator's, with --password-stdin), as Settings' installer page gives it |
| `--encrypt` | Encrypt the data partition with the password the install gives its person, or a passphrase asked for; laptops and computers with a screen are encrypted unless --no-encrypt |
| `--no-encrypt` | Leave the data partition plain, readable by whoever has the disk |
| `--protect-files` | Protect your files: keep the data partition on btrfs, with checksums that catch damage and a history of the homes (ADR-013); without it, ext4 as before |
| `--online LIST` | Download the newest signed release and install it, instead of a copy of this system: from --online=LIST, a release.toml address or path, or without it the list of the channel this stick follows |
| `--allow-http` | Take the --online list and its files over plain http://, for a local test server; the signature still checks them |
| `--unattended` | Install as the settings file's [install] table says, with nobody at the keyboard, once this slot is confirmed; without the table, do nothing (docs/FLEET.md) |

## `edel report [OPTIONS]`

Print what an issue about this machine needs, as TOML: the release, kernel, boot time, memory in use, PCI devices, the kernel log, and the last lines of the system log and of the desktop sessions' logs.

It changes something. It only writes the report's own file, which you can read before you send it.

| | What it does |
|---|---|
| `--esp` | Write it to /EFI/edel/report.toml on the EFI system partition instead, where any computer can read it from the disk or stick |
| `--battery MINUTES` | Also measure the battery for MINUTES (5 or more) with the computer left alone and unplugged: watts drawn, how long the processor rested, what woke it, and how deep the last sleep went |

## `edel settings`

settings: this machine's settings (its configuration), the same as in the Settings app; alone, it lists the pages.

### `edel settings get [KEY|PAGE] [OPTIONS]`

Show settings with their values and where each comes from: one key, one page (such as layout), or every page.

It only reads and changes nothing.

| | What it does |
|---|---|
| `KEY|PAGE` | A key such as network.hostname, or a page such as layout |
| `--toml` | Print the settings file's own TOML, for scripts |

### `edel settings set KEY=VALUE...`

Change settings, keeping everything else in the file as it was; the desktop follows its settings at once, apply makes the rest take effect.

It changes something. Look first with `edel settings diff`, the plan of `edel settings apply`.

| | What it does |
|---|---|
| `KEY=VALUE` | KEY=VALUE, one or more, such as network.hostname=lab-1 |

### `edel settings reset KEY... [OPTIONS]`

Give settings back to the release, as the Settings app's Reset does.

It changes something. Look first with `edel settings diff`, the plan of `edel settings apply`.

| | What it does |
|---|---|
| `KEY` | The keys, such as network.hostname |
| `--yes` | Delete developer mode's changes with system.developer_mode without asking |

### `edel settings diff [FILE]`

Show what apply would change, changing nothing; exits 1 when there is anything to change.

It only reads and changes nothing.

| | What it does |
|---|---|
| `FILE` | A settings file; without one, the machine's own |

### `edel settings apply`

Make this machine match its settings: the hostname, people, their ssh keys and developer mode.

It changes something. Look first with `edel settings diff`, the plan of `edel settings apply`.

### `edel settings import FILE`

Make FILE this machine's settings and apply it, such as a file exported on another machine.

It changes something. Look first with `edel settings diff FILE`.

| | What it does |
|---|---|
| `FILE` | The settings file, a path or an https:// address |

### `edel settings export`

Print this machine as a settings file, to keep or to import on another machine, and the /etc files it changed.

It only reads and changes nothing.

### `edel settings check [FILE]`

Check a settings file strictly: every unknown key, value or format, and every key this release does not act on yet, is refused.

It only reads and changes nothing.

| | What it does |
|---|---|
| `FILE` | The settings file, a path or an https:// address; without one, your own file and the machine's |

## `edel image`

Build and inspect Edel OS images.

### `edel image build DEFINITION [OPTIONS]`

Build an image from its definition file (run as root on Alpine).

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `DEFINITION` | Image definition, for example images/edel.toml |
| `--out OUT` | Directory for the finished images and the work area |
| `--files DIR` | Another directory to copy over the image, after the definition's own files; for test images. Can be given more than once |
| `--settings FILE` | A settings file baked in as the image's own, which seeds each machine's first boot; given more than once, the files are merged and a later one wins where two set the same key (docs/FLEET.md) |
| `--addon NAME` | An add-on to build from this image's root, beside the definition's own; for test images. Can be given more than once |
| `--features DIR` | Another directory of feature files to find add-ons in; for test images |
| `--no-addons` | Build none of the definition's own add-ons, only those --addon names; for test images, which need no released add-on |
| `--health-timeout SECS` | Seconds the boot guard waits for health before the watchdog restarts the machine, instead of the definition's; for test images |
| `--slot-mib MIB` | Size of each slot in MiB, instead of the definition's; for test images, such as the install test's live disk, which has the desktop stick's small slots |
| `--public-key FILE` | Another public key that may sign updates, after the definition's own; for test images. Can be given more than once |
| `--loader-tag TAG` | A tag written into grub.cfg so the boot loader differs from an untagged build, and onto the slot's command line as edel.tag=TAG; for test images |
| `--version VERSION` | The release version written into the image, such as 2026.10.3; without it the image keeps its development version |
| `--channel CHANNEL` | The channel written into the image, such as preview or stable |
| `--apk-cache DIR` | An apk cache to share between the images of one build, so they all install from one package index |
| `--repository DIR` | Our own apk repository, such as out/packages/packages from ci/packages.sh, with its signing keys in its keys folder; apk takes packages from it before Alpine's, and the image keeps neither |
| `--apps-from URL` | Where the default apps come from: a .flatpakrepo file's address or a Flatpak repository's, such as file:///src/out/apps-repo for a test; Flathub when not given |
| `--apps-url URL` | The address machines update the default apps from, when it is not where the build took them, as for a test image built from a local repository that its VM reaches over HTTP |
| `--app ID` | A default app to install instead of the definition's list; for test images. Can be given more than once |
| `--dropped-app ID` | A default app this image drops, kept for each person who used it, instead of the definition's; for test images. Can be given more than once |
| `--no-compress` | Skip the .gz copy of a VM image's disk (the slot's .gz, the update image, is always made); for test images |
| `--plan` | Only show the plan: every step, changing nothing |

### `edel image check DEFINITION`

Check an image definition without building it.

It only reads and changes nothing.

| | What it does |
|---|---|
| `DEFINITION` | Image definition, for example images/edel.toml |

### `edel image deps LISTS...`

List the images' packages from Alpine community, docs/backports.md.

It only reads and changes nothing.

| | What it does |
|---|---|
| `LISTS` | Package lists the build wrote, for example out/*.packages |

## `edel theme`

theme: a look as a set of pictures and appearance values, built in or your own; the Appearance page of Settings shows the same ones.

### `edel theme list [OPTIONS]`

List the built-in themes, then yours, with the one in use marked.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel theme save NAME`

Keep the theme in use as a theme of yours called NAME, with your changes on top; the screen stays the same.

It changes something. It only adds to the settings file; `edel settings diff` shows what the file changes.

| | What it does |
|---|---|
| `NAME` | A name of letters, digits and hyphens, such as my-aurora |

### `edel theme delete NAME`

Delete one of your themes; the theme in use cannot be deleted.

It changes something. It touches only your own saved ones, never the one in use.

| | What it does |
|---|---|
| `NAME` | The theme's name, as theme list shows it |

### `edel theme reset`

Take your changes off the theme in use, so it shows as it was made.

It changes something. It takes only your own changes off the theme in use.

### `edel theme export NAME [FILE]`

Write a theme, built in or your own, as one NAME.edeltheme file with its pictures, to give to someone or keep; a file is never written over.

It changes something. It only writes the theme's own file.

| | What it does |
|---|---|
| `NAME` | The theme's name, as theme list shows it |
| `FILE` | The file to write; NAME.edeltheme in this folder when none is given |

### `edel theme import FILE`

Add a theme from a .edeltheme file to your themes, with its pictures; the theme in use stays as it is, so choose it with settings set.

It changes something. It only adds to the settings file; `edel settings diff` shows what the file changes.

| | What it does |
|---|---|
| `FILE` | The .edeltheme file to read; a file that does not check is refused |

## `edel preset`

preset: a layout, built in or your own, kept as the layout in use; the Layout page of Settings shows the same ones.

### `edel preset list [OPTIONS]`

List the built-in presets, then yours, with the one in use marked.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel preset save NAME`

Keep the layout in use as a preset of yours called NAME, with your changes on top; the screen stays the same.

It changes something. It only adds to the settings file; `edel settings diff` shows what the file changes.

| | What it does |
|---|---|
| `NAME` | A name of letters, digits and hyphens, such as my-hive |

### `edel preset delete NAME`

Delete one of your presets; the preset in use cannot be deleted.

It changes something. It touches only your own saved ones, never the one in use.

| | What it does |
|---|---|
| `NAME` | The preset's name, as preset list shows it |

## `edel addon`

addon: software beside the system, such as more fonts or printing, that comes at the next restart and goes as easily; the same as in the settings file's addons.installed.

### `edel addon list [OPTIONS]`

List the add-ons of this machine's channel, marked installed, built in or chosen.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

## `edel desktop`

desktop: turn the desktop off, leaving a text screen from the next restart, or bring it back; your files and settings stay.

### `edel desktop on`

Bring the desktop back at the next restart.

It changes something. It changes one line of the settings file, and the other word undoes it.

### `edel desktop off`

Start with a text screen from the next restart, without the desktop.

It changes something. It changes one line of the settings file, and the other word undoes it.

## `edel web-app`

web-app: a website made an app, with its own window, name and icon in the launcher; it runs in Firefox with a profile of its own.

### `edel web-app add URL [OPTIONS]`

Make a website an app with its own window, name and icon in the launcher.

It changes something. It adds one app of yours, which `edel web-app remove` takes away.

| | What it does |
|---|---|
| `URL` | The website, such as example.org or https://example.org |
| `--name NAME` | The app's name in the launcher; the website's host when none is given |

### `edel web-app remove NAME`

Remove one of your web apps and its own profile, by its name.

It changes something. It removes only the web app you name, with its profile.

| | What it does |
|---|---|
| `NAME` | The app's name, as web-app list shows it |

### `edel web-app list [OPTIONS]`

List your web apps, with their websites.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

## `edel app`

app: find, install, remove, list and update apps, or put one back on its version before its last update; the short form, app, is the same command (your own apps; doas for the default apps).

### `edel app find WORDS... [OPTIONS]`

Find apps to install, by what they are called or what they do.

It only reads and changes nothing.

| | What it does |
|---|---|
| `WORDS` | Words such as photo editor, or a part of a name |
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel app info NAME [OPTIONS]`

Show what an app is: its version, licence, size and what it may reach, whether you have it or not.

It only reads and changes nothing.

| | What it does |
|---|---|
| `NAME` | The app's name, such as firefox, or its id, org.mozilla.firefox |
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel app install NAME... [OPTIONS]`

Install apps: for each administrator when you are one, as apps.installed in the settings file keeps them, else for you alone.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `NAME` | The apps' names, such as firefox, or their ids, such as org.mozilla.firefox; put quotes round a name of several words |
| `--plan` | Only say what it would install, from where and for whom, changing nothing |

### `edel app remove NAME... [OPTIONS]`

Remove apps you have, and take them off apps.installed; their data stays unless you say --data.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `NAME` | The apps' names, such as firefox, or their ids, such as org.mozilla.firefox; put quotes round a name of several words |
| `--data` | Delete the apps' data too, which cannot be undone |
| `--plan` | Only say what it would remove, changing nothing |

### `edel app list [OPTIONS]`

List the apps you have, the default apps among them.

It only reads and changes nothing.

| | What it does |
|---|---|
| `--toml` | Print it as TOML, for scripts; the guide's scripts.md lists the keys |

### `edel app update [NAME] [OPTIONS]`

Update your apps, or one of them, also one that stays on an older version since undo-update.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `NAME` | The app's name, such as firefox, or its id; without it, every app of yours but those that stay on an older version |
| `--plan` | Only say what it would update, changing nothing |

### `edel app undo-update NAME [OPTIONS]`

Put an app back on its version before its last update, with its data from just before it, and keep it there until edel app update.

It changes something: `--plan` shows what, changing nothing.

| | What it does |
|---|---|
| `NAME` | The app's name, such as firefox, or its id, org.mozilla.firefox |
| `--plan` | Only say what an undo would bring back, changing nothing |

### `edel app copy ID`

Make the copy an app works on of its folder, when there is none yet.

It changes something. It makes the app's own copy and leaves your folder as it is.

| | What it does |
|---|---|
| `ID` | The app's id, such as org.mozilla.firefox |

### `edel app changes ID [OPTIONS]`

List what the app changed in its copy of the folder.

It only reads and changes nothing.

| | What it does |
|---|---|
| `ID` | The app's id, such as org.mozilla.firefox |
| `--diff` | Also show the changes as diffs |

### `edel app accept ID`

Put the app's changes in the folder, except those you changed meanwhile.

It changes something. Look first with `edel app changes ID --diff`.

| | What it does |
|---|---|
| `ID` | The app's id, such as org.mozilla.firefox |

### `edel app discard ID`

Throw the app's changes to the folder away and make a fresh copy.

It changes something. Look first with `edel app changes ID --diff`; your folder stays as it is.

| | What it does |
|---|---|
| `ID` | The app's id, such as org.mozilla.firefox |

### `edel app proposal ID [OPTIONS]`

Show the changes to the system an AI agent proposes, or make or drop them.

It changes something. Without an option it only shows the changes; `--apply` makes those, as shown.

| | What it does |
|---|---|
| `ID` | The app's id, such as io.github.qwersyk.Newelle |
| `--apply DIGEST` | Make the changes, as shown with this digest; asks your password |
| `--drop` | Throw the proposal away, changing nothing |

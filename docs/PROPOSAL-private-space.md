# Proposal: a private space, a second desktop behind its own password

**Status:** Idea, planned as M8.101 for after the first public release; nothing is built or decided
**Date:** 2026-12-22
**Deciders:** Alimardon
**Related:** M8.2 (the encrypted data partition), M5.10 (the lock screen and the greeter), M7.18 (the keyring), M8.38 (factory reset), M8.100 (bringing everything along to another computer), ADR-011 (your devices as one), ADR-013 (people's files), [design principles](DESIGN-PRINCIPLES.md), [roadmap](ROADMAP.md)

These are notes for the session that takes the step up, so it can start cold. What Alimardon asked for comes first, then how it would look, what it can honestly promise, how it could be built, and what is still open.

## 1. What was asked

On 2026-12-22 Alimardon described phones with "two spaces": "one for most secure things, and that's hard to guess. It has its own system that's invisible to other side, and one is for daily usage, whatever you can let other people can stay there. Each has its own passwords." They asked for it to be written down, so that later "you can get back to these ideas, get familiar with what we going to build, how it looks like". Alimardon sees a design picture before anything is built.

## 2. What other systems do

| System | What it has | What we take |
|---|---|---|
| GrapheneOS | Up to 32 user profiles, each with its own encryption keys, and Android's Private Space. Ending a profile's session puts its keys out of memory. An optional duress password wipes the phone | Separate keys, and closing a space really closes it |
| Android's Private Space (Android 15) | One per device, with its own lock if wanted. Locked, its apps are stopped and gone from the launcher, recent apps, notifications and Settings, and even its entry can be hidden. Google says it cannot always be hidden from someone who connects the phone to a computer, from some apps, or from the device's logs. It is not in the phone's backup | Its honest wording. It warns against apps that must work in the background, and so should we |
| Xiaomi's Second Space | The closest to the ask: each space has its own password, and the lock screen opens the space whose password was typed. A forgotten password means deleting the space with its data | One lock screen, two passwords |
| Qubes OS | Separate virtual machines for separate parts of a life, on the Xen hypervisor; at least 6 GB of memory, 16 GB recommended | Nothing: strong, but far too heavy (Efficient). It guards apps from each other rather than hiding a space |
| VeraCrypt | A hidden volume inside another encrypted volume, and a whole hidden system, made to be impossible to prove. The boot password decides which system starts. Its system encryption is for Windows only | The warning in section 4: even with this design, its manual lists long conditions, advises against flash disks, and under Linux asks for hidden volumes to be used only from a live system |

So the feature Alimardon remembered is GrapheneOS's separation with Second Space's way in. No desktop system we know of has both built in.

## 3. How it would look

- **Making one.** Settings has one row, **Make a private space**, with one sentence. It asks for the person's own password, then a new one for the space, typed twice. It says two things plainly: nobody can bring the space back if its password is forgotten, and who it is hidden from (section 4). The row looks the same afterwards, so Settings never gives away that a space exists.
- **Opening it.** On the normal lock or login screen, under the person's own name, type the space's password instead of the daily one. No button, no hint, no second name. The desktop that opens is a full Edel OS desktop with its own files, apps, logins, wallpaper and settings.
- **Knowing where you are.** Inside, a small mark in the panel's status area says Private space; its menu has **Close private space**. The mark is there only inside.
- **Closing it.** Closing ends its apps and forgets its key. From then on it uses no memory and runs nothing. The daily desktop is where it was, still locked.
- **Its own settings.** Changing its password, backing it up and deleting it are on Settings' page inside the space, nowhere else.
- **A wrong password** looks, sounds and takes the same time whether or not a space exists.
- **On a phone** it is the same: the same lock screen, the same two passwords, the same mark. Only the sizes differ (ADR-004).

## 4. The honest promise

What Settings may say, in these terms: **While it is closed, nobody can read what is in it, even with the disk in their hands. People who use or borrow this computer will not see it. An expert who examines the disk, or an administrator of this computer, can find out that it exists.**

We never say "undetectable". A person whose safety hangs on that word could be hurt by it, so Reliable decides against it. The traces, and what to do with each:

| Trace | What it gives away | What we can do |
|---|---|---|
| The container on the data partition | A large encrypted file, and less free space than the visible files explain | Cannot be hidden from an administrator. Readable names and labels are avoided. On an encrypted disk nobody sees it without the disk's passphrase |
| The account list (`/etc/passwd`, readable by every program) | A second user id and home | No lasting entry: the account exists only while the space is open, and a start after a crash clears it (section 5) |
| System logs (`places::SYSTEM_LOG`) and `edel report` | Logins, mounts, times | The space's own lines are not written, or name nobody; `edel report` is checked for them |
| The session log, the app use record, recent files, thumbnails | App and file names | They already live in the person's home, so they fall inside the container |
| Apps | Names of installed apps | The space's own apps install into its home. The computer's default apps are shared and say nothing |
| The keyring's key (`places::KEYRING_KEYS`) | One file per person, named after them, outside the home | The space's key is kept inside its container, never there |
| The login screen's list of chosen desktops (`places::GREETER_SESSIONS`) | People's names | A space is never written there |
| Update records and copies made before an app update (`places::APP_UNDO_DIR`) | App names and people's names | The space's apps are updated only while it is open, with records inside it |
| History on a protected install, and the backup disk (ADR-013) | Old copies of a file that was moved into the space | Both hold only the homes' folder, so the container stays out by lying elsewhere. A file moved in from the daily home still has old copies: the move offers `edel backup forget` in the same dialog |
| Copies of the container taken at two times | That it is in use, and how much changed | It is never copied without the person asking from inside |
| Compressed memory (zram) and sleep | Pieces of open files in memory | Nothing reaches the disk, as zram is memory only. While the computer sleeps with the space open, its key is in memory, as the whole disk's key is |
| The network | The router and websites see its traffic | Out of reach; the page does not claim otherwise |
| A flash disk's spare blocks | Old encrypted pieces | Unreadable without the key; deleting a space destroys its key slots first |

A computer whose data is not encrypted shows more of these to anyone who takes the disk. The page says so there, and the space's content stays unreadable all the same.

While a space is open, an administrator or a harmful program running as root can read it. Nothing on one computer prevents that, short of Qubes OS's design.

## 5. How it could be built

**A space is a second account of the same person that exists only while it is open.** It has its own user id, home, apps, settings file and keyring, so the desktop, Settings, Flatpak, the portals and the keyring work in it as they do for any person, with no special case. That is what keeps it small.

**Its encryption.** The disk has one key today (M8.2: LUKS2 on the whole data partition), so everyone who can start the computer has it. A space needs its own:

| Option | Verdict |
|---|---|
| A. A LUKS2 container: one file on the data partition, with ext4 inside, opened by its own password | **Recommended to measure first.** One way for ext4 and btrfs disks alike, it hides names, sizes and dates, and it reuses `crypt.rs` and cryptsetup, already in the base. systemd-homed keeps homes this way, which shows it works. Its weak point is room: a file that grows as needed can meet a full disk, and one of fixed size takes its room at once |
| B. fscrypt: the kernel encrypts one folder with its own key | The fallback. Android and GrapheneOS use it, it shares free space with no fixed size, and Alpine 3.25's `linux-lts` has it built in. But it leaves file sizes, dates and permissions readable, and btrfs has no support for it that we could find merged (the patches were still in review in mid 2026), so protected installs would need another way |
| C. A partition of its own | Rejected: it changes the disk layout, the hardest thing to change, and shows itself in every disk tool |
| D. A hidden volume inside another, as VeraCrypt | Rejected: it can overwrite its own data when the outer one fills up (Reliable), and its promise does not hold on flash disks |
| E. A virtual machine per space, as Qubes OS | Rejected: memory, battery and graphics speed (Instant, Efficient) |

The container is encrypted a second time under the disk's own encryption. Whether anyone can feel that is measured, not assumed.

**Opening it.** `greetd.rs` logs in a named person through PAM. Two things are new. A small root step tries the typed password on that person's spaces when their own password does not match, and does the same work when there are none, so the time never tells. And the lock screen, which today checks the password without rights of its own (`unix_chkpwd`), has to reach that same step.

**musl reads accounts only from `/etc/passwd`** and has no plug-ins for it, so the account's line must really be there while the space is open. How it comes and goes safely, and what a crash leaves behind, is the most delicate part of the step.

**Two desktops at once.** Today greetd runs one session. The daily desktop should stay locked and whole behind the open space, so a second session is needed. That is also exactly **switching between two people without logging out**, which Edel OS lacks and families want. Build that first, as a part of its own, useful to everyone; the private space is then its second user.

**What it reuses:** `crypt.rs` (make, open, close, change a password), `data.rs`'s mounting, the greeter and the lock screen, the keyring, `edel settings`, the Backup page. **What is new:** the root step, the account that comes and goes, the second session, one row and one page in Settings. No service, no new package and no fifth part, as far as we can see today. Customization level 1 (ADR-007). It is taken out again by removing its module, its row and its page.

**One exception to ADR-008.** Every setting is the same in Settings, `edel` and the settings file. That a space exists is never written to the settings file, which people share and copy; `edel settings export` has nothing to say about it. The ADR gets a line for this when the step is built.

## 6. When other features meet it

The rule for all of them: **say the same sentence to everyone, space or no space.** Then nothing is lost by surprise, and nothing is given away.

| Feature | What it does |
|---|---|
| Factory reset (M8.38) | Erases it with everything else, and destroys the container's key slots first. Its warning always says that private spaces go too |
| Backup disk (M8.84) | Never includes it by itself, and the Backup page always says so. From inside, the space can be backed up to a disk, encrypted with its own password |
| Bringing everything to another computer (M8.100, planned) | The same: the page always says that private spaces do not come along, and that each can be copied from inside. It then travels closed, as one encrypted file |
| Removing a person | Their spaces go too, and the question always says so |
| A changed daily password | If it equals the space's password, the daily desktop wins and the space cannot be reached. Checking this without giving the space away is open |
| Updates and rollback | Untouched: the container is on the data partition, which no update writes. Its format is LUKS2 and ext4, so any slot opens it |
| Paired devices (ADR-011) | The space is not offered, listed or copied to them; inside, it starts unpaired |
| TPM unlock (M11.2) and fingerprints | Never open a space. Its password is always typed |
| AI agents (ADR-014) | An agent in the daily desktop cannot see it or be told of it |

## 7. Phones

The same design serves both, with two differences to plan for:

- **Short codes.** Six digits protect nothing once the disk can be copied: every code is soon tried. A phone needs its key tied to the phone's own security chip, or a real password for the space. Which chips our phones offer is learned in M9.7.
- **Calls and alarms** belong to the daily space and must ring while the private one is open, without showing it to the caller or in the log.

The daily space must open first after a start, as its passphrase unlocks the disk.

## 8. What to keep open now, at no cost

Homes, keys and places have one owner each, so most of the ground is there. New code should keep to these, and the exceptions named are the ones the step changes:

1. `crypt.rs`'s functions take a device and a name, never "the data partition".
2. A home's path is read from the account, never put together from `/home` and a name. `machine.rs`, which makes the accounts, does put it together today, and `edel report` looks for homes in `places::HOMES`.
3. Everything an app or the desktop remembers about a person goes in their home, never beside it on the data partition. The exceptions found today are `places::KEYRING_KEYS`, `places::APP_UNDO_DIR` and `places::GREETER_SESSIONS`, the desktop each person last chose.
4. The greeter and the lock screen share one look and one password field, and a wrong password has one answer.
5. Nothing new assumes that only one person's session runs. Today greetd's configuration, `places::SEAT_OWNER` and the files in `places::SESSION_DIR` do.
6. History, backups and copies take the homes' folder and a named list, never the whole data partition.

## 9. Still open

- **Room:** does the container grow as needed, or is its size chosen? If it grows, what happens when the disk is full? Decided by the measurement, with Reliable first.
- **Sleep:** by default the space stays open through sleep, as the whole disk does, and asks its password on waking. cryptsetup can also put the key out of memory during sleep (`luksSuspend`). Is that worth the added risk to open files?
- **Closing by itself** after some time unused: it protects more, and it can lose unsaved work.
- **More than one space** for a person: nothing in the design forbids it. Refusing a second would give the first away.
- **A password that erases** (GrapheneOS's duress password): not planned. One mistake and everything is gone (Reliable). Only on Alimardon's word.
- **Opened by the wrong person:** the daily user of a shared account sees nothing, but should an administrator be able to forbid private spaces on a work computer (ADR-009)?

## 10. The order of work

1. A design picture of the row, the lock screen, the mark and the space's page, for Alimardon.
2. The measurement: options A and B on ext4, A on btrfs, against a plain home. Speed, memory, a full disk, a power cut.
3. Switching between two people without logging out.
4. The private space itself, then a review of its security by a second pair of eyes before it ships.
5. The phone's half, in M9.

## Sources

- GrapheneOS: [features](https://grapheneos.org/features) and [FAQ](https://grapheneos.org/faq)
- Android's Private Space: [for developers of the system](https://source.android.com/docs/security/features/private-space) and [Google's help page](https://support.google.com/android/answer/15341885)
- Xiaomi: [Second Space questions](https://www.mi.com/uk/support/faq/details/KA-712199/) and [a forgotten password](https://www.mi.com/global/support/faq/details/KA-11385/)
- Qubes OS: [system requirements](https://doc.qubes-os.org/en/latest/user/hardware/system-requirements.html)
- VeraCrypt: [hidden operating system](https://veracrypt.io/en/VeraCrypt%20Hidden%20Operating%20System.html), [conditions for hidden volumes](https://veracrypt.io/en/Security%20Requirements%20for%20Hidden%20Volumes.html) and [supported systems](https://veracrypt.io/en/Supported%20Systems%20for%20System%20Encryption.html)
- [fscrypt in the kernel's documentation](https://www.kernel.org/doc/html/latest/filesystems/fscrypt.html), [its btrfs patches](https://lkml.iu.edu/2606.0/01796.html), and [systemd-homed's home directories](https://systemd.io/HOME_DIRECTORY/)

Read on 2026-12-22, some of it through a tool that summarises pages, so check a detail again before building on it. Alpine's kernel option was read from its 3.25 configuration. What our own parts do was read from the code, not tested. musl's reading of accounts, `luksSuspend` and the danger to a hidden volume when the outer one fills up are from general knowledge.

## Principles check

- **Reliable:** the promise stops at what we can keep; a full disk, a forgotten password and a backup are said before they hurt; no password that erases.
- **Instant:** opening a space is a login; the double encryption is measured before it is chosen.
- **Simple and modular:** a space is an account, so nothing else needs to know about it; switching people is built once and used twice.
- **Efficient:** closed, it is one file and no process.
- **Beautiful:** one row, one mark, the same lock screen.
- **Traded off:** full secrecy, given up for honesty; one exception to ADR-008's same everywhere; room on the disk that the daily desktop cannot explain.

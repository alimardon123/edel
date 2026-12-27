# The modules of our own files app

What each module holds, one bullet per module. Read the bullets of the modules you change before editing them, and keep them true in the same PR.

- `main.rs`: the program's start: its arguments, the window or the service for other apps, and waiting for the copies still at work when the window has closed.
- `start.rs`: what it is started with: folders, files, archives, `file:`, `trash:` and server addresses, and what of it another app may ask for.
- `service.rs`: "Show in folder" for other apps (`org.freedesktop.FileManager1`): started by the session bus, opens a window and ends ten seconds after the last ask.
- `folder.rs`: reading a folder on a thread, first the names, then sizes and dates; the search; the order files are shown in.
- `work.rs`: what takes a moment: small pictures, how much a folder holds, the start of a text; only what is in view waits in line.
- `kinds.rs`: what kind a file is, its word and its icon, by the end of its name; sizes and dates as people read them.
- `places.rs`: home and its folders, the pinned folders (GTK's own list), the Desktop folder and the links in it, the disks' tops, the files opened last, the room left, and `file:` addresses.
- `views.rs`: how each folder is shown, in one file among the person's state.
- `disk.rs`: the careful steps every change is made of, on open folder handles: place, copy, remove, compare; its three promises stand at its top.
- `jobs.rs`: copy, move, rename one or many, new, a link and its end, Trash, restore, delete, pack, unpack, undo and redo, each one job with its questions and its list of changes.
- `jobs/tests.rs`: those jobs played between two places, on the disks `EDEL_TEST_DISKS` names, with stops, races, a full disk and a kill in the middle.
- `trash.rs`: the Trash all Linux desktops share, the home's and the one of every other disk.
- `names.rs`: new names for many files: what they become and what is wrong with them.
- `pack.rs`: archives through libarchive's `bsdtar`, away from any terminal, with the names it could not write.
- `doing.rs`: the jobs under way, each on its own thread; long ones take turns.
- `details.rs`: what the details page says: all a folder holds, whose it is, who may change it, and changing that.
- `opens.rs`: the apps that open a file and the usual one for its kind, through `gio`.
- `disks.rs`: USB disks and memory cards through udisks2: open, unlock, eject.
- `servers.rs`: Windows shares, SSH, FTP and web folders through GVfs: addresses, connecting with its questions, the list of those known with the names people gave them.
- `keyring.rs`: servers' passwords in the keyring all apps share.
- `ui/mod.rs`: the window: its state, the first frame, hearing what the threads found, tabs, and what each thing a person can do does.
- `ui/tab.rs`: one tab: where it is, what is chosen, the way back, a search in it, and the other half where two folders stand side by side.
- `ui/bars.rs`: the tabs, the row with the path, and the tools.
- `ui/side.rs`: the side list: places, pinned folders, disks, servers and the room left.
- `ui/view.rs`: the files as icons, a list or names alone, one folder or two side by side, the preview and the line at the bottom.
- `ui/menu.rs`: the menu under its button and the one on a right click.
- `ui/keys.rs`: what a person can do, and the key for each.
- `ui/change.rs`: starting the jobs, their progress and their questions, naming in place, dragging.
- `ui/board.rs`: what lies on the clipboard, as other files apps write and read it.
- `ui/exchange.rs`: files on the clipboard and dragged between apps, on a Wayland queue of its own, as the toolkit exchanges only text.
- `ui/many.rs`: the dialog that renames many files.
- `ui/about.rs`: the choice of an app to open with, and the details page.
- `ui/far.rs`: the dialog that connects to a server.
- `ui/bits.rs`: small pieces: shades, buttons, a row of the side list.
- `ui/pictures.rs`: pictures of the window for designing it.
- `ui/tests.rs`: the window without a screen, driven by pointer and keyboard and found by role and name.

# The modules of the Task Manager

What each module holds, one bullet per module, as [crates/settings/LAYOUT.md](../settings/LAYOUT.md) does for Settings. Read the bullets of the modules you change before editing them, and keep them true in the same PR: a new module adds its bullet, a removed one takes its bullet out, a changed one edits only its own bullet.

- `main.rs`: the application's start: the window's app id (`APP_ID`, `edel::places::TASK_MANAGER_APP`), the reading thread (`sampler`), and the single-window rule: a lock file says a first start is running, and a second start activates that window through the window list, then ends.
- `model.rs`: the plain data the parts hand to each other (the readings, the rates, the rows and the sentence), with no system call and no toolkit.
- `machine.rs`: the whole computer's counters (processor, memory, disk, network, power) read from `/proc` and `/sys` and turned into rates between two readings; each parser is a pure function on text.
- `processes.rs`: every process's counters, read from `/proc` once a round, with the costly files (command line, owner, sandbox) read only for a new process or one whose program changed, in buffers reused across the round.
- `connections.rs`: which app the network's bytes belong to, from the kernel's connection list (`sock_diag`) and each process's sockets; the bytes UDP moves that no connection explains are shared out by `share_rest`.
- `graphics.rs`: the graphics cards: how busy each is, its memory, and which app uses it, from each open card file's `fdinfo` and the drivers' files in `/sys`; a sleeping card is only asked whether it sleeps, and a silent driver's use stays unknown.
- `windows.rs`: the windows for Show window and Quit, from the compositor's wlr foreign toplevel protocol, on a Wayland connection of the Task Manager's own; without the protocol the list is empty.
- `ending.rs`: ends a process safely through a pidfd and its start time, so a number reused by another process is never signalled; a process of another account is refused, not ended.
- `apps.rs`: groups processes into one row per app (by program, Flatpak sandbox or parent), with the desktop's and the system's parts as groups of their own.
- `story.rs`: the one sentence at the top of the window about what matters now, from ordered rules, a problem named only after three samples in a row.
- `words.rs`: the numbers people read (sizes, speeds, percents, durations), written as the rest of Edel OS writes them, through `edel::i18n`.
- `sampler.rs`: the reading thread: reads once a second, turns counters into rates, hands the newest picture to the window, reads only the window list while the window cannot be seen, and ends when the window closes.
- `view.rs`: what a person chose in the View menu, the `[task_manager]` keys: read with everybody's look, saved in the person's settings file away from the drawing.
- `ui/mod.rs`: the window: the sentence, the row of tiles and the list of apps with their processes; every toolkit call of the app is in `ui/`, and this module does no reading and no waiting.
- The look, the toolkit's theme and the icons made of the design tokens, and a menu's items are `crates/look`, shared with our other small apps.
- `ui/order.rs`: which rows the list shows and in which order, sorted by a smoothed value and kept in place while the pointer is over the list.
- `ui/tiles.rs`: the tiles at the top, one for each kind of thing however many the computer has, and the card with the larger graph that a click on a tile opens, each a single drawing that a screen reader reads as a button.
- `ui/pictures.rs`: pictures of the window with made-up numbers, one and two graphics cards in light and dark, for designing it: `cargo test -p edel-task-manager pictures -- --ignored` writes them into `out/look/`.
- `ui/tests.rs`: the window without a screen, found by role and name as a screen reader finds it, and driven by pointer and keyboard.

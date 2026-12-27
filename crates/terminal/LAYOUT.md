# The modules of the terminal

What each module holds, one bullet per module, as [crates/settings/LAYOUT.md](../settings/LAYOUT.md) does for Settings. A new module adds its bullet, a removed one takes its bullet out, a changed one edits only its own bullet.

- `main.rs`: the application's start: the command line (the folder to open, a program to run), the window's app id (`edel::places::TERMINAL_APP`) and the window.
- `session.rs`: one shell: the engine, the pseudo-terminal it runs in, started once its pane's size is known, and the commands it ran. The only file that knows the engine.
- `marks.rs`: the shell's marks (OSC 133) found in what it prints, and the list of commands they make, with how each ended and how long it took. No toolkit, no clock of its own.
- `suggest.rs`: what is offered in grey while a person types: the rest of a command of before, from bash's own history, or of a name in the folder being typed, read on a thread of its own.
- `panes.rs`: one tab's split tree: where each pane sits, and which takes the keyboard when one closes.
- `folder.rs`: what the tabs and the status line say about a folder: its short name, its path from home and its Git branch, read from the files, with no program started.
- `prefs.rs`: the `[terminal]` keys of the settings file, read as every part reads its own and saved away from the drawing.
- `ui/mod.rs`: the window: the panes of the open tab and the line at the bottom, which says the folder, the branch and a failed command unless its switch is off.
- `ui/tabs.rs`: the tabs, on top once there are two, and the tools at the end of the line at the bottom: a new tab, splitting, search and the menu.
- `ui/pane.rs`: one pane: the terminal, and over it what we know of its commands (how each went, its time, the fading of its bar) and the search.
- `ui/menu.rs`: the menu, the same one on a right click, and the settings.
- `ui/keys.rs`: what a person can do in the window and the key for each; the menu, the right click and the keyboard all come here.
- `ui/drops.rs`: files dragged onto the window: the Wayland half the toolkit lacks, on a queue and thread of its own that end before the window does.
- `ui/pictures.rs`: pictures of the window with real shells in a home folder made for them, for designing it.
- `ui/tests.rs`: the window without a screen, found by role and name and driven by pointer and keyboard.
- `tests/prompt.rs`: the prompt bar in a real bash: when it is drawn, and whose prompt it leaves alone.

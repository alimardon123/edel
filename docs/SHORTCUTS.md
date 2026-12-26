# Shortcuts

Generated from `ACTIONS` in `crates/edel/src/shortcuts.rs` (roadmap M5.13); a cargo test holds this file to it. Change a shortcut with `edel settings set shortcuts.ACTION=KEYS`, such as `edel settings set shortcuts.close_window=Super+X`, or in `[shortcuts]` of the settings file; `""` unbinds an action, and `edel settings reset shortcuts.ACTION` brings its default back. Modifiers are `Super`, `Ctrl`, `Alt` and `Shift`; the other key is a letter, a digit or one of `Return`, `Tab`, `Space`, `Escape`, `Print`, `BackSpace`, `Delete`, `Insert`, `Home`, `End`, `Page_Up`, `Page_Down`, `Up`, `Down`, `Left`, `Right` and `F1` to `F12`; one modifier alone, such as the launcher's `Super`, is that key tapped with nothing else. A way out (close, launcher, lock) always keeps keys, and no two actions share keys. An action whose step has not landed yet leaves its keys to the app that has the keyboard.

An app gets a key of its own in `[shortcuts.apps]`, by its desktop file id: `"org.gnome.Calculator" = "Super+C"` opens the calculator on Super+C, `edel settings set 'shortcuts.apps={ "org.gnome.Calculator" = "Super+C" }'` writes it, and one app has one shortcut. The person's table replaces the machine's whole. A key a way out, an action the file sets or another app holds cannot be taken; an action's default keys can, and the action then has none.

## Windows

| Action | Keys | What it does | Way out |
|---|---|---|---|
| `close_window` | `Super+Q` | Close the focused window | yes |
| `minimize_window` | `Super+H` | Minimize the focused window; the panel or Alt+Tab brings it back |  |
| `toggle_maximize` | `Super+M` | Maximize the focused window, or give it its size back |  |
| `toggle_fullscreen` | `Super+F` | Make the focused window fill its screen, or leave fullscreen |  |
| `switch_windows` | `Alt+Tab` | Switch windows, the most recently used first, while the modifiers are held; with Shift, back |  |
| `toggle_tiling` | `Super+Y` | Switch this workspace between floating and tiling |  |
| `choose_tiling_style` | `Super+Shift+Y` | Open the layout button's menu of tiling styles, with the keyboard on it |  |
| `focus_window_left` | `Super+Left` | Focus the window to the left of the focused one |  |
| `focus_window_right` | `Super+Right` | Focus the window to the right of the focused one |  |
| `focus_window_up` | `Super+Up` | Focus the window above the focused one |  |
| `focus_window_down` | `Super+Down` | Focus the window below the focused one |  |
| `move_window_left` | `Super+Shift+Left` | Swap the focused window with the one to its left when tiled, or snap it left when floating |  |
| `move_window_right` | `Super+Shift+Right` | Swap the focused window with the one to its right when tiled, or snap it right when floating |  |
| `move_window_up` | `Super+Shift+Up` | Swap the focused window with the one above it when tiled, or snap it up when floating |  |
| `move_window_down` | `Super+Shift+Down` | Swap the focused window with the one below it when tiled, or snap it down when floating |  |
| `arrange_windows_left` | `Super+Alt+Shift+Left` | Arrange every window on the screen, the focused one taking the left half, when floating |  |
| `arrange_windows_right` | `Super+Alt+Shift+Right` | Arrange every window on the screen, the focused one taking the right half, when floating |  |
| `arrange_windows_up` | `Super+Alt+Shift+Up` | Arrange every window on the screen, the focused one taking the top half, when floating |  |
| `arrange_windows_down` | `Super+Alt+Shift+Down` | Arrange every window on the screen, the focused one taking the bottom half, when floating |  |
| `cycle_column_width` | `Super+R` | Make the focused column a third, a half or two thirds of the screen wide, in the scroll style |  |

## Apps

| Action | Keys | What it does | Way out |
|---|---|---|---|
| `open_launcher` | `Super` | Open or close the launcher, Super tapped alone | yes |
| `open_search` | `Super+S` | Open or close the search bar in the middle of the screen |  |
| `open_terminal` | `Super+T` | Open a terminal |  |
| `open_files` | `Super+E` | Opens the files app (default_apps.files) |  |
| `open_browser` | `Super+B` | Opens the web browser (default_apps.browser) |  |
| `open_task_manager` | `Ctrl+Shift+Escape` | Open the Task Manager |  |
| `take_screenshot` | `Print` | Take a screenshot |  |

## Workspaces

| Action | Keys | What it does | Way out |
|---|---|---|---|
| `show_workspaces` | `Super+W` | Open the workspace overview, every workspace in a strip and the shown one's windows spread out, or leave it |  |
| `next_workspace` | `Super+Ctrl+Right` | Show the workspace after the shown one; stops at the last |  |
| `previous_workspace` | `Super+Ctrl+Left` | Show the workspace before the shown one; stops at the first |  |
| `move_to_next_workspace` | `Super+Ctrl+Shift+Right` | Move the focused window to the workspace after the shown one, and follow it |  |
| `move_to_previous_workspace` | `Super+Ctrl+Shift+Left` | Move the focused window to the workspace before the shown one, and follow it |  |
| `go_to_workspace_1` | `Super+1` | Go to workspace 1 |  |
| `go_to_workspace_2` | `Super+2` | Go to workspace 2 |  |
| `go_to_workspace_3` | `Super+3` | Go to workspace 3 |  |
| `go_to_workspace_4` | `Super+4` | Go to workspace 4 |  |
| `go_to_workspace_5` | `Super+5` | Go to workspace 5 |  |
| `go_to_workspace_6` | `Super+6` | Go to workspace 6 |  |
| `go_to_workspace_7` | `Super+7` | Go to workspace 7 |  |
| `go_to_workspace_8` | `Super+8` | Go to workspace 8 |  |
| `go_to_workspace_9` | `Super+9` | Go to workspace 9 |  |
| `move_to_workspace_1` | `Super+Shift+1` | Move the focused window to workspace 1 |  |
| `move_to_workspace_2` | `Super+Shift+2` | Move the focused window to workspace 2 |  |
| `move_to_workspace_3` | `Super+Shift+3` | Move the focused window to workspace 3 |  |
| `move_to_workspace_4` | `Super+Shift+4` | Move the focused window to workspace 4 |  |
| `move_to_workspace_5` | `Super+Shift+5` | Move the focused window to workspace 5 |  |
| `move_to_workspace_6` | `Super+Shift+6` | Move the focused window to workspace 6 |  |
| `move_to_workspace_7` | `Super+Shift+7` | Move the focused window to workspace 7 |  |
| `move_to_workspace_8` | `Super+Shift+8` | Move the focused window to workspace 8 |  |
| `move_to_workspace_9` | `Super+Shift+9` | Move the focused window to workspace 9 |  |

## System

| Action | Keys | What it does | Way out |
|---|---|---|---|
| `lock_screen` | `Super+L` | Lock the screen | yes |
| `next_keyboard_layout` | `Super+Space` | Switch to the next keyboard layout of region.keyboard |  |
| `toggle_game_mode` | `Super+G` | Turn game mode on or off until the next login: a fullscreen game gets variable refresh |  |
| `toggle_frame_rate` | `Super+Shift+G` | Show or hide the frame rate over a fullscreen game until the next login |  |
| `restart_shell` | `Super+Shift+Escape` | Start the panel again after the compositor stopped it, as asked | yes |
| `show_tray` | `Super+Shift+B` | Open or close the tray's apps behind its arrow, with the keyboard on them |  |
| `clipboard_history` | `Super+V` | Open the clipboard history: the last texts and pictures you copied |  |
| `undo_desktop_edit` | `Super+Z` | Undo the change an editor's Done just made, while its Undo bar shows |  |

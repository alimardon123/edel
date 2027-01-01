#!/bin/sh
# desktop-test.sh CASE... (roadmap M4.1 to M4.5): boots the CI desktop image
# (ci/desktop/vm.toml) once, with a virtual GPU, keyboard, tablet and
# mouse, a QMP socket for ci/qmp.py and a second serial port for commands
# to its test service, waits for that service's results on the serial
# console, then runs each CASE against the running VM:
#
#   console     the login prompt on serial, /run/user/UID made with mode
#               0700 by pam_rundir for the autologin, foot's window on a
#               screenshot that is not one colour, and typing `exit` after
#               a click into foot closes it
#   compositor  the compositor's ready line, its effect tier (Full, which
#               CI's session forces, logged, and the same from edel
#               status), the top left corner in the background colour of
#               design/tokens.toml, and its numbers (boot to ready, memory,
#               its RSS, frame p99, idle frames) within ci/budgets.toml,
#               written to the step summary
#   floating    the two test clients where the floating policy puts them,
#               in the state file and in their colours on screen
#   titlebar    every window with a title bar in the token colours and its
#               title on it; a click on two's close button closes it, and
#               dragging one's bar moves it
#   tiling      edel settings set layout.tiling=true, sent to the VM, tiles
#               foot and one side by side with their bars; Super+Y puts
#               them back where they floated, overlapping
#   shape       appearance.gaps=12 and border_width=3 with a red focused
#               border, sent to the VM, tiles foot and one 12 px apart as
#               frames, with one's red border; tiling off and shape default
#               put the release's shape back (M5.12b2b)
#   depth       appearance.window_opacity and window_opacity_unfocused at 90
#               percent, sent to the VM: one's middle is its colour blended
#               over the wallpaper colour at 90 percent; depth default
#               brings 100 back (M5.12b3)
#   text        appearance.text_size = 150 scales the title bars' and the
#               panel's text by half, rounded half up, the title font is
#               changed to Noto Sans and then to a font this system lacks
#               (kept), and text default brings the release's back (M5.12b5)
#   cursor      appearance.cursor_size = 48 and icon_size = 150 through the
#               machine's file: the compositor logs cursor default at 48 px,
#               the arrow is drawn at 48 px (black where a 24 px one is not),
#               shell-ui follows with its icons at a new count, the
#               Arabic and Hindi faces are on the image, and cursor default
#               brings 24 px back (M5.12b5)
#   contrast    appearance.contrast = high, sent to the VM, logs contrast high
#               and shell-ui follows the colours; the panel at 640,790
#               is the light scheme's high-contrast panel colour, and
#               contrast default takes the key out, logged as contrast
#               normal, and the release's light panel is back (M6.9)
#   pointer     the cursor where the pointer is (drawn into the frame in
#               CI, EDEL_SOFTWARE_CURSOR=1), and wayland-info lists the
#               tablet, cursor shape, fractional scale and viewporter
#               protocols
#   desktop-menu  a left drag on the empty desktop draws a selection box
#               and letting go takes it away; a right click there opens
#               the desktop's menu, which Escape closes, and its Display
#               settings row is the second (M8.107)
#   desktop-files  files put in the Desktop folder show as icons; a box
#               selects two, which Delete trashes and Ctrl+Z brings back,
#               and one dragged onto a folder moves into it (M8.51)
#   outputs     both screens of virtio-vga,max_outputs=2 lit (the second
#               forced on by the image's kernel command line, at the seed
#               settings file's mode 1024x768), side by side in the state
#               file, and the second turned off by
#               edel settings set displays.Virtual-2.enabled=false; a
#               window opens on the screen the mouse took the pointer to
#               (M5.2g); with workspaces.per_screen on, Super+2 shows
#               workspace 2 on Virtual-2 alone, and off, both screens switch
#               together (M5.2k)
#   one-screen  the second screen off and the pointer in the middle, as
#               outputs leaves them, for a part of
#               the cases that does not run outputs (M6.17)
#   release-pictures  every preset in light and dark, at scale 1 and 2,
#               a screendump of each as release-PRESET-SCHEME-SCALE.png
#               for the release checklist (M8.7); no window is opened
#   own-terminal  our terminal opens with a shell, a command typed in it
#               runs, a screen reader finds its buttons, Ctrl+Shift+D puts a
#               second shell beside the first, Super+Q closes it, and it
#               keeps its memory and idle budgets (M8.117)
#   own-files   another app's "Show in folder" opens our own files app with
#               the file chosen; by keyboard it is renamed, copied, put in
#               the trash and brought back, and the app keeps its memory and
#               idle budgets (M10.29)
#   xwayland    no X11 process at first; xclock, an X11 app, starts XWayland
#               through xwayland-satellite and opens with our title bar,
#               whose close button closes it
#   layers      a second layer-shell panel (the test client, --layer
#               bottom) lies above shell-ui's along the bottom in its
#               colour, keeps its height free of tiled windows, and goes
#               when closed (M5.1a)
#   snap        a window dragged by its bar to the top edge is maximized,
#               to the left edge takes the left half, an outline showing
#               where while held, and dragged away gets its size back
#               (M8.49); the pointer shows the resize arrows on each edge
#               and corner and while one is dragged
#   own-bars    a GTK app's own title bars take the button layout from the
#               settings portal: close first when layout.window_buttons is
#               left, the glyphs from the Edel icon theme (M6.16)
#   capture     shell-ui's Access dialog, asked over D-Bus, answers 0 when
#               Allow is clicked; a screenshot through xdg-desktop-portal
#               writes a PNG; a screencast gives a 1280x800 stream (M6.3)
#   panel       shell-ui's panel along the bottom in the token colour with
#               its clock drawn, within its memory budget, and back after
#               kill -9 (M5.1b); its layout toggle tiles the windows and
#               floats them again (M5.3a); a screen reader reads it over
#               AT-SPI (M5.1d)
#   animations  appearance.animations = "reduced" logs fades only and its
#               removal logs the tier's own animations again; ten windows
#               opening one after another and closing at the tier llvmpipe
#               picks keep the frame budget (M5.11b)
#   shortcuts   edel settings set shortcuts.close_window=Super+X, sent to the VM,
#               moves close_window: Super+Q then leaves a window open and Super+X
#               closes it; Super+T opens a terminal; removing the key
#               brings Super+Q back (M5.13a)
#   workspaces  Super+Shift+2 sends a new window to workspace 2, which
#               the state file says while workspace 1 stays shown;
#               Super+2 shows it tiled, as layout.tiling from the tiling
#               case says, Super+Y floats that workspace alone, Super+1
#               brings workspace 1 back as it was, and the window closed
#               while hidden leaves the state file (M5.2a); then
#               edel-testclient --workspace 3, over ext-workspace-v1, sees
#               four workspaces with the first shown and shows the third,
#               and --workspace 1 brings the first back (M5.2b); over
#               wlr-foreign-toplevel-management away is on no screen while
#               hidden, and activating it shows workspace 2 (M5.2d); the
#               panel's switcher shows the first as the accent pill, and
#               a click on its 3 shows the third (M5.2c); a name shows in
#               the label (AT-SPI: Workspaces: Mail shown, 1 of 4), and the
#               button look's third underline segment shows the third
#               (M5.2m)
#   workspaces-dynamic  workspaces.dynamic = true leaves one workspace
#               with no window, a window adds an empty one after it,
#               Super+Ctrl+Right and Left show the next and the first,
#               Super+Ctrl+Shift+Right moves the window to the next and
#               follows it, closing it leaves one again, workspaces.names
#               = ["Mail"] keeps Mail with one empty after it, and the keys'
#               reset brings Classic's four back (M5.2i)
#   app-workspaces  workspaces.apps = { "edel-placed" = 3 } opens a
#               window of that app on workspace 3 while the person stays on
#               workspace 1: the state file's window reads 3, the top level
#               one 1; closing it logs unmapped, and the rule's reset ends
#               the case (M5.2l)
#   overview    Super+W shows the overview, every workspace of the screen as a
#               frame with its windows' last pictures: a test client, lap,
#               sent to workspace 2 while the person stays on 1 shows its
#               colour in frame 2 and not in frame 1; dragging its picture
#               onto frame 3 moves it there and the overview stays open;
#               Escape leaves; Super+W again and a click on frame 3 show
#               workspace 3 and leave, and Super+1 goes back (M5.2j)
#   windows     a new window adds a button to the panel's window list,
#               lit; its title bar's minimize button hides it and a click
#               on its button brings it back (M5.2h)
#   launcher    Super opens the launcher; typing foot and Return starts
#               foot; Escape closes it (M5.3b)
#   menu-shapes the app menu's two other shapes: centred over the panel,
#               its pages along the top, and large in the middle of the
#               screen, what is behind it dimmed; a click beside either
#               closes it (M8.110e)
#   menu-files  the files changed last and an app installed lately stand
#               under the app menu's favourites, and typing finds files by
#               name (M8.110d)
#   menu-folders one favourite dropped on another makes a folder of apps,
#               which opens, is named, gives an app to the desktop and goes
#               to the panel; a file found has a menu of its own (M8.110f)
#   search-bar  Super+S opens the search bar, one line in the middle of
#               the screen, which grows with what it finds; Return starts
#               foot, and Escape and Super+S close it (M8.110c)
#   quick       the status area's pill in the panel (a click on it) opens quick
#               settings above it, the panel's colour at 1000,745 where the
#               background was; the output's volume, set to 20 percent, is
#               the slider's accent at a tenth of its track, a drag on the
#               track from three tenths to half sets the sink to about 0.50 as
#               wpctl status shows, a click on the Dark style tile writes
#               appearance.mode to ci's settings file and the compositor takes
#               the dark colours; Escape and a second click on the pill close
#               the card (M5.9a)
#   notify      a notification sent on ci's session bus as an app sends it
#               (gdbus call, org.freedesktop.Notifications.Notify) shows a
#               banner at the panel's corner in the panel's colour; a click
#               on the clock opens the notification centre with it listed;
#               with notifications.do_not_disturb set, a second one is
#               listed but shows no banner; unset, a third shows one again
#               and it goes by itself (M5.9b)
#   switcher    with Alt held, Tab shows the window switcher with the
#               window used before chosen; letting go switches (M5.3c)
#   styles      layout.tiling_style = "split" leaves workspace 4 floating;
#               Super+Y tiles four windows there, each halving the one
#               before; Super+Shift+Left swaps the last two, and stack
#               lays them out as master and stack (M5.16a); the layout
#               button's right-click menu chooses split (M5.16b)
#   scroll      layout.tiling_style = "scroll" lays four windows on workspace
#               4 out as columns, the newest whole and the first off screen;
#               Super+Left and the window list scroll to them (M5.16c)
#   sandbox     a client in a security context sees none of the shell's
#               four protocols, which a plain client sees (M5.22)
#   activation  a sandboxed window asking to come forward on its own does
#               not take the keyboard; a plain one still may (the review
#               of 2026-10-25)
#   everyday    the five everyday protocols are offered, a locked pointer
#               gives its window relative motion, and a window keeping the
#               screen on is counted in the state file (M5.23)
#   language    region.language = "xx" puts shell-ui in a made-up
#               language, whose launcher draws its one long word where
#               English leaves the search line empty; unset, English
#               (M5.24a)
#   display     Settings opened on its Displays page (edel-settings --page
#               displays) draws the chosen scale in the accent; a click on
#               Scale 200% for Virtual-1 makes the compositor log
#               `output Virtual-1 scale 2` and writes the line to ci's
#               settings file, a click on its Reset logs scale 1 and takes
#               the line out (M5.7a)
#   sound       the compositor started PipeWire, WirePlumber and the
#               PulseAudio server from the preset's session list (M5.7b);
#               the VM's sound card (-device intel-hda -device hda-duplex)
#               shows as a sink in wpctl status, and Settings opened on
#               its Sound page (edel-settings --page sound), the volume
#               slider holding the keyboard, takes Home and six presses of
#               Right and wpctl status shows the sink at 0.30; kept as
#               sound.png; the seed's sound.low_latency links ci's PipeWire
#               drop-in to the low-latency file, and pw-metadata shows its
#               quantum, a wrong value is refused in words, and reset takes
#               the link out (M7.6b); PipeWire crashed on purpose comes
#               back with WirePlumber, and a sink with them
#   network     NetworkManager and BlueZ (M5.8a): nmcli -t general status
#               reports connected (the VM's user-mode network, by
#               NetworkManager's own DHCP), ci, in group seat, may change the
#               network and nobody may not (the network feature's D-Bus
#               policy stands in for polkit), bluetoothctl list exits 0 with
#               no adapter in the VM; Settings opened on its Network and
#               Bluetooth pages (edel-settings --page network, --page
#               bluetooth) draws each page and says on its stderr what its
#               headline is ("Connected", "This computer has no Bluetooth");
#               kept as network.png and bluetooth.png
#   firewall    the firewall (M8.14 part A): its table loads with policy drop
#               and ssh's drop-in; a listener on port 8080 answers the
#               machine itself, and the host gets no bytes from it through
#               QEMU's port 2290, nor from port 22 (2292) while ssh is off;
#               firewall off lets the host in, firewall on shuts it again,
#               and ssh on answers the host with its SSH banner. Part B
#               (M8.14): edel status and Settings' System page say the
#               firewall is on, the data plain and no update checked, and
#               off once it is switched off (system-security.png)
#   power       UPower, and the Power and Users pages (M5.8b): upower -e
#               exits 0 as ci with upowerd running (QEMU has no battery, so
#               it lists the display device and perhaps a power cable);
#               Settings opened on its Power and Users pages
#               (edel-settings --page power, --page users) draws each page
#               and says on its stderr what its headline is ("Plugged in",
#               "ci"); then, tiled alone on a screen made 366 logical px
#               wide by scale 3.5, Compact, each page again: the window is no
#               wider than the screen, the sidebar is folded away and the
#               page's margins on both sides are the window token's colour;
#               kept as power.png, users.png, power-compact.png and
#               users-compact.png
#   updates     updates.channel is refused unless it is a channel name,
#               read back, and an edel update --check with no release
#               takes that channel's list; Settings opened on its Updates
#               page (edel-settings --page updates) runs edel status and
#               says so on its stderr, and its card at the top is the
#               card token's colour; kept as updates.png (M5.8c); the
#               About page (edel-settings --page about) likewise, kept
#               as about.png (M5.8d)
#   keyring     oo7's daemon started by the session, opened by its key;
#               a secret stored as ci and one by Test A through the
#               Secret portal; both read back the same after the daemon
#               and the portal stop and start again (M7.18)
#   tray        a StatusNotifierItem from edel-testclient --sni (a
#               #33aa66 pixmap) registers with shell-ui's watcher and its
#               icon lies in the panel's tray; AT-SPI names it, a click
#               and a right click reach it, and the icon goes with its app
#               (M5.2e)
#   settings-unknown  Settings' System page with ci's file holding acent
#               under [appearance], which no release knows: the page's
#               group logs appearance.acent as not understood, Remove at its
#               place takes the line out, and the log then says nothing is
#               left (M6.11)
#   factory-reset  Settings' System page Tabbed to Erase everything:
#               its sheet's Erase waits for the computer's name and a
#               password, and Escape closes it with nothing erased (M8.38)
#   welcome     the Welcome (edel-settings --welcome, M6.12), full screen:
#               its language, keyboard, layout and style pages each log where
#               their buttons lie; Next on the first two writes nothing,
#               mac-like's card makes the desktop mac-like, Dark gives
#               the dark scheme, Start using Edel OS closes it, and both keys
#               are in ci's file until `welcome mine default` takes them out;
#               a second Welcome, skipped on its first page, writes nothing
#   settings-shortcuts  Settings' Shortcuts page opened on the close_window row:
#               Change, then Super+W, which the sheet takes (the compositor
#               logs `shortcuts inhibited for`) instead of opening the
#               overview; Use here writes close_window = "Super+W" and the
#               overview's line empty, which the compositor takes; the
#               shortcut lines come out again and Super+Q closes Settings
#               (M5.13b), kept as settings-shortcuts.png
#   settings-tour  Settings opened on each page edel settings lists (the page
#               list is read from the tool), each maximized and drawn,
#               and each again at 366 px,
#               as settings-tour-PAGE-*.png; a page Settings refuses is skipped
#               and named in the PASS line
#   own-presets edel preset save of Hive with the buttons on the left as
#               mine, which leaves [layout] with preset = "mine" and nothing
#               moved on screen; Classic and mine again; Settings' Layout
#               page with mine after phone, kept as settings-own-presets.png;
#               edel preset delete refused while mine is in use (M5.17)
#   theme       edel theme save, export, delete and import round trip as
#               root: a theme saved as mine is written under [themes],
#               exported as a tar archive of theme.toml, taken out and
#               imported back, and a hand-made archive with an extra run.sh
#               is refused, the entry named (M5.12b6)
#   scale       edel settings set displays.Virtual-1.scale=2 halves the
#               logical screen and doubles the title bar's height in
#               screen pixels, the window keeps its share of the screen,
#               and is back as it was with the reset
#   default-apps-keys
#               [default_apps] (M6.10): two test clients' desktop files
#               and the keys that name them; applied, /etc/xdg/mimeapps.list
#               holds their MIME types, Super+E opens the files app and
#               Super+B the browser, Super+U the app shortcuts.apps names
#               (M8.115), startup.apps reads back, Settings'
#               Default apps page logs its places, and reset removes the file again
#   suspend     edel suspend, as ci, suspends the VM to memory (QEMU reports
#               it suspended), QMP's system_wakeup brings it back, and a window
#               opened after the wakeup is drawn; the kernel's PM lines are
#               printed; run after flatpak (M6.7)
#   clipboard   a test client copies two texts with the keys 1 and 2,
#               Super+V lists them, Down and Return paste the first into it
#               (Ctrl+V from the compositor); with clipboard.history off the
#               list stays empty, and after a lock and unlock it is empty (M7.13)
#   smoothness  a fullscreen game stand-in in game mode times 1200 frames as
#               the screen presented them, reported, while the compositor
#               times its own work on each: its slowest 1 percent at most
#               game_work_p99_extra_ms after its median, and the share that went straight to the
#               screen at least game_direct_percent_floor; one more run when
#               the first is over (M7.7e)
#   frame-rate  Super+Shift+G shows the frame rate overlay over a fullscreen
#               game stand-in (frame-rate.png), the game timed again with it
#               on, our work within game_work_p99_extra_ms, and hidden again (M8.27)
#   lid         edel-testclient --lid shuts a lid switch on uinput for 8 s as
#               root: the compositor hears it, shell-ui locks the screen and
#               suspends the VM (QEMU reports it suspended), QMP's
#               system_wakeup brings it back, the lid opens, and ci's password
#               unlocks the screen; run after suspend (M7.8)
#   touch       edel-testclient --tablet-mode turns a tablet-mode switch on
#               uinput on for 10 s as root: the settings portal's touch-mode
#               reads true, then false, and Settings sizes its rows for
#               touch and back (M9.6)
#   rotation    displays.Virtual-1.rotation = 90 turns the screen, the panel
#   resolution  displays.Virtual-1.resolution = 1024x768 and its reset change
#               the screen's size, the panel along its bottom at both
#               along the glass's right edge, and the reset turns it back
#               (M9.8)
#   sharp       a fullscreen game drawn at half size through wp_viewporter is
#               scaled two times pixel for pixel, its checkerboard sharp
#               (M8.28)
#   respawn     kill -9 edel-compositor ends the session, and greetd's
#               greeter, our compositor, logs a new ready line within 5 s,
#               picks the Lite tier itself under llvmpipe, and owns the
#               health file; typing ci and a password into
#               its agreety starts ci's compositor again; last, as it
#               ends the first session
#   live        alone (CI runs it in the VM test lane, as it boots another
#               image): the one image as released, out/edel-x86_64.img
#               (images/edel.toml), started as a removable USB stick (QEMU's
#               usb-storage, removable=on) on a plain screen (-vga std),
#               with no seed and no test service; edel boot live says the
#               stick logs live in with the install button first in its panel
#               (on the fresh disk it does not), the slot is confirmed, and the panel
#               lies along the bottom in the token colour, so the desktop
#               showed with nobody logging in (M3.6), timed as the try walk
#               and the install-page walk (M8.15a); and the checks the
#               laptop stick had in boot-test: /data, the hardware
#               watchdog, the report on the EFI system partition, ssh off
#   rollback    alone (CI runs it in the VM test lane, ci/vm-tests.sh, as
#               it restarts the VM): the test service installs the update
#               ci/build.sh signs, served here on port 8001, puts a
#               compositor that only fails into slot B and restarts; no
#               frame, so the guard lets the watchdog restart slot B, and
#               GRUB, out of tries, starts slot A, which says so (M4.8);
#               a dev box made before the update still runs (M7.17)
#   input-method  region.input_method = fcitx5 starts fcitx5 with the desktop
#               (the compositor logs `started fcitx5`); Super+T opens foot,
#               Ctrl+Alt+Shift+U and e9 open fcitx5's Unicode picker, whose
#               popup the compositor shows (`input method popup shown`,
#               input-method.png); Escape, Super+Q, and reset stop fcitx5
#               (`input method off, fcitx5 ended`) (M6.8)
#   office-fonts  fontconfig draws Carlito for Calibri and Liberation Sans,
#               Serif and Mono for Arial, Times New Roman and Courier New,
#               as a Word or PowerPoint file asks (M7.6d)
#   profiles    /dev/uinput is group seat's (M7.6b), then, with gaming
#               named, `edel settings set apps.installed-=` Steam leaves it out (system.profiles_without), apply ends 0 and
#               the diff no longer installs it; reset takes the key out (M7.6c)
#   profile-office  the office profile, its apps left out and printing on
#               (built into this image, shipped off): apply ends 0, the
#               diff is empty, lpstat -r as ci says the scheduler is
#               running, and the reset stops cupsd; basics-test's printing
#               row (M7.6b)
#   profile-creative  with the seed's sound.low_latency reset, the creative
#               profile links ci's PipeWire drop-in again, the ScreenCast
#               portal gives a 1280x800 stream, and the compositor offers
#               zwp_tablet_manager_v2 for pens (M7.6b)
#   profile-gaming  a stand-in for Steam served as ci's Flathub: the gaming
#               profile's apply installs it, the launcher starts it and its
#               window maps; the compositor offers tearing control (M7.6b)
#   profile-developer  the developer profile: apply
#               ends 0, the diff is empty, and podman runs our own
#               container image, imported as edel:ci, as ci, an admin,
#               printing ok (M7.6b)
#   dev-box     the dev box (M7.17): the containers add-on's distrobox
#               makes the default box from the image this host serves,
#               a .deb app and an AppImage installed in it show in the
#               launcher and the .deb's command runs from the session's
#               PATH
#   ai-agents   the AI agents add-on (built in): addons.installed+= makes
#               apply install its two Flatpak stand-ins for ci, Newelle
#               starts from the launcher, a stand-in agent's edel settings
#               set shows in the diff and its reset undoes it, and dropping
#               the add-on leaves the diff empty, no file of it in /etc
#               or /usr/lib/edel and none of its apps in flatpak ps (M7.9)
#   game-session  last, as it ends ci's session: with the gaming profile
#               installing the stand-in for Steam, the login screen's
#               Edel OS Game session logs ci in to the compositor alone,
#               which runs flatpak run com.valvesoftware.Steam -gamepadui
#               fullscreen in game mode, shell-ui with no panels but the
#               lock (Super+L, unlocked with ci's password), and Super+Q
#               ending the game brings the login screen back (M8.26)
#   app-command `app find`, `install`, `list`, `update`, `undo-update` and `remove`
#               as ci types them, against a small repository made in the VM,
#               as an administrator and as someone who is none (M10.19)
#   disks       a USB stick plugged in opens, takes a file and is ejected, then
#               the same locked with a password and pulled out while open;
#               before the cases that show a file chooser, as nothing of it
#               may run until somebody asks (M8.118)
#   servers     a file goes to an SFTP, an FTP, a Windows and a WebDAV server
#               and back, and a zip opens like a folder (M8.118)
#   flatpak     last but suspend and lid: `edel settings set apps.installed` lists io.mpv.Mpv
#               and `edel settings apply` installs it for ci from Flathub
#               with flatpak --user (up to 900 s for the download); mpv's
#               window maps in the session (flatpak-mpv.png); `edel settings
#               diff` then says nothing, no polkitd runs, and the key taken
#               out again leaves the app installed (M6.1)
#   descriptors twenty windows opened and closed leave the compositor and
#               shell-ui fewer than window_descriptors_left more open files (M8.11)
#   history     last in part A, as it boots the disk it installed (M8.83): on
#               this ext4 desktop the Backup page says in one sentence that the
#               machine keeps no history, its card as Updates' is
#               (settings-backup-ext4.png); edel install then puts the running
#               image on the second disk the main boot gave the VM, which boots
#               alone: the page lists two points or more, one holding a marker
#               that is deleted, and Choose file's chooser, opened in that
#               point, brings the file back under its own name, owned by ci
#               (settings-backup.png, settings-backup-chooser.png,
#               settings-backup-restored.png); the points at 366 px, Compact,
#               settings-backup-compact.png; last, with ci gone from
#               that disk, the Welcome restores ci from the backup disk made
#               on the page (welcome-restore.png) and the disk boots again
#   another-base last: the power is pulled after a sync, every partition but the
#               data partition is written again from the image, and the new
#               system lists mpv for ci, maps it with the title ci's setting
#               gives and has nothing to apply (M8.13a)
#   weak        last: the image booted again on 2 processors and 2 GiB, QEMU
#               held to 2 host cores, its boot, held memory, frames and
#               Test A's cold first window within their weak_ budgets (M8.86)
#   web-app     `edel web-app add https://example.org` makes it an app of
#               ci's: the launcher lists one more app, typing example.com
#               shows the Install row first (web-app-row.png); the desktop
#               file runs Firefox with its own profile and id; `edel web-app
#               remove` takes the file and the profile out again (M6.4)
#
# Screenshots and the serial log are kept in out/desktop-test/. The VM
# gets 2 GiB and 4 CPUs; the VM and server tests keep 512 MiB and 2, so
# their budgets stay honest.
set -eu
. ci/vm.sh
. ci/budgets.sh

# smooth-compare.sh gives a directory of its own (DESKTOP_TEST_DIR), so the
# part's pictures and log stay, and the disk image to boot (DESKTOP_TEST_IMAGE).
dir=${DESKTOP_TEST_DIR:-out/desktop-test}
log=$dir.log
mkdir -p "$dir"
export QMP="$dir/qmp.sock"
commands="$dir/commands.sock"
rm -f "$QMP" "$commands" "$dir"/*.png "$dir/passed" "$dir/pictures" "$dir/case-start" "$dir/smooth-over" "$dir/smooth-times"

say() {
	echo "DESKTOP-TEST: $*"
}

fail() {
	echo "FAIL: $*"
	# What the session's compositor is doing at that moment, once per
	# run: its threads' states, wait channels and kernel stacks, so a
	# compositor that stopped answering shows where it waits.
	if [ -z "${failing:-}" ] && [ -S "${commands:-}" ]; then
		failing=1
		guest 'compositor state' 2>/dev/null
		wait_for 'DESKTOP-TEST: compositor_state ' 10 && echo "compositor: $(value compositor_state)"
		wait_for 'DESKTOP-TEST: compositor_stack ' 5 && echo "compositor stack: $(value compositor_stack)"
	fi
	stop_vm
	exit 1
}

# value KEY: the value the test service printed for KEY; a line may
# start with the login prompt, which getty prints without a newline.
value() {
	sed -n "s/.*DESKTOP-TEST: $1 //p" "$log" | tr -d '\r' | tail -n 1
}

# extra P99 P50: how much later than the median P50 the p99 P99 comes, in
# ms to the tenth, empty when either is missing: frames late beyond the
# screen's own pace, which alone sets the median on a paced screen.
extra() {
	[ -n "$1" ] && [ -n "$2" ] && awk -v a="$1" -v b="$2" 'BEGIN { printf "%.1f", a - b }'
}

# shot NAME X Y WANT: takes screenshots into $dir/NAME.png, one a second
# for up to 10 s, until the pixel at X, Y is #WANT (or any of several
# colours written RRGGBB|RRGGBB), or with WANT !RRGGBB until it is
# anything else; prints the last colour and fails if it never was. Slow
# runners draw late, and windows animate (M5.11b).
shot() {
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/$1.png"
		colour=$(python3 ci/qmp.py pixel "$dir/$1.png" "$2" "$3")
		matches "$colour" "$4" && break
		i=$((i + 1))
		[ "$i" -lt 10 ] || break
		sleep 1
	done
	echo "$colour"
	matches "$colour" "$4"
}

# matches COLOUR WANT: whether COLOUR is what shot's WANT asks for.
matches() {
	case "$2" in
	!*) [ "$1" != "${2#!}" ] ;;
	*) case "|$2|" in *"|$1|"*) true ;; *) false ;; esac ;;
	esac
}

# token KEY [TABLE]: the colour KEY has in design/tokens.toml's
# [colour.light] table, the release's default scheme (M5.12a), or in
# TABLE, such as colour for the dark one (M5.5c), as rrggbb.
token() {
	case "$1" in
	title_bar_focused) focused_bar "${2:-colour.light}" ;;
	*) raw_token "$@" ;;
	esac
}

# size_token NAME: the size NAME as design/tokens.toml's [size] table writes it.
size_token() {
	awk -v key="$1" '
		/^\[/ { here = ($1 == "[size]"); next }
		here && $1 == key { print $3; exit }
	' design/tokens.toml
}

# raw_token NAME [TABLE]: the token NAME as design/tokens.toml writes it.
raw_token() {
	awk -v key="$1" -v table="[${2:-colour.light}]" '
		/^\[/ { here = ($1 == table); next }
		here && $1 == key && $3 ~ /^"#[0-9a-f]{6}"$/ { print substr($3, 3, 6); exit }
	' design/tokens.toml
}

# focused_bar [TABLE]: the focused title bar as the desktop draws it, the
# token with size.title_tint percent of the release's accent mixed in
# (edel::tokens' tinted); both roundings when a channel lands on a half.
focused_bar() {
	python3 - "$(raw_token title_bar_focused "$1")" "$(raw_token accent "$1")" \
		"$(awk '/^\[/ { here = ($1 == "[size]"); next } here && $1 == "title_tint" { print $3; exit }' design/tokens.toml)" <<-'EOF'
		import math, sys
		base, accent, tint = sys.argv[1], sys.argv[2], int(sys.argv[3]) / 100
		low, high = [], []
		for i in (0, 2, 4):
		    b, a = int(base[i:i + 2], 16), int(accent[i:i + 2], 16)
		    v = b + (a - b) * tint
		    low.append(math.floor(v + 0.5) if abs(v % 1 - 0.5) > 0.01 else math.floor(v))
		    high.append(math.floor(v + 0.5) if abs(v % 1 - 0.5) > 0.01 else math.ceil(v))
		one, two = "".join("%02x" % c for c in low), "".join("%02x" % c for c in high)
		print(one if one == two else one + "|" + two)
	EOF
}

# guest COMMAND: sends one line to the test service, which runs the
# commands it knows as root and prints "ran COMMAND: STATUS".
guest() {
	python3 -c 'import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.connect(sys.argv[1])
s.sendall(sys.argv[2].encode() + b"\n")
# QEMU drops what it has not passed to the serial port when the socket
# closes, so the line gets a second to go through.
time.sleep(1)
s.close()' "$commands" "$1"
}

# wait_for PATTERN [SECONDS]: waits up to SECONDS (20) for a serial line
# matching PATTERN.
wait_for() {
	i=0
	while ! tr -d '\r' <"$log" 2>/dev/null | grep -qE "$1"; do
		i=$((i + 1))
		[ "$i" -lt $((${2:-20} * 5)) ] || return 1
		sleep 0.2
	done
}

# inbound PORT: what the host gets from the guest's forwarded PORT when it
# connects and sends nothing, read for up to 5 s and printed as it arrives
# (the firewall case reads it). QEMU's user network accepts a connection on
# the host at once, so a port the firewall closes shows as no bytes, not as
# a refused connection; a refused connection prints nothing.
inbound() {
	python3 -c 'import socket, sys
s = socket.socket()
s.settimeout(5)
data = b""
try:
    s.connect(("127.0.0.1", int(sys.argv[1])))
    while True:
        chunk = s.recv(4096)
        if not chunk:
            break
        data += chunk
except OSError:
    pass
sys.stdout.write(data.decode(errors="replace"))' "$1"
}

# The background colour the compositor clears to, from the design tokens.
background=$(token background)
# foot's own background. Window frames open centred in the area above
# shell-ui's 40 px panel (M5.1b), 1280x760, and cascade (M4.3), each a
# 28 px title bar above the window and a 1 px border round the rest
# (M4.4): foot, asked for 400x300, draws 400x286, whole character
# cells of Noto Sans Mono at 13 px (M6.13), and opens first at 440,250; 460,530 is inside it but outside the test
# clients opened after it. foot now takes the terminal's background from
# the tokens (M6.13), in the scheme the desktop starts in, light.
foot=$(raw_token background colour.light.terminal)
foot_x=460 foot_y=530

case_console() {
	grep -q 'edel login:' "$log" || fail "no login prompt on the serial console"
	rundir=$(value rundir)
	[ "$rundir" = "700 ci" ] || fail "/run/user/UID of ci is \"$rundir\", not mode 700 owned by ci"
	shot console "$foot_x" "$foot_y" "$foot" >/dev/null ||
		fail "foot's window is not on the screen: $foot_x,$foot_y is not #$foot"
	uniform=$(python3 ci/qmp.py uniform "$dir/console.png")
	[ "$uniform" = varied ] || fail "the screen is $uniform"
	# Click into foot and type into its shell: the keyboard reaches the
	# window through libinput and the seat, and the window closes.
	python3 ci/qmp.py click "$foot_x" "$foot_y"
	python3 ci/qmp.py type 'exit\n'
	# Up and left of the click, where the cursor does not reach.
	shot typed $((foot_x - 8)) $((foot_y - 8)) "$background" >/dev/null ||
		fail "typing exit did not close foot; $((foot_x - 8)),$((foot_y - 8)) is not the background #$background"
	echo "PASS: the desktop image booted to the login prompt, logged ci in to the compositor with /run/user/UID at 0700, showed foot and closed it when exit was typed (${waited}s)"
}

# check WHAT MEASURED KEY UNIT: MEASURED against KEY in ci/budgets.toml,
# printed, and added as a row to $rows for a budgets table; sets $over to
# 1 when it is over, or when it or its key is missing. The compositor case checks the desktop's
# own keys with it, the weak case the same measures' `weak_` keys (M8.86).
check() {
	limit=$(budget "$3")
	if [ -n "$limit" ] && [ -n "$2" ] && awk -v m="$2" -v b="$limit" 'BEGIN { exit !(m <= b) }'; then
		verdict=ok
	else
		verdict='**over**'
		over=1
	fi
	echo "budget $3: ${2:-none} $4, budget $limit $4, $verdict"
	rows="$rows| $1 | ${2:-none} $4 | $limit $4 | $verdict |
"
}

# Nothing Flatpak-related runs in the background (M6.2a): before any app
# starts, the session runs no Flatpak helper and no portal; they start on
# D-Bus activation when an app asks.
case_background() {
	asked=$(count 'DESKTOP-TEST: background ')
	guest 'background'
	wait_more 'DESKTOP-TEST: background ' "$asked" || fail "the service did not list the background processes"
	[ "$(value background)" = none ] || fail "Flatpak or portal processes run before any app starts: $(value background)"
	echo "PASS: no Flatpak helper and no portal ran before the first app"
}

case_compositor() {
	line=$(value ready_line)
	case "$line" in
	"output "*" ready") ;;
	*) fail "the compositor wrote no ready line to its health file: \"$line\"" ;;
	esac
	# llvmpipe draws on the CPU, so the compositor picks the Lite tier
	# itself (M5.11); edel status reads the tier now from the state
	# file, and the animations follow it.
	case "$(value tier)" in
	"edel-compositor: tier=lite (renderer llvmpipe"*) ;;
	*) fail "the compositor did not pick tier=lite under llvmpipe: \"$(value tier)\"" ;;
	esac
	# and gives apps GTK's own way of drawing without GL there (M10.13).
	[ "$(value gtk_renderer)" = cairo ] ||
		fail "apps start with GSK_RENDERER \"$(value gtk_renderer)\" on a machine without a graphics driver, not cairo"
	# Apps hear the language Settings shows, and a home has its folders (M8.113).
	[ "$(value lang)" = en_US.UTF-8 ] ||
		fail "apps start with LANG \"$(value lang)\" where no language is chosen, not en_US.UTF-8"
	[ "$(value home_folders)" = 'Desktop Documents Downloads Music Pictures Videos' ] ||
		fail "the person's home has the folders \"$(value home_folders)\""
	now=$(value tier_now)
	[ "tier=$(value status_tier)" = "$now" ] ||
		fail "edel status said effects \"$(value status_tier)\", but the compositor logged $now last"
	case "$(value animations)" in
	"edel-compositor: animations at tier ${now#tier=}, motion full: "*) ;;
	*) fail "the animations are not the ${now#tier=} tier's: \"$(value animations)\"" ;;
	esac
	# Windows open centred (M4.3), so the background shows in a corner.
	shot compositor 20 20 "$background" >/dev/null ||
		fail "the top left corner of the screen is not the background #$background"
	over=0
	rows=''
	check 'Boot to the compositor ready' "$(value ready_seconds)" desktop_ready_seconds s
	check 'Memory the desktop holds, session idle' "$(value memory_held_mib)" desktop_held_mib MiB
	echo "memory in use (MemTotal less MemAvailable, not budgeted): $(value memory_in_use_mib) MiB"
	check 'Compositor RSS' "$(value compositor_rss_mib)" compositor_rss_mib MiB
	check 'Time between frames, p99 beyond the median' "$(extra "$(value frame_p99_ms)" "$(value frame_p50_ms)")" frame_p99_extra_ms ms
	check 'Frames drawn while idle' "$(value idle_frames)" idle_frames ''
	echo "memory in use, by part (MiB): $(value memory_parts)"
	echo "memory in use, the most per process (Pss MiB): $(value memory_top)"
	# Where the held memory sits (M8.46), reported only.
	echo "memory held, by process (MiB): $(value memory_kinds)"
	echo "memory in tmpfs (MiB): $(value memory_tmpfs)"
	echo "memory shared through memfd, /dev/shm and SysV (MiB): $(value memory_memfd)"
	echo "memory in the largest slab caches (MiB): $(value memory_slab)"
	echo "memory of the kernel's own (MiB): $(value memory_kernel)"
	echo "graphics buffers held through DRM files (KiB): $(value memory_drm)"
	echo "dma-bufs: $(value memory_dmabuf)"
	echo "the compositor's largest anonymous mappings (KiB): $(value memory_compositor_anon)"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		cat >>"$GITHUB_STEP_SUMMARY" <<-EOF
			### Desktop budgets (our compositor under llvmpipe, M4.2b)

			| Measure | Measured | Budget | Verdict |
			|---|---|---|---|
			$rows
			Frames: $(value frames), median $(value frame_p50_ms) ms between them; $(value ready_line); $(value telemetry).

		EOF
	fi
	[ "$over" = 0 ] || fail "the compositor is over a budget in ci/budgets.toml"
	echo "PASS: $(value ready_line) in $(value ready_seconds) s at ${now#tier=}, the centre is the background, every budget met; $(value telemetry)"
}

case_floating() {
	sed -n 's/.*DESKTOP-TEST: state //p' "$log" | tr -d '\r' >"$dir/state.toml"
	# Above a 40 px panel on a 1280x800 screen, centred frames share the
	# centre 640,380, so
	# one's frame, opened after foot's, sits 32 px down and right of
	# centred, and two's 64 px; each window is 28 px below its frame's top
	# and 1 px inside its left edge.
	python3 - "$dir/state.toml" <<-'EOF' || fail "the state file does not show the test clients where the floating policy puts them"
		import sys, tomllib
		state = tomllib.load(open(sys.argv[1], "rb"))
		windows = {w["title"]: w for w in state["windows"]}
		place = lambda t: (windows[t]["x"], windows[t]["y"], windows[t]["width"], windows[t]["height"])
		assert state["format"] == 1 and state["policy"] == "floating", state
		assert place("one") == (522, 325, 300, 200), place("one")
		assert place("two") == (604, 382, 200, 150), place("two")
		assert windows["two"]["focused"], "the newest window has the keyboard"
		assert [w["title"] for w in state["windows"]][-2:] == ["one", "two"], "two is on top"
	EOF
	shot floating 530 333 cc3333 >/dev/null || fail "test client one is not red at 530,333"
	shot floating 704 457 3366cc >/dev/null || fail "test client two is not blue at its centre, 704,457"
	echo "PASS: the floating policy placed foot and two test clients centred and cascading, the state file lists them, and each shows its colour"
}

case_titlebar() {
	bar=$(token title_bar)
	focused=$(token title_bar_focused)
	sed -n 's/.*DESKTOP-TEST: state //p' "$log" | tr -d '\r' >"$dir/state.toml"
	# Each bar's left end, 5 px in from its window's left edge and 24 px
	# above its top, from the state file, since foot sizes itself to whole
	# character cells: two's lighter, as it has the keyboard.
	bars=$(
		python3 - "$dir/state.toml" <<-'EOF'
			import sys, tomllib
			windows = tomllib.load(open(sys.argv[1], "rb"))["windows"]
			assert len(windows) == 3 and all(w["title_bar"] for w in windows), windows
			for w in windows:
			    print(w["title"], w["x"] + 5, w["y"] - 24)
		EOF
	) || fail "the state file does not give foot and the test clients title bars"
	while read -r title x y; do
		want=$bar
		[ "$title" = two ] && want=$focused
		shot titlebar "$x" "$y" "$want" >/dev/null || fail "$title's title bar is not #$want at $x,$y"
	done <<-EOF
		$bars
	EOF
	text=$(python3 ci/qmp.py uniform "$dir/titlebar.png" 610 356 135 24)
	[ "$text" = varied ] || fail "two's title bar shows no title: it is $text"
	# Resting on two's close button shows its tooltip with the shortcut
	# (M8.50b); the click then closes two and takes the tooltip away.
	python3 ci/qmp.py move 791 368
	wait_for 'edel-compositor: title bar tooltip Close, Super\+Q$' ||
		fail "resting on two's close button at 791,368 showed no tooltip: $(tr -d '\r' <"$log" | grep -a 'title bar tooltip' | tail -n 1)"
	sleep 0.5
	python3 ci/qmp.py screendump "$dir/titlebar-tooltip.png"
	# Close two with its close button, the bar's rightmost 28 px.
	python3 ci/qmp.py click 791 368
	wait_for 'edel-compositor: unmapped window two' ||
		fail "clicking two's close button at 791,368 did not close it"
	wait_for 'DESKTOP-TEST: windows 2 ' || fail "the state file still lists two"
	# Drag one by its bar 200 px right and 180 up, to where later cases
	# expect it; foot stays uncovered at $foot_x,$foot_y for the console
	# case.
	python3 ci/qmp.py drag 560 311 760 131
	wait_for 'DESKTOP-TEST: windows 2 .*one@72[123],14[456],300x200' ||
		fail "dragging one's title bar from 560,311 to 760,131 did not move it to about 722,145: $(value windows)"
	echo "PASS: foot and the test clients have title bars in the token colours with their titles, resting on two's close button showed \"Close, Super+Q\", the button closed it and one's bar moved it"
}

case_xwayland() {
	# The compositor holds an X11 display, and nothing runs for it until an
	# X11 app connects (M4.7); xclock is one that draws no bar of its own,
	# so it gets ours, through xwayland-satellite.
	value x11 | grep -q 'X11 apps on :[0-9]' || fail "the compositor holds no X11 display: \"$(value x11)\""
	[ "$(value x11_processes)" = 0 ] ||
		fail "$(value x11_processes) X11 processes ran before any X11 app did"
	guest xclock
	wait_for 'DESKTOP-TEST: windows [0-9]+ .*xclock@' || fail "xclock did not open: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: windows .*xclock@\([0-9]*\),\([0-9]*\),\([0-9]*\)x.*/\1 \2 \3/p' | tail -n 1)
	read -r x y w <<-EOF
		$place
	EOF
	# Its bar's left end, in the focused colour: it has the keyboard.
	focused=$(token title_bar_focused)
	shot xwayland $((x + 5)) $((y - 24)) "$focused" >/dev/null ||
		fail "xclock at $x,$y has no title bar in #$focused at $((x + 5)),$((y - 24))"
	wait_for 'DESKTOP-TEST: x11_rss_mib [0-9]' ||
		fail "the test service did not say what XWayland and satellite use"
	# Its close button, the bar's rightmost 28 px.
	python3 ci/qmp.py click $((x + w - 13)) $((y - 14))
	wait_for 'edel-compositor: unmapped window xclock' ||
		fail "clicking xclock's close button at $((x + w - 13)),$((y - 14)) did not close it"
	echo "PASS: no X11 process ran until xclock connected, then XWayland and xwayland-satellite ($(value x11_rss_mib) MiB) showed it at $x,$y with a title bar in the focused colour, and its close button closed it"
}

suspend_fail() {
	guest 'suspend log' 2>/dev/null || :
	wait_for 'DESKTOP-TEST: suspend_log ' 10 || :
	fail "$1; edel suspend said: $(value suspend_log)"
}

lid_fail() {
	guest 'lid log' 2>/dev/null || :
	wait_for 'DESKTOP-TEST: lid_log ' 10 || :
	fail "$1; edel-testclient's lid said: $(value lid_log)"
}

case_suspend() {
	# Suspend and resume (M6.7). The VM offers suspend to memory only with
	# q35's S3 on (the -global line of the desktop VM); ci runs edel
	# suspend, which goes through the login feature's doas rule to zzz,
	# and QEMU reports the guest suspended. QMP's system_wakeup brings it
	# back, and a window opened after the wakeup is drawn (suspend.png,
	# not one colour). The kernel's PM lines are printed for the log.
	guest 'suspend states'
	wait_for 'DESKTOP-TEST: suspend_states ' || fail "the service did not read /sys/power/state"
	states=$(value suspend_states)
	case " $states " in
	*" mem "*) ;;
	*) fail "the VM offers no suspend to memory (/sys/power/state: $states)" ;;
	esac
	woke=$(count 'edel-compositor: woke after')
	guest 'suspend now'
	i=0
	until [ "$(python3 ci/qmp.py status)" = suspended ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || suspend_fail "QEMU did not report the guest suspended within 20 s"
		sleep 1
	done
	sleep 2
	python3 ci/qmp.py wakeup
	i=0
	until [ "$(python3 ci/qmp.py status)" = running ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "QEMU did not report the guest running within 20 s of system_wakeup"
		sleep 1
	done
	# The command line's serial port loses the first bytes it is sent
	# after the wakeup (the guest read `ortcut window`), so a command that
	# changes nothing is sent until the test service answers it.
	i=0
	answered=$(count 'DESKTOP-TEST: ran suspend states')
	until [ "$(count 'DESKTOP-TEST: ran suspend states')" -gt "$answered" ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "the test service answered no command within 20 s of the wakeup"
		guest 'suspend states'
		sleep 1
	done
	opened=$(count 'edel-compositor: mapped window keys')
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' "$opened" 60 ||
		fail "the desktop drew no window after the wakeup: $(value windows)"
	# A GPU may forget its modes over a suspend (M8.62): the compositor
	# sees the boot clock run ahead of the monotonic one and sets every
	# screen's mode again before its next frame.
	wait_more 'edel-compositor: woke after [0-9]* s asleep; modes set again after resume' "$woke" 30 ||
		fail "the compositor did not set the screens' modes again after the wakeup"
	sleep 2
	python3 ci/qmp.py screendump "$dir/suspend.png"
	uniform=$(python3 ci/qmp.py uniform "$dir/suspend.png")
	[ "$uniform" = varied ] || fail "the screen after the wakeup is $uniform"
	closed=$(count 'edel-compositor: unmapped window keys')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window keys' "$closed" || fail "Super+Q did not close the window after the wakeup"
	guest 'suspend log'
	wait_for 'DESKTOP-TEST: suspend_log ' || fail "the service did not read the suspend log"
	wait_for 'DESKTOP-TEST: suspend_dmesg ' || fail "the service did not read the kernel's PM lines"
	# Battery care (M7.16e): zzz runs the resume hook edel-battery-care,
	# which runs edel boot battery-care and prints its line. zzz inherits
	# edel suspend's output, which is /tmp/suspend.log that `suspend log`
	# prints, so the line shows the hook ran; the VM has no battery, so the
	# line says this computer offers no charge limit.
	value suspend_log | grep -q 'edel boot battery-care: this computer offers no charge limit' ||
		fail "the resume hook did not run edel boot battery-care after the wakeup: $(value suspend_log)"
	echo "PASS: edel suspend as ci suspended the VM to memory (QEMU said suspended), system_wakeup woke it, and the desktop drew a new window after (suspend.png); kernel: $(value suspend_dmesg); edel suspend said: $(value suspend_log)"
}

case_lid() {
	# The lid (M7.8): a lid switch on uinput, which edel-testclient --lid
	# shuts as root for 8 s (the test service's `lid close`), as a laptop's
	# lid reports itself. The compositor hears it, shell-ui locks the screen
	# and then suspends the VM (its lid default), so QEMU reports suspended;
	# QMP's system_wakeup brings it back, the lid opens, and ci's password
	# unlocks the screen. Kept as lid.png. Each line is counted before the
	# lid closes, as earlier cases may have logged the same one.
	guest 'lock password'
	wait_for 'DESKTOP-TEST: ran lock password: 0' || fail "ci's password could not be set"
	closed=$(count 'edel-compositor: lid closed')
	shell=$(count 'edel-shell-ui: lid closed: suspend')
	locked=$(count 'edel-compositor: screen locked$')
	opened=$(count 'edel-compositor: lid opened')
	guest 'lid close'
	# The guest suspends within a second of the lid closing, before its log
	# lines reach the serial line, so QEMU is asked first and the lines are
	# read after the wakeup.
	i=0
	until [ "$(python3 ci/qmp.py status)" = suspended ]; do
		i=$((i + 1))
		if [ "$i" -ge 30 ]; then
			wait_more 'edel-compositor: lid closed' "$closed" 1 || lid_fail "the compositor did not hear the lid close"
			wait_more 'edel-shell-ui: lid closed: suspend' "$shell" 1 || lid_fail "shell-ui did not take the lid close for suspend"
			lid_fail "QEMU did not report the guest suspended within 30 s of the lid closing"
		fi
		sleep 1
	done
	sleep 2
	python3 ci/qmp.py wakeup
	i=0
	until [ "$(python3 ci/qmp.py status)" = running ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "QEMU did not report the guest running within 20 s of system_wakeup"
		sleep 1
	done
	# As in case_suspend, the serial line loses the first bytes sent after
	# the wakeup, so a command that changes nothing is sent until answered.
	i=0
	answered=$(count 'DESKTOP-TEST: ran lid log')
	until [ "$(count 'DESKTOP-TEST: ran lid log')" -gt "$answered" ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "the test service answered no command within 20 s of the wakeup"
		guest 'lid log'
		sleep 1
	done
	wait_more 'edel-compositor: lid closed' "$closed" || lid_fail "the compositor did not hear the lid close"
	wait_more 'edel-shell-ui: lid closed: suspend' "$shell" || lid_fail "shell-ui did not take the lid close for suspend"
	wait_more 'edel-compositor: screen locked$' "$locked" || lid_fail "the screen was not locked before the suspend"
	wait_more 'edel-compositor: lid opened' "$opened" 30 || lid_fail "the compositor did not hear the lid open after the wakeup"
	# QEMU's virtio-gpu shows "Display output is not active" after S3, as
	# in case_suspend's picture, whatever the guest draws: the picture is
	# kept, and the unlock below proves the lock screen still takes keys.
	sleep 2
	python3 ci/qmp.py screendump "$dir/lid.png"
	uniform=$(python3 ci/qmp.py uniform "$dir/lid.png")
	[ "$uniform" = varied ] || fail "the locked screen after the lid opened is $uniform"
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" || fail "ci's password did not unlock the screen after the lid opened"
	echo "PASS: the lid closed (uinput), shell-ui locked the screen and suspended the VM (QEMU said suspended), system_wakeup woke it, the lid opened and ci's password unlocked it (lid.png)"
}

case_default_apps_keys() {
	# [default_apps] (M6.10): the two keys become the system's MIME defaults,
	# and Super+E and Super+B open the apps they name, which are test clients.
	guest 'default apps on'
	wait_for 'DESKTOP-TEST: default_apps_mime ' ||
		fail "edel settings apply did not write /etc/xdg/mimeapps.list: $(value default_apps_mime)"
	mime=$(value default_apps_mime)
	for want in 'text/plain=edel-test-files.desktop;' 'x-scheme-handler/https=edel-test-browser.desktop;'; do
		case "$mime" in *"$want"*) ;; *) fail "mimeapps.list lacks $want: $mime" ;; esac
	done
	# default_apps.files is unset, so the files app is the first app of the
	# FileManager category, the test client; the browser is named by its key.
	opened=$(count 'edel-compositor: mapped window test-files')
	python3 ci/qmp.py key meta_l-e
	wait_more 'edel-compositor: mapped window test-files' "$opened" ||
		fail "Super+E did not open the files app: $(value windows)"
	closed=$(count 'edel-compositor: unmapped window test-files')
	sleep 1
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window test-files' "$closed" ||
		fail "Super+Q did not close the files app"
	opened=$(count 'edel-compositor: mapped window test-browser')
	python3 ci/qmp.py key meta_l-b
	wait_more 'edel-compositor: mapped window test-browser' "$opened" ||
		fail "Super+B did not open the browser: $(value windows)"
	closed=$(count 'edel-compositor: unmapped window test-browser')
	sleep 1
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window test-browser' "$closed" ||
		fail "Super+Q did not close the browser"
	# [shortcuts.apps] (M8.115): keys of a person's own open the app they name.
	wait_for 'edel-compositor: shortcut for app edel-test-files is Super[+]U' ||
		fail "the compositor did not take shortcuts.apps"
	opened=$(count 'edel-compositor: mapped window test-files')
	python3 ci/qmp.py key meta_l-u
	wait_more 'edel-compositor: mapped window test-files' "$opened" ||
		fail "Super+U did not open the app of shortcuts.apps: $(value windows)"
	wait_for 'edel-compositor: opened app edel-test-files by its shortcut' ||
		fail "the compositor did not say the shortcut opened edel-test-files"
	closed=$(count 'edel-compositor: unmapped window test-files')
	sleep 1
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window test-files' "$closed" ||
		fail "Super+Q did not close the app its own shortcut opened"
	# Startup (M6.10): `edel settings get` reads startup.apps back, which is
	# all CI checks, as a session starts its apps once and this one started
	# already, so no app is started here. Settings' Default apps page then
	# logs where each role's choice lies once laid out, and Super+Q closes
	# it; `startup off` takes the list out again.
	guest 'startup on'
	wait_for 'DESKTOP-TEST: startup_apps ' ||
		fail "edel settings get did not read startup.apps back: $(value startup_apps)"
	case "$(value startup_apps)" in
	*edel-test-files*) ;;
	*) fail "startup.apps does not name edel-test-files: $(value startup_apps)" ;;
	esac
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings default apps'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 ||
		fail "Settings did not open on the Default apps page: $(value windows)"
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: settings_default_apps_log ')
		guest 'settings default apps log'
		wait_more 'DESKTOP-TEST: settings_default_apps_log ' "$seen" 10 || true
		value settings_default_apps_log | grep -q 'edel-settings: default apps places' && break
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings never logged edel-settings: default apps places: $(value settings_default_apps_log)"
		sleep 1
	done
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	guest 'startup off'
	# Removed, the keys leave no file behind: the system's choice is none.
	guest 'default apps off'
	wait_for 'DESKTOP-TEST: default_apps_mime_after ' ||
		fail "edel settings apply did not say what /etc/xdg/mimeapps.list holds after the reset"
	after=$(value default_apps_mime_after)
	case "$after" in *'No such file'*) ;; *) fail "mimeapps.list is still there after the reset: $after" ;; esac
	echo "PASS: [default_apps] wrote text/plain and x-scheme-handler/https into /etc/xdg/mimeapps.list, Super+E opened the files app and Super+B the browser they name, Super+U of shortcuts.apps opened its app, each closed with Super+Q, startup.apps read back with edel-test-files and Settings' Default apps page logged its places, and the reset removed the file"
}

case_respawn() {
	# greetd owns the compositor's lifecycle (M4.7b): when the session's
	# compositor dies, the session ends and greetd starts its greeter, our
	# compositor running shell-ui's greeter (M5.10b), which writes the
	# health file.
	# Startup after a login (M6.10): startup.apps is set before the kill, so
	# the session that ci starts by logging in again opens the test client
	# it names. Its window count is taken first; the login checks below wait
	# for one more.
	guest 'startup login'
	wait_for 'DESKTOP-TEST: startup_login ' ||
		fail "the service did not set startup.apps for the login"
	case "$(value startup_login)" in
	*edel-test-startup*) ;;
	*) fail "startup.apps does not name edel-test-startup for the login: \"$(value startup_login)\"" ;;
	esac
	started=$(count 'edel-compositor: mapped window test-startup')
	guest 'kill compositor'
	wait_for 'DESKTOP-TEST: (respawn_seconds|respawn:)' ||
		fail "no word from the test service after kill -9 edel-compositor"
	seconds=$(value respawn_seconds)
	[ -n "$seconds" ] || fail "greetd's greeter never logged a ready line: $(value respawn:)"
	awk -v s="$seconds" 'BEGIN { exit !(s <= 5) }' ||
		fail "the greeter's compositor showed its first frame $seconds s after the kill, over 5"
	owner=$(value ready_owner)
	[ "$owner" = greetd ] || fail "the health file is $owner's, not the greeter's"
	# The greeter's compositor picks its tier itself too: Lite, under
	# llvmpipe (M5.11).
	case "$(value greeter_tier)" in
	"edel-compositor: tier=lite (renderer llvmpipe"*) ;;
	*) fail "the greeter's compositor did not pick tier=lite under llvmpipe: \"$(value greeter_tier)\"" ;;
	esac
	# The login screen itself (M5.10b, M5.10c): shell-ui's greeter on
	# every screen, with the people in a row. ci is picked by its place
	# on the last `greeter places` line and its middle clicked; its
	# password is asked at once, so no name is typed. A wrong password is
	# said and asked for again; ci's own logs in, which ends the
	# greeter's compositor, and greetd starts ci's, which takes the
	# health file back. Kept as greeter.png and greeter-person.png.
	wait_for 'DESKTOP-TEST: greeter_shown ' || fail "no word from the test service about the greeter"
	case "$(value greeter_shown)" in
	"edel-shell-ui: greeter shown, "*) ;;
	*) fail "shell-ui's greeter did not show: \"$(value greeter_shown)\"" ;;
	esac
	shot greeter 640 790 "$(token lock_backdrop_deep)" >/dev/null ||
		fail "the greeter at 640,790 is not the lock's #$(token lock_backdrop_deep)"
	# With ci's session ended, the controllers are nobody's (M8.37): greetd's
	# PAM file ran edel-seat as the session closed, so ci's programs can no
	# longer open /dev/uinput while someone else may log in.
	asked=$(count 'DESKTOP-TEST: gaming_devices ')
	guest 'gaming devices'
	wait_more 'DESKTOP-TEST: gaming_devices ' "$asked" || fail "the service did not look at /dev/uinput at the greeter"
	[ "$(value gaming_devices | cut -d' ' -f1-3)" = 'root 600 refused' ] ||
		fail "at the greeter, /dev/uinput is not root's alone with mode 600, refused to ci, as edel-seat makes it when ci's session closes: $(value gaming_devices)"
	# Nothing of a desktop acts before a login (M8.108): the keys that open
	# apps, the launcher, the tray, the overview and the lock, and a right
	# click, do nothing there; the next keyboard layout, which a password
	# may need, still comes.
	python3 ci/qmp.py key meta_l-t meta_l-e meta_l-b meta_l-w meta_l-l meta_l-g meta_l-v meta_l-2 meta_l-shift-b meta_l
	python3 ci/qmp.py rightclick 100 300
	python3 ci/qmp.py key meta_l-spc
	sleep 2
	guest 'greeter desktop'
	wait_for 'DESKTOP-TEST: greeter_desktop ' 10 || fail "no word from the test service about the greeter's keys"
	[ "$(value greeter_desktop)" = '1 ' ] || [ "$(value greeter_desktop)" = 1 ] ||
		fail "the login screen took a desktop's shortcut, or not Super+Space: \"$(value greeter_desktop)\", expected 1 layout change and nothing else"
	guest 'greeter places'
	wait_for 'DESKTOP-TEST: greeter.log .*greeter places ' 10 ||
		fail "the greeter's log has no places line: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greete[rd].log ' | tail -n 60)"
	places=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: greeter\.log .*greeter places //p' | tail -n 1)
	# `person0 X+Y+WxH ci,` on that line: the box of ci's disc.
	box=$(printf '%s\n' "$places" | sed -n 's/.*person[0-9]* \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) ci,.*/\1 \2 \3 \4/p')
	[ -n "$box" ] || fail "ci is not on the greeter's people row: \"$places\""
	# The session chip (M5.10c3b): its `session X+Y+WxH Edel OS` place
	# on the same line. A click opens the sessions' menu, whose row
	# `sessionN X+Y+WxH CI other` is clicked, so ci logs in with it.
	chip=$(printf '%s\n' "$places" | sed -n 's/.*session \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) Edel OS.*/\1 \2 \3 \4/p')
	[ -n "$chip" ] || fail "the greeter has no session chip for Edel OS: \"$places\""
	read -r cx cy cw ch <<-EOF
		$chip
	EOF
	python3 ci/qmp.py click $((cx + cw / 2)) $((cy + ch / 2))
	sleep 1
	guest 'greeter places'
	wait_for 'DESKTOP-TEST: greeter.log .*session[0-9][0-9]* [0-9+x]* CI other' 10 ||
		fail "the session chip's menu has no CI other row: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greeter.log ' | tail -n 3)"
	places=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: greeter\.log .*greeter places //p' | tail -n 1)
	row=$(printf '%s\n' "$places" | sed -n 's/.*session[0-9][0-9]* \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) CI other.*/\1 \2 \3 \4/p')
	[ -n "$row" ] || fail "no row named CI other on the greeter's places line: \"$places\""
	read -r rx ry rw rh <<-EOF
		$row
	EOF
	python3 ci/qmp.py click $((rx + rw / 2)) $((ry + rh / 2))
	sleep 1
	read -r bx by bw bh <<-EOF
		$box
	EOF
	python3 ci/qmp.py click $((bx + bw / 2)) $((by + bh / 2))
	sleep 1
	shot greeter-person 640 790 "$(token lock_backdrop_deep)" >/dev/null || true
	python3 ci/qmp.py type 'not-it\n'
	# greetd answers a wrong password after PAM's own wait; the greeter
	# asks for ci's password again at once, and the right one is typed.
	sleep 5
	python3 ci/qmp.py type 'edel-desktop-test\n'
	if ! wait_for 'DESKTOP-TEST: login_ready ' 90; then
		guest 'greeter log'
		sleep 3
		fail "no word from the test service after the login: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greete[rd].log ' | tail -n 60)"
	fi
	case "$(value login_ready)" in
	"ci output "*" ready") ;;
	*)
		guest 'greeter log'
		sleep 3
		fail "logging in as ci through the greeter did not start ci's compositor: \"$(value login_ready)\"" ;;
	esac
	# The app startup.apps names (M6.10) opened in ci's new session. Super+Q
	# closes it, since the windows checks of the cases after this count
	# exactly; startup login off takes the name out of the file.
	wait_more 'edel-compositor: mapped window test-startup' "$started" 60 ||
		fail "the app startup.apps names did not open after ci logged in again"
	asked=$(count 'DESKTOP-TEST: gaming_devices ')
	guest 'gaming devices'
	wait_more 'DESKTOP-TEST: gaming_devices ' "$asked" || fail "the service did not look at /dev/uinput after the login"
	[ "$(value gaming_devices | cut -d' ' -f1-3)" = 'ci 600 writable' ] ||
		fail "after ci logged in again, /dev/uinput is not ci's with mode 600, as edel-seat makes it when ci's session opens: $(value gaming_devices)"
	closed=$(count 'edel-compositor: unmapped window test-startup')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window test-startup' "$closed" || fail "Super+Q did not close the startup window"
	guest 'startup login off'
	wait_for 'DESKTOP-TEST: startup_login_off' ||
		fail "the service did not take startup.apps back after the login"
	case "$(value greeter_said)" in
	*"greeter: wrong username or password|"*"greeter: session started for ci|"*"greeter: desktop ci-other|"*) ;;
	*) fail "the greeter did not refuse the wrong password and then start ci's CI other session: $(value greeter_said)" ;;
	esac
	# The session the chip chose (M5.10c3b): CI other's own session left
	# its file in ci's runtime directory, and the login screen wrote the
	# choice down for ci in the greeter's sessions file.
	guest 'ci other'
	wait_for 'DESKTOP-TEST: ci_other ' 10 ||
		fail "no word from the test service about CI other's session"
	[ "$(value ci_other)" = "ci-other ci" ] ||
		fail "CI other's session did not start for ci: \"$(value ci_other)\""
	guest 'greeter sessions'
	wait_for 'DESKTOP-TEST: greeter_sessions ' 10 ||
		fail "no word from the test service about the greeter's sessions file"
	case "$(value greeter_sessions)" in
	*'ci = "ci-other"'*) ;;
	*) fail "the greeter's sessions file does not remember CI other for ci: \"$(value greeter_sessions)\"" ;;
	esac
	# The session's log (M5.28a), ci's ~/.local/state/edel/session.log:
	# the new session warns that the one before ended without closing,
	# edel status points to that log, and edel report holds both logs'
	# last lines, the new one's ready line among them.
	wait_for 'DESKTOP-TEST: log_report ' || fail "no word from the test service about the session's log"
	[ "$(value log_warned)" = 1 ] || fail "the new session's log does not say the session before ended without closing"
	case "$(value log_status)" in
	"logs: ci's last desktop session ended without closing; its log is /home/ci/.local/state/edel/session.old.log"*) ;;
	*) fail "edel status did not point to the killed session's log: \"$(value log_status)\"" ;;
	esac
	read -r logs ready <<-EOF
		$(value log_report)
	EOF
	[ "$logs" = 2 ] && [ "$ready" -ge 1 ] ||
		fail "edel report holds $logs session logs, not 2, with $ready ready lines, not at least 1"
	echo "PASS: kill -9 edel-compositor ended the session, greetd's greeter, our compositor, logged \"$(value greeter | sed 's/^edel-compositor: //')\" $seconds s later and showed shell-ui's greeter, which refused a wrong password, whose session chip chose CI other, so logging in there started CI other's session (ci's file in its runtime directory, the choice in the greeter's sessions file), and that session's compositor started again, whose log said the session before ended without closing; edel status pointed to that log, and edel report held both logs' last lines; the app startup.apps names, test-startup, opened after the login; /dev/uinput was root's alone at the greeter, refused to ci, and ci's again after the login (M8.37)"
}

case_game_session() {
	# A game session (M8.26): the gaming add-on's edel-game.desktop, which
	# the login screen offers beside Edel OS. The gaming profile installs
	# the stand-in for Steam (ci/apps/make-repo.sh), which takes Steam's
	# -gamepadui as a game draws, on every frame. ci's session ends, ci
	# logs in to Edel OS Game from the login screen's session chip, and
	# the compositor runs the stand-in fullscreen, game mode on, with a
	# shell-ui that draws no panels but keeps the lock screen and the idle
	# ladder. Super+L locks and ci's password unlocks. Super+Q ends the
	# game, which ends the session, and the login screen shows again. Kept
	# as game-session.png and game-session-lock.png.
	asked=$(count 'DESKTOP-TEST: gaming_standin ')
	guest 'gaming standin'
	wait_more 'DESKTOP-TEST: gaming_standin ' "$asked" || fail "the service did not point ci's Flathub at the stand-in"
	[ "$(value gaming_standin | cut -d' ' -f1)" = 0 ] || fail "adding the stand-in's remote for ci failed: $(value gaming_standin)"
	profile_on gaming
	asked=$(count 'DESKTOP-TEST: greeter_again ')
	guest 'end session'
	wait_more 'DESKTOP-TEST: greeter_again ' "$asked" 60 || fail "no word from the test service after ci's session ended"
	again=$(value greeter_again)
	[ "${again%% *}" != "${again##* }" ] || fail "the login screen did not show again after ci's session ended: $again"
	guest 'greeter places'
	wait_for 'DESKTOP-TEST: greeter.log .*greeter places ' 10 ||
		fail "the greeter's log has no places line: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greete[rd].log ' | tail -n 60)"
	places=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: greeter\.log .*greeter places //p' | tail -n 1)
	box=$(printf '%s\n' "$places" | sed -n 's/.*person[0-9]* \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) ci,.*/\1 \2 \3 \4/p')
	[ -n "$box" ] || fail "ci is not on the greeter's people row: \"$places\""
	chip=$(printf '%s\n' "$places" | sed -n 's/.*session \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) .*/\1 \2 \3 \4/p')
	[ -n "$chip" ] || fail "the greeter has no session chip: \"$places\""
	read -r cx cy cw ch <<-EOF
		$chip
	EOF
	python3 ci/qmp.py click $((cx + cw / 2)) $((cy + ch / 2))
	sleep 1
	asked=$(count 'DESKTOP-TEST: greeter.log .*session[0-9][0-9]* [0-9+x]* Edel OS Game')
	guest 'greeter places'
	wait_more 'DESKTOP-TEST: greeter.log .*session[0-9][0-9]* [0-9+x]* Edel OS Game' "$asked" 10 ||
		fail "the session chip's menu has no Edel OS Game row: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greeter.log ' | tail -n 3)"
	places=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: greeter\.log .*greeter places //p' | tail -n 1)
	row=$(printf '%s\n' "$places" | sed -n 's/.*session[0-9][0-9]* \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) Edel OS Game.*/\1 \2 \3 \4/p')
	read -r rx ry rw rh <<-EOF
		$row
	EOF
	python3 ci/qmp.py click $((rx + rw / 2)) $((ry + rh / 2))
	sleep 1
	read -r bx by bw bh <<-EOF
		$box
	EOF
	python3 ci/qmp.py click $((bx + bw / 2)) $((by + bh / 2))
	sleep 1
	started=$(count 'edel-compositor: a game session: flatpak run com.valvesoftware.Steam -gamepadui')
	full=$(count 'edel-compositor: window edel-testclient fullscreen')
	playing=$(count 'a game is playing')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: a game session: flatpak run com.valvesoftware.Steam -gamepadui' "$started" 90 || {
		guest 'greeter log'
		sleep 3
		fail "logging in to Edel OS Game did not start the compositor's game session: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: greete[rd].log ' | tail -n 60)"
	}
	wait_more 'edel-compositor: window edel-testclient fullscreen' "$full" 60 ||
		fail "the stand-in for Steam did not show fullscreen in the game session"
	wait_more 'a game is playing' "$playing" 30 || fail "the game session did not turn game mode on for the stand-in"
	asked=$(count 'DESKTOP-TEST: game_session ')
	guest 'game session'
	wait_more 'DESKTOP-TEST: game_session ' "$asked" 10 || fail "no word from the test service about the game session's processes"
	case "$(value game_session)" in
	'compositor 1 shell-ui 1 greeter '*) ;;
	*) fail "the game session runs one compositor and one shell-ui for ci, not: $(value game_session)" ;;
	esac
	wait_for 'edel-shell-ui: a game session: no panels or desktop widgets' 30 ||
		fail "the game session's shell-ui did not say it draws no panels"
	shown=$(value game_session | sed 's/.* greeter //')
	shot game-session 640 400 cc3333 >/dev/null ||
		fail "the middle of the screen is not the stand-in's #cc3333 in the game session"
	# Super+L locks the screen over the game, as on the desktop, and ci's
	# password unlocks it (game-session-lock.png).
	# The lock's field takes keys once shell-ui has drawn it, which it
	# logs with its places; under a game drawing every frame that came
	# up to 300 frames after "screen locked", and the password typed
	# before it was lost.
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	placed=$(count 'edel-shell-ui: lock places ')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" || fail "Super+L did not lock the screen in the game session"
	wait_more 'edel-shell-ui: lock places ' "$placed" 30 || fail "shell-ui did not draw the lock in the game session"
	sleep 1
	python3 ci/qmp.py screendump "$dir/game-session-lock.png"
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" || fail "ci's password did not unlock the game session's screen"
	# The game has the keyboard again once the lock's surface is gone.
	sleep 1
	python3 ci/qmp.py key meta_l-q
	# The game's end ends the session: ci runs no compositor or shell-ui,
	# and the greeter has shown again.
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: game_session ')
		guest 'game session'
		wait_more 'DESKTOP-TEST: game_session ' "$asked" 10 || fail "no word from the test service after the game ended"
		case "$(value game_session)" in
		"compositor 0 shell-ui 0 greeter "*) [ "$(value game_session | sed 's/.* greeter //')" -gt "$shown" ] && break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "ending the game with Super+Q did not end the session and bring the login screen back: $(value game_session)"
		sleep 1
	done
	echo "PASS: with the gaming profile installing the stand-in for Steam, ci logged in to Edel OS Game from the login screen's session chip, the compositor ran flatpak run com.valvesoftware.Steam -gamepadui fullscreen, in game mode, with a shell-ui of no panels whose lock Super+L showed and ci's password undid, and Super+Q ending the game brought the login screen back"
}

case_layers() {
	# A second panel (M5.1a): the test client on the top layer along the
	# bottom, the screen's width and 40 px high, in #2f343f, stacked above
	# shell-ui's own panel (M5.1b). Only one window is open, where titlebar
	# left it.
	guest 'panel on'
	wait_for 'DESKTOP-TEST: layers [0-9]+ .*edel-testclient@0,720,1280x40' ||
		fail "the test panel is not above shell-ui's along the bottom in the state file: $(value layers)"
	shot layers 640 740 2f343f >/dev/null || fail "640,740 is not the test panel's #2f343f"
	# Windows tile, and would maximize, in the area above both. Super+Y
	# switches whatever the settings file says: the tiling case leaves
	# layout.tiling at true with the windows floating.
	python3 ci/qmp.py key meta_l-y
	wait_for 'DESKTOP-TEST: windows 1 one@9,36,1262x675' ||
		fail "one did not tile above the panels: $(value windows)"
	python3 ci/qmp.py key meta_l-y
	i=0
	while [ "$(value windows)" != '1 one@722,145,300x200' ]; do
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "one did not float back: $(value windows)"
		sleep 0.2
	done
	guest 'panel off'
	i=0
	while value layers | grep -q 'edel-testclient@'; do
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "the test panel did not go: $(value layers)"
		sleep 0.2
	done
	echo "PASS: a second layer-shell panel lay above shell-ui's along the bottom in its colour, windows tiled above both (one@9,36,1262x675), and it went when closed"
}

# count PATTERN: how many serial lines match PATTERN so far.
count() {
	tr -d '\r' <"$log" | grep -cE "$1" || true
}

# a11y_tree [APP DEPTH]: what a screen reader finds, shell-ui with no
# argument, as `tree`: one node a line, DEPTH ROLE: NAME, of this walk
# only (each ends with a11y_done); it prints how long the walk took.
a11y_tree() {
	asked=$(count 'DESKTOP-TEST: a11y_done')
	walked=$(date +%s%N)
	guest "a11y tree${1:+ $*}"
	wait_more 'DESKTOP-TEST: a11y_done' "$asked" 30 || fail "the screen reader's walk of AT-SPI did not finish"
	# Its time, for the step's measure (M8.90): no part may grow by
	# more than 30 s from its walks.
	echo "a11y walk of ${1:-edel-shell-ui}: $(( ($(date +%s%N) - walked) / 1000000 )) ms"
	tree=$(tr -d '\r' <"$log" | awk '/DESKTOP-TEST: a11y_done/ { last = now; now = "" } /DESKTOP-TEST: a11y / { sub(/.*DESKTOP-TEST: a11y /, ""); now = now $0 "\n" } END { printf "%s", last }')
}

# a11y_state NODE: the states the last walk (`a11y_tree`) gives the node
# whose line is ROLE: NAME, such as "toggle button: Classic": checked,
# focused, pressed or selected, space-separated, empty for none (M8.90).
# A case reads a state here, as a screen reader hears it, rather than
# from a pixel's colour.
a11y_state() {
	printf '%s\n' "$tree" | awk -v node="$1" '
		found { if ($2 == "is:") { sub(/^[0-9]+ is: /, ""); print } exit }
		{ line = $0; sub(/^[0-9]+ /, "", line); if (line == node) found = 1 }'
}

# a11y_value NODE: the value the last walk gives the slider, spin button
# or progress bar whose line is ROLE: NAME, empty for none (M8.90).
a11y_value() {
	printf '%s\n' "$tree" | awk -v node="$1" '
		found { if ($2 == "is:") next; if ($2 == "value:") print $3; exit }
		{ line = $0; sub(/^[0-9]+ /, "", line); if (line == node) found = 1 }'
}

# panel_places: shell-ui's last `panel places` line once the panel has
# kept it for a second (up to 5 s), so a click is not aimed at a place a
# widget growing late (the status area's icons) is about to move.
panel_places() {
	last= i=0
	while :; do
		now=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1)
		{ [ -n "$now" ] && [ "$now" = "$last" ]; } || [ "$i" -ge 5 ] && break
		last=$now i=$((i + 1))
		sleep 1
	done
	printf '%s\n' "$now"
}

# wait_more PATTERN N [SECONDS]: waits up to SECONDS (20) for more than N
# lines to match.
wait_more() {
	i=0
	while [ "$(count "$1")" -le "$2" ]; do
		i=$((i + 1))
		[ "$i" -lt $((${3:-20} * 5)) ] || return 1
		sleep 0.2
	done
}

# update_log PATTERN: asks the guest for the update's log until its newest
# `update` line matches PATTERN, up to 10 tries a second apart (M7.7c).
update_log() {
	i=0
	until guest 'update log' && sleep 1 && value update | grep -q "$1"; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || return 1
	done
}

case_panel() {
	# shell-ui's panel (M5.1b), which the compositor started once the
	# desktop was on screen: a 40 px panel along the bottom, its top edge
	# straight from side to side (M8.107).
	panel=$(token panel)
	value layers | grep -q 'edel-panel@0,760,1280x40' ||
		fail "shell-ui's panel is not along the bottom in the state file: $(value layers)"
	shot panel 640 790 "$panel" >/dev/null || fail "640,790 is not the panel's #$panel"
	shot panel 640 761 "$panel" >/dev/null || fail "640,761, the panel's top row, is not #$panel"
	# The clock, at the panel's right end, is drawn: not one colour. It
	# is two lines (M5.29), the time over a short date, right-aligned to
	# 8 px from the panel's end: the time's letters lie in rows 768 to
	# 779 and the date's, a step smaller, in rows 784 to 792, so each
	# region is not one colour and the rows between them are.
	clock=$(python3 ci/qmp.py uniform "$dir/panel.png" 1214 765 62 30)
	[ "$clock" = varied ] || fail "the clock's region at the panel's right end is $clock"
	time_lines=$(python3 ci/qmp.py uniform "$dir/panel.png" 1236 768 36 12)
	[ "$time_lines" = varied ] || fail "the clock's time, at 1236,768 36x12, is $time_lines"
	date_lines=$(python3 ci/qmp.py uniform "$dir/panel.png" 1226 784 46 9)
	[ "$date_lines" = varied ] || fail "the clock's date, below the time at 1226,784 46x9, is $date_lines"
	between=$(python3 ci/qmp.py uniform "$dir/panel.png" 1226 781 46 2)
	[ "$between" = "uniform $panel" ] || fail "the rows between the clock's time and date, at 1226,781 46x2, are $between, not the panel's #$panel"
	cp "$dir/panel.png" "$dir/panel-polished.png"
	# The layout toggle (M5.3a): a click switches the shown workspace's
	# policy over edel-shell-v1, as Super+Y; another switches it back.
	# A screen reader hears which (M8.90): the button is named Layout:
	# tiling while the windows tile, and Layout: floating again after.
	toggle=$(panel_places | sed -n 's/.*layout \([0-9]*\)+.*/\1/p')
	[ -n "$toggle" ] || fail "shell-ui did not say where its layout toggle lies"
	tiled=$(count 'edel-compositor: windows now tiling')
	python3 ci/qmp.py click $((toggle + 18)) 780
	wait_more 'edel-compositor: windows now tiling' "$tiled" || fail "a click on the layout toggle at $((toggle + 18)),780 did not tile the windows"
	a11y_tree
	echo "$tree" | grep -qx '3 button: Layout: tiling' ||
		fail "while the windows tile a screen reader does not hear the layout toggle say so; it finds: $(echo "$tree" | grep 'button: Layout' | tr '\n' ';')"
	floated=$(count 'edel-compositor: windows now floating')
	python3 ci/qmp.py click $((toggle + 18)) 780
	wait_more 'edel-compositor: windows now floating' "$floated" || fail "a second click on the layout toggle did not float the windows again"
	# A screen reader (M5.1d): with accessibility turned on, AT-SPI holds
	# shell-ui, its panel and each widget, by role and name.
	a11y_tree
	for want in '1 application: edel-shell-ui' '2 frame: Panel' '3 button: Menu' '3 button: Layout: floating'; do
		echo "$tree" | grep -qx "$want" ||
			fail "AT-SPI does not hold \"$want\"; it holds: $(echo "$tree" | tr '\n' ';')"
	done
	echo "$tree" | grep -qE '^3 label: [0-9]{2}:[0-9]{2}, [A-Z][a-z]{2} [0-9]{1,2} [A-Z][a-z]{2}$' ||
		fail "AT-SPI holds no clock among the panel's widgets: $(echo "$tree" | tr '\n' ';')"
	# Its memory, as the service read it once the desktop was idle, with
	# no screen reader: what it holds of its own, without the pages it
	# maps from files, whose count swings from run to run.
	own=$(value shell_ui_own_mib)
	peak=$(value shell_ui_own_peak_mib)
	rss=$(value shell_ui_rss_mib)
	limit=$(budget shell_ui_own_mib)
	awk -v m="$own" -v b="$limit" 'BEGIN { exit !(m != "" && m <= b) }' ||
		fail "edel-shell-ui keeps ${own:-?} MiB of its own once settled (${peak:-?} MiB at most over 8 s, reads $(value shell_ui_own_reads), $(value shell_ui_threads) threads, $rss MiB resident), over its budget of $limit MiB; its largest mappings $(value shell_ui_anon_top), anonymous ranges $(value shell_ui_anon_ranges), threads and stack pointers $(value shell_ui_thread_stacks)"
	# Killed, it comes back: the compositor starts it again.
	started=$(count 'edel-compositor: started edel-shell-ui')
	guest 'kill panel'
	wait_more 'edel-compositor: started edel-shell-ui' "$started" ||
		fail "the compositor did not start edel-shell-ui again after kill -9"
	shot panel 640 790 "$panel" >/dev/null || fail "after kill -9, the panel did not come back at 640,790"
	# Hung, it comes back too (M8.56): stopped, it answers no ping, and
	# within two checks, 5 s apart, the compositor kills it and starts it
	# again.
	started=$(count 'edel-compositor: started edel-shell-ui')
	hung=$(count 'edel-compositor: edel-shell-ui did not answer for 5 s; restarting it')
	guest 'stop panel'
	wait_more 'edel-compositor: edel-shell-ui did not answer for 5 s; restarting it' "$hung" 20 ||
		fail "the compositor did not find the stopped edel-shell-ui hung"
	wait_more 'edel-compositor: started edel-shell-ui' "$started" ||
		fail "the compositor did not start edel-shell-ui again after it hung"
	sleep 2
	shot panel-after-hang 640 790 "$panel" >/dev/null || fail "after it hung, the panel did not come back at 640,790"
	# Crashing over and over, it is given up on, and the compositor says so
	# itself (M8.56): a message on the screen, and Super+Shift+Escape
	# starts shell-ui again. Kept as panel-stopped.png.
	shown=$(count 'edel-compositor: shown that the panel stopped working')
	guest 'crash panel'
	wait_more 'edel-compositor: shown that the panel stopped working' "$shown" 30 ||
		fail "the compositor did not show that the panel stopped working after it crashed six times: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui ended' | tail -n 2)"
	sleep 1
	python3 ci/qmp.py screendump "$dir/panel-stopped.png"
	started=$(count 'edel-compositor: started edel-shell-ui')
	python3 ci/qmp.py key meta_l-shift-esc
	wait_for 'edel-compositor: starting edel-shell-ui again, as asked' ||
		fail "Super+Shift+Escape did not start edel-shell-ui again"
	wait_more 'edel-compositor: started edel-shell-ui' "$started" ||
		fail "edel-shell-ui did not start after Super+Shift+Escape"
	sleep 2
	shot panel-again 640 790 "$panel" >/dev/null || fail "after Super+Shift+Escape, the panel did not come back at 640,790"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "shell-ui (M5.1b): $own MiB of its own (budget $limit MiB), $rss MiB resident with $(value shell_ui_file_mib) MiB mapped from files." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: shell-ui's panel lies along the bottom in #$panel with its clock drawn, its layout toggle tiled the windows and floated them again, a screen reader heard it say Layout: tiling, then Layout: floating, and found its menu button, layout button and clock over AT-SPI, it came back when stopped (hung), it holds $own MiB of its own (budget $limit), $(value shell_ui_shared_kib) kB of it buffers shared with the compositor, $rss MiB resident with $(value shell_ui_file_mib) MiB mapped from files, and it came back after kill -9"
}

case_animations() {
	# appearance.animations (M5.11b): reduced keeps the fades and drops the
	# growing and sliding (Lite slides since M8.52b); removing the key logs
	# the tier's own animations again.
	full=$(tr -d '\r' <"$log" | grep -c 'motion full: open' || true)
	guest 'motion reduced'
	wait_for 'edel-compositor: animations at tier [a-z]+, motion reduced: open [1-9][0-9]* ms, close [1-9][0-9]* ms, slide 0 ms' ||
		fail "appearance.animations = \"reduced\" did not leave fades only: $(tr -d '\r' <"$log" | grep -a 'animations at' | tail -n 1)"
	reduced=$(tr -d '\r' <"$log" | grep -a 'motion reduced: open' | tail -n 1 | sed 's/.*: open/open/')
	# appearance.animation_speed and animation_curve (M5.12b4): speed 200
	# halves the fade's length (at Lite, 100 ms to 50 ms), springy is logged,
	# and the launcher, a popup, fades in over its own length at that speed
	# and feel (`popup edel-...`, as the overlay's surface maps).
	reduced_open=$(tr -d '\r' <"$log" | grep -a 'motion reduced: open' | tail -n 1 | sed 's/.*: open \([0-9]*\) ms.*/\1/')
	guest 'motion speed 200'
	wait_for 'edel-compositor: animations at tier [a-z]+, motion reduced: open [0-9]+ ms, close [0-9]+ ms, slide 0 ms, speed 200 %' ||
		fail "appearance.animation_speed = 200 did not restyle the animations: $(tr -d '\r' <"$log" | grep -a 'animations at' | tail -n 1)"
	fast_open=$(tr -d '\r' <"$log" | grep -a 'speed 200 %' | tail -n 1 | sed 's/.*: open \([0-9]*\) ms.*/\1/')
	awk -v a="$fast_open" -v b="$reduced_open" 'BEGIN { exit !(a != "" && a * 2 == b) }' ||
		fail "speed 200 made the fade ${fast_open:-?} ms long, not half of the $reduced_open ms it was"
	guest 'motion curve springy'
	# M8.21 part 21e: the feel gives each kind its curve, a workspace
	# settling snappily under springy.
	wait_for 'curve springy \(windows springy, workspaces snappy, popups springy\)' ||
		fail "appearance.animation_curve = \"springy\" did not give each kind its curve: $(tr -d '\r' <"$log" | grep -a 'animations at' | tail -n 1)"
	popups=$(count 'popup edel-[a-z]+ opens over')
	python3 ci/qmp.py key meta_l
	wait_more 'popup edel-[a-z]+ opens over' "$popups" || fail "the launcher did not pop up at speed 200 and springy"
	popup=$(tr -d '\r' <"$log" | grep -aE 'popup edel-[a-z]+ opens over' | tail -n 1 | sed 's/^.*popup //')
	python3 ci/qmp.py key esc
	full=$(count 'motion full: open')
	guest 'motion default'
	i=0
	while [ "$(tr -d '\r' <"$log" | grep -c 'motion full: open' || true)" -le "$full" ]; do
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "removing appearance.animations did not bring the full animations back"
		sleep 0.2
	done
	# Ten windows opening one after another, then closing at once, while
	# weston-presentation-shm times the frames as at the start: first with
	# motion off, what opening ten programs costs without any animation,
	# then with the animations of the tier llvmpipe picks, Lite. M5.11's
	# done-when asks for the frame budget there: what the animations add
	# to the frames at p99 over the same ten windows without them, as the
	# runner's own speed moves both by up to 2 ms; the Full tier, which no
	# machine without a GPU starts in, drops on its own when its frames
	# miss (11a's cargo tests). The case says which tier each run ended at.
	# Measured as two pairs, off then full, and the smaller of the two
	# differences counts: a moment the runner was busy lifts one run of a
	# pair (4.1 ms with motion off and 1.8 ms added on 2026-10-08, against
	# 0.7 ms added on the runs before and after), while animations that
	# really cost more lift both pairs alike.
	added=
	for pair in 1 2; do
		off=$(count 'edel-compositor: animations at tier [a-z]+, motion off: open 0 ms')
		guest 'motion off'
		wait_more 'edel-compositor: animations at tier [a-z]+, motion off: open 0 ms' "$off" ||
			fail "appearance.animations = \"off\" did not stop the animations"
		windows=$(value windows)
		runs=$(count 'DESKTOP-TEST: open_ten_tier ')
		guest 'open ten'
		wait_more 'DESKTOP-TEST: open_ten_tier ' "$runs" 90 || fail "no word from the test service on the ten windows"
		pair_off=$(value open_ten_p99_ms)
		tier_off=$(value open_ten_tier)
		i=0
		while [ "$(value windows)" != "$windows" ]; do
			i=$((i + 1))
			[ "$i" -lt 100 ] || fail "the ten windows did not all close: $(value windows)"
			sleep 0.2
		done
		full=$(count 'motion full: open')
		guest 'motion default'
		wait_more 'motion full: open' "$full" || fail "removing appearance.animations again did not bring the animations back"
		runs=$(count 'DESKTOP-TEST: open_ten_tier ')
		guest 'open ten'
		wait_more 'DESKTOP-TEST: open_ten_tier ' "$runs" 90 || fail "no word from the test service on the ten windows"
		pair_full=$(value open_ten_p99_ms)
		pair_frames=$(value open_ten_frames)
		tier=$(value open_ten_tier)
		pair_added=$(awk -v m="$pair_full" -v o="$pair_off" 'BEGIN { if (m != "" && o != "") printf "%.1f", m - o }')
		echo "ten windows, pair $pair: frames p99 ${pair_off:-?} ms with motion off (tier $tier_off), ${pair_full:-?} ms with it full (tier $tier), ${pair_added:-?} ms added"
		if [ -z "$added" ] || awk -v a="$pair_added" -v b="$added" 'BEGIN { exit !(a != "" && a < b) }'; then
			added=$pair_added p99=$pair_full p99_off=$pair_off frames=$pair_frames
		fi
		i=0
		while [ "$(value windows)" != "$windows" ]; do
			i=$((i + 1))
			[ "$i" -lt 100 ] || fail "the ten windows did not all close: $(value windows)"
			sleep 0.2
		done
	done
	limit=$(budget animation_p99_ms)
	echo "ten windows: the smaller pair added ${added:-?} ms (${p99_off:-?} ms off, ${p99:-?} ms full), budget $limit ms"
	# Ten windows at speed 50 and at 200 (M5.12b4), each after its log line
	# shows, each p99 within the same budget over the default speed's p99
	# above. Not over motion off: at speed 50 each animation lasts twice as
	# long, so twice as many of the ten windows animate at once, which the
	# person asked for (1.7 and 1.9 ms over motion off on 2026-10-11, about
	# 1 ms over the default speed), while the frames stay far inside one.
	speeds=''
	for speed in 50 200; do
		runs=$(count "speed $speed %")
		guest "motion speed $speed"
		wait_more "speed $speed %" "$runs" || fail "appearance.animation_speed = $speed did not show in the animations' log"
		# Up to two runs, as the pairs above take the better of two: a
		# moment the runner was busy lifts one run (1.6 ms against 1.5 at
		# speed 50 on 2026-10-11), while a real cost lifts both.
		for try in 1 2; do
			windows=$(value windows)
			runs=$(count 'DESKTOP-TEST: open_ten_tier ')
			guest 'open ten'
			wait_more 'DESKTOP-TEST: open_ten_tier ' "$runs" 90 || fail "no word from the test service on the ten windows at speed $speed"
			speed_p99=$(value open_ten_p99_ms)
			speed_frames=$(value open_ten_frames)
			speed_added=$(awk -v m="$speed_p99" -v o="$p99" 'BEGIN { if (m != "" && o != "") printf "%.1f", m - o }')
			i=0
			while [ "$(value windows)" != "$windows" ]; do
				i=$((i + 1))
				[ "$i" -lt 100 ] || fail "the ten windows did not all close at speed $speed: $(value windows)"
				sleep 0.2
			done
			[ "${speed_frames:-0}" -ge 100 ] || fail "weston-presentation-shm timed only ${speed_frames:-no} frames with ten windows at speed $speed"
			awk -v a="$speed_added" -v b="$limit" 'BEGIN { exit !(a != "" && a <= b) }' && break
			echo "ten windows at speed $speed, run $try: $speed_added ms added, over the budget of $limit ms"
			[ "$try" = 1 ] ||
				fail "at speed $speed, ten windows added ${speed_added:-?} ms to the frames at p99 over the default speed (${p99:-?} ms) in both runs, over the budget of $limit ms"
		done
		echo "ten windows at speed $speed: frames p99 $speed_p99 ms, $speed_added ms more than the default speed over $speed_frames frames"
		speeds="$speeds speed $speed: p99 $speed_p99 ms, $speed_added ms added;"
	done
	full=$(count 'motion full: open')
	guest 'motion default'
	wait_more 'motion full: open' "$full" || fail "removing the speed and feel did not bring the default animations back"
	[ "${frames:-0}" -ge 100 ] || fail "weston-presentation-shm timed only ${frames:-no} frames while the ten windows opened"
	awk -v a="$added" -v b="$limit" 'BEGIN { exit !(a != "" && a <= b) }' ||
		fail "with ten windows opening and closing at tier $tier, the animations added ${added:-?} ms to the frames at p99 in the better of two pairs (${p99_off:-?} ms with motion off, ${p99:-?} ms with it full), over the budget of $limit ms"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Ten windows opening and closing with animations (M5.11b): frames p99 $p99 ms, $p99_off ms with motion off, $added ms added (budget $limit ms), $frames frames, tier $tier." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: appearance.animations = reduced left fades only ($reduced); speed 200 halved its fade to $fast_open ms and springy was logged; the launcher popped up ($popup); ten windows opened and closed at tier $tier with frames p99 $p99 ms over $frames frames, $added ms more than without animations ($p99_off ms), within $limit ms; at$speeds each over the default speed, within $limit ms"
}

case_shortcuts() {
	# [shortcuts] (M5.13a), live from the settings file: a window of its own,
	# which takes the keyboard as it opens.
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' 0 || fail "the test client keys did not open: $(value windows)"
	guest 'close on super-x'
	wait_for 'edel-compositor: shortcut close_window is Super\+X' ||
		fail "the compositor did not follow shortcuts.close_window = \"Super+X\""
	# Super+Q now reaches the window, which ignores it; Super+X closes it.
	python3 ci/qmp.py key meta_l-q
	sleep 2
	[ "$(count 'edel-compositor: unmapped window keys')" = 0 ] ||
		fail "Super+Q still closed keys after close_window moved to Super+X"
	python3 ci/qmp.py key meta_l-x
	wait_more 'edel-compositor: unmapped window keys' 0 || fail "Super+X did not close keys: $(value windows)"
	# Super+T opens a terminal, which Super+X closes in turn.
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py key meta_l-t
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T opened no terminal: $(value windows)"
	closed=$(count 'edel-compositor: unmapped window foot')
	sleep 1
	python3 ci/qmp.py key meta_l-x
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+X did not close the terminal"
	# Unset, close is Super+Q again.
	guest 'shortcuts default'
	wait_for 'edel-compositor: shortcut close_window is Super\+Q' ||
		fail "removing shortcuts.close_window did not bring Super+Q back"
	echo "PASS: shortcuts.close_window = \"Super+X\" moved close off Super+Q at once, Super+X closed keys, Super+T opened foot, and removing the key brought Super+Q back"
}

case_settings() {
	# Settings (M5.6a): the app opens as a window with our title bar,
	# asked for through KDE's server decoration protocol, its sidebar of
	# pages in the tokens' card colour beside the page in their window
	# colour; the chosen preset's card, Classic's, has a border in the
	# accent; a click on Mac-like's card writes layout.preset to ci's own
	# settings file, and the desktop switches to Mac-like at once; a click
	# on Classic, the default, takes the key out again. Kept as
	# settings.png and settings-mac.png.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open a window: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	panel=$(token panel)
	page=$(token window)
	side=$(token card)
	sleep 2
	shot settings $((x + 20)) $((y + h - 40)) "$side" >/dev/null ||
		fail "Settings' sidebar at $((x + 20)),$((y + h - 40)) is not the card token's #$side"
	shot settings $((x + w - 40)) $((y + h - 40)) "$page" >/dev/null ||
		fail "Settings' page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$page"
	# Our title bar above it: the compositor's focused bar colour.
	shot settings $((x + 8)) $((y - 14)) "$(token title_bar_focused)" >/dev/null ||
		fail "Settings has no title bar of ours at $((x + 8)),$((y - 14))"
	# The page's cards (crates/settings): a 204 px sidebar, the page's
	# text and cards at most 704 px wide with 32 px margins, centred in
	# what is left, three cards to a line 12 px apart.
	area=$((w - 204))
	clamp=$((area < 704 ? area : 704))
	left=$((x + 204 + (area - clamp) / 2 + 32))
	inner=$((clamp - 64))
	cell=$(((inner - 24) / 3))
	top=none
	for dx in 3 4 5 2 6; do
		top=$(python3 ci/qmp.py find "$dir/settings.png" $((left + dx)) "$y" $((y + h)) "$(token accent)")
		[ "$top" != none ] && break
	done
	[ "$top" != none ] || fail "no chosen card's accent border at $left in Settings"
	# Which preset is chosen, as a screen reader hears it (M8.90): the
	# cards are toggle buttons named by the preset, the chosen one pressed.
	a11y_tree io.github.alimardon123.edel.Settings 30
	case " $(a11y_state 'toggle button: Classic') " in
	*' pressed '*) ;;
	*) fail "a screen reader does not hear Classic's card chosen (\"$(a11y_state 'toggle button: Classic')\"); it finds: $(printf '%s\n' "$tree" | grep -A1 'toggle button: ' | tr '\n' ';')" ;;
	esac
	# The Tile windows switch is off while the windows float. GTK names
	# it a switch where AT-SPI has that role (Alpine's), a check box
	# where it has not.
	tile=$(printf '%s\n' "$tree" | sed -n 's/^[0-9]* \(switch\|check box\): Tile windows$/\1: Tile windows/p' | head -n 1)
	[ -n "$tile" ] ||
		fail "a screen reader finds no Tile windows switch in Settings; it finds: $(printf '%s\n' "$tree" | grep -E '(switch|check box): ' | tr '\n' ';')"
	case " $(a11y_state "$tile") " in
	*' checked '*) fail "a screen reader hears Tile windows on while the windows float" ;;
	esac
	classic=$((top + 40))
	mac=$((left + cell + 12 + cell / 2))
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now mac-like')
	python3 ci/qmp.py click "$mac" "$classic"
	wait_more 'edel-shell-ui: follows the settings: the preset is now mac-like' "$followed" ||
		fail "a click on Mac-like at $mac,$classic did not switch the desktop to Mac-like"
	a11y_tree io.github.alimardon123.edel.Settings 30
	case " $(a11y_state 'toggle button: Mac-like') | $(a11y_state 'toggle button: Classic') " in
	*' pressed '*'|'*' pressed '*) fail "after the click a screen reader hears both Mac-like's and Classic's cards chosen" ;;
	*' pressed '*'|'*) ;;
	*) fail "after the click a screen reader does not hear Mac-like's card alone chosen (Mac-like \"$(a11y_state 'toggle button: Mac-like')\", Classic \"$(a11y_state 'toggle button: Classic')\")" ;;
	esac
	guest 'settings file'
	wait_for 'DESKTOP-TEST: settings_file ' || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[layout\];preset = "mac-like"' ||
		fail "ci's settings file is not what edel settings set layout.preset=mac-like writes: $(value settings_file)"
	shot settings-mac 640 12 "$panel" >/dev/null || fail "Mac-like's bar is not along the top"
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now classic')
	python3 ci/qmp.py click $((left + cell / 2)) "$classic"
	wait_more 'edel-shell-ui: follows the settings: the preset is now classic' "$followed" ||
		fail "a click on Classic did not bring Classic back"
	# Reset (M5.6b), at the end of the Preset heading, left of Copy as
	# command, about 32 px above where the accent border was found:
	# Mac-like again, then Reset takes the key out of ci's file, and the
	# desktop goes back to Classic.
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now mac-like')
	python3 ci/qmp.py click "$mac" "$classic"
	wait_more 'edel-shell-ui: follows the settings: the preset is now mac-like' "$followed" ||
		fail "a second click on Mac-like did not switch the desktop to Mac-like"
	sleep 1
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now classic')
	python3 ci/qmp.py click $((left + inner - 50)) $((top - 32))
	wait_more 'edel-shell-ui: follows the settings: the preset is now classic' "$followed" ||
		fail "a click on Reset at $((left + inner - 50)),$((top - 32)) did not bring Classic back"
	guest 'settings file'
	sleep 1
	value settings_file | grep -q 'preset' &&
		fail "Reset left layout.preset in ci's file: $(value settings_file)"
	# Its memory while open, against its budget.
	guest 'settings memory'
	wait_for 'DESKTOP-TEST: settings_own_mib ' || fail "the service did not read Settings' memory"
	settings_own=$(value settings_own_mib)
	settings_limit=$(budget settings_own_mib)
	awk -v m="$settings_own" -v b="$settings_limit" 'BEGIN { exit !(m != "" && (b == "" || m <= b)) }' ||
		fail "Settings keeps ${settings_own:-?} MiB of its own while open ($(value settings_rss_mib) MiB resident), over its budget of $settings_limit MiB"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Settings (M5.6a): $settings_own MiB of its own while open (budget ${settings_limit:-none yet}), $(value settings_rss_mib) MiB resident." >>"$GITHUB_STEP_SUMMARY"
	fi
	# Narrow (M5.6b): tiled alone on a screen 512 px wide (scale 2.5),
	# Settings folds its sidebar away. Opened on the Layout page by name
	# (M5.32b, as Appearance now comes first), it shows that page across
	# the whole window with a way back to the list, so the page's colour
	# lies where the sidebar was at full width.
	tiled=$(count 'edel-compositor: windows now tiling')
	guest 'tiling on'
	wait_more 'edel-compositor: windows now tiling' "$tiled" || fail "layout.tiling = true did not tile Settings"
	# Settings follows the key at once: a screen reader hears Tile
	# windows on (M8.90).
	a11y_tree io.github.alimardon123.edel.Settings 30
	case " $(a11y_state "$tile") " in
	*' checked '*) ;;
	*) fail "with layout.tiling = true a screen reader does not hear Settings' Tile windows on (\"$(a11y_state "$tile")\")" ;;
	esac
	scaled=$(count 'edel-compositor: output Virtual-1 scale 2.5')
	guest 'scale 2.5'
	wait_more 'edel-compositor: output Virtual-1 scale 2.5' "$scaled" || fail "displays.Virtual-1.scale = 2.5 was not followed"
	sleep 3
	narrow=$(value windows | grep -o 'Settings[^@]*@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | head -n 1)
	[ -n "$narrow" ] || fail "Settings is not in the windows line: $(value windows)"
	set -- $(echo "$narrow" | sed 's/.*@//; s/[,x]/ /g')
	# A point low in the window's page margin, 24 px in from its left
	# edge, where the pages' list stands at full width and the page's
	# cards never reach: Settings keeps at least 360 by 300, so it may
	# reach past the screen's 320 px height.
	bottom=$(($2 + $4))
	[ "$bottom" -le 320 ] || bottom=320
	nx=$((($1 + 24) * 5 / 2)) ny=$((($2 + (bottom - $2) * 3 / 4) * 5 / 2))
	page=$(token window)
	shot settings-narrow "$nx" "$ny" "$page" >/dev/null ||
		fail "Settings at $narrow on the 512 px screen did not fold its sidebar: $nx,$ny is not the page's #$page"
	# The window's left side, where the sidebar was: 24 px in, at the same
	# height, is the page's colour too, so the sidebar is gone.
	lx=$((($1 + 24) * 5 / 2))
	shot settings-narrow "$lx" "$ny" "$page" >/dev/null ||
		fail "Settings at $narrow on the 512 px screen still shows its sidebar: $lx,$ny is not the page's #$page"
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	guest 'scale default'
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" || fail "unsetting the scale did not bring scale 1 back"
	floated=$(count 'edel-compositor: windows now floating')
	guest 'tiling off'
	wait_more 'edel-compositor: windows now floating' "$floated" || fail "layout.tiling = false did not float the windows again"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings opened at $x,$y ${w}x$h under our title bar with its sidebar and page in the token colours, Classic's card chosen and Tile windows off as a screen reader hears them, Mac-like's card wrote layout.preset and moved the bar to the top at once, Classic and Reset took the key out again, it held $settings_own MiB of its own ($(value settings_rss_mib) MiB resident), and on a 512 px screen it folded its sidebar away, with Tile windows heard on once layout.tiling was"
}

# sink_volume: the volume wpctl status shows on the sink in use, such as
# 0.30, asked of the test service, which runs it as ci.
sink_volume() {
	asked=$(count 'DESKTOP-TEST: sound_sinks ')
	guest 'sound status'
	wait_more 'DESKTOP-TEST: sound_sinks ' "$asked" 10 || return 1
	value sound_sinks | tr ';' '\n' | grep '^\*' | sed -n 's/.*vol: \([0-9.]*\).*/\1/p' | head -n 1
}

case_sound() {
	# Sound (M5.7b): the compositor started the sound system from the
	# preset's session list, WirePlumber found the VM's HDA card and made
	# its sink the one in use; Settings, opened on its Sound page, gives
	# the keyboard to the volume slider, and Home then six presses of
	# Right (a step is 5 percent) set the sink to 0.30, which wpctl status
	# shows. The volume is the sound system's own state; the one settings
	# key it reads is sound.low_latency, checked after the speaker profile
	# (M7.6b). Kept as sound.png.
	sink_volume >/dev/null || :
	for program in pipewire wireplumber; do
		case " $(value sound_started) " in
		*" $program "*) ;;
		*) fail "the compositor did not start $program from the session's list; it started: $(value sound_started); it said: $(value sound_said)" ;;
		esac
	done
	[ "$(value sound_pulse)" = yes ] ||
		fail "PipeWire serves no PulseAudio socket for ci: $(value sound_pulse)"
	i=0
	while :; do
		now=$(sink_volume)
		[ -n "$now" ] && break
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "wpctl status lists no sink in use after 60 s; the sound card did not come up: $(value sound_status)"
		sleep 3
	done
	# The speaker profile (M6.15): the VM's firmware names the model the
	# test's table matches (-smbios above), so edel boot speakers linked
	# ci-test.conf at boot and the session's PipeWire runs its filter.
	tr -d '\r' <"$log" 2>/dev/null | grep -qa 'edel boot speakers: Edel Speaker Test uses the speaker profile ci-test' ||
		fail "edel boot speakers did not give the VM's model its speaker profile: $(tr -d '\r' <"$log" 2>/dev/null | grep -a -m 3 'edel boot speakers')"
	case "$(value sound_status)" in
	*'CI speaker profile'* | *edel-speakers*) ;;
	*) fail "the speaker profile's filter is not in the sound system: $(value sound_status)" ;;
	esac
	# Low latency (M7.6b): the seed sets sound.low_latency, so the
	# compositor linked ci's PipeWire drop-in to the release's file before
	# it started PipeWire, and PipeWire's settings carry that file's quantum.
	asked=$(count 'DESKTOP-TEST: sound_latency_link ')
	guest 'sound latency'
	wait_more 'DESKTOP-TEST: sound_latency_link ' "$asked" 10 || fail "the service did not read the low-latency link"
	quantum=$(value sound_latency_wanted)
	[ -n "$quantum" ] || fail "the low-latency file names no default.clock.quantum"
	[ "$(value sound_latency_ours)" = yes ] ||
		fail "ci's PipeWire drop-in is not linked to the low-latency file: $(value sound_latency_link)"
	[ "$(value sound_latency_quantum)" = "$quantum" ] ||
		fail "pw-metadata -n settings 0 clock.quantum says $(value sound_latency_quantum), not the low-latency file's $quantum"
	[ "$(value sound_latency_max)" = "$quantum" ] ||
		fail "pw-metadata -n settings 0 clock.max-quantum says $(value sound_latency_max), not the low-latency file's $quantum"
	asked=$(count 'DESKTOP-TEST: sound_latency_bad ')
	guest 'sound latency bad'
	wait_more 'DESKTOP-TEST: sound_latency_bad ' "$asked" 10 || fail "the service did not try a wrong value"
	case "$(value sound_latency_bad)" in
	*'sound.low_latency: expected true or false, not "fast"'*) ;;
	*) fail "edel settings set sound.low_latency=fast did not say what it takes: $(value sound_latency_bad)" ;;
	esac
	guest 'sound latency off'
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: sound_latency_link ')
		guest 'sound latency'
		wait_more 'DESKTOP-TEST: sound_latency_link ' "$asked" 10 || fail "the service did not read the low-latency link"
		[ "$(value sound_latency_link)" = none ] && break
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "after edel settings reset sound.low_latency the link is still there: $(value sound_latency_link)"
		sleep 1
	done
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'sound window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Sound page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	sleep 3
	shot sound $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the Sound page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
	python3 ci/qmp.py key home
	sleep 1
	python3 ci/qmp.py key right right right right right right
	i=0
	while [ "$(sink_volume)" != 0.30 ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "after Home and six presses of Right on the Sound page, wpctl status shows the sink at $(sink_volume), not 0.30: $(value sound_status)"
		sleep 1
	done
	shot sound $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null || fail "Settings left the Sound page"
	guest 'sound memory'
	wait_for 'DESKTOP-TEST: sound_rss_kib ' || fail "the service did not read the sound system's memory"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Sound (M5.7b): resident memory of the sound system, KiB: $(value sound_rss_kib)." >>"$GITHUB_STEP_SUMMARY"
	fi
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	# PipeWire crashing (2026-11-02, CI): the compositor starts it again,
	# and WirePlumber, which ends well when PipeWire goes, with it, so the
	# sink comes back.
	revived=$(count 'edel-compositor: pipewire ended \(signal: 6 \(SIGABRT\)\) after running a while; starting it again')
	followed=$(count 'edel-compositor: wireplumber ended \(exit status: 0\) as pipewire, which it needs, crashed; starting it again')
	guest 'sound crash'
	wait_more 'edel-compositor: pipewire ended \(signal: 6 \(SIGABRT\)\) after running a while; starting it again' "$revived" 20 ||
		fail "the compositor did not start PipeWire again after it crashed: $(tr -d '\r' <"$log" | grep -a -E 'edel-compositor: (pipewire|wireplumber) ' | tail -n 4)"
	wait_more 'edel-compositor: wireplumber ended \(exit status: 0\) as pipewire, which it needs, crashed; starting it again' "$followed" 20 ||
		fail "WirePlumber was not started again with PipeWire: $(tr -d '\r' <"$log" | grep -a -E 'edel-compositor: (pipewire|wireplumber) ' | tail -n 4)"
	i=0
	while [ -z "$(sink_volume)" ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "after PipeWire crashed and both came back, wpctl status lists no sink in use: $(value sound_status)"
		sleep 3
	done
	echo "PASS: the compositor started pipewire and wireplumber, PipeWire served the PulseAudio socket itself, edel boot speakers gave the VM's model its speaker profile and its filter runs in the sound system, Settings opened on its Sound page with the slider focused, and Home with six presses of Right set the sink to 0.30 as wpctl status shows (sound system resident, KiB: $(value sound_rss_kib)), the seed's sound.low_latency linked ci's PipeWire drop-in and pw-metadata showed clock.quantum and clock.max-quantum $quantum, a wrong value was refused in words and reset took the link out, and after PipeWire crashed the compositor started it and WirePlumber again and a sink was back in use"
}

case_network() {
	# Network and Bluetooth (M5.8a). NetworkManager, started as a service,
	# gives the VM's virtio network an address through its own DHCP client
	# (busybox's networking is not on the desktop), so nmcli, run as ci,
	# reports `connected`. Not asking polkit, NetworkManager authorizes what
	# the D-Bus policy lets reach it: `nmcli radio wifi` changes
	# something and works for ci, in group seat, and is refused for
	# nobody. QEMU has no Bluetooth adapter: bluetoothd runs and
	# bluetoothctl list exits 0 with nothing listed. Settings opened on
	# each page draws it (the window token's colour in its corner, kept as
	# network.png and bluetooth.png) and says what its headline is on its
	# stderr, which the service reads back.
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: network_status ')
		guest 'network status'
		wait_more 'DESKTOP-TEST: network_status ' "$asked" 15 || fail "the service did not run nmcli"
		case "$(value network_status)" in
		connected:*) break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "nmcli -t general status does not report connected after 60 s: \"$(value network_status)\"; devices: $(value network_devices); daemons: $(value network_daemons)"
		sleep 3
	done
	asked=$(count 'DESKTOP-TEST: network_auth ')
	guest 'network auth'
	wait_more 'DESKTOP-TEST: network_auth ' "$asked" 30 || fail "the service did not try nmcli radio wifi"
	case "$(value network_auth)" in
	"ci=0 nobody="[1-9]*) ;;
	*) fail "ci should change the network and nobody should be refused: $(value network_auth)" ;;
	esac
	# Wi-Fi join: two access points on mac80211_hwsim's radios, one WPA2
	# and one WPA3, joined through edel::network::join as Settings does; a
	# wrong password is refused in words and leaves no connection behind.
	asked=$(count 'DESKTOP-TEST: wifi_left ')
	guest 'wifi join'
	wait_more 'DESKTOP-TEST: wifi_left ' "$asked" 400 || fail "the service did not finish the Wi-Fi join: $(value wifi_seen)"
	case "$(value wifi_seen)" in
	*edel-psk:WPA2*edel-sae:WPA3* | *edel-sae:WPA3*edel-psk:WPA2*) ;;
	*) fail "the two access points should show as WPA2 and WPA3: \"$(value wifi_seen)\"; $(value wifi_left)" ;;
	esac
	case "$(value wifi_wrong)" in
	*"edel-psk: refused: the password for edel-psk was missing or wrong"*"kept: 0") ;;
	*) fail "a wrong password should be refused in words and leave nothing behind: $(value wifi_wrong); $(value wifi_left)" ;;
	esac
	for ssid in edel-psk edel-sae; do
		case "$(value "wifi_$ssid")" in
		*"$ssid: joined "*" on: $ssid 10.42."*) ;;
		*) fail "edel::network::join should join $ssid and get an address: $(value "wifi_$ssid"); $(value wifi_left)" ;;
		esac
	done
	case "$(value wifi_left)" in
	"radios 0, namespaces 0, "*) ;;
	*) fail "the Wi-Fi join should leave the machine as found: $(value wifi_left)" ;;
	esac
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: bluetooth_list ')
		guest 'bluetooth status'
		wait_more 'DESKTOP-TEST: bluetooth_list ' "$asked" 30 || fail "the service did not run bluetoothctl"
		case "$(value bluetooth_list)" in
		"0: "*) break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 6 ] || fail "bluetoothctl list does not exit 0: \"$(value bluetooth_list)\"; $(value bluetooth_daemon)"
		sleep 5
	done
	for page in network bluetooth; do
		opened=$(count 'edel-compositor: mapped window Settings')
		guest "$page window"
		wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its $page page: $(value windows)"
		place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
		set -- $place
		x=$1 y=$2 w=$3 h=$4
		sleep 3
		shot "$page" $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
			fail "the $page page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
		i=0
		while :; do
			asked=$(count "DESKTOP-TEST: ${page}_log ")
			guest "$page log"
			wait_more "DESKTOP-TEST: ${page}_log " "$asked" || fail "the service did not read Settings' log"
			value "${page}_log" | grep -q "edel-settings: $page page shows" && break
			i=$((i + 1))
			[ "$i" -lt 10 ] || fail "the $page page did not say what it shows within 10 tries: $(value "${page}_log")"
			sleep 2
		done
		shows=$(value "${page}_log" | tr ';' '\n' | grep "edel-settings: $page page shows" | head -n 1)
		case "$page:$shows" in
		'network:edel-settings: network page shows "Connected"') ;;
		'bluetooth:edel-settings: bluetooth page shows "This computer has no Bluetooth"') ;;
		*) fail "the $page page shows something else than expected: $shows" ;;
		esac
		closed=$(count 'edel-compositor: unmapped window Settings')
		python3 ci/qmp.py key meta_l-q
		wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	done
	guest 'network memory'
	wait_for 'DESKTOP-TEST: network_rss_kib ' || fail "the service did not read the daemons' memory"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Network and Bluetooth (M5.8a): resident (VmRSS) and proportional (Pss) memory of the daemons, KiB: $(value network_rss_kib)." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: nmcli -t general status reports connected ($(value network_status)), ci may change the network and nobody may not, bluetoothctl list exits 0 with no adapter in the VM, and Settings drew its Network and Bluetooth pages (daemons, KiB: $(value network_rss_kib))"
}

case_firewall() {
	# The firewall (M8.14 part A). Its table must load with policy drop and
	# ssh's drop-in (rules 0, drop=1, ssh=1). The listener must answer the
	# machine itself first, so a closed port from the host means the firewall
	# closed it. From the host, port 2290 (the listener) and 2292 (ssh) must
	# give no bytes. firewall off lets the host in; firewall on shuts it
	# again; ssh on gives the SSH banner. Then the machine is left as found.
	# edel status as ci reads it, once the service has run it (M8.14 part B),
	# into status_now.
	security_status() {
		asked=$(count 'DESKTOP-TEST: security_status ')
		guest 'security status'
		wait_more 'DESKTOP-TEST: security_status ' "$asked" 30 || fail "the service did not run edel status"
		status_now=$(value security_status)
	}
	asked=$(count 'DESKTOP-TEST: firewall_rules ')
	guest 'firewall rules'
	wait_more 'DESKTOP-TEST: firewall_rules ' "$asked" 15 || fail "the service did not read the firewall's table"
	[ "$(value firewall_rules)" = "0 drop=1 ssh=1" ] || fail "the firewall's table should load with policy drop and ssh's drop-in: $(value firewall_rules)"
	guest 'firewall listen'
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: firewall_local ')
		guest 'firewall local'
		wait_more 'DESKTOP-TEST: firewall_local ' "$asked" 15 || fail "the service did not try the listener on port 8080"
		value firewall_local | grep -q edel-open && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "the listener on port 8080 answers nothing, even to the machine itself: $(value firewall_local)"
		sleep 1
	done
	closed=$(inbound 2290)
	case "$closed" in *edel-open*) fail "the firewall let the host reach the listener: $closed" ;; esac
	ssh_closed=$(inbound 2292)
	case "$ssh_closed" in *SSH-*) fail "ssh answers the host while services.ssh is off: $ssh_closed" ;; esac
	asked=$(count 'DESKTOP-TEST: ran firewall off: ')
	guest 'firewall off'
	wait_more 'DESKTOP-TEST: ran firewall off: ' "$asked" 60 || fail "the service did not switch the firewall off"
	[ "$(value 'ran firewall off:')" = 0 ] || fail "edel settings could not switch the firewall off: $(value 'ran firewall off:')"
	i=0
	while :; do
		open=$(inbound 2290)
		case "$open" in *edel-open*) break ;; esac
		i=$((i + 1))
		[ "$i" -lt 6 ] || fail "with the firewall off the host still gets no answer from the listener: \"$open\""
		sleep 5
	done
	# With the firewall off, edel status says so.
	security_status
	case "$status_now" in
	*'firewall: off;'*) ;;
	*) fail "edel status should say the firewall is off once services.firewall is false: $status_now" ;;
	esac
	asked=$(count 'DESKTOP-TEST: ran firewall on: ')
	guest 'firewall on'
	wait_more 'DESKTOP-TEST: ran firewall on: ' "$asked" 60 || fail "the service did not switch the firewall on"
	[ "$(value 'ran firewall on:')" = 0 ] || fail "edel settings could not switch the firewall on: $(value 'ran firewall on:')"
	i=0
	while :; do
		shut=$(inbound 2290)
		case "$shut" in *edel-open*) ;; *) break ;; esac
		i=$((i + 1))
		[ "$i" -lt 6 ] || fail "with the firewall on again the host still reaches the listener: \"$shut\""
		sleep 5
	done
	# The three facts (M8.14 part B), with the firewall on: edel status says
	# so, and Settings' System page shows them and logs the same words.
	security_status
	case "$status_now" in
	*'updates: not checked yet;'*'data: not encrypted;'*'firewall: on;'*) ;;
	*) fail "edel status should say no update checked, the data not encrypted and the firewall on, in that order: $status_now" ;;
	esac
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'security window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its System page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	sleep 3
	shot system-security $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the System page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
	asked=$(count 'DESKTOP-TEST: security_log ')
	guest 'security log'
	wait_more 'DESKTOP-TEST: security_log ' "$asked" || fail "the service did not read Settings' log"
	case "$(value security_log)" in
	*'edel-settings: system security firewall on, data not-encrypted, updates not-checked'*) ;;
	*) fail "Settings' System page did not log the three facts: $(value security_log)" ;;
	esac
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	asked=$(count 'DESKTOP-TEST: ran ssh on: ')
	guest 'ssh on'
	wait_more 'DESKTOP-TEST: ran ssh on: ' "$asked" 60 || fail "the service did not switch ssh on"
	[ "$(value 'ran ssh on:')" = 0 ] || fail "edel settings could not switch ssh on: $(value 'ran ssh on:')"
	i=0
	while :; do
		banner=$(inbound 2292)
		case "$banner" in *SSH-2.0*) break ;; esac
		i=$((i + 1))
		[ "$i" -lt 12 ] || fail "with ssh on the host gets no SSH banner through the firewall: \"$banner\""
		sleep 5
	done
	asked=$(count 'DESKTOP-TEST: ran ssh default: ')
	guest 'ssh default'
	wait_more 'DESKTOP-TEST: ran ssh default: ' "$asked" 60 || fail "the service did not put ssh back"
	asked=$(count 'DESKTOP-TEST: ran firewall listen off: ')
	guest 'firewall listen off'
	wait_more 'DESKTOP-TEST: ran firewall listen off: ' "$asked" || fail "the service did not stop the listener"
	echo "PASS: firewall: the table loads with policy drop and ssh's drop-in; the listener answers the machine itself; from the host, port 2290 gives no bytes and port 2292 no SSH banner while ssh is off; firewall off let the listener's answer through, firewall on shut it again, and ssh on gave the SSH banner through; edel status said the firewall on, the data not encrypted and no update checked, and off with the firewall off, and Settings' System page showed and logged the same (system-security.png); ssh and the listener are back as they were"
}

case_power() {
	# Power and Users (M5.8b). upowerd, started as a service on the system
	# bus, answers `upower -e` for ci with exit 0 (the VM has no battery,
	# so it lists the display device and perhaps a power cable). Settings
	# opened on each page draws it (the window token's colour in its
	# corner, kept as power.png and users.png) and says what its headline
	# is on its stderr, which the service reads back: a machine with no
	# battery is "Plugged in", and the Users page leads with ci. Then the
	# Compact rule (crates/settings/CLAUDE.md): maximized on an empty
	# workspace of a screen made 366 logical px wide by scale 3.5, each
	# page is drawn again
	# (power-compact.png, users-compact.png); GTK sizes a window to its
	# content's minimum, so a page too wide would leave the window wider
	# than the screen, and the page's margins on both sides must be the
	# window token's colour, which they are only with the sidebar folded
	# away and nothing cut off.
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: power_list ')
		guest 'power status'
		wait_more 'DESKTOP-TEST: power_list ' "$asked" 15 || fail "the service did not run upower"
		case "$(value power_list)" in
		"0: /org/freedesktop/UPower/devices/"*) break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "upower -e does not exit 0 with a device within 30 s: \"$(value power_list)\"; $(value power_daemon)"
		sleep 3
	done
	for want in 'power:Plugged in' 'users:ci'; do
		page=${want%%:*}
		expect=${want#*:}
		opened=$(count 'edel-compositor: mapped window Settings')
		guest "$page window"
		wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its $page page: $(value windows)"
		place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
		set -- $place
		x=$1 y=$2 w=$3 h=$4
		sleep 3
		shot "$page" $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
			fail "the $page page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
		i=0
		while :; do
			asked=$(count "DESKTOP-TEST: ${page}_log ")
			guest "$page log"
			wait_more "DESKTOP-TEST: ${page}_log " "$asked" || fail "the service did not read Settings' log"
			value "${page}_log" | grep -q "edel-settings: $page page shows" && break
			i=$((i + 1))
			[ "$i" -lt 10 ] || fail "the $page page did not say what it shows within 10 tries: $(value "${page}_log")"
			sleep 2
		done
		shows=$(value "${page}_log" | tr ';' '\n' | grep "edel-settings: $page page shows" | head -n 1)
		[ "$shows" = "edel-settings: $page page shows \"$expect\"" ] ||
			fail "the $page page shows something else than \"$expect\": $shows"
		closed=$(count 'edel-compositor: unmapped window Settings')
		python3 ci/qmp.py key meta_l-q
		wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	done
	guest 'power memory'
	wait_for 'DESKTOP-TEST: power_rss_kib ' || fail "the service did not read upowerd's memory"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Power (M5.8b): resident (VmRSS) and proportional (Pss) memory of upowerd, KiB: $(value power_rss_kib)." >>"$GITHUB_STEP_SUMMARY"
	fi
	# Compact: 366 logical px wide, Settings maximized on an empty
	# workspace, as a phone shows an app (tiled beside another window it
	# would get a tile narrower than its own minimum).
	python3 ci/qmp.py key meta_l-4
	i=0
	while [ "$(value windows | cut -d" " -f1)" != 0 ]; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+4 did not show an empty workspace: $(value windows)"
		sleep 0.2
	done
	scaled=$(count 'edel-compositor: output Virtual-1 scale 3.5')
	guest 'scale 3.5'
	wait_more 'edel-compositor: output Virtual-1 scale 3.5' "$scaled" || fail "displays.Virtual-1.scale = 3.5 was not followed"
	for page in power users; do
		opened=$(count 'edel-compositor: mapped window Settings')
		guest "$page window"
		wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its $page page at 366 px: $(value windows)"
		sleep 2
		python3 ci/qmp.py key meta_l-m
		sleep 3
		compact=$(value windows | grep -o 'Settings[^@]*@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | head -n 1)
		[ -n "$compact" ] || fail "Settings is not in the windows line: $(value windows)"
		set -- $(echo "$compact" | sed 's/.*@//; s/[,x]/ /g')
		x=$1 y=$2 w=$3 h=$4
		# The screen is 366 logical px wide at scale 3.5; a page that
		# does not fit makes GTK size the window to the page's minimum.
		[ "$((x + w))" -le 366 ] || fail "the $page page does not fit at Compact width: Settings reaches $((x + w)) px on a 366 px screen ($compact)"
		# Margins left and right of the page, and the page between them: the
		# window token. Physical pixels are logical ones times 3.5.
		mid=$(((y + h / 2) * 7 / 2))
		shot "$page-compact" $(((x + 8) * 7 / 2)) "$mid" "$(token window)" >/dev/null ||
			fail "the $page page at Compact width has no page margin at its left edge (the sidebar did not fold away?)"
		shot "$page-compact" $(((x + w - 8) * 7 / 2)) "$mid" "$(token window)" >/dev/null ||
			fail "the $page page at Compact width is cut off at its right edge"
		closed=$(count 'edel-compositor: unmapped window Settings')
		python3 ci/qmp.py key meta_l-q
		wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	done
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	guest 'scale default'
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" || fail "unsetting the scale did not bring scale 1 back"
	python3 ci/qmp.py key meta_l-1
	echo "PASS: upower -e exits 0 with upowerd running ($(value power_list)), Settings drew its Power page (\"Plugged in\") and its Users page (\"ci\"), and at Compact width, 366 px, maximized, both fit with the sidebar folded away (upowerd, KiB: $(value power_rss_kib))"
}

case_settings_panels() {
	# Settings' Panels group (M5.31d): ci's file holds one panel with only
	# the clock, which shell-ui draws at once (`panels now bottom (1
	# widgets)`). Settings opens on the Panels page asked for by name, its
	# log says where Edit panels and Reset lie in the window, and Edit panels
	# asks shell-ui over the bus for its editor, which opens (`panel editor
	# asked for over the bus`, `panel editor shown`); Escape closes it without
	# writing (`panel editor hidden`). Reset takes panels.list out of ci's
	# file and the bar is Classic's again (`panels now bottom (10 widgets)`).
	one=$(count 'edel-shell-ui: panels now bottom \(1 widgets\)')
	guest 'settings panels line'
	wait_more 'edel-shell-ui: panels now bottom \(1 widgets\)' "$one" ||
		fail "shell-ui did not draw the one panel ci's file asks for: $(value layers)"
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings panels'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the Panels page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	# The places line comes from Settings' own stderr, read by the service.
	edit_at=none reset_at=none
	i=0
	while [ "$edit_at" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where its Panels group lies: $(value settings_panels_log)"
		guest 'settings panels log'
		text=$(value settings_panels_log)
		edit_at=$(echo "$text" | sed -n 's/.*panels group places edit \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
		reset_at=$(echo "$text" | sed -n 's/.*, reset \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
		[ -n "$edit_at" ] || edit_at=none
		[ "$edit_at" = none ] && sleep 1
	done
	[ -n "$reset_at" ] || fail "Reset is not on the Panels group, so ci's own line is not there: $text"
	set -- $edit_at
	ex=$1 ey=$2 ew=$3 eh=$4
	set -- $reset_at
	rx=$1 ry=$2 rw=$3 rh=$4
	asked=$(count 'edel-shell-ui: panel editor asked for over the bus')
	shown=$(count 'edel-shell-ui: panel editor shown')
	python3 ci/qmp.py click $((x + ex + ew / 2)) $((y + ey + eh / 2))
	wait_more 'edel-shell-ui: panel editor asked for over the bus' "$asked" ||
		fail "Edit panels at $((x + ex + ew / 2)),$((y + ey + eh / 2)) did not ask shell-ui for its editor: $(value settings_panels_log)"
	wait_more 'edel-shell-ui: panel editor shown' "$shown" || fail "shell-ui did not open its panel editor: $(value layers)"
	hidden=$(count 'edel-shell-ui: panel editor hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: panel editor hidden' "$hidden" || fail "Escape did not close the panel editor"
	# Reset: ci's line goes, and the desktop's panels are Classic's again.
	ten=$(count 'edel-shell-ui: panels now bottom \(10 widgets\)')
	python3 ci/qmp.py click $((x + rx + rw / 2)) $((y + ry + rh / 2))
	wait_more 'edel-shell-ui: panels now bottom \(10 widgets\)' "$ten" ||
		fail "Reset did not bring the panels back: $(value layers)"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'list = ' &&
		fail "Reset left panels.list in ci's settings file: $(value settings_file)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: ci's panels.list drew one bottom panel at once, Settings opened on its Panels page with Edit panels at $((x + ex + ew / 2)),$((y + ey + eh / 2)), the click asked shell-ui for its editor, which opened and closed with Escape, and Reset took the line out of ci's file and brought Classic's ten widgets back"
}

case_settings_workspaces() {
	# Settings' Workspaces group (M5.2n): Settings opens on the Workspaces page
	# asked for by name, scrolls the group to the top and logs
	# where the Number of workspaces row's nine buttons lie in the window.
	# A click on 6 writes workspaces.count = 6 to ci's file and the
	# compositor follows (`6 workspaces`); the line taken out, Classic's
	# four come back.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings workspaces'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the Workspaces page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	six=none
	i=0
	while [ "$six" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where its Workspaces group lies: $(value settings_workspaces_log)"
		guest 'settings workspaces log'
		text=$(value settings_workspaces_log)
		six=$(echo "$text" | sed -n 's/.*workspaces group places count \([^,]*\),.*/\1/p' | cut -d' ' -f6 | sed 's/[+x]/ /g')
		[ -n "$six" ] || six=none
		[ "$six" = none ] && sleep 1
	done
	set -- $six
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	# As the display case, a moment for the page to settle, and its picture
	# before the click, so a miss shows where the buttons were.
	sleep 2
	python3 ci/qmp.py screendump "$dir/settings-workspaces-before.png"
	six=$(count 'edel-compositor: 6 workspaces$')
	python3 ci/qmp.py click "$cx" "$cy"
	if ! wait_more 'edel-compositor: 6 workspaces$' "$six"; then
		guest 'settings workspaces log'
		guest 'settings file'
		sleep 2
		fail "a click on the count's 6 at $cx,$cy did not give six workspaces (settings-workspaces-before.png); ci's file: $(value settings_file); Settings said: $(value settings_workspaces_log)"
	fi
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[workspaces\];count = 6' ||
		fail "ci's settings file is not what edel settings set workspaces.count=6 writes: $(value settings_file)"
	python3 ci/qmp.py screendump "$dir/settings-workspaces.png"
	# The line taken out again, so the cases after find Classic's four.
	four=$(count 'edel-compositor: 4 workspaces$')
	guest 'settings workspaces reset'
	wait_more 'edel-compositor: 4 workspaces$' "$four" || fail "taking workspaces.count out did not bring Classic's four back"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings opened on its Workspaces page at the count, a click on the count's 6 at $cx,$cy wrote workspaces.count = 6 to ci's file and the compositor made six workspaces (settings-workspaces.png), and taking the line out brought four back"
}

case_settings_appearance() {
	# Settings' Appearance page (M5.2q): opened by the name of its Style
	# row, it logs where Light, Dark and Automatic lie in the window. A
	# click on Dark writes appearance.mode = "dark" to ci's file and the
	# compositor takes the dark scheme (`colour scheme dark`); the line
	# taken out again, it is light, the release's default. Its sidebar's
	# group headings are logged (M5.32b), kept with the picture of the
	# sidebar as settings-sidebar.png.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings appearance'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the Appearance page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	dark=none
	i=0
	while [ "$dark" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where its Style row lies: $(value settings_appearance_log)"
		guest 'settings appearance log'
		text=$(value settings_appearance_log)
		dark=$(echo "$text" | sed -n 's/.*appearance group places style \([^,]*\),.*/\1/p' | cut -d' ' -f2 | sed 's/[+x]/ /g')
		[ -n "$dark" ] || dark=none
		[ "$dark" = none ] && sleep 1
	done
	# The sidebar (M5.32b): its headings are logged where they lie once the
	# list is laid out, and the picture of Settings opened on Appearance at
	# its own size is kept as settings-sidebar.png.
	sidebar=0
	for i in 1 2 3 4 5 6 7 8 9 10; do
		guest 'settings appearance log'
		text=$(value settings_appearance_log)
		if echo "$text" | grep -q 'sidebar group desktop ' && echo "$text" | grep -q 'sidebar group system '; then
			sidebar=1
			break
		fi
		sleep 1
	done
	[ "$sidebar" = 1 ] || fail "Settings' sidebar did not log its desktop and system headings: $text"
	python3 ci/qmp.py screendump "$dir/settings-sidebar.png"
	set -- $dark
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	sleep 2
	said=$(count 'edel-compositor: colour scheme dark')
	whole=$(count 'edel-compositor: new look shown whole after')
	python3 ci/qmp.py click "$cx" "$cy"
	if ! wait_more 'edel-compositor: colour scheme dark' "$said"; then
		python3 ci/qmp.py screendump "$dir/settings-appearance-miss.png"
		guest 'settings file'
		sleep 2
		fail "a click on Dark at $cx,$cy did not give the dark scheme (settings-appearance-miss.png); ci's file: $(value settings_file)"
	fi
	wait_more 'edel-compositor: new look shown whole after' "$whole" ||
		fail "the dark scheme was not shown whole, under the screen's last picture"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[appearance\];mode = "dark"' ||
		fail "ci's settings file is not what edel settings set appearance.mode=dark writes: $(value settings_file)"
	sleep 2
	python3 ci/qmp.py screendump "$dir/settings-appearance.png"
	said=$(count 'edel-compositor: colour scheme light')
	guest 'scheme mine default'
	wait_more 'edel-compositor: colour scheme light' "$said" || fail "taking appearance.mode out did not bring the light scheme back"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings opened on its Appearance page, a click on Dark at $cx,$cy wrote appearance.mode = \"dark\" to ci's file and the compositor took the dark scheme (settings-appearance.png), and taking the line out brought light back"
}

case_theme() {
	# Themes (M5.12b6, step 12b6), as root on the machine's file: the theme
	# in use saved as mine, which writes it under [themes] as settings set
	# does, exported as one .edeltheme file that tar reads and holds only
	# theme.toml, taken out and imported back, chosen by settings set, a
	# hand-made archive with an extra run.sh refused, the entry named, and
	# a list of pictures set on top of the theme in use and saved as a
	# theme of its own (M5.12b6, part c2).
	asked() {
		n=$(count "DESKTOP-TEST: $1 ")
		guest "$2"
		wait_more "DESKTOP-TEST: $1 " "$n" || fail "the service did not answer $2"
	}
	guest 'theme clean'
	asked theme_save 'theme save'
	value theme_save | grep -q '^0 ' || fail "edel theme save mine failed: $(value theme_save)"
	asked theme_machine 'theme machine'
	value theme_machine | grep -q '\[themes\];mine = ' ||
		fail "edel theme save mine did not write mine under [themes]: $(value theme_machine)"
	asked theme_export 'theme export'
	value theme_export | grep -q '^0 ' || fail "edel theme export mine failed: $(value theme_export)"
	asked theme_archive 'theme archive'
	value theme_archive | grep -q '^theme.toml $' ||
		fail "the exported file is not a theme.toml archive: $(value theme_archive)"
	asked theme_delete 'theme delete'
	value theme_delete | grep -q '^0 ' || fail "edel theme delete mine failed: $(value theme_delete)"
	asked theme_machine 'theme machine'
	if value theme_machine | grep -q '\[themes\];mine = '; then
		fail "edel theme delete mine left mine in the machine's file: $(value theme_machine)"
	fi
	asked theme_import 'theme import'
	value theme_import | grep -q '^0 ' || fail "edel theme import of the exported file failed: $(value theme_import)"
	value theme_import | grep -q 'Added theme .* as mine,' ||
		fail "edel theme import did not add mine: $(value theme_import)"
	asked theme_machine 'theme machine'
	value theme_machine | grep -q '\[themes\];mine = ' ||
		fail "edel theme import did not bring mine back under [themes]: $(value theme_machine)"
	asked theme_chosen 'theme choose'
	value theme_chosen | grep -q 'mine' || fail "edel settings set appearance.theme=mine did not take: $(value theme_chosen)"
	guest 'theme reset'
	asked theme_bad 'theme bad'
	value theme_bad | grep -q '^0 ' && fail "a theme file with an extra run.sh was imported: $(value theme_bad)"
	value theme_bad | grep -q 'run.sh is not part of a theme' ||
		fail "the refused archive does not name run.sh: $(value theme_bad)"
	guest 'theme reset'
	asked pictures_set 'pictures set'
	value pictures_set | grep -q '^0 ' || fail "edel settings set appearance.pictures failed: $(value pictures_set)"
	asked pictures_value 'pictures get'
	value pictures_value | grep -q 'aurora' || fail "edel settings get appearance.pictures does not say aurora: $(value pictures_value)"
	asked pictures_save 'pictures save'
	value pictures_save | grep -q '^0 ' || fail "edel theme save pics failed: $(value pictures_save)"
	asked pictures_machine 'pictures machine'
	value pictures_machine | grep -q 'pics = { pictures = \["aurora"\] }' ||
		fail "edel theme save pics did not write pictures = [\"aurora\"] under [themes.pics]: $(value pictures_machine)"
	if value pictures_machine | grep -q ';pictures = \["aurora"\];'; then
		fail "edel theme save pics left appearance.pictures in the machine's file: $(value pictures_machine)"
	fi
	guest 'theme clean'
	echo "PASS: edel theme save mine wrote mine under [themes]; edel theme export wrote mine as a tar archive holding theme.toml alone; after edel theme delete and edel theme import of that file, mine is back under [themes] and edel settings set appearance.theme=mine took; a file with an extra run.sh was refused with a non-zero exit, naming run.sh; edel settings set appearance.pictures took the list, and edel theme save pics wrote it into [themes.pics] and took appearance.pictures out"
}

case_settings_wallpaper() {
	# Settings' Wallpaper group (M5.10c4c): its log names each card's place,
	# and the card of the test pair ci (ci-light.png, #d08a2e, and ci-dark.png,
	# #2e6fd0) is clicked. The click writes appearance.wallpaper = "ci" to
	# ci's file, and the compositor draws ci-light.png in the light scheme
	# (`wallpaper PATH`, then `wallpaper on Virtual-1 1280x800`), so the
	# screen's top left is #d08a2e. The top left is Settings' only if its
	# window starts at 4,4 or before; then the top right is checked
	# instead, the same colour. Super+Q closes Settings, the line taken out
	# of ci's file brings the background back (`wallpaper none`). Kept as
	# settings-wallpaper.png and settings-wallpaper-gone.png.
	# The theme in use holds no pictures (Edel's three would push the test
	# pair's card out of the window), so nothing is drawn before the click
	# and the ci card is near the top of More wallpapers.
	guest 'wallpaper pictures none'
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings wallpaper'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the Wallpaper page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	# The wallpaper cards are in the pictures sheet (M5.12b6b), which the
	# Appearance page's "N pictures" button opens: its place is on the
	# appearance line, clicked first, and the sheet's cards are logged then.
	pictures=none
	i=0
	while [ "$pictures" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the pictures button lies: $(value settings_wallpaper_log)"
		guest 'settings wallpaper log'
		text=$(value settings_wallpaper_log)
		pictures=$(echo "$text" | sed -n 's/.*appearance group places .*pictures \([0-9+x]*\).*/\1/p' | sed 's/[+x]/ /g')
		[ -n "$pictures" ] || pictures=none
		[ "$pictures" = none ] && sleep 1
	done
	set -- $pictures
	python3 ci/qmp.py click "$(($x + $1 + $3 / 2))" "$(($y + $2 + $4 / 2))"
	sleep 2
	# The page lays itself out again as its rows fill in, so the card's
	# place counts only once two readings a second apart agree.
	card=none
	before=
	i=0
	while [ "$card" = none ] || [ "$card" != "$before" ]; do
		[ "$card" = none ] || {
			before=$card
			sleep 1
		}
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the ci card lies, or it kept moving: $(value settings_wallpaper_log)"
		guest 'settings wallpaper log'
		text=$(value settings_wallpaper_log)
		# The places are NAME X+Y+WxH pairs, then `, reset X+Y+WxH`; the
		# commas and the log's `;` line ends become spaces first.
		card=$(echo "$text" | sed -n 's/.*wallpaper group places //p' | tr ',;' '  ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "ci") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$card" ] || card=none
		[ "$card" = none ] && sleep 1
	done
	set -- $card
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	# The top left, outside Settings' window; the top right if the window
	# reaches it (the panel lies along the bottom).
	sx=4 sy=4
	if [ "$x" -le 4 ] && [ "$y" -le 4 ]; then
		sx=1276
	fi
	sleep 2
	shown=$(count 'edel-compositor: wallpaper on Virtual-1 1280x800')
	logged=$(count 'edel-compositor: wallpaper .*/ci-light[.]png$')
	python3 ci/qmp.py click "$cx" "$cy"
	if ! wait_more 'edel-compositor: wallpaper .*/ci-light[.]png$' "$logged"; then
		python3 ci/qmp.py screendump "$dir/settings-wallpaper-miss.png"
		guest 'settings file'
		sleep 2
		fail "a click on the ci card at $cx,$cy did not make the compositor take ci-light.png (settings-wallpaper-miss.png); ci's file: $(value settings_file)"
	fi
	wait_more 'edel-compositor: wallpaper on Virtual-1 1280x800' "$shown" || fail "the compositor did not draw ci-light.png on Virtual-1 at 1280x800"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[appearance\];.*wallpaper = "ci"' ||
		fail "ci's settings file is not what the Wallpaper card writes: $(value settings_file)"
	shot settings-wallpaper "$sx" "$sy" d08a2e >/dev/null ||
		fail "the wallpaper at $sx,$sy is not the ci card's #d08a2e (settings-wallpaper.png)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	none=$(count 'edel-compositor: wallpaper none')
	guest 'wallpaper mine default'
	wait_more 'edel-compositor: wallpaper none' "$none" || fail "taking appearance.wallpaper out of ci's file did not give no picture (wallpaper none)"
	shot settings-wallpaper-gone "$sx" "$sy" "$(token background)" >/dev/null ||
		fail "with no wallpaper the background at $sx,$sy is not #$(token background) (settings-wallpaper-gone.png)"
	echo "PASS: Settings' Wallpaper group put the ci card at $cx,$cy; a click wrote appearance.wallpaper = \"ci\" to ci's file and the compositor drew ci-light.png, #d08a2e at $sx,$sy (settings-wallpaper.png), and taking the line out brought the background back (settings-wallpaper-gone.png)"
}

case_settings_theme() {
	# Settings' theme card (M5.12b6): the Appearance page of
	# appearance.wallpaper logs where each theme tile lies, and the tile of
	# the built-in theme Aurora (pictures aurora and aurora-arc, accent
	# wallpaper) is clicked. The click writes theme = "aurora" to ci's file,
	# and the compositor takes aurora-light.png and its colour, which the
	# switcher's shown pill shows. The second picture, aurora-arc, is picked
	# on the pictures sheet and written as appearance.wallpaper, with the
	# accent it gives. An accent that ci's file sets over the theme makes it
	# Changed, which the theme line says. Super+Q closes Settings, and
	# `theme mine default` takes the theme's three keys out of ci's file, so
	# no picture is drawn. Kept as settings-theme.png,
	# settings-theme-changed.png and settings-theme-picture.png.
	# Super+1 shows the first workspace, whose pill lies at x + 29.
	python3 ci/qmp.py key meta_l-1
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings theme'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the theme card: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	[ -n "$place" ] || fail "the compositor did not say where Settings' window lies: $(value windows)"
	set -- $place
	x=$1 y=$2
	# The aurora tile, from the themes row's log line: NAME X+Y+WxH pairs,
	# then `, new X+Y+WxH`; the commas and the log's `;` line ends become
	# spaces first.
	tile=none
	i=0
	while [ "$tile" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the aurora tile lies: $(value settings_theme_log)"
		guest 'settings theme log'
		text=$(value settings_theme_log)
		tile=$(echo "$text" | sed -n 's/.*themes places //p' | tr ',;' '  ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "aurora") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$tile" ] || tile=none
		[ "$tile" = none ] && sleep 1
	done
	set -- $tile
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	sleep 2
	wallpaper_seen=$(count 'edel-compositor: wallpaper .*/aurora-light[.]png$')
	accents=$(count 'edel-compositor: accent #')
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	placed=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click "$cx" "$cy"
	if ! wait_more 'edel-compositor: wallpaper .*/aurora-light[.]png$' "$wallpaper_seen"; then
		python3 ci/qmp.py screendump "$dir/settings-theme-miss.png"
		guest 'settings file'
		sleep 2
		fail "a click on the aurora tile at $cx,$cy did not make the compositor take aurora-light.png (settings-theme-miss.png); ci's file: $(value settings_file)"
	fi
	wait_more 'edel-compositor: accent #' "$accents" || fail "the compositor did not take an accent for aurora-light.png"
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the aurora accent"
	# The places laid out again in the new look, not the last ones before it.
	wait_more 'edel-shell-ui: panel places' "$placed" ||
		fail "shell-ui did not lay its panel out again in the new look"
	accent=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: accent #\([0-9a-f]\{6\}\)$/\1/p' | tail -n 1)
	[ -n "$accent" ] || fail "the compositor logged no accent after the click on the aurora tile"
	[ "$accent" != "$(token accent)" ] ||
		fail "the aurora theme's accent is the light accent #$accent, not the picture's colour"
	place=$(panel_places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	[ -n "$place" ] || fail "shell-ui did not say where the workspace switcher lies"
	shot settings-theme $((place + 29)) 780 "$accent" >/dev/null ||
		fail "the switcher's shown pill at $((place + 29)),780 is not #$accent after a click on the aurora tile (settings-theme.png)"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[appearance\];.*theme = "aurora"' ||
		fail "ci's settings file is not what the theme tile writes: $(value settings_file)"
	# The second picture: the pictures button of the theme line, which
	# opens the sheet, then the aurora-arc card of its wallpaper group.
	pictures=none
	i=0
	while [ "$pictures" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the pictures button lies: $(value settings_theme_log)"
		guest 'settings theme log'
		text=$(value settings_theme_log)
		pictures=$(echo "$text" | sed -n 's/.*appearance group places .*pictures \([0-9+x]*\).*/\1/p' | sed 's/[+x]/ /g')
		[ -n "$pictures" ] || pictures=none
		[ "$pictures" = none ] && sleep 1
	done
	set -- $pictures
	python3 ci/qmp.py click "$(($x + $1 + $3 / 2))" "$(($y + $2 + $4 / 2))"
	sleep 2
	# The last wallpaper group line that names aurora-arc, its places as
	# NAME X+Y+WxH pairs after `wallpaper group places`.
	arc=none
	i=0
	while [ "$arc" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the aurora-arc card lies: $(value settings_theme_log)"
		guest 'settings theme log'
		text=$(value settings_theme_log)
		arc=$(echo "$text" | tr ';' '\n' | grep 'wallpaper group places' | grep ' aurora-arc [0-9]' | tail -n 1 |
			sed 's/.*wallpaper group places //' | tr ',' ' ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "aurora-arc") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$arc" ] || arc=none
		[ "$arc" = none ] && sleep 1
	done
	set -- $arc
	ax=$((x + $1 + $3 / 2)) ay=$((y + $2 + $4 / 2))
	sleep 2
	wallpaper_seen=$(count 'edel-compositor: wallpaper .*/aurora-arc-light[.]png$')
	accents=$(count 'edel-compositor: accent #')
	python3 ci/qmp.py click "$ax" "$ay"
	if ! wait_more 'edel-compositor: wallpaper .*/aurora-arc-light[.]png$' "$wallpaper_seen"; then
		python3 ci/qmp.py screendump "$dir/settings-theme-picture-miss.png"
		guest 'settings file'
		sleep 2
		fail "a click on the aurora-arc card at $ax,$ay did not make the compositor take aurora-arc-light.png (settings-theme-picture-miss.png); ci's file: $(value settings_file)"
	fi
	wait_more 'edel-compositor: accent #' "$accents" || fail "the compositor did not take an accent for aurora-arc-light.png"
	second=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: accent #\([0-9a-f]\{6\}\)$/\1/p' | tail -n 1)
	[ -n "$second" ] && [ "$second" != "$accent" ] ||
		fail "the aurora-arc picture's accent #$second is not the aurora picture's #$accent"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q '\[appearance\];.*wallpaper = "aurora-arc"' ||
		fail "ci's settings file does not hold wallpaper = \"aurora-arc\" after the card: $(value settings_file)"
	value settings_file | grep -q '\[appearance\];.*theme = "aurora"' ||
		fail "ci's settings file lost theme = \"aurora\" after the card: $(value settings_file)"
	python3 ci/qmp.py screendump "$dir/settings-theme-picture.png"
	# An accent set over the theme in ci's file makes it Changed; the theme
	# line logs `theme aurora changed accent` once Settings follows the file.
	guest 'theme accent mine'
	i=0
	while :; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not show the aurora theme as Changed: $(value settings_theme_log)"
		guest 'settings theme log'
		value settings_theme_log | grep -q 'theme aurora changed accent' && break
		sleep 1
	done
	python3 ci/qmp.py screendump "$dir/settings-theme-changed.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	none=$(count 'edel-compositor: wallpaper none')
	guest 'theme mine default'
	wait_more 'edel-compositor: wallpaper none' "$none" ||
		fail "taking the theme's keys out of ci's file did not give no picture (wallpaper none)"
	echo "PASS: Settings' theme card put the aurora tile at $cx,$cy; the compositor took aurora-light.png and #$accent, the switcher's pill that colour (settings-theme.png); the aurora-arc card gave #$second and wrote wallpaper = \"aurora-arc\" beside theme = \"aurora\" (settings-theme-picture.png); an accent over the theme showed Changed: accent (settings-theme-changed.png); and theme mine default left no picture"
}

case_settings_accent() {
	# Settings' accent swatches (M5.12b1c): Settings opened on its Appearance
	# page by the name of the accent row logs where each swatch lies; a click
	# on the red one writes appearance.accent = "red", and the compositor
	# takes the light red #d0363f, which the switcher's shown pill shows at
	# once. Super+Q closes Settings, and `colours default` takes the accent
	# out, so the light blue is back. Kept as settings-accent.png.
	# Super+1 shows the first workspace, whose pill lies at x + 29.
	python3 ci/qmp.py key meta_l-1
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings accent'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Accent row: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	red=none
	i=0
	while [ "$red" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the red swatch lies: $(value settings_accent_log)"
		guest 'settings accent log'
		text=$(value settings_accent_log)
		# The places are NAME X+Y+WxH pairs, then `, reset X+Y+WxH`; the
		# commas and the log's `;` line ends become spaces first.
		red=$(echo "$text" | sed -n 's/.*accent group places //p' | tr ',;' '  ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "red") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$red" ] || red=none
		[ "$red" = none ] && sleep 1
	done
	set -- $red
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	sleep 2
	said=$(count 'edel-compositor: accent #d0363f')
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	placed=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click "$cx" "$cy"
	if ! wait_more 'edel-compositor: accent #d0363f' "$said"; then
		python3 ci/qmp.py screendump "$dir/settings-accent-miss.png"
		guest 'settings file'
		sleep 2
		fail "a click on the red swatch at $cx,$cy did not make the compositor take #d0363f (settings-accent-miss.png); ci's file: $(value settings_file)"
	fi
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the red accent"
	# The places laid out again in the new look, not the last ones before it.
	wait_more 'edel-shell-ui: panel places' "$placed" ||
		fail "shell-ui did not lay its panel out again in the new look"
	place=$(panel_places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	[ -n "$place" ] || fail "shell-ui did not say where the workspace switcher lies"
	shot settings-accent $((place + 29)) 780 d0363f >/dev/null ||
		fail "the switcher's shown pill at $((place + 29)),780 is not #d0363f after a click on the red swatch (settings-accent.png)"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'accent = "red"' ||
		fail "ci's settings file is not what the swatch writes: $(value settings_file)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	placed=$(count 'edel-shell-ui: panel places')
	guest 'accent mine default'
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the settings after the accent was taken out"
	wait_more 'edel-shell-ui: panel places' "$placed" ||
		fail "shell-ui did not lay its panel out again after the reset"
	shot settings-accent-default $((place + 29)) 780 "$(token accent)" >/dev/null ||
		fail "the switcher's shown pill at $((place + 29)),780 is not the light accent #$(token accent) after reset"
	echo "PASS: Settings' accent swatches put the red one at $cx,$cy; a click wrote appearance.accent = \"red\" to ci's file and the compositor took #d0363f, the switcher's pill red (settings-accent.png), and colours default brought the light accent back"
}

# shape_logged PATTERN: asks the test service for Settings' log (its
# stderr, which the serial console does not carry) and tells whether it
# holds PATTERN.
shape_logged() {
	guest 'settings shape log'
	value settings_shape_log | grep -q "$1"
}

case_settings_shape() {
	# Settings' Shape group (M5.12b2c): Settings opened on its Appearance
	# page by the name of the gaps row logs where the group's sliders lie.
	# The gaps slider has the keyboard then: End takes it to 64 and sixteen
	# presses of Left to 48, so Settings writes appearance.gaps = 48 to ci's
	# file, and the compositor lays its windows 48 apart (`shape gaps
	# 48/48`). Super+Q closes Settings, and `shape mine default` takes the
	# six keys out of ci's file, the compositor back at `shape gaps 8/8`.
	# Kept as settings-shape.png.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings shape'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Appearance page by the gaps row: $(value windows)"
	i=0
	until shape_logged 'shape group places'; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the Shape group lies: $(value settings_shape_log)"
		sleep 1
	done
	said=$(count 'edel-compositor: shape gaps 48/48')
	python3 ci/qmp.py key end
	i=0
	while [ "$i" -lt 16 ]; do
		python3 ci/qmp.py key left
		i=$((i + 1))
	done
	i=0
	until shape_logged 'shape appearance.gaps 48 written'; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not write appearance.gaps = 48: $(value settings_shape_log)"
		sleep 1
	done
	wait_more 'edel-compositor: shape gaps 48/48' "$said" 60 ||
		fail "the compositor did not lay its windows 48 apart after appearance.gaps = 48"
	python3 ci/qmp.py screendump "$dir/settings-shape.png"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'gaps = 48' ||
		fail "ci's settings file is not what the gaps slider writes: $(value settings_file)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	reset=$(count 'edel-compositor: shape gaps 8/8, border 1, title bar 28')
	guest 'shape mine default'
	wait_more 'edel-compositor: shape gaps 8/8, border 1, title bar 28' "$reset" ||
		fail "the compositor did not go back to shape gaps 8/8 after the six keys were taken out"
	echo "PASS: Settings' Shape group took the gaps slider to 48 from the keyboard and wrote appearance.gaps = 48 to ci's file and the compositor laid its windows 48 apart (settings-shape.png), and shape mine default brought the gaps back to 8"
}

case_settings_shortcuts() {
	# The Shortcuts page (M5.13b): Settings opened on the close_window row
	# logs where each Change button lies. Change opens the sheet (M8.112), a
	# part of Settings' own window, so the sheet's opening and its places are
	# in Settings' log, not a window of the compositor's; the sheet asks the
	# compositor for the keys (`shortcuts inhibited for`), so Super+W reaches
	# it and no overview opens. The chord is the overview's, so the sheet
	# shows the conflict and Use here writes close_window = "Super+W" and the
	# overview's line empty, in one write, which the compositor follows
	# (`shortcut close_window is Super+W`). Then `shortcuts mine default` takes
	# both lines out of ci's file, and Super+Q closes Settings again. Kept as
	# settings-shortcuts.png.
	# Super+1 shows the first workspace, as settings-accent does.
	python3 ci/qmp.py key meta_l-1
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings shortcuts'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the Shortcuts page by the close_window row: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	close=none
	i=0
	while [ "$close" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the close_window row lies: $(value settings_shortcuts_log)"
		guest 'settings shortcuts log'
		text=$(value settings_shortcuts_log)
		# The places are ACTION X+Y+WxH pairs, as the other groups log them.
		close=$(echo "$text" | sed -n 's/.*shortcuts group places //p' | tr ',;' '  ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "close_window") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$close" ] || close=none
		[ "$close" = none ] && sleep 1
	done
	set -- $close
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	sleep 2
	inhibited=$(count 'edel-compositor: shortcuts inhibited for')
	python3 ci/qmp.py click "$cx" "$cy"
	# The sheet is in Settings' log: `sheet open TITLE at X+Y+WxH`, relative to
	# the Settings window, which is why its places below are added to $x $y.
	sheet=none
	i=0
	while [ "$sheet" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "the Change button at $cx,$cy opened no sheet: $(value settings_shortcuts_log)"
		guest 'settings shortcuts log'
		sheet=$(value settings_shortcuts_log | sed -n 's/.*sheet open Change shortcut at \(.*\)/\1/p' | tail -n 1)
		[ -n "$sheet" ] || sheet=none
		[ "$sheet" = none ] && sleep 1
	done
	wait_more 'edel-compositor: shortcuts inhibited for' "$inhibited" ||
		fail "the Change sheet did not ask the compositor for its keys"
	overview=$(count 'edel-compositor: overview shown')
	python3 ci/qmp.py key meta_l-w
	use=none
	i=0
	while [ "$use" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "the sheet did not show the conflict for Super+W: $(value settings_shortcuts_log)"
		guest 'settings shortcuts log'
		text=$(value settings_shortcuts_log)
		# `use X+Y+WxH, cancel X+Y+WxH`, relative to the Settings window.
		use=$(echo "$text" | sed -n 's/.*shortcut dialog places use //p' | tr ',;' '  ' |
			sed 's/[+x]/ /g' | awk '{ print $1, $2, $3, $4 }')
		[ -n "$use" ] && [ "$(echo "$use" | wc -w)" = 4 ] || use=none
		[ "$use" = none ] && sleep 1
	done
	[ "$(count 'edel-compositor: overview shown')" = "$overview" ] ||
		fail "Super+W opened the overview while the Change sheet held the keys"
	set -- $use
	ux=$((x + $1 + $3 / 2)) uy=$((y + $2 + $4 / 2))
	said=$(count 'edel-compositor: shortcut close_window is Super\+W')
	back=$(count 'edel-compositor: shortcuts back')
	python3 ci/qmp.py click "$ux" "$uy"
	wait_more 'edel-compositor: shortcut close_window is Super\+W' "$said" ||
		fail "Use here at $ux,$uy did not make the compositor take close_window = Super+W: $(value settings_shortcuts_log)"
	wait_more 'edel-compositor: shortcuts back' "$back" || fail "the compositor did not give the keys back after the sheet closed"
	sleep 1
	python3 ci/qmp.py screendump "$dir/settings-shortcuts.png"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'close_window = "Super+W"' ||
		fail "ci's settings file does not hold close_window = \"Super+W\": $(value settings_file)"
	value settings_file | grep -q 'show_workspaces = ""' ||
		fail "ci's settings file does not clear the overview's Super+W: $(value settings_file)"
	reset=$(count 'edel-compositor: shortcut close_window is Super\+Q')
	guest 'shortcuts mine default'
	wait_more 'edel-compositor: shortcut close_window is Super\+Q' "$reset" ||
		fail "the compositor did not go back to close_window = Super+Q after the two lines were taken out"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings once its keys were back"
	echo "PASS: the Shortcuts page's Change button at $cx,$cy opened the sheet in Settings, which took Super+W (no overview), offered Use here at $ux,$uy and wrote close_window = \"Super+W\" and the overview's line empty to ci's file, which the compositor took (settings-shortcuts.png); shortcuts mine default brought Super+Q back and Super+Q closed Settings"
}

same_file() {
	python3 -c 'import sys
sys.exit(open(sys.argv[1], "rb").read() != open(sys.argv[2], "rb").read())' "$1" "$2"
}

# tour_open PAGE: starts Settings on PAGE by the service's `settings tour`
# and waits for its window; returns 1 when this machine's Settings has no
# such page (it refuses it before it draws anything, and the service says
# so in its log).
tour_open() {
	asked=$(count 'DESKTOP-TEST: settings_tour ')
	opened=$(count 'edel-compositor: mapped window Settings')
	guest "settings tour $1"
	wait_more 'DESKTOP-TEST: settings_tour ' "$asked" 30 || fail "the service did not start Settings on the $1 page"
	case "$(value settings_tour)" in
	"$1 refused") return 1 ;;
	esac
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the $1 page: $(value windows)"
}

# tour_place: the last Settings window's place, X Y W H, from the log.
tour_place() {
	tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1
}

# tour_close: Super+Q on Settings, which must unmap.
tour_close() {
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
}

case_settings_unknown() {
	# The System page's group of what this release did not understand
	# (M6.11, after settings-shortcuts): ci's file gets `acent = "red"`
	# under [appearance], a key no release knows (the release's is accent).
	# Settings opens on the System page, whose log names the key, and Remove,
	# at the place the log gives, takes the line out of ci's file, so the log
	# says nothing is left. The service writes the line, opens the page and
	# reads Settings' log (`settings unknown line`, `settings system`,
	# `settings system log`), as it does for the other settings cases.
	guest 'settings unknown line'
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings system'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the System page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	remove=none
	i=0
	while [ "$remove" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the Remove button lies: $(value settings_system_log)"
		guest 'settings system log'
		text=$(value settings_system_log)
		remove=$(echo "$text" | sed -n 's/.*system group places remove appearance\.acent \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
		[ -n "$remove" ] || remove=none
		[ "$remove" = none ] && sleep 1
	done
	echo "$text" | grep -q 'system not understood appearance\.acent' ||
		fail "Settings did not name appearance.acent as not understood: $text"
	set -- $remove
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	# The page with the line it did not understand, before Remove.
	sleep 1
	python3 ci/qmp.py screendump "$dir/settings-unknown.png"
	python3 ci/qmp.py click "$cx" "$cy"
	i=0
	while :; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "a click on Remove at $cx,$cy did not leave nothing not understood: $(value settings_system_log)"
		guest 'settings system log'
		value settings_system_log | grep -q 'system not understood nothing' && break
		sleep 1
	done
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'acent' &&
		fail "Remove left appearance.acent in ci's settings file: $(value settings_file)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings opened on its System page and logged that it did not understand appearance.acent in ci's file; a click on Remove at $cx,$cy took the line out, and Settings then logged nothing not understood, with ci's file free of acent (settings-unknown.png)"
}

case_factory_reset() {
	# Erase everything on Settings' System page (M8.38, part b): the page
	# opens, Tab takes it to its last group, and Erase... at the place
	# the page logs opens the dialog of what goes and what stays. Its Erase
	# button waits for the computer's name and a password, as the log's
	# `factory-reset ready` lines say; Escape closes it and nothing is
	# erased. Erase is never pressed here.
	# system_log: a new reading of this Settings' log, never the last case's.
	system_log() {
		read_logs=$(count 'DESKTOP-TEST: settings_system_log ')
		guest 'settings system log'
		wait_more 'DESKTOP-TEST: settings_system_log ' "$read_logs" || fail "the service did not read Settings' log"
	}
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings system'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the System page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	# The tablet's wheel never reaches the page (see the tour), so Tab
	# walks the keyboard's focus down it, and the page scrolls to each
	# focused button, until Erase... lies inside the window.
	sleep 2
	erase=none
	tries=0
	while [ "$erase" = none ]; do
		tries=$((tries + 1))
		[ "$tries" -lt 120 ] || fail "Tab did not bring Erase... into the window: $(value settings_system_log)"
		python3 ci/qmp.py key tab
		[ $((tries % 5)) -eq 0 ] || continue
		sleep 1
		system_log
		erase=$(value settings_system_log | sed -n 's/.*system group places erase \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
		[ -n "$erase" ] || erase=none
		# Only a place whose middle, where the click lands, is inside the
		# window: GTK scrolls a focused button at the page's end to within a
		# pixel of the window's edge (615+26 in a 640 high window).
		[ "$erase" != none ] && set -- $erase && [ $(($2 + $4 / 2)) -ge "$h" ] && erase=none
	done
	set -- $erase
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	sleep 1
	python3 ci/qmp.py screendump "$dir/factory-reset-row.png"
	python3 ci/qmp.py click "$cx" "$cy"
	# The sheet is a part of Settings' window (M8.112): its opening is in
	# Settings' log, `sheet open TITLE at X+Y+WxH`.
	i=0
	until value settings_system_log | grep -q 'sheet open Erase everything at'; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "a click on Erase... at $cx,$cy opened no Erase everything sheet: $(value settings_system_log)"
		sleep 1
		system_log
	done
	ready() {
		system_log
		value settings_system_log | sed -n 's/.*factory-reset ready \(true\|false\).*/\1/p'
	}
	# ready_is WANT WHAT: until the dialog's last ready line says WANT.
	ready_is() {
		i=0
		until [ "$(ready)" = "$1" ]; do
			i=$((i + 1))
			[ "$i" -lt 10 ] || fail "Erase's ready was not $1 $2: $(value settings_system_log)"
			sleep 1
		done
	}
	ready_is false "as the dialog opened"
	guest 'hostname'
	wait_for 'DESKTOP-TEST: hostname ' || fail "the service did not read the computer's name"
	name=$(value hostname)
	sleep 1
	python3 ci/qmp.py type "$name"
	python3 ci/qmp.py screendump "$dir/factory-reset.png"
	ready_is false "with the name alone"
	python3 ci/qmp.py key tab
	python3 ci/qmp.py type 'not-it'
	ready_is true "with the name $name and a password"
	python3 ci/qmp.py screendump "$dir/factory-reset-ready.png"
	python3 ci/qmp.py key backspace backspace backspace backspace backspace backspace
	ready_is false "once the password was taken out"
	python3 ci/qmp.py key esc
	i=0
	until value settings_system_log | grep -q 'sheet closed Erase everything'; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Escape did not close the Erase everything sheet: $(value settings_system_log)"
		sleep 1
		system_log
	done
	value settings_system_log | grep -q 'factory-reset asked' && fail "Settings ran edel factory-reset: $(value settings_system_log)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings' System page, Tabbed to its end, logged Erase... at $cx,$cy; a click opened Erase everything, whose Erase waited for the computer's name ($name) and a password and for both again once the password went, and Escape closed it with nothing erased (factory-reset-row.png, factory-reset.png, factory-reset-ready.png)"
}

# welcome_window: the Welcome window's top left corner, wx and wy, once it
# fills the screen. The compositor maps it at its floating size and place
# and maximizes it at once, so its `mapped window` line names a place it
# leaves; the service's windows line follows it to where it ends up.
welcome_window() {
	i=0
	while :; do
		place=$(value windows | sed -n 's/.*Welcome@\([0-9]*\),\([0-9]*\),\([0-9]*\)x[0-9]*.*/\1 \2 \3/p')
		set -- $place
		[ -n "${3:-}" ] && [ "$3" -gt 1000 ] && break
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the Welcome did not fill the screen: $(value windows)"
		sleep 0.2
	done
	wx=$1 wy=$2
}

# welcome_find PAGE WORDS [MARK]: waits (up to about 40 s) for the
# Welcome's log to hold, after PAGE's own line (or after MARK, a line of
# the log), WORDS and a place X Y W H (its places line, which the Welcome
# logs once two frames agree, and again when the window changes size), and
# sets wp to the last such place. Returns 1 when it never came.
welcome_find() {
	mark=${3:-welcome page $1}
	wp=none i=0
	while [ "$wp" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || return 1
		guest 'welcome log'
		text=$(value welcome_log)
		wp=$(echo "${text##*$mark;}" | sed -n "s/.*$2 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p" | head -n 1)
		[ -n "$wp" ] || wp=none
		[ "$wp" = none ] && sleep 1
	done
	# The loop's last test was false when the place was found, and a
	# function returns its last command's status.
	return 0
}

# welcome_click PAGE WORDS: clicks the middle of the place welcome_find
# gives for WORDS on PAGE.
welcome_click() {
	welcome_find "$1" "$2" "${3:-}" || fail "Welcome did not log where \"$2\" lies on its $1 page: $(value welcome_log)"
	set -- $wp
	python3 ci/qmp.py click "$((wx + $1 + $3 / 2))" "$((wy + $2 + $4 / 2))"
}

# welcome_has PATTERN: whether the Welcome's log holds PATTERN, read again
# (up to 10 tries) until it does.
welcome_has() {
	i=0
	while :; do
		i=$((i + 1))
		guest 'welcome log'
		value welcome_log | grep -q "$1" && return 0
		[ "$i" -lt 10 ] || return 1
	done
}

# settings_now: ci's settings file as the service reads it now, in $settings.
settings_now() {
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	settings=$(value settings_file)
}

case_welcome() {
	# The Welcome (M6.12, part 1, after settings-unknown): Settings' first-start
	# pages in one maximized window, `edel-settings --welcome`. Each page logs
	# where its buttons and cards lie once laid out, which the case reads
	# from the service's log to click them. Next on language and keyboard
	# writes nothing; a click on mac-like's card writes layout.preset (the
	# desktop follows it), a click on Dark writes appearance.mode (the
	# compositor takes the dark scheme), and Start using Edel OS, on Done,
	# closes the Welcome. The service then takes both keys out of ci's file.
	# A second run is skipped on its first page: it closes with nothing
	# written, and ci's file is the same as before.
	opened=$(count 'edel-compositor: mapped window Welcome')
	shown=$(count 'DESKTOP-TEST: welcome_shown_ms ')
	guest 'welcome'
	wait_more 'edel-compositor: mapped window Welcome' "$opened" 60 || fail "Welcome did not open: $(value windows)"
	welcome_window
	# Its budgets (M6.12): the time from its start to its first page, and
	# what it holds of its own while it shows, read as Settings' is.
	wait_more 'DESKTOP-TEST: welcome_shown_ms ' "$shown" 40 || fail "the service did not time the Welcome"
	welcome_shown=$(value welcome_shown_ms)
	shown_limit=$(budget welcome_shown_ms)
	awk -v m="$welcome_shown" -v b="$shown_limit" 'BEGIN { exit !(m != "" && m <= b) }' ||
		fail "the Welcome took ${welcome_shown:-?} ms to show its first page, over its budget of $shown_limit ms"
	held=$(count 'DESKTOP-TEST: settings_own_mib ')
	guest 'settings memory'
	wait_more 'DESKTOP-TEST: settings_own_mib ' "$held" || fail "the service did not read the Welcome's memory"
	welcome_own=$(value settings_own_mib)
	own_limit=$(budget welcome_own_mib)
	awk -v m="$welcome_own" -v b="$own_limit" 'BEGIN { exit !(m != "" && m <= b) }' ||
		fail "the Welcome keeps ${welcome_own:-?} MiB of its own while it shows ($(value settings_rss_mib) MiB resident), over its budget of $own_limit MiB"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Welcome (M6.12): first page in $welcome_shown ms (budget $shown_limit), $welcome_own MiB of its own (budget $own_limit), $(value settings_rss_mib) MiB resident." >>"$GITHUB_STEP_SUMMARY"
	fi
	welcome_click language 'places next'
	welcome_click keyboard 'places next'
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now mac-like')
	welcome_click layout 'mac-like'
	wait_more 'edel-shell-ui: follows the settings: the preset is now mac-like' "$followed" 30 ||
		fail "a click on the mac-like card did not change the preset: $(value welcome_log)"
	sleep 2
	python3 ci/qmp.py screendump "$dir/welcome-layout.png"
	# Mac-like's bar along the top and dock along the bottom leave the
	# maximized window another area, so its corner is read again, and Next
	# is clicked where the Welcome logs it after that (it logs its places
	# again when the window changes size).
	welcome_window
	welcome_click layout 'places next' 'welcome layout.preset mac-like written'
	said=$(count 'edel-compositor: colour scheme dark')
	welcome_click style 'dark'
	wait_more 'edel-compositor: colour scheme dark' "$said" 30 ||
		fail "a click on Dark did not give the dark scheme: $(value welcome_log)"
	sleep 2
	python3 ci/qmp.py screendump "$dir/welcome-style.png"
	welcome_click style 'places next'
	closed=$(count 'edel-compositor: unmapped window Welcome')
	welcome_click done 'places next'
	wait_more 'edel-compositor: unmapped window Welcome' "$closed" 30 ||
		fail "Start using Edel OS did not close the Welcome: $(value welcome_log)"
	welcome_has 'welcome done' || fail "the Welcome did not log that it was done: $(value welcome_log)"
	settings_now
	echo "$settings" | grep -q 'preset = "mac-like"' ||
		fail "the Welcome did not write layout.preset = \"mac-like\" to ci's file: $settings"
	echo "$settings" | grep -q 'mode = "dark"' ||
		fail "the Welcome did not write appearance.mode = \"dark\" to ci's file: $settings"
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now classic')
	scheme=$(count 'edel-compositor: colour scheme light')
	guest 'welcome mine default'
	wait_more 'edel-shell-ui: follows the settings: the preset is now classic' "$followed" ||
		fail "taking layout.preset out did not bring Classic back"
	wait_more 'edel-compositor: colour scheme light' "$scheme" ||
		fail "taking appearance.mode out did not bring the light scheme back"
	# The second run: Skip on the first page closes it, and writes nothing.
	settings_now
	before=$settings
	opened=$(count 'edel-compositor: mapped window Welcome')
	guest 'welcome'
	wait_more 'edel-compositor: mapped window Welcome' "$opened" 60 || fail "Welcome did not open again: $(value windows)"
	welcome_window
	closed=$(count 'edel-compositor: unmapped window Welcome')
	welcome_click language 'skip'
	wait_more 'edel-compositor: unmapped window Welcome' "$closed" 30 ||
		fail "Skip did not close the Welcome: $(value welcome_log)"
	welcome_has 'welcome skipped at language' ||
		fail "the Welcome did not log that it was skipped at its first page: $(value welcome_log)"
	settings_now
	[ "$settings" = "$before" ] ||
		fail "Skip changed ci's settings file (it may not gain a [region] line): $settings"
	echo "PASS: Settings' Welcome showed its first page in $welcome_shown ms (budget $shown_limit) holding $welcome_own MiB of its own (budget $own_limit), opened full screen and each page logged its places; Next on language and keyboard wrote nothing, a click on mac-like's card restarted the desktop as mac-like, a click on Dark gave the dark scheme (welcome-layout.png, welcome-style.png), and Start using Edel OS closed it, with layout.preset and appearance.mode in ci's file; the keys taken out again, a second Welcome skipped on its first page wrote nothing"
}

case_settings_tour() {
	# Settings' pages, photographed (the tour, after settings-shape). The
	# page list is what `edel settings` prints, read by the service
	# (`settings pages`), never written here. Each page opens by
	# `edel-settings --page NAME` (the service's `settings tour`) and is
	# maximized (Super+M), so a picture holds as much of the page as the
	# screen does, and drawn (settings-tour-NAME-1.png). Pages are not
	# scrolled: Page_Down moved the sidebar's selection, which held the
	# keyboard, the tablet's wheel never reached the page, and QMP sends a
	# button to no input device of our choosing (its device names a
	# display), so the maximized picture is what the tour shows. A page this machine's Settings does
	# not show yet is skipped: edel settings lists pages the Settings app
	# has not built (apps,
	# add-ons and services, as the Settings app stood on 2026-10-11), and Settings refuses each one
	# before drawing. Then every page that opened is drawn at Compact
	# width, 366 logical px wide by scale 3.5 as the power case does, on
	# an empty workspace (Super+4), maximized (Super+M), as
	# settings-tour-NAME-narrow.png. The case fails only when Settings does
	# not open on a page it has.
	guest 'settings pages'
	wait_for 'DESKTOP-TEST: settings_pages ' 20 || fail "the service did not list edel settings' pages"
	pages=$(value settings_pages)
	[ -n "$pages" ] || fail "edel settings lists no pages"
	shown=
	missing=
	for page in $pages; do
		if ! tour_open "$page"; then
			missing="$missing $page"
			continue
		fi
		shown="$shown $page"
		sleep 2
		python3 ci/qmp.py key meta_l-m
		sleep 2
		python3 ci/qmp.py screendump "$dir/settings-tour-$page-1.png"
		tour_close
	done
	# Rows that lie below the first screen of their page, opened by their
	# key, which scrolls the row to the top of its page (`--page KEY`),
	# maximized, each kept as settings-tour-KEY.png: the Glass group
	# (M8.21 part 21m).
	for key in appearance.glass; do
		tour_open "$key" || fail "Settings did not open on the $key row"
		sleep 2
		python3 ci/qmp.py key meta_l-m
		sleep 2
		python3 ci/qmp.py screendump "$dir/settings-tour-$key.png"
		tour_close
	done
	# Compact, as the power case makes it: 366 logical px wide, Settings
	# maximized on an empty workspace.
	python3 ci/qmp.py key meta_l-4
	i=0
	while [ "$(value windows | cut -d" " -f1)" != 0 ]; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+4 did not show an empty workspace: $(value windows)"
		sleep 0.2
	done
	scaled=$(count 'edel-compositor: output Virtual-1 scale 3.5')
	guest 'scale 3.5'
	wait_more 'edel-compositor: output Virtual-1 scale 3.5' "$scaled" || fail "displays.Virtual-1.scale = 3.5 was not followed"
	for page in $shown; do
		tour_open "$page" || fail "Settings no longer opens on the $page page at 366 px"
		sleep 2
		python3 ci/qmp.py key meta_l-m
		sleep 3
		python3 ci/qmp.py screendump "$dir/settings-tour-$page-narrow.png"
		tour_close
	done
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	guest 'scale default'
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" || fail "unsetting the scale did not bring scale 1 back"
	python3 ci/qmp.py key meta_l-1
	set -- $shown
	echo "PASS: edel settings lists $(echo $pages | wc -w) pages; Settings opened and photographed each of the $# it shows ($(echo $shown)) as settings-tour-PAGE-1.png, maximized, the rows far down a page by their key, and each again at 366 px, maximized, as settings-tour-PAGE-narrow.png; not shown yet, as Settings refuses them:${missing:- none}"
}

case_display() {
	# Displays (M5.7a): Settings opened on its Displays page lists each
	# screen from the compositor's state file; the first screen's Scale
	# row, 100% chosen in the accent, is where its rows start (a card of
	# four rows under the arrangement picture, in crates/settings). A
	# click on 200% writes displays.KEY.scale to ci's settings file
	# and the compositor logs the new scale; the screen is then 640x400
	# logical pixels, the window keeps its size and is pulled to the top
	# left, and the Reset the row shows once the value is the person's own
	# takes the line out again. Kept as display.png and display-scale2.png.
	# The screen's maker and model come from its EDID (M8.57b), QEMU's.
	n=$(count 'DESKTOP-TEST: screen_identity ')
	guest 'screen identity line'
	wait_more 'DESKTOP-TEST: screen_identity ' "$n" 20 || fail "the service did not read the screen's identity"
	value screen_identity | grep -qE 'screen Virtual-1 is [A-Z]{3} .' ||
		fail "the compositor read no maker and model from the screen's EDID: $(value screen_identity)"
	echo "the first screen: $(value screen_identity)"
	# The name the settings file knows the screen by (M8.57c): the EDID's
	# name, or the connector when two screens share it, as QEMU's two
	# alike screens do here, so this case reads Virtual-1. Settings
	# writes its keys under that name.
	screen_key=$(value screen_identity | sed -n 's/.*, in the settings file \([A-Za-z0-9_-]*\)$/\1/p')
	[ -n "$screen_key" ] || fail "the compositor named no settings file key for the screen: $(value screen_identity)"
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'display window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open a window on its Displays page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3
	# The page's card as in the settings case: at most 704 px wide with
	# 32 px margins, centred beside the 204 px sidebar.
	area=$((w - 204))
	clamp=$((area < 704 ? area : 704))
	left=$((x + 204 + (area - clamp) / 2 + 32))
	right=$((left + clamp - 64))
	# The first screen's Scale row: its 200% button 45 px in from the
	# card's right edge, the chosen 100% button's left end 285 px in, and
	# Reset 354 px in. The row's height on the page is found, not written:
	# the first accent pixel down that column is the chosen 100% button's
	# top, and the row's middle is 8 px under it (the page's intro, above
	# it, changes length with its words).
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/display.png"
		top=$(python3 ci/qmp.py find "$dir/display.png" $((right - 285)) $((y + 150)) $((y + 600)) "$(token accent)")
		[ "$top" = none ] || break
		i=$((i + 1))
		[ "$i" -lt 10 ] || break
		sleep 1
	done
	[ "$top" != none ] ||
		fail "the Displays page does not show Virtual-1's 100% scale chosen: no accent #$(token accent) down x $((right - 285))"
	row=$((top + 8))
	scaled=$(count 'edel-compositor: output Virtual-1 scale 2$')
	python3 ci/qmp.py click $((right - 45)) "$row"
	wait_more 'edel-compositor: output Virtual-1 scale 2$' "$scaled" ||
		fail "a click on Scale 200% at $((right - 45)),$row did not give Virtual-1 scale 2"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q "\\[displays.$screen_key\\];scale = 2" ||
		fail "ci's settings file is not what edel settings set displays.$screen_key.scale=2 writes: $(value settings_file)"
	# Not kept, the change undoes itself (M8.57): the page's bar counts 15 s
	# down and then writes the file back as it was, so a mode or scale that
	# leaves the screen unreadable comes back by itself. Kept as
	# display-scale2.png, the bar showing.
	sleep 2
	python3 ci/qmp.py screendump "$dir/display-scale2.png"
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" 25 ||
		fail "scale 2, not kept, did not undo itself within 15 s"
	logged=$(count 'DESKTOP-TEST: display_log ')
	guest 'display log'
	wait_more 'DESKTOP-TEST: display_log ' "$logged" || fail "the service did not read Settings' log"
	value display_log | grep -q 'edel-settings: display change undone, not kept within 15 s' ||
		fail "Settings did not say it undid the display change: $(value display_log)"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'scale' &&
		fail "the undo left displays.$screen_key.scale in ci's file: $(value settings_file)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: Settings opened on its Displays page showed Virtual-1's 100% scale chosen, a click on 200% logged output Virtual-1 scale 2 and wrote displays.$screen_key.scale, the key the compositor named for the screen, to ci's file, and, not kept, the change undid itself within 15 s"
}

case_updates() {
	# Updates (M5.8c): updates.channel, the channel `edel update` follows,
	# is refused when it is not a channel name; set through the command
	# (as root, the machine's file, as every service command) it reads
	# back, and `edel update --check` with no release named says which
	# channel's list it takes, before it reaches the network, so it works
	# with or without one. Settings opened on its Updates page runs `edel
	# status` and says so on its stderr, which the service reads back;
	# the page is the window token's colour in its corner, kept as
	# updates.png; the card at its top (M5.8d), the headline and the big
	# buttons, is the card token's colour. The About page opened the same
	# way is kept as about.png, its window and its card at the top
	# checked alike. Reset brings the image's own channel back (CI's images
	# are built for their own, not preview).
	guest 'channel bad'
	wait_for 'DESKTOP-TEST: channel_bad ' || fail "the service did not report the refused channel"
	value channel_bad | grep -q 'is not a channel name' ||
		fail "edel settings set updates.channel=Beta was not refused with its message: $(value channel_bad)"
	guest 'channel set'
	asked=$(count 'DESKTOP-TEST: channel_value ')
	guest 'channel get'
	wait_more 'DESKTOP-TEST: channel_value ' "$asked" || fail "the service did not read updates.channel"
	value channel_value | grep -q '"preview"' ||
		fail "edel settings get updates.channel does not read back preview: $(value channel_value)"
	asked=$(count 'DESKTOP-TEST: channel_update ')
	guest 'channel update'
	wait_more 'DESKTOP-TEST: channel_update ' "$asked" 40 || fail "edel update --check did not finish in 30 s"
	value channel_update | grep -q 'checking https://[^ ]*/preview/release.toml' ||
		fail "edel update --check with no release does not take the preview channel's list: $(value channel_update)"
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'updates window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open a window on its Updates page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	sleep 3
	shot updates $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the Updates page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
	# The card at the top (crates/settings, M5.8d): the page's cards are
	# at most 704 px wide with 32 px margins, centred beside the 204 px
	# sidebar; 120 px down is inside the card, under the page's one-line
	# intro and above the card's words.
	area=$((w - 204))
	clamp=$((area < 704 ? area : 704))
	card_x=$((x + 204 + (area - clamp) / 2 + 32 + clamp - 64 - 40))
	shot updates $card_x $((y + 120)) "$(token card)" >/dev/null ||
		fail "the Updates page has no card at the top at $card_x,$((y + 120)) in the card token's #$(token card)"
	i=0
	while :; do
		asked=$(count 'DESKTOP-TEST: updates_log ')
		guest 'updates log'
		wait_more 'DESKTOP-TEST: updates_log ' "$asked" || fail "the service did not read Settings' log"
		value updates_log | grep -q 'edel-settings: updates page read edel status, exit' && break
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "the Updates page did not run edel status within 10 tries: $(value updates_log)"
		sleep 2
	done
	status_line=$(value updates_log | tr ';' '\n' | grep 'edel-settings: updates page read edel status' | head -n 1)
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	# The About page (M5.8d): the window and its card at the top.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'about window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open a window on its About page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	sleep 3
	shot about $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the About page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
	area=$((w - 204))
	clamp=$((area < 704 ? area : 704))
	card_x=$((x + 204 + (area - clamp) / 2 + 32 + clamp - 64 - 40))
	shot about $card_x $((y + 80)) "$(token card)" >/dev/null ||
		fail "the About page has no card at the top at $card_x,$((y + 80)) in the card token's #$(token card)"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings after the About page"
	guest 'channel reset'
	asked=$(count 'DESKTOP-TEST: channel_value ')
	guest 'channel get'
	wait_more 'DESKTOP-TEST: channel_value ' "$asked" || fail "the service did not read updates.channel after the reset"
	# Reset leaves no line in any file, so get shows the default that
	# applies and the layer giving it (M6.11), never this machine's value.
	value channel_value | grep -q '(image default)' && ! value channel_value | grep -q '"preview"' ||
		fail "edel settings reset updates.channel left it set: $(value channel_value)"
	asked=$(count 'DESKTOP-TEST: channel_update ')
	guest 'channel update'
	wait_more 'DESKTOP-TEST: channel_update ' "$asked" 40 || fail "edel update --check did not finish in 30 s after the reset"
	value channel_update | grep -q 'checking https://[^ ]*/release.toml' ||
		fail "edel update --check with no release names no channel's list after the reset: $(value channel_update)"
	value channel_update | grep -q '/preview/' &&
		fail "edel update --check still takes the preview channel after the reset: $(value channel_update)"
	echo "PASS: updates.channel refused Beta, read back preview and made edel update --check take the preview channel's list, Settings opened on its Updates page with its card at the top and said it ran edel status ($status_line), the About page opened with its card too, and Reset gave the image's own channel back"
}

case_keyboard() {
	# Keyboard layouts (M5.21): region.keyboard = "de,us" loads German
	# then US at once; in foot the key QEMU calls y then types z, as on a
	# German keyboard, so typing "touch y" makes a file named z; Super+Space
	# goes to the next layout; a layout xkeyboard-config lacks is refused
	# with a message that names its list; unset, the layout is US again.
	guest 'keyboard bad'
	wait_for 'DESKTOP-TEST: keyboard_bad ' || fail "the service did not report the refused layout"
	value keyboard_bad | grep -q 'is not a keyboard layout this computer knows' ||
		fail "edel settings set region.keyboard=xx was not refused with its message: $(value keyboard_bad)"
	guest 'keyboard de'
	wait_for 'edel-compositor: keyboard layouts de, us' || fail "the compositor did not load the layouts de and us"
	# The layout indicator (M5.9f): with two layouts the panel shows the one
	# in use, DE, and a click on it goes to the next, English. shell-ui says
	# where it lies (`panel places`); the click is at its middle. Super+Space
	# then goes back to German, as the rest of the case expects.
	wait_for 'edel-shell-ui: panel places .*keyboard [0-9]+\+[1-9][0-9]*' 5 ||
		fail "the panel shows no keyboard indicator with two layouts: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	kbd=$(panel_places | sed -n 's/.*keyboard \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	set -- $kbd
	at=$(($1 + $2 / 2))
	switched=$(count 'edel-compositor: keyboard layout now English')
	python3 ci/qmp.py click "$at" 780
	wait_more 'edel-compositor: keyboard layout now English' "$switched" ||
		fail "a click on the keyboard indicator at $at,780 did not go to English"
	switched=$(count 'edel-compositor: keyboard layout now German')
	python3 ci/qmp.py key meta_l-spc
	wait_more 'edel-compositor: keyboard layout now German' "$switched" ||
		fail "Super+Space did not go back to German after the click"
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py key meta_l-t
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T opened no terminal: $(value windows)"
	sleep 2
	python3 ci/qmp.py type 'cd'
	python3 ci/qmp.py key ret
	python3 ci/qmp.py type 'touch y'
	python3 ci/qmp.py key ret
	sleep 1
	guest 'key file'
	wait_for 'DESKTOP-TEST: keyfile ' || fail "the service did not look for the file"
	[ "$(value keyfile)" = z ] || fail "with the German layout, typing y in foot made $(value keyfile), not z"
	switched=$(count 'edel-compositor: keyboard layout now English')
	python3 ci/qmp.py key meta_l-spc
	wait_more 'edel-compositor: keyboard layout now English' "$switched" ||
		fail "Super+Space did not go to the next layout, English (US)"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot"
	guest 'keyboard default'
	wait_for "edel-compositor: keyboard layout us, xkb's default" || fail "unsetting region.keyboard did not bring the US layout back"
	# The key repeat delay (M8.64): region.repeat_delay = 300 reaches the
	# seat at once, and a reset brings the release's 600 back.
	n=$(count 'edel-compositor: keyboard repeats after 300 ms, 25 a second')
	guest 'repeat delay 300'
	wait_more 'edel-compositor: keyboard repeats after 300 ms, 25 a second' "$n" 30 || fail "the compositor did not take region.repeat_delay 300 within 30 s ($(value repeat_said))"
	n=$(count 'edel-compositor: keyboard repeats after 600 ms, 25 a second')
	guest 'repeat delay reset'
	wait_more 'edel-compositor: keyboard repeats after 600 ms, 25 a second' "$n" 30 || fail "the compositor did not go back to 600 ms when region.repeat_delay was reset"
	# Num Lock is on at login on a VM, whose screen is not a laptop's (M8.64).
	n=$(count 'DESKTOP-TEST: num_lock_line ')
	guest 'num lock line'
	wait_more 'DESKTOP-TEST: num_lock_line ' "$n" 20 || fail "the service did not read the Num Lock line"
	case "$(value num_lock_line)" in
	*'num lock on'*) ;;
	*) fail "the compositor did not turn Num Lock on at login on a VM: $(value num_lock_line)" ;;
	esac
	echo "PASS: region.keyboard = \"de,us\" loaded at once, the panel showed the keyboard indicator and a click on it went to English (US) and Super+Space back to German, y typed z in foot, Super+Space went to English (US), xx was refused with its message, and unsetting it brought US back; region.repeat_delay 300 reached the seat and a reset brought 600 back, and Num Lock was on at login"
}

case_workspaces() {
	# Classic's four workspaces (M5.2a). away opens on the first, over the
	# windows there, and takes the keyboard.
	first=$(value windows)
	opened=$(count 'edel-compositor: mapped window away')
	guest 'away window'
	wait_more 'edel-compositor: mapped window away' "$opened" || fail "the test client away did not open: $(value windows)"
	shot workspaces 640 393 7744aa >/dev/null || fail "away is not drawn at 640,393"
	# Super+Shift+2 sends it to the second, which the state file says;
	# the first stays shown.
	python3 ci/qmp.py key meta_l-shift-2
	wait_for 'edel-compositor: window away to workspace 2' || fail "Super+Shift+2 did not send away to workspace 2"
	wait_for 'DESKTOP-TEST: hidden on 1, 1 away@2$' || fail "the state file does not keep away on workspace 2: $(value hidden)"
	shot workspaces 640 393 '!7744aa' >/dev/null || fail "away is still drawn on workspace 1"
	# Super+2 shows it tiled, as layout.tiling = true from the tiling case
	# says for every workspace; Super+Y floats this one alone, with away
	# centred where its floating policy put it.
	python3 ci/qmp.py key meta_l-2
	wait_for 'edel-compositor: workspace 2' || fail "Super+2 did not show workspace 2"
	wait_for 'DESKTOP-TEST: windows 1 away@9,36,1262x715' || fail "away does not fill workspace 2, tiled: $(value windows)"
	shot workspaces 640 393 7744aa >/dev/null || fail "away is not drawn on workspace 2"
	floated=$(count 'edel-compositor: windows now floating')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now floating' "$floated" || fail "Super+Y did not float workspace 2"
	wait_for 'DESKTOP-TEST: windows 1 away@540,318,200x150' || fail "away is not centred on workspace 2, floating: $(value windows)"
	# Super+1 brings the first back as it was, floating.
	back=$(count "DESKTOP-TEST: windows $first\$")
	kept=$(count 'DESKTOP-TEST: hidden on 1, 1 away@2$')
	python3 ci/qmp.py key meta_l-1
	wait_for 'edel-compositor: workspace 1' || fail "Super+1 did not show workspace 1"
	wait_more "DESKTOP-TEST: windows $first\$" "$back" || fail "Super+1 did not bring back $first: $(value windows)"
	wait_more 'DESKTOP-TEST: hidden on 1, 1 away@2$' "$kept" || fail "away is not kept on workspace 2: $(value hidden)"
	shot workspaces 640 393 '!7744aa' >/dev/null || fail "away is drawn on workspace 1"
	# As a window list sees them (M5.2d): away is on no screen while its
	# workspace is hidden, and activating it shows its workspace and
	# focuses it.
	guest 'toplevels'
	wait_for 'DESKTOP-TEST: toplevels .*away-( |$)' ||
		fail "wlr-foreign-toplevel-management does not list away on no screen: $(value toplevels)"
	shows=$(count 'edel-compositor: workspace 2')
	guest 'toplevels away'
	wait_more 'edel-compositor: workspace 2' "$shows" || fail "activating away did not show workspace 2"
	wait_for 'DESKTOP-TEST: toplevels .*away\*' || fail "activating away did not focus it: $(value toplevels)"
	again=$(count "DESKTOP-TEST: windows $first\$")
	python3 ci/qmp.py key meta_l-1
	wait_more "DESKTOP-TEST: windows $first\$" "$again" || fail "Super+1 did not bring workspace 1 back after the activation"
	# away closes while hidden, and leaves the state file.
	none=$(count 'DESKTOP-TEST: hidden on 1, 0$')
	closed=$(count 'edel-compositor: unmapped window away')
	guest 'away off'
	wait_more 'edel-compositor: unmapped window away' "$closed" || fail "away, closed on workspace 2, was not unmapped"
	wait_more 'DESKTOP-TEST: hidden on 1, 0$' "$none" || fail "the state file still lists away: $(value hidden)"
	# ext-workspace-v1 (M5.2b): a client sees the four workspaces, the
	# first shown, and shows the third, as the panel's switcher will.
	guest 'activate 3'
	wait_for 'DESKTOP-TEST: ext workspaces 1 2 3\* 4$' ||
		fail "edel-testclient --workspace 3 did not see workspace 3 shown: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: ext' | tail -n 3)"
	wait_for 'DESKTOP-TEST: ext workspaces 1\* 2 3 4$' || fail "the client did not first see workspace 1 shown"
	wait_for 'edel-compositor: workspace 3' || fail "the compositor did not show workspace 3"
	wait_for 'DESKTOP-TEST: hidden on 3, ' || fail "the state file does not say workspace 3 is shown: $(value hidden)"
	seen=$(count 'DESKTOP-TEST: ext workspaces 1\* 2 3 4$')
	back=$(count "DESKTOP-TEST: windows $first\$")
	guest 'activate 1'
	wait_more 'DESKTOP-TEST: ext workspaces 1\* 2 3 4$' "$seen" || fail "edel-testclient --workspace 1 did not bring workspace 1 back"
	wait_more "DESKTOP-TEST: windows $first\$" "$back" || fail "workspace 1 is not back as it was: $(value windows)"
	# The panel's switcher (M5.2c): three round buttons, the shown one the
	# accent pill, then the fourth peeking in, faded; a click on its 3
	# shows the third. Each button is 20 px, the pill 32, 5 apart, after
	# 6 px of room and the 14 px, and a gap, where the button before them
	# would peek in; the fourth's strip starts 112 px in.
	guest 'panel places'
	wait_for 'DESKTOP-TEST: places .*workspaces [0-9]+\+' || fail "shell-ui did not say where its widgets lie"
	x=$(value places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	accent=$(token accent)
	# Each pill is checked 4 px in from its left end, clear of its digit.
	shot switcher $((x + 29)) 780 "$accent" >/dev/null || fail "the switcher's 1, at $((x + 29)),780, is not the accent pill"
	# The arrow towards the fourth workspace: its tip, 1.5 px past its
	# middle at x + 115, on the panel's middle row.
	shot switcher $((x + 116)) 780 "!$(token panel)" >/dev/null || fail "the arrow towards the fourth workspace is not drawn at $((x + 116)),780"
	shows=$(count 'edel-compositor: workspace 3')
	python3 ci/qmp.py click $((x + 97)) 780
	wait_more 'edel-compositor: workspace 3' "$shows" || fail "a click on the switcher's 3 did not show workspace 3"
	# The view follows: 2, then 3 as the pill, then 4.
	shot switcher $((x + 54)) 780 "$accent" >/dev/null || fail "after the click, the pill at $((x + 54)),780 is not the accent"
	back=$(count "DESKTOP-TEST: windows $first\$")
	python3 ci/qmp.py key meta_l-1
	wait_more "DESKTOP-TEST: windows $first\$" "$back" || fail "Super+1 did not bring workspace 1 back after the switcher: $(value windows)"
	# The switcher's look and names (M5.2m). With workspaces.names
	# = ["Mail"] the label of the shown workspace reads Mail, as AT-SPI
	# holds it (workspace 1 is shown here). Then appearance.switcher_look
	# = button draws the word over an underline split per workspace, and
	# a click at the middle of its third segment shows workspace 3. Both
	# keys are reset last, so the numbers look is back for what follows.
	guest 'switcher names'
	wait_for 'DESKTOP-TEST: ran switcher names: 0' || fail "workspaces.names did not run in the VM"
	i=0
	while :; do
		a11y_tree
		echo "$tree" | grep -qE ': Workspaces: Mail shown, 1 of 4$' && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "AT-SPI does not hold Workspaces: Mail shown, 1 of 4; it holds: $(echo "$tree" | tr '\n' ';')"
		sleep 1
	done
	looks=$(count 'edel-shell-ui: workspaces look button')
	guest 'switcher button'
	wait_for 'DESKTOP-TEST: ran switcher button: 0' || fail "appearance.switcher_look did not run in the VM"
	wait_more 'edel-shell-ui: workspaces look button' "$looks" || fail "shell-ui did not read the button look"
	wait_for 'edel-shell-ui: workspace segments ' || fail "shell-ui did not log the button look's underline"
	placed=$(count 'DESKTOP-TEST: places ')
	guest 'panel places'
	wait_more 'DESKTOP-TEST: places ' "$placed" || fail "shell-ui did not say where its widgets lie"
	x=$(value places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	segment=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: workspace segments ' | tail -n 1 | sed 's/.*workspace segments //' | cut -d, -f3)
	middle=$(echo "$segment" | awk -F+ '{ printf "%d", $1 + $2 / 2 + 0.5 }')
	[ -n "$x" ] && [ -n "$middle" ] || fail "the switcher's place ($x) or its third segment ($segment) is not in the log"
	shows=$(count 'edel-compositor: workspace 3')
	python3 ci/qmp.py click $((x + middle)) 780
	wait_more 'edel-compositor: workspace 3' "$shows" || fail "a click at $((x + middle)),780, on the third segment of the button look, did not show workspace 3"
	python3 ci/qmp.py screendump "$dir/switcher-button.png" || fail "the switcher's screenshot was not taken"
	back=$(count 'edel-compositor: workspace 1')
	python3 ci/qmp.py key meta_l-1
	wait_more 'edel-compositor: workspace 1' "$back" || fail "Super+1 did not show workspace 1 after the button look"
	looks=$(count 'edel-shell-ui: workspaces look numbers')
	guest 'switcher default'
	wait_for 'DESKTOP-TEST: ran switcher default: 0' || fail "the switcher's keys did not reset in the VM"
	wait_more 'edel-shell-ui: workspaces look numbers' "$looks" || fail "shell-ui did not go back to the numbers look"
	# Reordering by drag (M5.2p): away waits on workspace 3, and with the
	# first shown the switcher's buttons lie at x + 25 (1, the 32 px pill),
	# x + 62 (2) and x + 87 (3), each 20 px wide (room 6, the end 14, gaps
	# 5). Dragging 3's button onto 1's moves workspace 3 first, with away;
	# the first, shown, becomes the second. Dragging the first button onto
	# the third's place puts them back as they were, for the cases after.
	opened=$(count 'edel-compositor: mapped window away')
	guest 'away window'
	wait_more 'edel-compositor: mapped window away' "$opened" || fail "the test client away did not open again"
	sent=$(count 'edel-compositor: window away to workspace 3')
	python3 ci/qmp.py key meta_l-shift-3
	wait_more 'edel-compositor: window away to workspace 3' "$sent" || fail "Super+Shift+3 did not send away to workspace 3"
	placed=$(count 'DESKTOP-TEST: places ')
	guest 'panel places'
	wait_more 'DESKTOP-TEST: places ' "$placed" || fail "shell-ui did not say where its widgets lie"
	x=$(value places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	moved=$(count 'edel-compositor: workspace 3 moved to 1$')
	python3 ci/qmp.py drag $((x + 97)) 780 $((x + 41)) 780
	wait_more 'edel-compositor: workspace 3 moved to 1$' "$moved" || fail "dragging workspace 3's button, at $((x + 97)),780, onto workspace 1's did not move it first"
	wait_for 'edel-shell-ui: moved workspace 3 to 1$' || fail "shell-ui did not log the move"
	i=0
	while :; do
		state_now || fail "the VM did not answer 'state now'"
		python3 - "$dir/state-now.toml" >"$dir/order.now" <<-'EOF' && break
			import sys, tomllib
			state = tomllib.load(open(sys.argv[1], "rb"))
			away = [w.get("workspace") for w in state.get("windows", []) if w.get("title") == "away"]
			print(f"away is on workspace {away}, the shown one is {state.get('workspace')}")
			sys.exit(0 if away == [1] and state.get("workspace") == 2 else 1)
		EOF
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "after the move away should be on workspace 1 and the second shown: $(cat "$dir/order.now")"
		sleep 1
	done
	moved=$(count 'edel-compositor: workspace 1 moved to 3$')
	python3 ci/qmp.py drag $((x + 35)) 780 $((x + 97)) 780
	wait_more 'edel-compositor: workspace 1 moved to 3$' "$moved" || fail "dragging the first button onto the third's place did not put the workspaces back"
	closed=$(count 'edel-compositor: unmapped window away')
	guest 'away off'
	wait_more 'edel-compositor: unmapped window away' "$closed" || fail "away did not close"
	wait_for "DESKTOP-TEST: windows $first\$" || fail "the first workspace is not back as it was: $(value windows)"
	echo "PASS: Super+Shift+2 sent away to workspace 2, Super+2 showed it tiled, Super+Y floated that workspace alone, Super+1 brought back $first, and away, closed while hidden, left the state file; over ext-workspace-v1 a client saw four workspaces and showed the third, then the first; the panel's switcher showed 1 as the accent pill, and a click on its 3 showed the third; with workspaces.names = [\"Mail\"] AT-SPI held \"Workspaces: Mail shown, 1 of 4\", appearance.switcher_look = button drew its underline at $x, a click at $((x + middle)),780 on its third segment showed workspace 3 (switcher-button.png), and the reset brought the numbers back; dragging workspace 3's button onto the first moved it first with away, and dragging it back put them as they were"
}

# state_is WANT: asks the test service for the workspaces the state file holds
# (`shown N count N names [...]`) until they read WANT, up to five times a second
# apart; prints the last answer and fails if they never did.
state_is() {
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: workspace_state ')
		guest 'workspace state'
		wait_more 'DESKTOP-TEST: workspace_state ' "$seen" || return 1
		now=$(value workspace_state)
		[ "$now" = "$1" ] && return 0
		i=$((i + 1))
		[ "$i" -lt 5 ] || break
		sleep 1
	done
	echo "$now"
	return 1
}

case_workspaces_dynamic() {
	# Dynamic workspaces (M5.2i): with no window and workspaces.dynamic
	# on, one workspace is left. A window adds an empty one after it, and
	# Super+Ctrl+Right and Left show the second and the first, stopping at
	# the ends. Super+Ctrl+Shift+Right moves the window to the second and
	# follows it, so the first, empty now and not shown, closes. Closing
	# the window leaves one again. A named workspace stays when it is empty,
	# so Mail keeps the first with one empty after it. Resetting both keys
	# brings Classic's four back.
	cleared=$(count 'DESKTOP-TEST: windows 0$')
	guest 'dynamic clear'
	# Run last, after respawn's new session, there may be none to close.
	[ "$(value windows)" = 0 ] || wait_more 'DESKTOP-TEST: windows 0$' "$cleared" || fail "the test windows did not close: $(value windows)"
	left=$(count 'edel-compositor: workspaces now 1 \(dynamic\)')
	guest 'dynamic on'
	wait_more 'edel-compositor: workspaces now 1 \(dynamic\)' "$left" || fail "workspaces.dynamic did not leave one workspace"
	state_is 'shown 1 count 1 names [""]' || fail "the state file does not hold one workspace: $(value workspace_state)"
	# A window adds an empty second workspace after the first.
	added=$(count 'edel-compositor: workspaces now 2 \(dynamic\)')
	guest 'away window'
	wait_more 'edel-compositor: workspaces now 2 \(dynamic\)' "$added" || fail "a window did not add a second workspace"
	state_is 'shown 1 count 2 names ["", ""]' || fail "the state file does not hold two: $(value workspace_state)"
	# Super+Ctrl+Right shows the second; Right again stays there.
	shows=$(count 'edel-compositor: workspace 2$')
	python3 ci/qmp.py key meta_l-ctrl-right
	wait_more 'edel-compositor: workspace 2$' "$shows" || fail "Super+Ctrl+Right did not show workspace 2"
	state_is 'shown 2 count 2 names ["", ""]' || fail "Super+Ctrl+Right did not leave workspace 2 shown: $(value workspace_state)"
	python3 ci/qmp.py key meta_l-ctrl-right
	state_is 'shown 2 count 2 names ["", ""]' || fail "Super+Ctrl+Right went past the last workspace: $(value workspace_state)"
	# Super+Ctrl+Left shows the first again, where away is.
	shows=$(count 'edel-compositor: workspace 1$')
	shown_away=$(count 'DESKTOP-TEST: windows 1 away@')
	python3 ci/qmp.py key meta_l-ctrl-left
	wait_more 'edel-compositor: workspace 1$' "$shows" || fail "Super+Ctrl+Left did not show workspace 1"
	wait_more 'DESKTOP-TEST: windows 1 away@' "$shown_away" || fail "workspace 1 does not show away: $(value windows)"
	state_is 'shown 1 count 2 names ["", ""]' || fail "Super+Ctrl+Left did not leave workspace 1 shown: $(value workspace_state)"
	# Super+Ctrl+Shift+Right sends away to the second and follows it: the
	# first, empty now, closes, so away's workspace is the first of two.
	sent=$(count 'edel-compositor: window away to workspace 2$')
	python3 ci/qmp.py key meta_l-ctrl-shift-right
	wait_more 'edel-compositor: window away to workspace 2$' "$sent" || fail "Super+Ctrl+Shift+Right did not send away to workspace 2"
	# Alone on screen before and after, away may print no new windows
	# line; the state file below shows where it is.
	wait_for 'DESKTOP-TEST: windows 1 away@' || fail "the window did not follow to its workspace: $(value windows)"
	state_is 'shown 1 count 2 names ["", ""]' || fail "after the move, away's workspace is not the first of two: $(value workspace_state)"
	# Closing away leaves one workspace again.
	closed=$(count 'edel-compositor: workspaces now 1 \(dynamic\)')
	guest 'away off'
	wait_more 'edel-compositor: workspaces now 1 \(dynamic\)' "$closed" || fail "closing away did not leave one workspace"
	state_is 'shown 1 count 1 names [""]' || fail "closing away did not leave one: $(value workspace_state)"
	# A named workspace stays when empty: Mail, with one empty after it.
	named=$(count 'edel-compositor: workspaces now 2 \(dynamic\)')
	guest 'dynamic names'
	wait_more 'edel-compositor: workspaces now 2 \(dynamic\)' "$named" || fail "Mail did not keep its place with one empty workspace after it"
	state_is 'shown 1 count 2 names ["Mail", ""]' || fail "the state file does not name Mail: $(value workspace_state)"
	# Both keys reset: Classic's four workspaces, without names.
	fours=$(count 'edel-compositor: 4 workspaces$')
	guest 'dynamic default'
	wait_more 'edel-compositor: 4 workspaces$' "$fours" || fail "the preset's four workspaces did not come back"
	state_is 'shown 1 count 4 names ["", "", "", ""]' || fail "the reset did not give four unnamed workspaces: $(value workspace_state)"
	# Workspaces added here start in layout.tiling's policy, tiling since
	# the tiling case, and the floated first closed while empty: Super+Y
	# floats the first again, as the cases after this one expect.
	toggled=$(count 'edel-compositor: windows now (tiling|floating)$')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now (tiling|floating)$' "$toggled" || fail "Super+Y did not switch the first workspace's policy"
	if tr -d '\r' <"$log" | grep -aE 'edel-compositor: windows now (tiling|floating)$' | tail -n 1 | grep -q tiling; then
		toggled=$(count 'edel-compositor: windows now floating$')
		python3 ci/qmp.py key meta_l-y
		wait_more 'edel-compositor: windows now floating$' "$toggled" || fail "Super+Y did not float the first workspace again"
	fi
	echo "PASS: with workspaces.dynamic on and no window, one workspace was left; away added a second, Super+Ctrl+Right and Left showed it and stopped at both ends, Super+Ctrl+Shift+Right sent away there and followed it, so the empty first closed and away's workspace was the first of two; closing away left one; workspaces.names = [\"Mail\"] kept Mail with one empty after it; both keys' reset brought back the four unnamed workspaces"
}

case_app_workspaces() {
	# Apps on their workspace (M5.2l): workspaces.apps names the test
	# client's app id, edel-placed, for workspace 3. Its window opens there
	# while the person stays on workspace 1, so the state file's window
	# reads workspace 3 and the top level one 1. Closing it logs unmapped,
	# as a window closed while hidden does, and the rule's reset ends it.
	guest 'apps on 3'
	wait_for 'DESKTOP-TEST: ran apps on 3: 0' || fail "workspaces.apps did not run in the VM"
	opened=$(count 'edel-compositor: window placed opened on workspace 3 \(workspaces.apps\)')
	guest 'placed window'
	wait_more 'edel-compositor: window placed opened on workspace 3 \(workspaces.apps\)' "$opened" || fail "placed did not open on workspace 3 under its rule: $(value windows)"
	# The state file may lag the log by a moment, so it is read up to 5 times.
	i=0
	while :; do
		state_now || fail "the VM did not answer 'state now'"
		python3 - "$dir/state-now.toml" >"$dir/app.now" <<-'EOF' && break
			import sys, tomllib
			state = tomllib.load(open(sys.argv[1], "rb"))
			placed = [w.get("workspace") for w in state.get("windows", []) if w.get("title") == "placed"]
			print(f"placed is on workspace {placed}, the person on workspace {state.get('workspace')}")
			sys.exit(0 if placed == [3] and state.get("workspace") == 1 else 1)
		EOF
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "placed did not wait on workspace 3 while the person stayed on 1: $(cat "$dir/app.now")"
		sleep 1
	done
	closed=$(count 'edel-compositor: unmapped window placed$')
	guest 'placed off'
	wait_more 'edel-compositor: unmapped window placed$' "$closed" || fail "placed did not close from workspace 3"
	guest 'apps off'
	wait_for 'DESKTOP-TEST: ran apps off: 0' || fail "the workspaces.apps reset did not run in the VM"
	echo "PASS: workspaces.apps = { \"edel-placed\" = 3 } opened a window of that app on workspace 3 while the person stayed on workspace 1 (the state file's window reads 3, the top level one 1), closing it logged unmapped, and the reset ran"
}

# overview_fail WHY: fails the overview case with WHY, the compositor's
# last overview lines and whether it is still running.
overview_fail() {
	guest 'compositor state'
	wait_for 'DESKTOP-TEST: compositor_state ' || true
	fail "$1; the compositor's last overview lines: $(tr -d '\r' <"$log" | grep -a 'edel-compositor: overview' | tail -n 3 | tr '\n' '|'); $(value compositor_state)"
}

case_overview() {
	# The overview (M5.2j-a, laid out anew in M5.2j-b): Super+W, or a click
	# on the panel switcher's lit workspace, shows every workspace small in
	# a strip on a tray down the left (`workspaces.overview_strip`'s
	# default) and the shown workspace's windows spread out on the rest,
	# each placed as the compositor's `overview places` line says. lap, a
	# test client, opens on workspace 1: tiled, the overview changes no
	# window (the windows line is the same after it); its colour shows
	# spread on the stage and small in frame 1; dragged onto frame 2 it
	# moves there and the overview stays; a click on frame 2 shows that
	# workspace's windows on the stage and stays; frame 3 dragged onto
	# frame 1 takes its place, and back; a click on lap goes to it and
	# leaves. Kept as overview.png and overview-two.png.
	opened=$(count 'edel-compositor: mapped window lap ')
	guest 'lap window'
	wait_more 'edel-compositor: mapped window lap ' "$opened" || fail "the test client lap did not open: $(value windows)"
	# Tiled, the overview moves no window: the windows line before and
	# after it is the same.
	python3 ci/qmp.py key meta_l-y
	sleep 1
	before=$(value windows)
	shown=$(count 'edel-compositor: overview shown$')
	python3 ci/qmp.py key meta_l-w
	wait_more 'edel-compositor: overview shown$' "$shown" || overview_fail "Super+W did not show the overview"
	hidden=$(count 'edel-compositor: overview hidden$')
	python3 ci/qmp.py key esc
	wait_more 'edel-compositor: overview hidden$' "$hidden" || overview_fail "Escape did not leave the overview"
	sleep 1
	[ "$(value windows)" = "$before" ] || fail "the overview moved windows on a tiled workspace: $before, then $(value windows)"
	python3 ci/qmp.py key meta_l-y
	sleep 1
	# Open again, floating, and read where its parts lie.
	shown=$(count 'edel-compositor: overview shown$')
	python3 ci/qmp.py key meta_l-w
	wait_more 'edel-compositor: overview shown$' "$shown" || fail "Super+W did not show the overview again"
	i=0
	until places=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: overview places ' | tail -n 1) &&
		echo "$places" | grep -q ', window lap '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the overview does not say where lap is spread: $places"
		sleep 0.2
	done
	echo "$places" | grep -q 'places [^ ]* left, tray ' || fail "with no workspaces.overview_strip the strip is not on the left: $places"
	# The middle of a part named in the places line: "x y".
	middle() {
		echo "$places" | sed -n "s/.*, $1 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p" |
			awk '{ print int($1 + $3 / 2), int($2 + $4 / 2) }'
	}
	box() {
		echo "$places" | sed -n "s/.*, $1 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p"
	}
	set -- $(middle 'window lap')
	lap_x=$1 lap_y=$2
	set -- $(middle frame1)
	one_x=$1 one_y=$2
	set -- $(middle frame2)
	two_x=$1 two_y=$2
	[ -n "$lap_x" ] && [ -n "$two_x" ] || fail "the places line lacks lap or frame 2: $places"
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/overview.png"
		on_stage=$(python3 ci/qmp.py where "$dir/overview.png" $(box 'window lap') e0a030)
		in_one=$(python3 ci/qmp.py where "$dir/overview.png" $(box frame1) e0a030)
		if [ "$on_stage" != none ] && [ "$in_one" != none ]; then
			break
		fi
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "lap's colour e0a030 is not spread on the stage ($on_stage) and small in frame 1 ($in_one): $places"
		sleep 1
	done
	# The pointer resting on frame 1 shows its tooltip, the workspace's
	# name and its apps (M5.2j-b4): lap, which has no launcher file, by
	# its title.
	tipped=$(count 'edel-compositor: overview tooltip 1: lap$')
	python3 ci/qmp.py move "$one_x" "$one_y"
	wait_more 'edel-compositor: overview tooltip 1: lap$' "$tipped" ||
		fail "resting on frame 1 at $one_x,$one_y showed no tooltip \"1: lap\": $(tr -d '\r' <"$log" | grep -a 'overview tooltip' | tail -n 1)"
	python3 ci/qmp.py screendump "$dir/overview-tooltip.png"
	# lap dragged onto frame 2 moves there; the overview stays.
	hidden=$(count 'edel-compositor: overview hidden$')
	moved=$(count 'edel-compositor: window lap to workspace 2$')
	python3 ci/qmp.py drag "$lap_x" "$lap_y" "$two_x" "$two_y"
	wait_more 'edel-compositor: window lap to workspace 2$' "$moved" || fail "dragging lap from $lap_x,$lap_y onto frame 2 at $two_x,$two_y did not move it to workspace 2"
	[ "$(count 'edel-compositor: overview hidden$')" = "$hidden" ] || fail "the overview left after lap was dropped on frame 2"
	# The last places line, read again until it does or does not name lap.
	latest() {
		places=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: overview places ' | tail -n 1)
	}
	i=0
	while latest && echo "$places" | grep -q ', window lap '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "workspace 1's stage still shows lap after it moved: $places"
		sleep 0.2
	done
	# A click on frame 2 shows workspace 2 on the stage, and stays.
	shows=$(count 'edel-compositor: workspace 2$')
	python3 ci/qmp.py click "$two_x" "$two_y"
	wait_more 'edel-compositor: workspace 2$' "$shows" || fail "a click on frame 2 at $two_x,$two_y did not show workspace 2"
	[ "$(count 'edel-compositor: overview hidden$')" = "$hidden" ] || fail "a click on frame 2 left the overview"
	i=0
	until latest && echo "$places" | grep -q ', window lap '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "workspace 2's stage does not show lap: $places"
		sleep 0.2
	done
	# Frame 3 dragged onto frame 1 takes its place (M5.2j-b2), and frame 1
	# dragged onto frame 3 puts them back; the overview stays.
	set -- $(middle frame3)
	three_x=$1 three_y=$2
	[ -n "$three_x" ] || fail "the places line lacks frame 3: $places"
	moved=$(count 'edel-compositor: workspace 3 moved to 1$')
	python3 ci/qmp.py drag "$three_x" "$three_y" "$one_x" "$one_y"
	wait_more 'edel-compositor: workspace 3 moved to 1$' "$moved" || fail "dragging frame 3 from $three_x,$three_y onto frame 1 at $one_x,$one_y did not move workspace 3 to 1"
	moved=$(count 'edel-compositor: workspace 1 moved to 3$')
	python3 ci/qmp.py drag "$one_x" "$one_y" "$three_x" "$three_y"
	wait_more 'edel-compositor: workspace 1 moved to 3$' "$moved" || fail "dragging frame 1 onto frame 3 did not put the workspaces back"
	[ "$(count 'edel-compositor: overview hidden$')" = "$hidden" ] || fail "moving workspaces in the strip left the overview"
	sleep 1
	python3 ci/qmp.py screendump "$dir/overview-two.png"
	set -- $(middle 'window lap')
	lap_x=$1 lap_y=$2
	# At Lite, the tier llvmpipe runs at, the overview shows the picture
	# each window last drew and lets the apps rest (M5.2j-b4: live
	# pictures are Full's and Balanced's): lap turning 33aa66 leaves its
	# picture e0a030, and leaving shows the new colour.
	guest 'lap recolour'
	sleep 2
	python3 ci/qmp.py screendump "$dir/overview-still.png"
	[ "$(python3 ci/qmp.py where "$dir/overview-still.png" $(box 'window lap') 33aa66)" = none ] ||
		fail "at Lite the overview's picture of lap followed it to 33aa66"
	[ "$(python3 ci/qmp.py where "$dir/overview-still.png" $(box 'window lap') e0a030)" != none ] ||
		fail "at Lite the overview's picture of lap is no longer the e0a030 it last drew"
	# A click on lap goes to it and leaves.
	python3 ci/qmp.py click "$lap_x" "$lap_y"
	wait_more 'edel-compositor: overview hidden$' "$hidden" || overview_fail "a click on lap at $lap_x,$lap_y did not leave the overview"
	i=0
	until set -- $(value windows | tr ' ' '\n' | sed -n 's/^lap@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p') &&
		[ -n "${1:-}" ] && python3 ci/qmp.py screendump "$dir/overview-left.png" &&
		[ "$(python3 ci/qmp.py pixel "$dir/overview-left.png" $(($1 + $3 / 2)) $(($2 + $4 / 2)))" = 33aa66 ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "after the overview, lap does not show the 33aa66 it drew: $(value windows)"
		sleep 1
	done
	back=$(count 'edel-compositor: workspace 1$')
	python3 ci/qmp.py key meta_l-1
	wait_more 'edel-compositor: workspace 1$' "$back" || fail "Super+1 did not show workspace 1 after the overview"
	# A click on the panel switcher's lit workspace, 1, opens it too.
	set -- $(panel_places |
		sed -n 's/.*workspaces \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where its switcher lies"
	lit=$(($1 + 29))
	asked=$(count 'edel-shell-ui: overview asked for$')
	shown=$(count 'edel-compositor: overview shown$')
	python3 ci/qmp.py click "$lit" 780
	wait_more 'edel-shell-ui: overview asked for$' "$asked" || fail "a click on the switcher's lit workspace at $lit,780 did not ask for the overview"
	wait_more 'edel-compositor: overview shown$' "$shown" || fail "the compositor did not show the overview the switcher asked for"
	hidden=$(count 'edel-compositor: overview hidden$')
	python3 ci/qmp.py key esc
	wait_more 'edel-compositor: overview hidden$' "$hidden" || overview_fail "Escape did not leave the overview"
	# Typing in the overview searches (M5.2j-b3): foot and Return start
	# foot and leave; Super+Q closes it again.
	sleep 1
	shown=$(count 'edel-compositor: overview shown$')
	python3 ci/qmp.py key meta_l-w
	wait_more 'edel-compositor: overview shown$' "$shown" ||
		overview_fail "Super+W did not show the overview for the search"
	started=$(count 'edel-compositor: overview started foot$')
	mapped=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py type 'foot'
	wait_for 'edel-compositor: overview search foot: [0-9]+ windows, [1-9][0-9]* apps$' ||
		fail "typing foot in the overview found no app"
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: overview started foot$' "$started" || fail "Return in the overview's search did not start foot"
	wait_more 'edel-compositor: mapped window foot' "$mapped" || fail "foot did not open from the overview's search"
	# As in the keyboard case, foot has its shell up before Super+Q.
	sleep 2
	unmapped=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	if ! wait_more 'edel-compositor: unmapped window foot' "$unmapped"; then
		# Which window had the keyboard: the toplevels list stars it.
		guest 'toplevels'
		wait_for 'DESKTOP-TEST: toplevels ' || true
		overview_fail "Super+Q did not close the foot the search started: windows $(value windows); toplevels, the focused starred: $(value toplevels)"
	fi
	closed=$(count 'edel-compositor: unmapped window lap$')
	guest 'lap off'
	wait_more 'edel-compositor: unmapped window lap$' "$closed" || fail "lap did not close"
	echo "PASS: tiled, the overview moved no window; Super+W laid the strip down the left with lap spread on the stage and small in frame 1; lap dragged onto frame 2 moved there with the overview open; a click on frame 2 showed workspace 2 and stayed; frame 3 dragged onto frame 1 moved there and back; resting on frame 1 showed its tooltip; at Lite lap's picture stayed e0a030 while it drew 33aa66; a click on lap left to it; a click on the switcher's lit workspace at $lit,780 opened the overview and Escape left it; typing foot in the overview found it and Return started it"
}

# launcher_place NAME: where the launcher's part NAME lies on the screen, as
# "X Y WIDTH HEIGHT", from shell-ui's last "launcher places" line, which
# gives the card's left edge and each part's place on the card; the card
# stands 8 px over Classic's panel, 40 px high.
launcher_place() {
	tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher places at ' | tail -n 1 | tr ',' '\n' |
		sed -n -e 's/.*launcher places at \([0-9]*\)$/at \1/p' -e 's/^ card \([0-9]*\)x\([0-9]*\)$/card \1 \2/p' \
			-e "s/^ $1 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\)\$/part \1 \2 \3 \4/p" |
		awk '$1 == "at" { left = $2 } $1 == "card" { w = $2; h = $3; top = 800 - 40 - 8 - h; if (want == "card") print left, top, w, h }
			$1 == "part" { print left + $2, top + $3, $4, $5; exit }' want="$1"
}

# search_line NAME WANT: takes screenshots into $dir/NAME.png, one a
# second for up to 10 s, until the open launcher's search line, for 120 px
# from 260 px into it across its middle 20 rows, is WANT, uniform (empty
# there) or varied (words reach it); prints the last answer and fails if
# never.
search_line() {
	read -r x y w h <<-EOF
		$(launcher_place search)
	EOF
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/$1.png"
		seen=$(python3 ci/qmp.py uniform "$dir/$1.png" $((x + 260)) $((y + h / 2 - 10)) 120 20)
		case "$seen" in "$2"*) break ;; esac
		i=$((i + 1))
		[ "$i" -lt 10 ] || break
		sleep 1
	done
	echo "$seen"
	case "$seen" in "$2"*) true ;; *) false ;; esac
}

case_language() {
	# Translations (M5.24a): region.language = "xx", a made-up language
	# the test feature ships a catalogue for, is followed by shell-ui,
	# which reads its words in it without starting again (M6.17); the
	# launcher's "Search apps, files and settings" becomes a line long enough to reach 260 px
	# into the search line, where English leaves it empty. Unset, English is
	# back. Kept
	# as language-xx.png and language-en.png.
	for language in en xx en; do
		if [ "$language" = xx ]; then
			followed=$(count 'edel-shell-ui: follows the settings: the language is now xx')
			guest 'language xx'
			wait_more 'edel-shell-ui: follows the settings: the language is now xx' "$followed" ||
				fail "setting region.language=xx was not followed by shell-ui"
			wait_for 'edel-shell-ui: words in xx, 1 translated' || fail "shell-ui did not read xx's one word"
			want=varied
		elif [ "$(count 'edel-shell-ui: words in xx')" -gt 0 ]; then
			followed=$(count 'edel-shell-ui: follows the settings: the language is now English')
			guest 'language default'
			wait_more 'edel-shell-ui: follows the settings: the language is now English' "$followed" ||
				fail "unsetting region.language was not followed by shell-ui"
			want=uniform
		else
			want=uniform
		fi
		sleep 2
		shown=$(count 'edel-shell-ui: launcher shown')
		python3 ci/qmp.py key meta_l
		wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher in $language"
		seen=$(search_line "language-$language" "$want") ||
			fail "in $language the launcher's search line past 260 px is $seen, not $want"
		hidden=$(count 'edel-shell-ui: launcher hidden')
		python3 ci/qmp.py key esc
		wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher in $language"
	done
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Translations (M5.24a): language-xx.png and language-en.png are in the edel-desktop-test artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: region.language = \"xx\" was followed by shell-ui, which read xx's one word, and the launcher drew it past 260 px into its search line, where English leaves the search line empty; unset, English came back"
}

case_menu_shapes() {
	# The app menu's other shapes (M8.110e), with enough apps for pages:
	# each opens in the middle of the screen with its pages along the top,
	# shows a page clicked, and closes at a click beside it; Large dims
	# what is behind it while it is open.
	guest 'many apps'
	bare=$(shot shapes-bare 1270 300 '!000001')
	for shape in centred large; do
		case "$shape" in centred) want="270, card 740x632" ;; large) want="134, card 1011x677" ;; esac
		guest "menu shape $shape"
		wait_for "DESKTOP-TEST: menu_shape $shape" || fail "layout.app_menu=$shape was not set"
		shown=$(count 'edel-shell-ui: launcher shown')
		hidden=$(count 'edel-shell-ui: launcher hidden')
		python3 ci/qmp.py key meta_l
		wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the $shape app menu"
		line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher places at' | tail -n 1 | sed 's/.*places at //')
		[ "${line%%, search *}" = "$want" ] || fail "the $shape app menu opened at ${line%%, search *}, not at $want"
		sleep 1
		python3 ci/qmp.py screendump "$dir/menu-$shape.png"
		if [ "$shape" = large ]; then
			shot menu-dimmed 1270 300 "!$bare" >/dev/null || fail "1270,300 is still #$bare behind the large app menu: nothing dimmed it"
		else
			shot menu-beside 1270 300 "$bare" >/dev/null || fail "1270,300 is not #$bare beside the centred app menu"
		fi
		# Down goes to the pages, Right shows the next, every app.
		pages=$(count 'edel-shell-ui: launcher page all')
		python3 ci/qmp.py key down
		python3 ci/qmp.py key right
		wait_more 'edel-shell-ui: launcher page all' "$pages" || fail "Down and Right in the $shape app menu did not show every app"
		python3 ci/qmp.py click 1270 300
		wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "a click beside the $shape app menu did not close it"
	done
	shot menu-undimmed 1270 300 "$bare" >/dev/null || fail "1270,300 is not #$bare again after the large app menu closed"
	guest 'menu shape default'
	guest 'many apps off'
	echo "PASS: layout.app_menu gave the app menu centred over the panel and large in the middle of the screen (menu-centred.png, menu-large.png), the arrows turned the pages along their top, Large alone dimmed what was behind it, and a click beside each closed it"
}

case_menu_files() {
	# The person's files in the app menu (M8.110d): the ones changed last
	# under the favourites with the new app first, and found by name.
	guest 'many apps'
	guest 'menu files'
	wait_for 'DESKTOP-TEST: menu_files there' || fail "ci's files for the app menu were not made"
	hidden=$(count 'edel-shell-ui: launcher hidden')
	read=$(count 'edel-shell-ui: launcher read [1-9]')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher read [1-9]' "$read" || fail "the app menu did not read ci's files"
	sleep 1
	python3 ci/qmp.py screendump "$dir/menu-files.png"
	a11y_tree
	printf '%s' "$tree" | grep -q 'Budget 2027.ods, Documents, today' || fail "the app menu does not list the newest file as a screen reader reads it"
	printf '%s' "$tree" | grep -q 'Zz New, new' || fail "the app installed lately is not marked as new"
	python3 ci/qmp.py type 'budg'
	sleep 1
	python3 ci/qmp.py screendump "$dir/menu-files-found.png"
	a11y_tree
	printf '%s' "$tree" | grep -q 'Budget old.ods, House, ' || fail "typing budg did not find the file in a folder of Documents"
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the app menu"
	guest 'menu files gone'
	guest 'many apps off'
	echo "PASS: the app menu listed the file changed last and the app installed last (menu-files.png), and typing found files by name in folders too (menu-files-found.png)"
}

case_menu_folders() {
	# Folders of apps (M8.110f): made by dropping a favourite on another,
	# named, an app dragged out to the desktop, and the folder to the
	# panel, from where it opens alone. Then a file's right click menu.
	guest 'many apps'
	guest 'menu favourites'
	guest 'menu files'
	sleep 2
	middle() { launcher_place "$1" | awk '{ print $1 + int($3 / 2), $2 + int($4 / 2) }'; }
	icon() { launcher_place "$1" | awk '{ print $1 + int($3 / 2), $2 + int($4 * 2 / 5) }'; }
	shown=$(count 'edel-shell-ui: launcher places')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher places' "$shown" || fail "Super did not open the app menu"
	sleep 1
	one=$(icon 'app Zz Test 01')
	two=$(icon 'app Zz Test 02')
	[ -n "$one" ] && [ -n "$two" ] || fail "the favourites of ci's file are not in the app menu"
	# shellcheck disable=SC2086 # two numbers each
	python3 ci/qmp.py carry $one $two
	wait_for 'edel-shell-ui: favourites [^,]*: zz-test-02, zz-test-01, settings' || fail "an app dropped on another did not make a folder"
	sleep 1
	# The folder has taken the first app's place.
	# shellcheck disable=SC2086
	python3 ci/qmp.py click $one
	wait_for 'edel-shell-ui: launcher folder .* open' || fail "a click did not open the folder"
	python3 ci/qmp.py key f2
	python3 ci/qmp.py type 'tests'
	python3 ci/qmp.py key ret
	wait_for 'edel-shell-ui: favourites tests: zz-test-02, zz-test-01, settings' || fail "F2, a name and Return did not name the folder"
	sleep 1
	python3 ci/qmp.py screendump "$dir/menu-folder.png"
	a11y_tree
	printf '%s' "$tree" | grep -q 'Zz Test 02' || fail "a screen reader does not find the apps in the folder"
	inside=$(icon 'inside Zz Test 01')
	# shellcheck disable=SC2086
	python3 ci/qmp.py carry $inside 1150 450
	wait_for 'edel-shell-ui: desktop files places .*Zz Test 01' || fail "an app dragged out of the folder is not on the desktop"
	python3 ci/qmp.py key esc
	python3 ci/qmp.py key esc
	sleep 1
	shown=$(count 'edel-shell-ui: launcher places')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher places' "$shown" || fail "Super did not open the app menu again"
	sleep 1
	cell=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places .*, apps ' | tail -n 1 | sed 's/.*, apps \([0-9]*\)+\([0-9]*\).*/\1 \2/' | awk '{ print $1 + 2 }')
	folder=$(icon 'app tests')
	# shellcheck disable=SC2086
	python3 ci/qmp.py carry $folder "$cell" 780
	wait_for 'edel-shell-ui: pinned apps (.*, )?tests: zz-test-02, zz-test-01' || fail "the folder dragged to the panel is not on it"
	python3 ci/qmp.py key esc
	python3 ci/qmp.py key esc
	sleep 1
	python3 ci/qmp.py click $((cell + 18)) 780
	wait_for 'edel-shell-ui: app folder shown' || fail "a click on the folder on the panel did not open it"
	sleep 1
	python3 ci/qmp.py screendump "$dir/menu-folder-panel.png"
	python3 ci/qmp.py key esc
	wait_for 'edel-shell-ui: app folder hidden' || fail "Escape did not close the folder on the panel"
	shown=$(count 'edel-shell-ui: launcher places')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher places .*app Budget old.ods' 0 || fail "the app menu does not list ci's files"
	wait_more 'edel-shell-ui: launcher places' "$shown" || fail "Super did not open the app menu a third time"
	sleep 1
	file=$(middle 'app Budget old.ods')
	# shellcheck disable=SC2086
	python3 ci/qmp.py rightclick $file
	wait_for 'edel-shell-ui: file menu shown' || fail "a right click on a file in the app menu gave no menu"
	sleep 1
	python3 ci/qmp.py screendump "$dir/menu-file.png"
	python3 ci/qmp.py key up
	python3 ci/qmp.py key ret
	wait_for 'edel-shell-ui: desktop files places .*Budget old.ods' || fail "Add to desktop in the file's menu did not put it there"
	guest 'menu favourites gone'
	guest 'menu files gone'
	guest 'many apps off'
	echo "PASS: a favourite dropped on another made a folder, which was named (menu-folder.png), gave an app to the desktop, went to the panel and opened there (menu-folder-panel.png); a file's own menu put it on the desktop (menu-file.png)"
}

case_search_bar() {
	# The search bar (M8.110c): Super+S opens one line in the middle of
	# the screen, typing grows it, Return starts the best match and closes
	# it, and Escape and the same keys close it too.
	shown=$(count 'edel-shell-ui: search bar shown')
	hidden=$(count 'edel-shell-ui: search bar hidden')
	bar() { tr -d '\r' <"$log" | grep -a 'edel-shell-ui: search bar places' | tail -n 1 | sed 's/.*places at //; s/, search .*//'; }
	python3 ci/qmp.py key meta_l-s
	wait_more 'edel-shell-ui: search bar shown' "$shown" || fail "Super+S did not open the search bar"
	[ "$(bar)" = "320, card 640x64" ] || fail "the search bar opened at $(bar), not one line in the middle"
	sleep 1
	python3 ci/qmp.py screendump "$dir/search-bar.png"
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py type foot
	wait_for 'edel-shell-ui: search bar places .* app Terminal ' || fail "typing foot did not find the terminal in the search bar"
	[ "$(bar)" != "320, card 640x64" ] || fail "the search bar did not grow with what it found"
	sleep 1
	python3 ci/qmp.py screendump "$dir/search-bar-found.png"
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Return in the search bar did not open foot"
	wait_more 'edel-shell-ui: search bar hidden' "$hidden" || fail "the search bar did not close when foot started"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot after the search bar"
	# A switch and a sum are found too (M8.110b), and a row of Settings
	# opens the page it is on.
	python3 ci/qmp.py key meta_l-s
	sleep 1
	python3 ci/qmp.py type "dark"
	wait_for 'edel-shell-ui: search bar places .* app Dark style ' || fail "typing dark did not find the Dark style switch"
	python3 ci/qmp.py key ctrl-backspace
	python3 ci/qmp.py type "5 miles in km"
	wait_for 'edel-shell-ui: search bar places .* app 8.05 km ' || fail "5 miles in km was not answered"
	python3 ci/qmp.py screendump "$dir/search-bar-sum.png"
	python3 ci/qmp.py key ret
	wait_for 'edel-shell-ui: launcher copied an answer' || fail "Return did not copy the sum's answer"
	python3 ci/qmp.py key meta_l-s
	sleep 1
	python3 ci/qmp.py type "title bars"
	wait_for 'edel-shell-ui: search bar places .* app Title bars ' || fail "typing title bars did not find the setting"
	opened=$(count 'edel-compositor: mapped window Settings')
	python3 ci/qmp.py key ret
	wait_for 'edel-shell-ui: launched Settings [(]edel-settings --page layout.title_bars[)]' || fail "Return did not open the setting"
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open from the search bar"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings after the search bar"
	for keys in esc meta_l-s; do
		shown=$(count 'edel-shell-ui: search bar shown')
		hidden=$(count 'edel-shell-ui: search bar hidden')
		python3 ci/qmp.py key meta_l-s
		wait_more 'edel-shell-ui: search bar shown' "$shown" || fail "Super+S did not open the search bar again"
		python3 ci/qmp.py key "$keys"
		wait_more 'edel-shell-ui: search bar hidden' "$hidden" || fail "$keys did not close the search bar"
	done
	echo "PASS: Super+S opened the search bar as one line in the middle, it grew with what it found, Return started foot, copied a sum and opened a setting, and Escape and Super+S closed it"
}

case_launcher() {
	# The launcher (M5.3b, M8.110): Super, tapped alone, opens it over
	# the menu button, 8 px from the screen's side and the panel, in the
	# panel's colour; 188,748 lies in its bottom margin, below its foot, and
	# is the background before. The screen beside it stays as it was. Typed
	# and listing an app, a screen reader (M6.9) finds it in AT-SPI as a
	# frame named Launcher with a list item for each app listed.
	background=$(token background)
	panel=$(token panel)
	shot launcher 188 748 "$background" >/dev/null || fail "188,748 is not the background before the launcher opens"
	bare=$(shot launcher-bare 1100 100 '!000001')
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super, tapped alone, did not open the launcher"
	shot launcher 188 748 "$panel" >/dev/null || fail "the launcher is not drawn at 188,748 in the panel's colour"
	shot launcher 1100 100 "$bare" >/dev/null || fail "1100,100 is not #$bare with the launcher open: the screen beside it changed"
	place=$(launcher_place card)
	case "$place" in "8 "*) ;; *) fail "the launcher lies at ${place:-nowhere}, not 8 px from the screen's left side" ;; esac
	apps=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher shown' | tail -n 1 | sed 's/.*shown, //')
	# Typed, foot is the best match, and Return starts it.
	opened=$(count 'edel-compositor: mapped window foot')
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py type foot
	# A screen reader (M6.9): the launcher with foot listed is a frame
	# named Launcher, its list items are the apps listed. The walk runs
	# before Return, while the launcher is open.
	a11y_tree
	echo "$tree" | grep -qx '2 frame: Launcher' ||
		fail "AT-SPI does not hold a window named Launcher while it is open; it holds: $(echo "$tree" | tr '\n' ';')"
	listed=$(echo "$tree" | grep -c '^3 list item: ')
	[ "$listed" -ge 1 ] || fail "AT-SPI holds the launcher with no list item for the typed foot; it holds: $(echo "$tree" | tr '\n' ';')"
	first=$(echo "$tree" | sed -n 's/^3 list item: //p' | head -n 3 | tr '\n' ',' | sed 's/,$//')
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "typing foot and Return did not open foot"
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "the launcher did not close when foot started"
	tr -d '\r' <"$log" 2>/dev/null | grep -aq 'edel-shell-ui: launched Terminal (foot)' || fail "the launcher did not start foot's own command"
	# The busy pointer (M8.52c): shell-ui said foot was starting, and its
	# window ended the wait.
	tr -d '\r' <"$log" | grep -aq 'edel-compositor: app foot starting' || fail "the compositor was not told foot was starting"
	wait_for 'edel-compositor: app foot started in [0-9]+ ms' || fail "foot's window did not end the busy pointer"
	started=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: app foot started in \([0-9]*\) ms.*/\1/p' | tail -n 1)
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot, which should have had the keyboard"
	# Opened again with foot typed, Shift+F10 (as the Menu key or a
	# right click on its row, M8.53c) closes the launcher and opens foot's
	# own menu, as a right click on its panel cell does; Escape closes
	# that menu. Opened a third time, Escape closes the launcher.
	shown=$(count 'edel-shell-ui: launcher shown')
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher a second time"
	python3 ci/qmp.py type foot
	menus=$(count 'edel-shell-ui: app menu rows')
	gone=$(count 'edel-shell-ui: app windows hidden')
	# The machine then has two graphics chips (M8.39b): a laptop's Intel
	# one, which the desktop draws on, and an RTX. No CI machine has
	# them, so the service lays two cards over /sys/class/drm.
	guest 'two chips'
	wait_for 'DESKTOP-TEST: two_chips on' || fail "the service laid no second graphics chip over /sys/class/drm"
	python3 ci/qmp.py key shift-f10
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Shift+F10 on foot's row did not close the launcher"
	wait_more 'edel-shell-ui: app menu rows' "$menus" || fail "Shift+F10 on foot's row in the launcher opened no app menu"
	rows=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app menu rows' | tail -n 1 | sed 's/.*app menu rows //')
	echo "$rows" | grep -q 'App settings' || fail "foot's menu from the launcher has no App settings row: $rows"
	# Its row for the strong chip, chosen with the arrows, starts foot
	# with Mesa's switch in its environment. Kept as two-chips.png.
	row=$(echo "$rows" | tr '|' '\n' | grep -nx 'Open on NVIDIA graphics' | cut -d: -f1)
	[ -n "$row" ] || fail "foot's menu offers no NVIDIA graphics on a machine with two chips: $rows"
	i=1
	while [ "$i" -lt "$row" ]; do
		python3 ci/qmp.py key down
		i=$((i + 1))
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/two-chips.png"
	opened=$(count 'edel-compositor: mapped window foot')
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Open on NVIDIA graphics did not open foot"
	guest 'foot chip'
	wait_for 'DESKTOP-TEST: foot_chip DRI_PRIME=1' || fail "foot opened on NVIDIA graphics has no DRI_PRIME=1: $(value foot_chip)"
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close the foot opened on NVIDIA graphics"
	# With one chip again the row is gone, and Escape closes the menu.
	guest 'two chips off'
	wait_for 'DESKTOP-TEST: two_chips off' || fail "the service did not take the second graphics chip away"
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher after foot's menu"
	python3 ci/qmp.py type foot
	menus=$(count 'edel-shell-ui: app menu rows')
	gone=$(count 'edel-shell-ui: app windows hidden')
	python3 ci/qmp.py key shift-f10
	wait_more 'edel-shell-ui: app menu rows' "$menus" || fail "Shift+F10 on foot's row opened no app menu the second time"
	one=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app menu rows' | tail -n 1 | sed 's/.*app menu rows //')
	case "$one" in *graphics*) fail "foot's menu offers another graphics chip on a machine with one: $one" ;; esac
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: app windows hidden' "$gone" || fail "Escape did not close foot's menu opened from the launcher"
	shown=$(count 'edel-shell-ui: launcher shown')
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher a third time"
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher"
	shot launcher 188 748 "$background" >/dev/null || fail "188,748 is not the background after the launcher closed"
	guest 'shell rss'
	wait_for 'DESKTOP-TEST: shell_ui_rss_now_mib [0-9]' || fail "the service did not read shell-ui's memory"
	# A click on the menu button opens it too, and with twenty apps more,
	# named Zz Test, its groups are pages at the side (M8.110): a click on
	# Tools shows that page. Its top right corner dragged 100 px out makes
	# it that much larger, and it opens so the next time.
	guest 'many apps'
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py click 24 780
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "a click on the menu button did not open the launcher with twenty more apps"
	sleep 1
	python3 ci/qmp.py screendump "$dir/launcher-pages.png"
	read -r x y w h <<-EOF
		$(launcher_place 'page tools')
	EOF
	[ -n "$h" ] || fail "the launcher has no page for Tools with twenty more apps"
	pages=$(count 'edel-shell-ui: launcher page tools')
	python3 ci/qmp.py click $((x + w / 2)) $((y + h / 2))
	wait_more 'edel-shell-ui: launcher page tools' "$pages" || fail "a click on Tools did not show its page"
	read -r x y w h <<-EOF
		$(launcher_place card)
	EOF
	sized=$(count 'edel-shell-ui: launcher sized')
	python3 ci/qmp.py drag $((x + w - 8)) $((y + 8)) $((x + w + 92)) $((y - 42))
	wait_more 'edel-shell-ui: launcher sized' "$sized" || fail "the launcher's top right corner could not be dragged"
	python3 ci/qmp.py screendump "$dir/launcher-larger.png"
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher after its corner was dragged"
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher after it was made larger"
	larger=$(launcher_place card)
	[ "${larger#8 }" = "$((y - 50)) $((w + 100)) $((h + 50))" ] ||
		fail "the launcher opens at $larger after its corner went 100 px right and 50 px up, not at 8 $((y - 50)) $((w + 100)) $((h + 50))"
	# A list longer than the launcher scrolls (M8.73): End chooses the
	# twentieth, out of sight before, and Return starts it.
	python3 ci/qmp.py type 'zz test'
	python3 ci/qmp.py key end
	sleep 1
	python3 ci/qmp.py screendump "$dir/launcher-end.png"
	launched=$(count 'edel-shell-ui: launched Zz Test 20')
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: launched Zz Test 20' "$launched" ||
		fail "End and Return in a list of twenty did not start the twentieth app: the launcher does not scroll"
	guest 'many apps off'
	echo "PASS: Super opened the launcher in the panel's colour with $apps at $place, the screen beside it as it was, a screen reader found it as a window named Launcher with $listed list items ($first) while foot was typed, typing foot and Return started foot (the pointer busy for $started ms until its window mapped) and closed it, Super+Q closed foot, Shift+F10 on foot's row opened foot's own menu ($rows), whose Open on NVIDIA graphics, there with two graphics chips only, started foot with DRI_PRIME=1 (two-chips.png), and Escape closed it again; a click on the menu button opened it too, Tools showed its page (launcher-pages.png), and its corner dragged made it larger, as it then opened, at $larger (launcher-larger.png); shell-ui then held $(value shell_ui_own_now_mib) MiB of its own, $(value shell_ui_shared_now_kib) kB of it shared buffers, $(value shell_ui_rss_now_mib) MiB resident"
}

case_app_permissions() {
	# What each app may use (M6.14a): ci sets Test A's camera to Never and
	# its files to Only files you pick with edel settings set, the line
	# Settings' Apps page writes; shell-ui lays them onto the portals'
	# permission store and Test A's Flatpak override file at the files'
	# change, flatpak permission-show lists the camera's no and the file
	# holds !home; the reset takes both out again, so the portal asks.
	camera=$(count 'edel-shell-ui: app permission camera no for org.edel.TestA')
	files=$(count 'edel-shell-ui: app files ask for org.edel.TestA')
	asked=$(count 'DESKTOP-TEST: app_permissions_set ')
	guest 'app permissions on'
	wait_more 'DESKTOP-TEST: app_permissions_set ' "$asked" || fail "the service did not set Test A's permissions"
	[ "$(value app_permissions_set)" = 0 ] || fail "edel settings set as ci refused apps.camera and apps.files"
	wait_more 'edel-shell-ui: app permission camera no for org.edel.TestA' "$camera" 30 ||
		fail "shell-ui did not set Test A's camera to no in the permission store within 30 s of the settings change"
	wait_more 'edel-shell-ui: app files ask for org.edel.TestA' "$files" 30 ||
		fail "shell-ui did not write Test A's override file within 30 s of the settings change"
	asked=$(count 'DESKTOP-TEST: app_permissions ')
	guest 'app permissions show'
	wait_more 'DESKTOP-TEST: app_permissions ' "$asked" || fail "the service did not show Test A's permissions"
	store=$(value app_permissions)
	override=$(value app_override)
	echo "$store" | grep -q 'devices.*camera.*org.edel.TestA.*no' ||
		fail "flatpak permission-show did not list Test A's camera as no: $store"
	echo "$override" | grep -q 'filesystems=.*!home' ||
		fail "Test A's override file has no !home: $override"
	# Test A's own page in Settings (`--app`), its camera Never and its
	# files Only files you pick (settings-app.png).
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings app'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 ||
		fail "Settings did not open on Test A's page: $(value windows)"
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: settings_app_log ')
		guest 'settings app log'
		wait_more 'DESKTOP-TEST: settings_app_log ' "$seen" 10 || true
		value settings_app_log | grep -q 'edel-settings: app org.edel.TestA shown' && break
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings never showed Test A's page: $(value settings_app_log)"
		sleep 1
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/settings-app.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	back=$(count 'edel-shell-ui: app permission camera for org.edel.TestA back to asking')
	allowed=$(count 'edel-shell-ui: app files allow for org.edel.TestA')
	asked=$(count 'DESKTOP-TEST: app_permissions_reset ')
	guest 'app permissions off'
	wait_more 'DESKTOP-TEST: app_permissions_reset ' "$asked" || fail "the service did not reset Test A's permissions"
	wait_more 'edel-shell-ui: app permission camera for org.edel.TestA back to asking' "$back" 30 ||
		fail "shell-ui did not take Test A's camera entry out after the reset"
	wait_more 'edel-shell-ui: app files allow for org.edel.TestA' "$allowed" 30 ||
		fail "shell-ui did not give Test A its files back after the reset"
	asked=$(count 'DESKTOP-TEST: app_permissions ')
	guest 'app permissions show'
	wait_more 'DESKTOP-TEST: app_permissions ' "$asked" || fail "the service did not show Test A's permissions again"
	after=$(value app_permissions)
	if echo "$after" | grep -q 'camera.*org.edel.TestA'; then
		fail "Test A's camera entry is still in the permission store after the reset: $after"
	fi
	echo "PASS: Test A's camera set to never and its files to ask as ci reached the permission store ($store) and its override file ($override), and Settings opened on Test A's page (settings-app.png); the reset took the entry out ($after) and gave its files back"
}

# in_use_failed WHY: fails the in-use case with WHY and what pw-dump sees,
# with gst-launch-1.0's and the recording's output.
in_use_failed() {
	asked=$(count 'DESKTOP-TEST: in_use_graph ')
	guest 'in use graph'
	wait_more 'DESKTOP-TEST: in_use_graph ' "$asked" 10 || true
	fail "$1; pw-dump: $(value in_use_graph); $(value in_use_logs)"
}

# in_use_place NAME: the X Y W H of shell-ui's last `in use sign` place (on
# the screen), the W H of the card (card), or the X Y W H of NAME (such as
# stop:gst-launch-1.0) in its last `in use card places`, from the card's
# corner.
in_use_place() {
	if [ "$1" = sign ]; then
		place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: in use sign \([0-9]*+[0-9]*+[0-9]*x[0-9]*\).*/\1/p' | tail -n 1)
	elif [ "$1" = card ]; then
		place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: in use card places ' | tail -n 1 |
			sed -n 's/.*places card \([0-9]*x[0-9]*\).*/\1/p')
	else
		place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: in use card places ' | tail -n 1 |
			sed -n "s/.*$1 \([0-9]*+[0-9]*+[0-9]*x[0-9]*\).*/\1/p")
	fi
	[ -n "$place" ] || return 1
	echo "$place" | tr '+x' '  '
}

case_in_use() {
	# What each app may use, while it uses it (M6.14b): pw-cli makes a fake
	# camera and a fake microphone; gst-launch-1.0 watching the camera
	# brings shell-ui's amber sign beside the status area (in-use.png), a
	# click on it opens the card naming the app (in-use-card.png), and its
	# Stop cuts the app off: the sign goes and the use is in ci's record.
	# Test A, recording the microphone from inside its sandbox, through
	# PipeWire (pw-record) and through PulseAudio (parecord), is named by
	# its Flatpak id; set to Never (apps.microphone), WirePlumber hides the
	# microphones from it and the sign never shows it again. Settings' page
	# for Test A then lists its use under Recent use (settings-app-recent.png).
	asked=$(count 'DESKTOP-TEST: in_use_fakes ')
	guest 'in use fakes'
	wait_more 'DESKTOP-TEST: in_use_fakes ' "$asked" || fail "the service did not make the fake camera and microphone"
	fakes=$(value in_use_fakes)
	case "$fakes" in '0 0'*) ;; *) fail "pw-cli could not make the fake camera and microphone: $fakes" ;; esac
	shown=$(count 'edel-shell-ui: in use: .*camera')
	guest 'in use camera'
	wait_more 'edel-shell-ui: in use: .*camera' "$shown" 30 ||
		in_use_failed "shell-ui did not show the camera in use within 30 s of gst-launch-1.0 watching it"
	line=$(tr -d '\r' <"$log" | grep -a -E 'edel-shell-ui: in use: .*camera' | tail -n 1)
	echo "$line" | grep -q 'gst-launch-1.0 camera' || fail "shell-ui did not name gst-launch-1.0 as the camera's app: $line"
	wait_for 'edel-shell-ui: in use sign [0-9]' 10 || fail "shell-ui did not log where the in-use sign is"
	sleep 1
	place=$(in_use_place sign) || fail "no place for the in-use sign"
	set -- $place
	sx=$1 sy=$2 sw=$3 sh=$4
	python3 ci/qmp.py screendump "$dir/in-use.png"
	amber=$(token in_use)
	sign=$(python3 ci/qmp.py pixel "$dir/in-use.png" $((sx + 3)) $((sy + sh / 2)))
	near "$sign" "$(printf '%d' "0x$(echo "$amber" | cut -c1-2)")" "$(printf '%d' "0x$(echo "$amber" | cut -c3-4)")" "$(printf '%d' "0x$(echo "$amber" | cut -c5-6)")" ||
		fail "the in-use sign at $sx,$sy ${sw}x$sh is $sign, not the token in_use $amber (in-use.png)"
	opened=$(count 'edel-shell-ui: in use card places ')
	python3 ci/qmp.py click $((sx + sw / 2)) $((sy + sh / 2))
	wait_more 'edel-shell-ui: in use card places ' "$opened" 10 || fail "a click on the in-use sign did not open its card"
	place=$(in_use_place stop:gst-launch-1.0) ||
		fail "the in-use card has no Stop for gst-launch-1.0: $(tr -d '\r' <"$log" | grep -a 'in use card places' | tail -n 1)"
	card=$(in_use_place card) || fail "shell-ui did not say how big the in-use card is"
	# The places are the card's own; the card is centred in its surface,
	# which adds its shadow's room, at the place the state file gives.
	i=0
	until value layers | grep -q 'edel-in-use@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no in-use card surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-in-use@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-in-use@//; s/[,x]/ /g') $card
	cx=$(($1 + ($3 - $5) / 2)) cy=$(($2 + ($4 - $6) / 2))
	set -- $place
	sleep 1
	python3 ci/qmp.py screendump "$dir/in-use-card.png"
	stopped=$(count 'edel-shell-ui: in use stopped gst-launch-1.0, exit 0')
	recorded=$(count 'edel-shell-ui: in use recorded gst-launch-1.0 camera')
	python3 ci/qmp.py click $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	wait_more 'edel-shell-ui: in use stopped gst-launch-1.0, exit 0' "$stopped" 10 || fail "Stop did not cut gst-launch-1.0 off (pw-cli destroy)"
	wait_more 'edel-shell-ui: in use recorded gst-launch-1.0 camera' "$recorded" 15 ||
		in_use_failed "the camera's use did not end within 15 s of Stop"
	# The microphone, from inside Test A's sandbox.
	shown=$(count 'edel-shell-ui: in use: .*org.edel.TestA microphone')
	guest 'in use mic'
	wait_more 'edel-shell-ui: in use: .*org.edel.TestA microphone' "$shown" 60 ||
		in_use_failed "shell-ui did not show Test A using the microphone within 60 s of pw-record in its sandbox"
	recorded=$(count 'edel-shell-ui: in use recorded org.edel.TestA microphone')
	asked=$(count 'DESKTOP-TEST: in_use_mic_stopped ')
	guest 'in use mic stop'
	wait_more 'DESKTOP-TEST: in_use_mic_stopped ' "$asked" || fail "the service did not stop Test A's recording"
	wait_more 'edel-shell-ui: in use recorded org.edel.TestA microphone' "$recorded" 15 ||
		in_use_failed "Test A's use of the microphone did not end within 15 s of its recording stopping"
	# The same through PulseAudio's socket, as an app built on libpulse.
	shown=$(count 'edel-shell-ui: in use: .*org.edel.TestA microphone')
	guest 'in use mic pulse'
	wait_more 'edel-shell-ui: in use: .*org.edel.TestA microphone' "$shown" 60 ||
		in_use_failed "shell-ui did not show Test A using the microphone within 60 s of parecord in its sandbox"
	recorded=$(count 'edel-shell-ui: in use recorded org.edel.TestA microphone')
	asked=$(count 'DESKTOP-TEST: in_use_mic_stopped ')
	guest 'in use mic stop'
	wait_more 'DESKTOP-TEST: in_use_mic_stopped ' "$asked" || fail "the service did not stop Test A's PulseAudio recording"
	wait_more 'edel-shell-ui: in use recorded org.edel.TestA microphone' "$recorded" 15 ||
		in_use_failed "Test A's use of the microphone through PulseAudio did not end within 15 s of its recording stopping"
	# Never: WirePlumber hides the microphones from Test A.
	stored=$(count 'edel-shell-ui: app permission microphone no for org.edel.TestA')
	asked=$(count 'DESKTOP-TEST: in_use_mic_never ')
	guest 'in use mic never'
	wait_more 'DESKTOP-TEST: in_use_mic_never ' "$asked" || fail "the service did not set Test A's microphone"
	[ "$(value in_use_mic_never)" = 0 ] || fail "edel settings set as ci refused apps.microphone"
	wait_more 'edel-shell-ui: app permission microphone no for org.edel.TestA' "$stored" 30 ||
		fail "shell-ui did not set Test A's microphone to no in the permission store within 30 s"
	shown=$(count 'edel-shell-ui: in use: .*org.edel.TestA')
	guest 'in use mic'
	sleep 15
	[ "$(count 'edel-shell-ui: in use: .*org.edel.TestA')" -le "$shown" ] ||
		in_use_failed "Test A was shown using the microphone while apps.microphone says never"
	asked=$(count 'DESKTOP-TEST: in_use_mic_stopped ')
	guest 'in use mic stop'
	wait_more 'DESKTOP-TEST: in_use_mic_stopped ' "$asked" || true
	refused=$(value in_use_mic_stopped)
	shown=$(count 'edel-shell-ui: in use: .*org.edel.TestA')
	guest 'in use mic pulse'
	sleep 15
	[ "$(count 'edel-shell-ui: in use: .*org.edel.TestA')" -le "$shown" ] ||
		in_use_failed "Test A was shown using the microphone through PulseAudio while apps.microphone says never"
	asked=$(count 'DESKTOP-TEST: in_use_mic_stopped ')
	guest 'in use mic stop'
	wait_more 'DESKTOP-TEST: in_use_mic_stopped ' "$asked" || true
	refused="$refused; through PulseAudio: $(value in_use_mic_stopped)"
	# The record, and Test A's page in Settings.
	asked=$(count 'DESKTOP-TEST: in_use_record ')
	guest 'in use record'
	wait_more 'DESKTOP-TEST: in_use_record ' "$asked" || fail "the service did not show ci's record of use"
	record=$(value in_use_record)
	echo "$record" | grep -q ' camera gst-launch-1.0' || fail "ci's record of use has no camera line for gst-launch-1.0: $record"
	echo "$record" | grep -q ' microphone org.edel.TestA' || fail "ci's record of use has no microphone line for Test A: $record"
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings app'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on Test A's page: $(value windows)"
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: settings_app_log ')
		guest 'settings app log'
		wait_more 'DESKTOP-TEST: settings_app_log ' "$seen" 10 || true
		value settings_app_log | grep -q 'edel-settings: app org.edel.TestA recent use [1-9]' && break
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings' page for Test A listed no recent use: $(value settings_app_log)"
		sleep 1
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/settings-app-recent.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	asked=$(count 'DESKTOP-TEST: in_use_off ')
	guest 'in use off'
	wait_more 'DESKTOP-TEST: in_use_off ' "$asked" || fail "the service did not take the fakes away"
	echo "PASS: gst-launch-1.0 watching a fake camera showed the in-use sign in in_use's amber ($sign at $sx,$sy, in-use.png), its card's Stop cut it off and the use was recorded (in-use-card.png); Test A recording in its sandbox through PipeWire and PulseAudio was named by its Flatpak id, and set to never it was not shown again ($refused); ci's record: $record; Settings listed Test A's recent use (settings-app-recent.png)"
}

# location_ask: Test A asks the Location portal from its sandbox and holds
# the place 8 s; prints its answer line.
location_ask() {
	asked=$(count 'DESKTOP-TEST: location_answer ')
	guest 'location ask'
	wait_more 'DESKTOP-TEST: location_answer ' "$asked" 60 || fail "Test A did not answer within 60 s of asking for its location"
	value location_answer
}

# location_others: how many of three other programs' calls the portal answers.
location_others() {
	asked_others=$(count 'DESKTOP-TEST: location_others ')
	guest 'location others'
	wait_more 'DESKTOP-TEST: location_others ' "$asked_others" 40 || fail "the service did not call the portal"
	value location_others
}

# location_choice CHOICE: sets Test A's apps.location as ci and waits for
# shell-ui to write VALUES into the permission store.
location_choice() {
	stored=$(count "edel-shell-ui: app permission location $2 for org.edel.TestA")
	asked=$(count 'DESKTOP-TEST: location_choice ')
	guest "location $1"
	wait_more 'DESKTOP-TEST: location_choice ' "$asked" || fail "the service did not set Test A's location"
	[ "$(value location_choice)" = 0 ] || fail "edel settings set as ci refused apps.location $1"
	wait_more "edel-shell-ui: app permission location $2 for org.edel.TestA" "$stored" 30 ||
		fail "shell-ui did not write Test A's location as $2 into the permission store within 30 s"
}

case_location() {
	# Location (M6.14c): the machine's city, picked once as root, is what
	# GeoClue's static source tells Test A through the location portal
	# while apps.location allows it, with the in-use sign up while Test A
	# holds it (location.png) and no GeoClue socket on the network, as the
	# online lookup is off; set to never Test A gets nothing; with the
	# person's Location off it gets nothing though allowed; and quick
	# settings' Location tile turns the switch off and on.
	asked=$(count 'DESKTOP-TEST: location_place ')
	guest 'location place'
	wait_more 'DESKTOP-TEST: location_place ' "$asked" 30 || fail "the service did not pick the city"
	place=$(value location_place)
	case "$place" in '0 '*41.333333\;69.300000\;*) ;; *) fail "edel settings set location.place=Asia/Tashkent and apply did not write Tashkent to /etc/geolocation: $place" ;; esac
	# With no choice made, the person is asked, and a question nobody has
	# answered yet holds up nobody else: other programs still reach the
	# portal, and when Test A leaves, its question leaves with it, kept as
	# no answer (packages/xdg-desktop-portal, and portal.rs's asker_gone).
	asked=$(count 'edel-shell-ui: access asked for org.edel.TestA')
	ended=$(count 'edel-shell-ui: access cancelled for org.edel.TestA')
	guest 'location question'
	wait_more 'edel-shell-ui: access asked for org.edel.TestA' "$asked" 30 ||
		fail "Test A's wish for the location asked the person nothing within 30 s"
	others=$(location_others)
	[ "$others" = 3 ] || fail "while Test A's question was open, the portal answered $others of 3 other calls"
	left=$(count 'DESKTOP-TEST: location_leave ')
	guest 'location leave'
	wait_more 'edel-shell-ui: access cancelled for org.edel.TestA' "$ended" 20 ||
		fail "Test A left and its question stayed"
	wait_more 'DESKTOP-TEST: location_leave ' "$left" 20 || fail "the service did not read the permission store"
	left=$(value location_leave)
	[ "${left% }" = 0 ] || fail "a question nobody answered was kept as an answer, or Test A could not be closed: $left"
	others=$(location_others)
	[ "$others" = 3 ] || fail "after Test A left, the portal answered $others of 3 calls"
	location_choice allow 'EXACT 0'
	shown=$(count 'edel-shell-ui: in use: .*org.edel.TestA location')
	asked=$(count 'DESKTOP-TEST: location_answer ')
	guest 'location ask'
	wait_more 'edel-shell-ui: in use: .*org.edel.TestA location' "$shown" 30 ||
		fail "shell-ui did not show Test A holding the location within 30 s: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: .*location' | tail -n 5)"
	wait_for 'edel-shell-ui: in use sign [0-9]' 10 || fail "shell-ui did not log where the in-use sign is"
	sleep 1
	python3 ci/qmp.py screendump "$dir/location.png"
	place=$(in_use_place sign) || fail "no place for the in-use sign"
	set -- $place
	amber=$(token in_use)
	sign=$(python3 ci/qmp.py pixel "$dir/location.png" $(($1 + 3)) $(($2 + $4 / 2)))
	near "$sign" "$(printf '%d' "0x$(echo "$amber" | cut -c1-2)")" "$(printf '%d' "0x$(echo "$amber" | cut -c3-4)")" "$(printf '%d' "0x$(echo "$amber" | cut -c5-6)")" ||
		fail "the in-use sign at $1,$2 is $sign, not the token in_use $amber (location.png)"
	asked_sockets=$(count 'DESKTOP-TEST: location_sockets ')
	guest 'location sockets'
	wait_more 'DESKTOP-TEST: location_sockets ' "$asked_sockets" 40 || fail "the service did not list GeoClue's sockets"
	sockets=$(value location_sockets)
	case "$sockets" in '0 '*) ;; *) fail "GeoClue holds network sockets, or does not run, while the lookup is off: $sockets" ;; esac
	case "$sockets" in *60-edel-online*) fail "the online lookup's file is there while location.online is off: $sockets" ;; esac
	wait_more 'DESKTOP-TEST: location_answer ' "$asked" 60 || fail "Test A did not answer within 60 s of asking for its location"
	answer=$(value location_answer)
	case "$answer" in 'location 41.3333 69.3000 '*) ;; *) fail "Test A was not told Tashkent's place: $answer" ;; esac
	# The sign follows GeoClue's InUse (with shell-ui as its agent), not
	# shell-ui's fallback for a GeoClue that never says it is in use.
	if tr -d '\r' <"$log" 2>/dev/null | grep -aq 'GeoClue does not say the place is in use\|GeoClue did not take the shell as its agent'; then
		fail "GeoClue did not count Test A's place as in use: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: GeoClue' | tail -n 2)"
	fi
	# Never: the portal gives Test A nothing.
	location_choice never 'NONE 0'
	never=$(location_ask)
	case "$never" in 'location failed '*) ;; *) fail "Test A set to never was answered: $never" ;; esac
	# Location off: nothing though allowed.
	location_choice allow 'EXACT 0'
	told=$(count 'edel-shell-ui: location off told to the portal')
	asked=$(count 'DESKTOP-TEST: location_off ')
	guest 'location off'
	wait_more 'DESKTOP-TEST: location_off ' "$asked" || fail "the service did not turn Location off"
	wait_more 'edel-shell-ui: location off told to the portal' "$told" 30 || fail "shell-ui did not tell the portal Location is off within 30 s"
	off=$(location_ask)
	case "$off" in 'location failed create'*) ;; *) fail "Test A was answered while Location is off: $off" ;; esac
	# Quick settings' Location tile: on, then off, then on again.
	set -- $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.*status \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where its status area lies"
	pill_x=$(($1 + $2 / 2))
	shown=$(count 'edel-shell-ui: quick settings shown')
	python3 ci/qmp.py click "$pill_x" 780
	wait_more 'edel-shell-ui: quick settings shown' "$shown" || fail "a click on the status area did not open quick settings"
	i=0
	until value layers | grep -q 'edel-quick@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no quick settings surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-quick@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-quick@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*quick places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where the card's parts lie: $line"
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	set -- $(echo "$line" | sed -n 's/.* location \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "quick settings has no Location tile: $line"
	lx=$(($1 + cx + $3 / 2)) ly=$(($2 + cy + $4 / 2))
	python3 ci/qmp.py screendump "$dir/location-tile-off.png"
	for state in on off on; do
		said=$(count "edel-shell-ui: location $state\$")
		told=$(count "edel-shell-ui: location $state told to the portal")
		python3 ci/qmp.py click "$lx" "$ly"
		wait_more "edel-shell-ui: location $state\$" "$said" 10 || fail "a click on the Location tile at $lx,$ly did not turn Location $state"
		wait_more "edel-shell-ui: location $state told to the portal" "$told" 30 || fail "shell-ui did not tell the portal Location is $state"
	done
	python3 ci/qmp.py screendump "$dir/location-tile-on.png"
	python3 ci/qmp.py key esc
	# The file chooser from a sandbox (M8.61): every portal shell-ui does not
	# answer is xdg-desktop-portal-gtk's (`default=gtk`), so Test A's
	# OpenFile maps GTK's chooser, titled as asked (file-chooser.png), and
	# Escape closes it, which xdg-desktop-portal-gtk answers 2 (ended
	# another way; its Cancel button would answer 1): no file either way.
	mapped=$(count 'edel-compositor: mapped window Open a file ')
	asked=$(count 'DESKTOP-TEST: open_file_started ')
	guest 'open file'
	wait_more 'DESKTOP-TEST: open_file_started ' "$asked" 20 || fail "the service did not start Test A's file chooser"
	wait_more 'edel-compositor: mapped window Open a file ' "$mapped" 60 ||
		fail "the file chooser Test A asked the portal for did not show within 60 s"
	sleep 2
	python3 ci/qmp.py screendump "$dir/file-chooser.png"
	python3 ci/qmp.py key esc
	# wait_more counts with i, so the tries have their own counter.
	tries=0
	while :; do
		asked=$(count 'DESKTOP-TEST: open_file ')
		guest 'open file log'
		wait_more 'DESKTOP-TEST: open_file ' "$asked" 20 || fail "the service did not read Test A's file chooser answer"
		value open_file | grep -qE 'open file answered [12]' && break
		tries=$((tries + 1))
		[ "$tries" -lt 10 ] || fail "Escape did not close the file chooser: $(value open_file)"
		sleep 1
	done
	# Kept awake (M8.61): with power.screen_off_minutes at 1, Test A asks
	# the Inhibit portal to keep the screen on for 75 s, so shell-ui asks
	# for no idle step: the screens are still on 70 s later, past the
	# minute that would turn them off; once it lets go, shell-ui says so.
	guest 'screen off soon'
	wait_for 'DESKTOP-TEST: ran screen off soon: 0' 20 || fail "the service did not set power.screen_off_minutes to 1"
	held=$(count 'edel-shell-ui: kept awake for org.edel.TestA')
	freed=$(count 'edel-shell-ui: no longer kept awake for org.edel.TestA')
	guest 'keep awake'
	wait_more 'edel-shell-ui: kept awake for org.edel.TestA' "$held" 30 ||
		fail "shell-ui did not hold the screen on for Test A's Inhibit request within 30 s"
	sleep 70
	n=$(count 'DESKTOP-TEST: screens ')
	guest 'screens'
	wait_more 'DESKTOP-TEST: screens ' "$n" 20 || fail "the service did not read the screens"
	line=$(value screens)
	case "$line" in
	*off=false*) ;;
	*) fail "the screens went off while Test A held them on ($line)" ;;
	esac
	wait_more 'edel-shell-ui: no longer kept awake for org.edel.TestA' "$freed" 30 ||
		fail "shell-ui did not let go when Test A ended its Inhibit request"
	asked=$(count 'DESKTOP-TEST: keep_awake ')
	guest 'keep awake log'
	wait_more 'DESKTOP-TEST: keep_awake ' "$asked" 20 || fail "the service did not read Test A's output"
	{ value keep_awake | grep -q 'keep awake held' && value keep_awake | grep -q 'keep awake let go'; } ||
		fail "Test A did not hold and let go of the screen: $(value keep_awake)"
	guest 'screen off reset'
	wait_for 'DESKTOP-TEST: ran screen off reset: 0' 20 || fail "the service did not reset power.screen_off_minutes"
	python3 ci/qmp.py key shift
	asked=$(count 'DESKTOP-TEST: location_reset ')
	guest 'location reset'
	wait_more 'DESKTOP-TEST: location_reset ' "$asked" 30 || fail "the service did not reset the location keys"
	echo "PASS: Test A's open question held up no other program and left with it, kept as no answer; Test A was told Tashkent ($answer) with the sign up (location.png) and GeoClue on no network ($sockets); never gave '$never', Location off gave '$off', and the quick settings tile turned it on, off and on (location-tile-off.png, location-tile-on.png); Test A's file chooser showed (file-chooser.png) and Escape closed it with no file, and its Inhibit request kept the screens on 70 s past a one-minute screen off until it let go"
}

case_default_apps() {
	# The default apps (M6.2): the image build installed the test app
	# org.edel.TestA from a repository made with no network into the data
	# partition's Flatpak installation, which the launcher reads through
	# its exports. Typed in the launcher, Return starts it in Flatpak's
	# sandbox, and its window maps; Super+Q closes it.
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher"
	opened=$(count 'edel-compositor: mapped window test-a')
	python3 ci/qmp.py type test
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: launched Test A' 0 || fail "the launcher did not list the default app Test A, from the data partition's installation"
	launched=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launched Test A' | tail -n 1 | sed 's/.*launched //')
	case $launched in
	*flatpak*) ;;
	*) fail "Test A was started as $launched, not through flatpak run" ;;
	esac
	if ! wait_more 'edel-compositor: mapped window test-a' "$opened" 60; then
		guest 'default app check'
		wait_for 'DESKTOP-TEST: default_app_run ' 30
		fail "Test A did not map a window within 60 s of starting; as ci the installation lists $(value default_app_list) and flatpak run said: $(value default_app_run)"
	fi
	python3 ci/qmp.py screendump "$dir/default-apps.png"
	closed=$(count 'edel-compositor: unmapped window test-a')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window test-a' "$closed" || fail "Super+Q did not close Test A"
	# What runs once an app has been up (M6.2a): Flatpak's session helper
	# and the document portal start with it, on D-Bus, so this is reported
	# and never failed.
	asked=$(count 'DESKTOP-TEST: background ')
	guest 'background'
	wait_more 'DESKTOP-TEST: background ' "$asked" || fail "the service did not list the background processes"
	after_app=$(value background)
	# Cold start (M6.2a): the page cache dropped first, so Test A's app and
	# its runtime are read from the disk; the service times its window and
	# measures the app's own memory (PSS).
	asked=$(count 'DESKTOP-TEST: caches_dropped')
	guest 'drop caches'
	wait_more 'DESKTOP-TEST: caches_dropped' "$asked" || fail "the service did not drop the page cache"
	asked=$(count 'DESKTOP-TEST: app_start cold ')
	guest 'app start cold'
	wait_more 'DESKTOP-TEST: app_start cold ' "$asked" 60 || fail "the service did not time Test A's cold start in 60 s"
	cold=$(value 'app_start cold')
	cold_ms=$(echo "$cold" | cut -d' ' -f1)
	[ "$cold_ms" != timeout ] || fail "Test A's cold start mapped no window in 30 s: $cold"
	closed=$(count 'edel-compositor: unmapped window test-a-cold')
	asked=$(count 'DESKTOP-TEST: app_stopped cold')
	guest 'app stop cold'
	wait_more 'DESKTOP-TEST: app_stopped cold' "$asked" || fail "the service did not stop Test A after its cold start"
	wait_more 'edel-compositor: unmapped window test-a-cold' "$closed" || fail "Test A's cold window did not close"
	# Warm start (M6.2a): again with the page cache as it is, and the
	# window kept open while it is photographed.
	asked=$(count 'DESKTOP-TEST: app_start warm ')
	guest 'app start warm'
	wait_more 'DESKTOP-TEST: app_start warm ' "$asked" 60 || fail "the service did not time Test A's warm start in 60 s"
	warm=$(value 'app_start warm')
	warm_ms=$(echo "$warm" | cut -d' ' -f1)
	pss_kib=$(echo "$warm" | cut -d' ' -f2)
	[ "$warm_ms" != timeout ] || fail "Test A's warm start mapped no window in 30 s: $warm"
	[ "${pss_kib:-0}" -gt 0 ] || fail "the service found no process of Test A to measure: $warm"
	python3 ci/qmp.py screendump "$dir/flatpak-warm.png"
	closed=$(count 'edel-compositor: unmapped window test-a-warm')
	asked=$(count 'DESKTOP-TEST: app_stopped warm')
	guest 'app stop warm'
	wait_more 'DESKTOP-TEST: app_stopped warm' "$asked" || fail "the service did not stop Test A after its warm start"
	wait_more 'edel-compositor: unmapped window test-a-warm' "$closed" || fail "Test A's warm window did not close"
	# The budgets (M6.2a): the two starts in ms, and Test A's memory in MiB.
	cold_budget=$(budget flatpak_cold_ms)
	warm_budget=$(budget flatpak_warm_ms)
	pss_budget=$(budget flatpak_app_pss_mib)
	[ "$cold_ms" -le "$cold_budget" ] || fail "Test A's cold start took $cold_ms ms, over the budget of $cold_budget ms"
	[ "$warm_ms" -le "$warm_budget" ] || fail "Test A's warm start took $warm_ms ms, over the budget of $warm_budget ms"
	pss_mib=$(awk -v k="$pss_kib" 'BEGIN { printf "%.1f", k / 1024 }')
	awk -v m="$pss_mib" -v b="$pss_budget" 'BEGIN { exit !(m + 0 <= b + 0) }' ||
		fail "Test A's own memory is $pss_mib MiB (PSS), over the budget of $pss_budget MiB"
	# The settings portal (M6.2a): its second ReadAll, which an app meets
	# once it runs, must answer the appearance settings and within budget.
	asked=$(count 'DESKTOP-TEST: portal_readall ')
	guest 'portal readall'
	wait_more 'DESKTOP-TEST: portal_readall ' "$asked" || fail "the service did not call the settings portal's ReadAll"
	readall=$(value portal_readall)
	readall_first=$(echo "$readall" | cut -d' ' -f1)
	readall_ms=$(echo "$readall" | cut -d' ' -f2)
	reply=$(echo "$readall" | cut -d' ' -f3-)
	case $reply in
	*org.freedesktop.appearance*) ;;
	*) fail "the settings portal's ReadAll did not answer org.freedesktop.appearance: $reply" ;;
	esac
	readall_budget=$(budget portal_readall_ms)
	[ "$readall_ms" -le "$readall_budget" ] ||
		fail "the settings portal answered ReadAll in $readall_ms ms, over $readall_budget ms"
	# The font caches (M6.2a): the image bakes them, Flatpak must not find
	# a stale /var/cache/fontconfig, and ci's own fontconfig builds none.
	asked=$(count 'DESKTOP-TEST: font_cache ')
	guest 'font cache'
	wait_more 'DESKTOP-TEST: font_cache ' "$asked" || fail "the service did not check the font caches"
	fonts=$(value font_cache)
	baked=$(echo "$fonts" | cut -d' ' -f1)
	varcache=$(echo "$fonts" | cut -d' ' -f2)
	own=$(echo "$fonts" | cut -d' ' -f3)
	[ "${baked:-0}" -gt 0 ] || fail "the slot carries no fonts' cache: the check said \"$fonts\""
	own_dirs=$(echo "$fonts" | cut -d' ' -f4-)
	[ "$varcache" != var-cache ] ||
		fail "/var/cache/fontconfig exists, for $own_dirs, so Flatpak would hand apps that stale cache instead of the slot's"
	[ "${own:-0}" = 0 ] || fail "ci's fontconfig built $own caches of its own, for $own_dirs, so the slot's cache was stale for those folders"
	# What it saves (M6.2a): the same fonts listed five times with the
	# baked cache and five times with none, as each app's first start did
	# before. Reported, and the cache must win: a cache that saves nothing
	# is not worth its size.
	asked=$(count 'DESKTOP-TEST: font_cost ')
	guest 'font cost'
	wait_more 'DESKTOP-TEST: font_cost ' "$asked" 60 || fail "the service did not time fc-list"
	cost=$(value font_cost)
	with_cache=$(echo "$cost" | cut -d' ' -f1)
	without_cache=$(echo "$cost" | cut -d' ' -f2)
	built=$(echo "$cost" | cut -d' ' -f3)
	[ "${built:-0}" -gt 0 ] || fail "fc-list with an empty cache folder built no cache, so the comparison measured nothing: $cost"
	[ "$with_cache" -lt "$without_cache" ] ||
		fail "listing the fonts five times took $with_cache ms with the baked cache and $without_cache ms without, so the cache saves nothing"
	echo "PASS: the launcher listed Test A from the default apps on the data partition, started it as $launched, and its window mapped and closed; cold start ${cold_ms} ms (budget $cold_budget ms), warm ${warm_ms} ms (budget $warm_budget ms), Test A's own memory ${pss_mib} MiB (budget $pss_budget MiB), ReadAll ${readall_first} ms then ${readall_ms} ms (budget $readall_budget ms), ${baked} baked font caches and none built by ci, fonts listed five times in ${with_cache} ms with them against ${without_cache} ms without (each app's first start before); after the first app ran: $after_app"
}

case_quick() {
	# Quick settings (M5.9a). The status area is a pill in the panel,
	# shell-ui says where (`panel places`); a click on it opens the card
	# above it, 8 px from the screen's side and the panel, in the panel's
	# colour: 1000,745 lies in its bottom padding and is the background
	# before. The VM has a network but no Wi-Fi adapter and no Bluetooth, so
	# its card holds the Do not disturb and Dark style tiles, the volume and
	# Settings; shell-ui
	# logs where each lies (`quick places`), in logical pixels from the
	# card's corner, which the layers line (the card and its shadow's room)
	# places on screen. Kept as quick.png.
	background=$(token background)
	panel=$(token panel)
	fill=$(token window)
	pill() {
		tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 |
			sed -n 's/.*status \([0-9]*\)+\([0-9]*\).*/\1 \2/p'
	}
	# The sound card comes up a little after the desktop.
	i=0
	while [ -z "$(sink_volume)" ]; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "wpctl status lists no sink in use after 60 s: $(value sound_status)"
		sleep 3
	done
	guest 'volume 20'
	i=0
	while [ "$(sink_volume)" != 0.20 ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "the sink is at $(sink_volume), not 0.20, after wpctl set-volume"
		sleep 1
	done
	set -- $(pill)
	[ -n "${1:-}" ] || fail "shell-ui did not say where its status area lies: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	pill_x=$(($1 + $2 / 2))
	shot quick 1000 745 "$background" >/dev/null || fail "1000,745 is not the background before quick settings open"
	# A click on the pill opens the card.
	shown=$(count 'edel-shell-ui: quick settings shown')
	python3 ci/qmp.py click "$pill_x" 780
	wait_more 'edel-shell-ui: quick settings shown' "$shown" || fail "a click on the status area at $pill_x,780 did not open quick settings"
	shot quick 1000 745 "$panel" >/dev/null || fail "the card is not drawn at 1000,745 in the panel's colour"
	i=0
	until value layers | grep -q 'edel-quick@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no quick settings surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-quick@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-quick@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*quick places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where the card's parts lie: $line"
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	[ "$1" = 352 ] || fail "the card is $1 px wide, not 352"
	set -- $(echo "$line" | sed -n 's/.*track \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the card has no volume track: $line"
	tx=$(($1 + cx)) ty=$(($2 + cy + $4 / 2)) tw=$3
	# 20 percent: the fill (the tokens' window colour, white on the light
	# scheme) three twentieths of the way along the track, clear of the
	# speaker at its left end, and the track's own colour near its end.
	shot quick $((tx + tw * 3 / 20)) "$ty" "$fill" >/dev/null || fail "the slider at $((tx + tw * 3 / 20)),$ty is not filled at 20 percent"
	shot quick $((tx + tw - 14)) "$ty" "!$fill" >/dev/null || fail "the slider at $((tx + tw - 14)),$ty is still filled near its end"
	# A drag from three tenths of the track to half of it.
	python3 ci/qmp.py drag $((tx + tw * 3 / 10)) "$ty" $((tx + tw / 2)) "$ty"
	i=0
	until awk -v v="$(sink_volume)" 'BEGIN { exit !(v >= 0.45 && v <= 0.55) }'; do
		i=$((i + 1))
		[ "$i" -lt 15 ] || fail "after dragging the slider to half, wpctl status shows the sink at $(sink_volume), not about 0.50"
		sleep 1
	done
	volume=$(sink_volume)
	shot quick $((tx + tw * 2 / 5)) "$ty" "$fill" >/dev/null || fail "after the drag the slider at $((tx + tw * 2 / 5)),$ty is not filled"
	# A second click on the pill closes the card, and it opens again.
	hidden=$(count 'edel-shell-ui: quick settings hidden')
	python3 ci/qmp.py click "$pill_x" 780
	wait_more 'edel-shell-ui: quick settings hidden' "$hidden" || fail "a second click on the status area did not close quick settings"
	# It fades out as it faded in (M8.52e), said once a session.
	wait_for 'edel-compositor: popup edel-quick closes over [0-9]+ ms' || fail "quick settings did not fade out as it closed"
	shot quick 1000 745 "$background" >/dev/null || fail "1000,745 is not the background after the card closed"
	shown=$(count 'edel-shell-ui: quick settings shown')
	python3 ci/qmp.py click "$pill_x" 780
	wait_more 'edel-shell-ui: quick settings shown' "$shown" || fail "the status area did not open quick settings again"
	# The Dark style tile: a click on its left part writes appearance.mode
	# to ci's file and the compositor takes the dark colours.
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*dark_style \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the card has no Dark style tile: $line"
	dx=$(($1 + cx + 24)) dy=$(($2 + cy + $4 / 2))
	said=$(count 'edel-compositor: colour scheme dark')
	python3 ci/qmp.py click "$dx" "$dy"
	wait_more 'edel-compositor: colour scheme dark' "$said" || fail "a click on Dark style at $dx,$dy did not turn the colour scheme dark"
	guest 'settings file'
	i=0
	until value settings_file | grep -q 'mode = "dark"'; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "ci's settings file does not hold appearance.mode = \"dark\": $(value settings_file)"
		guest 'settings file'
		sleep 1
	done
	# Back to light, as the person's file without the key; shell-ui follows
	# each scheme, and the open card opens again in it (M6.17).
	said=$(count 'edel-compositor: colour scheme light')
	followed=$(count 'edel-shell-ui: follows the settings: the colour scheme is now light')
	shown=$(count 'edel-shell-ui: quick settings shown')
	guest 'scheme mine default'
	wait_more 'edel-compositor: colour scheme light' "$said" || fail "taking appearance.mode out of ci's file did not bring the light scheme back"
	wait_more 'edel-shell-ui: follows the settings: the colour scheme is now light' "$followed" || fail "shell-ui did not follow the light scheme"
	wait_more 'edel-shell-ui: quick settings shown' "$shown" || fail "quick settings, open, did not open again in the light scheme"
	shot quick 640 790 "$panel" >/dev/null || fail "the panel at 640,790 is not the light scheme's #$panel"
	# The pointer resting on the Settings button, a gear alone, shows its
	# tooltip after 600 ms (M8.50); closing the card takes it away.
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*settings \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the card has no Settings button: $line"
	gx=$(($1 + cx + $3 / 2)) gy=$(($2 + cy + $4 / 2))
	tip=$(count 'edel-shell-ui: tooltip shown, Settings$')
	python3 ci/qmp.py move "$gx" "$gy"
	wait_more 'edel-shell-ui: tooltip shown, Settings$' "$tip" || fail "resting on the Settings button at $gx,$gy showed no tooltip: $(tr -d '\r' <"$log" | grep -a 'tooltip' | tail -n 1)"
	python3 ci/qmp.py screendump "$dir/quick-tooltip.png"
	gone=$(count 'edel-shell-ui: tooltip hidden')
	# Power, the footer's round button at the right, opens its list above
	# the footer (M5.9a): a click on the button, never on a row. The list
	# has Restart and Shut down, and Escape closes it before the card.
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*power \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the card has no Power button: $line"
	pwx=$(($1 + cx + $3 / 2)) pwy=$(($2 + cy + $4 / 2))
	listed=$(count 'edel-shell-ui: quick settings power list shown')
	python3 ci/qmp.py click "$pwx" "$pwy"
	wait_more 'edel-shell-ui: quick settings power list shown' "$listed" || fail "a click on Power at $pwx,$pwy did not open its list: $(tr -d '\r' <"$log" | grep -a 'quick' | tail -n 1)"
	i=0
	until tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1 | grep -q ' shutdown [0-9]*+'; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the power list shows no Shut down row: $(tr -d '\r' <"$log" | grep -a 'quick places' | tail -n 1)"
		sleep 0.2
	done
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	echo "$line" | grep -q ' restart [0-9]*+[0-9]*+[0-9]*x[0-9]*' || fail "the power list shows no Restart row: $line"
	python3 ci/qmp.py screendump "$dir/quick-power.png"
	powerhidden=$(count 'edel-shell-ui: quick settings power list hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: quick settings power list hidden' "$powerhidden" || fail "Escape did not close the power list first"
	# Escape closes the card, drawn in the light scheme's panel colour.
	shot quick 1000 745 "$panel" >/dev/null || fail "the card is not drawn at 1000,745 in the light scheme's panel colour"
	hidden=$(count 'edel-shell-ui: quick settings hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: quick settings hidden' "$hidden" || fail "Escape did not close quick settings"
	wait_more 'edel-shell-ui: tooltip hidden' "$gone" || fail "the Settings button's tooltip stayed after the card closed"
	shot quick 1000 745 "$background" >/dev/null || fail "1000,745 is not the background after Escape"
	echo "PASS: a click on the status area opened quick settings in the panel's colour, a drag on the volume slider took the sink from 0.20 to $volume as wpctl status shows, a second click on the pill closed the card, a click on Dark style wrote appearance.mode to ci's file and the compositor took the dark colours, the card stayed open in each scheme as shell-ui followed it, resting on the Settings button showed its tooltip, a click on Power opened its list with Restart and Shut down (quick-power.png) and Escape closed the list, and Escape closed the card and its tooltip"
}

case_notify() {
	# Notifications (M5.9b). An app sends a notification as ci on the
	# session bus (gdbus call, the one tool every image has for it), and
	# shell-ui shows a banner at the panel's corner, 8 px from the screen's
	# side and the panel, in the panel's colour: 1200,745 lies in its
	# padding, clear of its words and its cross, and is the background
	# before. A click on the clock opens the notification centre over it,
	# which lists the notification; Escape closes it. With
	# notifications.do_not_disturb set by `edel settings set`, a second
	# notification is listed in the centre, which the log says, and shows no
	# banner; with the key taken out again a third shows one, which goes by
	# itself after its few seconds. The layers lines (the card and its
	# shadow's room) are the regions. Kept as notify.png.
	background=$(token background)
	panel=$(token panel)
	clock() {
		tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 |
			sed -n 's/.*clock \([0-9]*\)+\([0-9]*\).*/\1 \2/p'
	}
	set -- $(clock)
	[ -n "${1:-}" ] || fail "shell-ui did not say where its clock lies: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	clock_x=$(($1 + $2 / 2))
	shot notify 1200 745 "$background" >/dev/null || fail "1200,745 is not the background before a notification"
	# The first notification: a banner in the panel's colour.
	shown=$(count 'edel-shell-ui: banner shown')
	guest 'notify one'
	wait_more 'edel-shell-ui: banner shown' "$shown" || fail "a notification sent on the session bus showed no banner: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui' | tail -n 5)"
	# Another process may write into the middle of this line on the shared
	# console ("edel-shell-ui: notification " then the compositor's own line,
	# then "1 from ci-test: Hello from CI"), so the whole line, or its two
	# halves, will do.
	tr -d '\r' <"$log" 2>/dev/null | grep -aEq 'edel-shell-ui: notification [0-9]+ from ci-test: Hello from CI' ||
		{ tr -d '\r' <"$log" 2>/dev/null | grep -aq 'edel-shell-ui: notification ' &&
			tr -d '\r' <"$log" 2>/dev/null | grep -aq 'ci-test: Hello from CI'; } ||
		fail "shell-ui did not log the notification it was sent: $(tr -d '\r' <"$log" | grep -a 'Hello from CI' | tail -n 2)"
	shot notify 1200 745 "$panel" >/dev/null || fail "the banner is not drawn at 1200,745 in the panel's colour"
	i=0
	# Listed with its size: the state file may name it before its first
	# commit gives it one, as 0x0.
	until value layers | grep -q 'edel-notification@[0-9]*,[0-9]*,[1-9]'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no notification surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-notification@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-notification@//; s/[,x]/ /g')
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: banner places' | tail -n 1)
	set -- $1 $2 $3 $4 $(echo "$line" | sed -n 's/.*banner places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${5:-}" ] || fail "shell-ui did not say how big the banner is: $line"
	[ "$5" = 360 ] || fail "the banner is $5 px wide, not 360"
	# Its surface is the card and the room for its shadow round it.
	[ "$3" -ge "$5" ] && [ "$4" -ge "$6" ] || fail "the banner's region ${3}x$4 is smaller than its card ${5}x$6: $(value layers)"
	python3 ci/qmp.py screendump "$dir/notify.png"
	# A click on the clock opens the centre over it: the banner gives way.
	shown=$(count 'edel-shell-ui: notification centre shown')
	python3 ci/qmp.py click "$clock_x" 780
	wait_more 'edel-shell-ui: notification centre shown' "$shown" || fail "a click on the clock at $clock_x,780 did not open the notification centre"
	i=0
	# Listed with its size: the state file may name it before its first
	# commit gives it one, as 0x0.
	until value layers | grep -q 'edel-centre@[0-9]*,[0-9]*,[1-9]'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no notification centre: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-centre@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-centre@//; s/[,x]/ /g')
	cw=$3 ch=$4
	shot notify 1200 745 "$panel" >/dev/null || fail "the centre is not drawn at 1200,745 in the panel's colour"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: centre places' | tail -n 1)
	echo "$line" | grep -q 'centre places card 360x[0-9]*, .*notification0 ' ||
		fail "the centre does not list the notification: $line"
	echo "$line" | grep -q 'clear ' && fail "Clear all shows with one notification in the centre: $line"
	echo "$line" | grep -q 'notification1 ' && fail "the centre lists two notifications after one was sent: $line"
	# Its surface is the card and, on Full and Balanced, the room for its
	# shadow round it; CI runs on Lite, where there is none (M5.5e).
	[ "$cw" -ge 360 ] && [ "$ch" -gt 300 ] || fail "the centre's region is only ${cw}x$ch: $(value layers)"
	python3 ci/qmp.py screendump "$dir/notify-centre.png"
	# Do not disturb: the next notification is listed and shows no banner.
	shown=$(count 'edel-shell-ui: banner shown')
	listed=$(count 'edel-shell-ui: notification [0-9]+ is listed, with no banner while do not disturb is on')
	guest 'dnd on'
	sleep 1
	guest 'notify two'
	wait_more 'edel-shell-ui: notification [0-9]+ is listed, with no banner while do not disturb is on' "$listed" ||
		fail "with do not disturb set, the second notification was not logged as listed without a banner: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui' | tail -n 5)"
	sleep 2
	[ "$(count 'edel-shell-ui: banner shown')" = "$shown" ] || fail "a banner showed while do not disturb was set"
	value layers | grep -q 'edel-notification@' && fail "a notification surface is listed while do not disturb is set: $(value layers)"
	i=0
	until tr -d '\r' <"$log" | grep -a 'edel-shell-ui: centre places' | tail -n 1 | grep -q 'notification1 '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the open centre does not list the second notification: $(tr -d '\r' <"$log" | grep -a 'centre places' | tail -n 1)"
		sleep 0.2
	done
	tr -d '\r' <"$log" | grep -a 'edel-shell-ui: centre places' | tail -n 1 | grep -q 'clear ' ||
		fail "Clear all does not show with two notifications in the centre: $(tr -d '\r' <"$log" | grep -a 'centre places' | tail -n 1)"
	# Escape closes the centre.
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the notification centre"
	shot notify 1200 745 "$background" >/dev/null || fail "1200,745 is not the background after the centre closed"
	# The key taken out, banners are back; this one goes by itself.
	guest 'dnd default'
	sleep 1
	shown=$(count 'edel-shell-ui: banner shown')
	hidden=$(count 'edel-shell-ui: banner hidden')
	guest 'notify three'
	wait_more 'edel-shell-ui: banner shown' "$shown" || fail "with do not disturb taken out again, the third notification showed no banner"
	wait_more 'edel-shell-ui: banner hidden' "$hidden" 15 || fail "the banner did not go away by itself after its few seconds"
	shot notify 1200 745 "$background" >/dev/null || fail "1200,745 is not the background after the banner went"
	# Where banners appear (M5.9j): notifications.position = "top-right"
	# puts the next banner in the screen's top right corner, "top-left" in
	# its top left, and taking the key out brings it back by the status
	# area, at the bottom right.
	places=''
	for where in top-right top-left default; do
		guest "banners $where"
		sleep 1
		shown=$(count 'edel-shell-ui: banner shown')
		hidden=$(count 'edel-shell-ui: banner hidden')
		guest 'notify three'
		wait_more 'edel-shell-ui: banner shown' "$shown" || fail "with notifications.position $where, a notification showed no banner"
		i=0
		until value layers | grep -q 'edel-notification@[0-9,]*x[1-9]'; do
			i=$((i + 1))
			[ "$i" -lt 50 ] || fail "the state file lists no notification surface with notifications.position $where: $(value layers)"
			sleep 0.2
		done
		set -- $(value layers | grep -o 'edel-notification@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-notification@//; s/[,x]/ /g')
		right=$(($1 + $3)) bottom=$(($2 + $4))
		case "$where" in
		top-right) [ "$2" -le 40 ] && [ "$right" -ge 1240 ] ;;
		top-left) [ "$2" -le 40 ] && [ "$1" -le 40 ] ;;
		default) [ "$bottom" -ge 700 ] && [ "$right" -ge 1240 ] ;;
		esac || fail "with notifications.position $where the banner lies at $1,$2 ${3}x$4: $(value layers)"
		places="$places $where $1,$2"
		wait_more 'edel-shell-ui: banner hidden' "$hidden" 15 || fail "the banner with notifications.position $where did not go away by itself"
	done
	# The notifications button (M5.9k): a panel holding it beside the
	# clock; a notification that comes while the list is closed is unread,
	# and the bell shows the accent's dot at its top right (24,12 into the
	# widget); a click opens the notifications alone, with no calendar, and
	# reads them; with notifications.badge = "count" the next one shows a
	# pill reaching past the dot, its right part at 32,12 in the accent.
	accent=$(token accent)
	guest 'panels bell'
	wait_for 'edel-shell-ui: panel places notifications [0-9]+\+34, clock [0-9]+\+[0-9]+$' ||
		fail "panels.list with the notifications button did not reach the panel: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	bell=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places notifications' | tail -n 1 | sed -n 's/.*notifications \([0-9]*\)+.*/\1/p')
	unread=$(count 'edel-shell-ui: unread notifications [1-9]')
	guest 'notify one'
	wait_more 'edel-shell-ui: unread notifications [1-9]' "$unread" || fail "a notification that came while the list was closed was not counted unread"
	shot bell-dot $((bell + 24)) 772 "$accent" >/dev/null || fail "the notifications button at $bell shows no dot in the accent at $((bell + 24)),772"
	shown=$(count 'edel-shell-ui: notification centre shown')
	read=$(count 'edel-shell-ui: unread notifications 0$')
	python3 ci/qmp.py click $((bell + 17)) 780
	wait_more 'edel-shell-ui: notification centre shown' "$shown" || fail "a click on the notifications button at $((bell + 17)),780 opened no notifications"
	wait_more 'edel-shell-ui: unread notifications 0$' "$read" || fail "opening the notifications did not read them"
	sleep 1
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: centre places' | tail -n 1)
	echo "$line" | grep -q 'prev ' && fail "the notifications button's list shows the calendar: $line"
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the notifications the button opened"
	guest 'badge count'
	wait_for 'edel-shell-ui: notifications badge count$' || fail "notifications.badge = count did not reach shell-ui"
	unread=$(count 'edel-shell-ui: unread notifications [1-9]')
	guest 'notify one'
	wait_more 'edel-shell-ui: unread notifications [1-9]' "$unread" || fail "the second notification was not counted unread"
	shot bell-count $((bell + 32)) 772 "$accent" >/dev/null || fail "with notifications.badge = count the button shows no count pill at $((bell + 32)),772"
	# The list hangs on the button wherever it lies (M5.9k): with the bell
	# at the panel's start, it opens at the screen's left, not its right.
	# The line before has the same shape, with the button at the end, so
	# the wait is for the button within the panel's first 100 px.
	guest 'panels bell start'
	wait_for 'edel-shell-ui: panel places notifications [0-9]{1,2}\+34, clock [0-9]+\+[0-9]+$' ||
		fail "panels.list with the notifications button first did not move it to the panel's start: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	start=$(tr -d '\r' <"$log" | grep -aE 'edel-shell-ui: panel places notifications [0-9]{1,2}\+' | tail -n 1 | sed -n 's/.*notifications \([0-9]*\)+.*/\1/p')
	shown=$(count 'edel-shell-ui: notification centre shown')
	python3 ci/qmp.py click $((start + 17)) 780
	wait_more 'edel-shell-ui: notification centre shown' "$shown" || fail "a click on the notifications button at $((start + 17)),780 opened no notifications"
	i=0
	until value layers | grep -q 'edel-centre@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no notifications list: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-centre@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-centre@//; s/[,x]/ /g')
	[ "$1" -le 40 ] || fail "the list of the notifications button at $start opened at $1,$2, not at the screen's left: $(value layers)"
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the list at the left"
	# Where the list opens (M5.9l): notifications.list = right makes the
	# clock's list a sheet along the screen's right side, as tall as the
	# screen leaves it (the panels keep their places), with the calendar at
	# its foot; the clock's places still name the calendar's parts.
	guest 'list right'
	wait_for 'edel-shell-ui: notifications list right$' || fail "notifications.list = right did not reach shell-ui: $(tr -d '\r' <"$log" | grep -a 'ran list right' | tail -n 1)"
	set -- $(clock)
	clock_x=$(($1 + $2 / 2))
	placed=$(count 'edel-shell-ui: notification centre placed right')
	python3 ci/qmp.py click "$clock_x" 780
	wait_more 'edel-shell-ui: notification centre placed right' "$placed" || fail "with notifications.list = right, a click on the clock at $clock_x,780 did not place the list on the right: $(tr -d '\r' <"$log" | grep -a 'centre placed' | tail -n 1)"
	i=0
	while :; do
		set -- $(value layers | grep -o 'edel-centre@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-centre@//; s/[,x]/ /g')
		[ "${4:-0}" -ge 600 ] && break
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the sheet with notifications.list = right is not tall: $(value layers)"
		sleep 0.2
	done
	right=$(($1 + $3))
	sheet_h=$4
	[ "$right" -ge 1240 ] && [ "$right" -le 1320 ] || fail "the sheet with notifications.list = right ends at $right, not at the screen's right edge: $(value layers)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: centre places' | tail -n 1)
	echo "$line" | grep -q 'prev ' && echo "$line" | grep -q 'next ' || fail "the sheet's places name no calendar: $line"
	python3 ci/qmp.py screendump "$dir/notify-right.png"
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the sheet on the right"
	# Back to the button: the list hangs by the clock again, shorter than
	# the sheet (a hung list with four notifications is about 600 px).
	guest 'list default'
	wait_for 'edel-shell-ui: notifications list button$' || fail "taking notifications.list out did not reach shell-ui"
	set -- $(clock)
	clock_x=$(($1 + $2 / 2))
	placed=$(count 'edel-shell-ui: notification centre placed button')
	python3 ci/qmp.py click "$clock_x" 780
	wait_more 'edel-shell-ui: notification centre placed button' "$placed" || fail "with notifications.list back to its default, a click on the clock did not place the list by the button"
	i=0
	while :; do
		set -- $(value layers | grep -o 'edel-centre@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-centre@//; s/[,x]/ /g')
		[ -n "${4:-}" ] && [ "$4" -gt 0 ] && break
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the hung list shows no surface: $(value layers)"
		sleep 0.2
	done
	[ "$4" -lt "$sheet_h" ] || fail "the list hung by the button is $4 px tall, not shorter than the sheet's $sheet_h: $(value layers)"
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the list hung by the button"
	ten=$(count 'edel-shell-ui: panels now bottom \(10 widgets\)')
	guest 'badge default'
	guest 'panels default'
	wait_more 'edel-shell-ui: panels now bottom \(10 widgets\)' "$ten" || fail "resetting panels.list did not bring Classic's panel back"
	# A click on a notification brings its app forward (M8.58): shell-ui
	# gets an xdg-activation token and tells the app it before the action,
	# so the test client, under another window, comes forward with it.
	shown=$(count 'edel-shell-ui: banner shown')
	mapped=$(count 'edel-compositor: mapped window notifier')
	guest 'notify window'
	wait_more 'edel-compositor: mapped window notifier' "$mapped" || fail "the notifying test client did not show"
	wait_more 'edel-shell-ui: banner shown' "$shown" || fail "the test client's notification showed no banner"
	mapped=$(count 'edel-compositor: mapped window snap')
	guest 'snap window'
	wait_more 'edel-compositor: mapped window snap' "$mapped" || fail "the window over the notifier did not show"
	sleep 1
	sent=$(count 'activation token sent')
	python3 ci/qmp.py click 1200 745
	wait_more 'activation token sent' "$sent" || fail "a click on the banner sent the app no activation token"
	logged=$(count 'DESKTOP-TEST: notifier_log ')
	# Its own counter: wait_more sets i.
	tries=0
	until value notifier_log | grep -q 'activation asked'; do
		tries=$((tries + 1))
		[ "$tries" -lt 10 ] || fail "the test client did not use the token: $(value notifier_log)"
		guest 'notify window log'
		wait_more 'DESKTOP-TEST: notifier_log ' "$logged" || fail "the service did not read the test client's log"
		logged=$(count 'DESKTOP-TEST: notifier_log ')
		sleep 0.5
	done
	value notifier_log | grep -q 'notification token;notification invoked default;activation asked' ||
		fail "the test client did not hear the token before the action: $(value notifier_log)"
	sleep 1
	guest 'toplevels'
	wait_for 'DESKTOP-TEST: toplevels .*notifier\*' ||
		fail "the click on the notification did not bring the test client forward: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: toplevels ' | tail -n 1)"
	guest 'notify window off'
	guest 'snap off'
	echo "PASS: a notification sent on the session bus showed a 360 px banner in the panel's colour, a click on the clock opened the notification centre with it listed, with do not disturb set the second one was listed without a banner, and with the key taken out the third showed a banner that went by itself; notifications.position put banners at$places; the notifications button showed the accent's dot for an unread one, opened the notifications without the calendar and read them, and with notifications.badge = count showed a count; moved to the panel's start, its list opened at the screen's left; a click on the test client's notification brought it forward with an activation token"
}

case_osd() {
	# The volume keys (M5.9c): the compositor keeps the keyboard's volume
	# up key from apps and tells shell-ui, which turns the sink in use up
	# by five percent and shows the pop-up, the slider and its button
	# above the status area, gone 1.5 s after the last key. Kept as
	# osd.png.
	before=$(sink_volume)
	[ -n "$before" ] || fail "wpctl status lists no sink in use: $(value sound_status)"
	want=$(awk -v v="$before" 'BEGIN { w = v + 0.05; if (w > 1) w = 1; printf "%.2f", w }')
	pressed=$(count 'edel-compositor: media key volume_up')
	shown=$(count 'edel-shell-ui: osd shown')
	hidden=$(count 'edel-shell-ui: osd hidden')
	python3 ci/qmp.py key volumeup
	wait_more 'edel-compositor: media key volume_up' "$pressed" || fail "the volume up key did not reach the compositor as a media key"
	wait_more 'edel-shell-ui: osd shown' "$shown" || fail "the volume up key showed no pop-up: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui' | tail -n 5)"
	i=0
	until value layers | grep -q 'edel-osd@'; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the state file lists no pop-up surface: $(value layers)"
		sleep 0.2
	done
	python3 ci/qmp.py screendump "$dir/osd.png"
	i=0
	until [ "$(sink_volume)" = "$want" ]; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "after the volume up key the sink is at $(sink_volume), not $want (it was $before)"
		sleep 1
	done
	wait_more 'edel-shell-ui: osd hidden' "$hidden" 10 || fail "the pop-up did not go by itself"
	echo "PASS: the volume up key took the sink from $before to $want as wpctl status shows, and shell-ui showed its pop-up above the status area and took it away by itself"
}

case_player() {
	# Now playing (M5.9d): a test MPRIS player plays "Night Drive" by
	# Lumen on ci's session bus; quick settings, opened from the status
	# area, reads it and shows its card, and a click on the card's play or
	# pause button reaches the player, which prints it (`mpris log`).
	# Kept as player.png. Then (M5.9i) a second player, Radio, paused, makes
	# two pages: the card shows a dot each, Edel test player's page first
	# as it plays, and a click on the second dot shows Radio's Morning
	# Walk. Kept as player-pages.png.
	guest mpris
	set -- $(panel_places |
		sed -n 's/.*status \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where its status area lies"
	pill_x=$(($1 + $2 / 2))
	sleep 2
	shown=$(count 'edel-shell-ui: quick settings shown')
	heard=$(count 'edel-shell-ui: player: Night Drive by Lumen')
	python3 ci/qmp.py click "$pill_x" 780
	wait_more 'edel-shell-ui: quick settings shown' "$shown" || fail "a click on the status area did not open quick settings"
	wait_more 'edel-shell-ui: player: Night Drive by Lumen' "$heard" ||
		fail "quick settings did not read the test player: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: player' | tail -n 3)"
	i=0
	until tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1 | grep -q ' play '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "quick settings shows no player card: $(tr -d '\r' <"$log" | grep -a 'quick places' | tail -n 1)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-quick@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-quick@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*quick places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	set -- $(echo "$line" | sed -n 's/.* play \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the player card has no play button: $line"
	python3 ci/qmp.py screendump "$dir/player.png"
	python3 ci/qmp.py click $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	i=0
	until guest 'mpris log' && value mpris | grep -q 'play pause'; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "a click on the card's play button at $((cx + $1 + $3 / 2)),$((cy + $2 + $4 / 2)) did not reach the player: $(value mpris)"
		sleep 1
	done
	# The second player: two pages, a dot each.
	pages=$(count 'edel-shell-ui: players: 2 \(')
	guest 'mpris second'
	wait_more 'edel-shell-ui: players: 2 \(' "$pages" ||
		fail "quick settings did not find the second player: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: player' | tail -n 3)"
	i=0
	until tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1 | grep -q ' dot2 '; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the player card shows no dots for two players: $(tr -d '\r' <"$log" | grep -a 'quick places' | tail -n 1)"
		sleep 0.2
	done
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: quick places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.* dot2 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the second dot has no place: $line"
	dot_x=$((cx + $1 + $3 / 2)) dot_y=$((cy + $2 + $4 / 2))
	walked=$(count 'edel-shell-ui: player: Morning Walk by Radio \(Radio\), paused, page 2 of 2')
	python3 ci/qmp.py click "$dot_x" "$dot_y"
	wait_more 'edel-shell-ui: player: Morning Walk by Radio \(Radio\), paused, page 2 of 2' "$walked" ||
		fail "a click on the second dot at $dot_x,$dot_y did not show Radio's player: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: player' | tail -n 3)"
	sleep 1
	python3 ci/qmp.py screendump "$dir/player-pages.png"
	hidden=$(count 'edel-shell-ui: quick settings hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: quick settings hidden' "$hidden" || fail "Escape did not close quick settings"
	guest 'mpris off'
	echo "PASS: quick settings read the test player over MPRIS and showed Night Drive by Lumen on its card, and a click on its play button reached the player (mpris $(value mpris)); a second player, Radio, gave the card two dots, and a click on the second at $dot_x,$dot_y showed Morning Walk by Radio, page 2 of 2"
}

case_fallback() {
	# The fallback notice (M5.9e): a record that the last update went back
	# (`fallback record`, written as root in the data partition, as
	# edel's update code writes it) is shown by shell-ui when it starts,
	# as a banner and in its list, and its stamp keeps the record's date.
	# After shell-ui starts again it says the notice was already seen and
	# shows no second banner. Kept as fallback.png.
	guest 'fallback record'
	shown=$(count 'edel-shell-ui: fallback notice shown')
	banners=$(count 'edel-shell-ui: banner shown')
	started=$(count 'edel-compositor: started edel-shell-ui')
	guest 'kill panel'
	wait_more 'edel-compositor: started edel-shell-ui' "$started" ||
		fail "the compositor did not start edel-shell-ui again after kill -9"
	wait_more 'edel-shell-ui: fallback notice shown' "$shown" ||
		fail "shell-ui did not show the fallback notice from the record: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui' | tail -n 5)"
	wait_more 'edel-shell-ui: banner shown' "$banners" ||
		fail "shell-ui showed no banner for the fallback notice"
	python3 ci/qmp.py screendump "$dir/fallback.png"
	already=$(count 'edel-shell-ui: fallback notice already seen')
	banners=$(count 'edel-shell-ui: banner shown')
	started=$(count 'edel-compositor: started edel-shell-ui')
	guest 'kill panel'
	wait_more 'edel-compositor: started edel-shell-ui' "$started" ||
		fail "the compositor did not start edel-shell-ui again after the second kill -9"
	wait_more 'edel-shell-ui: fallback notice already seen' "$already" ||
		fail "shell-ui did not say the fallback notice was already seen: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui' | tail -n 5)"
	sleep 2
	[ "$(count 'edel-shell-ui: banner shown')" = "$banners" ] || fail "a second banner showed for the same fallback record"
	guest 'fallback clear'
	echo "PASS: shell-ui showed the fallback notice as a banner when it started, and after it started again it said the notice was already seen and showed no second banner"
}

case_switcher() {
	# The window switcher (M5.3c): with away opened over one, Alt held
	# and Tab chooses one, the window used before away; shell-ui draws
	# the list in the middle of the screen in the panel's colour, 4 px
	# in from its left end clear of the rows; letting go of Alt switches
	# to one and hides the list.
	panel=$(token panel)
	opened=$(count 'edel-compositor: mapped window away')
	guest 'away window'
	wait_more 'edel-compositor: mapped window away' "$opened" || fail "the test client away did not open"
	shown=$(count 'edel-shell-ui: switcher shown')
	veiled=$(count 'edel-shell-ui: veil shown 1280x800 dimmed')
	python3 ci/qmp.py down alt
	python3 ci/qmp.py key tab
	wait_more 'edel-shell-ui: switcher shown' "$shown" ||
		{ python3 ci/qmp.py up alt; fail "Alt+Tab did not show the switcher"; }
	# The veil (M8.21 21o): the screen behind the switcher dimmed.
	wait_more 'edel-shell-ui: veil shown 1280x800 dimmed' "$veiled" ||
		{ python3 ci/qmp.py up alt; fail "the switcher opened with no veil over the screen"; }
	wait_for 'DESKTOP-TEST: layers [0-9]+ .*edel-switcher@[0-9]+,[0-9]+,420x[0-9]+' ||
		{ python3 ci/qmp.py up alt; fail "the state file does not list the switcher: $(value layers)"; }
	read -r x y h <<-EOF
		$(value layers | sed -n 's/.*edel-switcher@\([0-9]*\),\([0-9]*\),420x\([0-9]*\).*/\1 \2 \3/p')
	EOF
	shot switcher $((x + 4)) $((y + h / 2)) "$panel" >/dev/null ||
		{ python3 ci/qmp.py up alt; fail "the switcher is not drawn at $((x + 4)),$((y + h / 2)) in the panel's colour"; }
	tr -d '\r' <"$log" | grep -a 'edel-compositor: switcher at' | tail -n 1 | grep -q 'at one$' ||
		{ python3 ci/qmp.py up alt; fail "Alt+Tab did not choose one, the window before away"; }
	switched=$(count 'edel-compositor: switched to window one')
	hidden=$(count 'edel-shell-ui: switcher hidden')
	python3 ci/qmp.py up alt
	wait_more 'edel-compositor: switched to window one' "$switched" || fail "letting go of Alt did not switch to one"
	wait_more 'edel-shell-ui: switcher hidden' "$hidden" || fail "the switcher did not hide"
	wait_for 'edel-shell-ui: veil hidden' || fail "the veil stayed after the switcher hid"
	# A quick Alt+Tab (M8.52f), both let go within 100 ms, just switches:
	# the list waits 150 ms before it shows, so it never flashes up.
	shown=$(count 'edel-shell-ui: switcher shown')
	switched=$(count 'edel-compositor: switched to window away')
	python3 ci/qmp.py key alt-tab
	wait_more 'edel-compositor: switched to window away' "$switched" || fail "a quick Alt+Tab did not switch back to away"
	sleep 1
	[ "$(count 'edel-shell-ui: switcher shown')" = "$shown" ] || fail "a quick Alt+Tab showed the switcher; it waits 150 ms first"
	closed=$(count 'edel-compositor: unmapped window away')
	guest 'away off'
	wait_more 'edel-compositor: unmapped window away' "$closed" || fail "away did not close"
	echo "PASS: holding Alt, Tab showed the switcher at $x,$y in the panel's colour with one chosen, the window used before away, and letting go of Alt switched to one and hid it; a quick Alt+Tab switched back to away with no switcher shown"
}

case_presets() {
	# Presets (M5.4a): edel settings set layout.preset=hive gives
	# shell-ui Hive's bar along the top and tiles the windows, and
	# unsetting it brings Classic back, the panel along the bottom and the
	# windows floating, live; each is kept as preset-NAME.png with the
	# screenshots, for Alimardon to look at.
	panel=$(token panel)
	top=$(count 'edel-shell-ui: panel edel-panel along the top')
	tiled=$(count 'edel-compositor: windows now tiling')
	guest 'preset hive'
	wait_more 'edel-shell-ui: panel edel-panel along the top' "$top" ||
		fail "edel settings set layout.preset=hive did not bring shell-ui's bar to the top"
	tr -d '\r' <"$log" 2>/dev/null | grep -aq 'edel-shell-ui: follows the settings: the preset is now hive' ||
		fail "shell-ui did not follow the Hive preset"
	wait_more 'edel-compositor: windows now tiling' "$tiled" || fail "the Hive preset did not tile the windows"
	shot preset-hive 640 12 "$panel" >/dev/null || fail "Hive's bar is not at 640,12 in the panel's colour"
	# Zen (M5.18b): tiling in the split style with no title bars, from the
	# preset alone, and one slim bar along the top. Every window the test
	# has open is then tiled with no title bar of its own (the state file's
	# title_bar is false for each), and there is at least one.
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now zen')
	top=$(count 'edel-shell-ui: panel edel-panel along the top')
	guest 'preset zen'
	wait_more 'edel-shell-ui: follows the settings: the preset is now zen' "$followed" ||
		fail "edel settings set layout.preset=zen was not followed by shell-ui"
	wait_more 'edel-shell-ui: panel edel-panel along the top' "$top" ||
		fail "Zen did not bring shell-ui's bar to the top"
	# Hive tiles too, so no policy switch is logged; the state file says it.
	tries=0
	while :; do
		state_now || fail "the VM did not answer 'state now'"
		python3 - "$dir/state-now.toml" >"$dir/zen.now" <<-'EOF' && break
			import sys, tomllib
			windows = tomllib.load(open(sys.argv[1], "rb")).get("windows", [])
			bars = [w["title_bar"] for w in windows]
			print(f"{len(windows)} windows, title bars {bars}")
			sys.exit(0 if windows and not any(bars) else 1)
		EOF
		tries=$((tries + 1))
		[ "$tries" -lt 5 ] || fail "under Zen the windows should be tiled with no title bars: $(cat "$dir/zen.now")"
		sleep 1
	done
	shot preset-zen 640 12 "$panel" >/dev/null || fail "Zen's bar is not at 640,12 in the panel's colour"
	# Tablet (M9.4a): tiling side by side with every window's title bar,
	# under one large bar along the top.
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now tablet')
	guest 'preset tablet'
	wait_more 'edel-shell-ui: follows the settings: the preset is now tablet' "$followed" ||
		fail "edel settings set layout.preset=tablet was not followed by shell-ui"
	tries=0
	while :; do
		state_now || fail "the VM did not answer 'state now'"
		python3 - "$dir/state-now.toml" >"$dir/tablet.now" <<-'EOF' && break
			import sys, tomllib
			windows = tomllib.load(open(sys.argv[1], "rb")).get("windows", [])
			bars = [w["title_bar"] for w in windows]
			print(f"{len(windows)} windows, title bars {bars}")
			sys.exit(0 if windows and all(bars) else 1)
		EOF
		tries=$((tries + 1))
		[ "$tries" -lt 5 ] || fail "under Tablet the windows should be tiled with their title bars: $(cat "$dir/tablet.now")"
		sleep 1
	done
	shot preset-tablet 640 12 "$panel" >/dev/null || fail "Tablet's bar is not at 640,12 in the panel's colour"
	# Phone (M9.4b): one window at a time, the whole area, with no title
	# bar, between a slim bar on top and one along the bottom. Its count
	# is its own, as state_now's waits set i.
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now phone')
	guest 'preset phone'
	wait_more 'edel-shell-ui: follows the settings: the preset is now phone' "$followed" ||
		fail "edel settings set layout.preset=phone was not followed by shell-ui"
	# A second window, keys, so two share the one whole area.
	opened=$(count 'edel-compositor: mapped window keys')
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' "$opened" || fail "the test client keys did not open under Phone"
	tries=0
	while :; do
		state_now || fail "the VM did not answer 'state now'"
		python3 - "$dir/state-now.toml" >"$dir/phone.now" <<-'EOF' && break
			import sys, tomllib
			windows = tomllib.load(open(sys.argv[1], "rb")).get("windows", [])
			shown = [w["workspace"] for w in windows if w.get("focused")] or [1]
			here = [w for w in windows if w["workspace"] == shown[0]]
			places = {(w["x"], w["y"], w["width"], w["height"]) for w in here}
			bars = [w["title_bar"] for w in windows]
			print(f"{len(here)} windows on workspace {shown[0]} at {sorted(places)}, title bars {bars}")
			sys.exit(0 if len(here) > 1 and len(places) == 1 and not any(bars) else 1)
		EOF
		tries=$((tries + 1))
		[ "$tries" -lt 5 ] || fail "under Phone every window should fill the same whole area with no title bar: $(cat "$dir/phone.now")"
		sleep 1
	done
	shot preset-phone 640 12 "$panel" >/dev/null || fail "Phone's top bar is not at 640,12 in the panel's colour"
	closed=$(count 'edel-compositor: unmapped window keys')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window keys' "$closed" || fail "Super+Q did not close keys under Phone"
	bottom=$(count 'edel-shell-ui: panel edel-panel along the bottom')
	floated=$(count 'edel-compositor: windows now floating')
	guest 'preset default'
	wait_more 'edel-shell-ui: panel edel-panel along the bottom' "$bottom" ||
		fail "unsetting layout.preset did not bring Classic's panel back along the bottom"
	wait_more 'edel-compositor: windows now floating' "$floated" || fail "back on Classic, the windows did not float"
	shot preset-classic 640 790 "$panel" >/dev/null || fail "Classic's panel is not at 640,790 in the panel's colour"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Presets (M5.4a, M9.4a, M9.4b): preset-hive.png, preset-zen.png, preset-tablet.png, preset-phone.png and preset-classic.png are in the edel-images artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: edel settings set layout.preset=hive gave shell-ui Hive's bar along the top and tiled the windows; Zen (M5.18b) tiled them with no title bars under a slim bar at 640,12, kept as preset-zen.png; Tablet (M9.4a) tiled them with their title bars under a large bar at 640,12, kept as preset-tablet.png; Phone (M9.4b) gave each window the same whole area with no title bar, $(cat "$dir/phone.now"), kept as preset-phone.png; and unsetting the preset brought back Classic's panel along the bottom and floating windows"
}

case_own_presets() {
	# Your own presets (M5.17), as root on the machine's file, as the theme
	# commands are: Hive with the buttons on the left, saved as mine, writes
	# [presets.mine] with preset = "hive" and window_buttons = "left" and
	# leaves [layout] with preset = "mine", so nothing moves on screen and the
	# compositor logs no preset but hive. Then Classic (its buttons go right,
	# the buttons' key having moved into mine), mine again (Hive's bar on top,
	# the buttons on the left), Settings' Layout page with a card per preset,
	# mine after phone, kept as settings-own-presets.png. Super+Q closes it,
	# delete is refused while mine is in use and then deletes it, and the
	# layout keys are reset for the cases after this one.
	asked() {
		n=$(count "DESKTOP-TEST: $1 ")
		guest "$2"
		wait_more "DESKTOP-TEST: $1 " "$n" || fail "the service did not answer $2"
	}
	guest 'own preset clean'
	panel=$(token panel)
	top=$(count 'edel-shell-ui: panel edel-panel along the top')
	left=$(count 'edel-compositor: window buttons on the left')
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now hive')
	guest 'own preset hive'
	wait_more 'edel-shell-ui: panel edel-panel along the top' "$top" ||
		fail "layout.preset=hive did not bring shell-ui's bar to the top"
	wait_more 'edel-compositor: window buttons on the left' "$left" ||
		fail "layout.window_buttons = \"left\" did not put the buttons on the left"
	wait_more 'edel-shell-ui: follows the settings: the preset is now hive' "$followed" ||
		fail "shell-ui did not follow the Hive preset"
	shot own-hive 640 12 "$panel" >/dev/null || fail "Hive's bar is not at 640,12 in the panel's colour"
	asked own_preset_save 'own preset save'
	value own_preset_save | grep -q '^0 ' || fail "edel preset save mine failed: $(value own_preset_save)"
	asked own_preset_machine 'own preset machine'
	value own_preset_machine | grep -q '\[presets\];mine = { preset = "hive", window_buttons = "left" }' ||
		fail "edel preset save mine did not write mine from Hive with the buttons on the left: $(value own_preset_machine)"
	value own_preset_machine | grep -q '\[layout\];preset = "mine"' ||
		fail "edel preset save mine did not leave [layout] with preset = \"mine\": $(value own_preset_machine)"
	# Saving moves nothing on screen: the compositor logs no preset change
	# after Hive's, and Hive's bar is still on top.
	changes=$(count 'edel-shell-ui: follows the settings: the preset is now')
	sleep 2
	[ "$(count 'edel-shell-ui: follows the settings: the preset is now')" = "$changes" ] ||
		fail "saving mine changed the preset shell-ui follows: $(tr -d '\r' <"$log" | grep -a 'the preset is now' | tail -n 1)"
	shot own-saved 640 12 "$panel" >/dev/null || fail "after saving mine, Hive's bar is not at 640,12"
	asked own_preset_list 'own preset list'
	value own_preset_list | grep -q 'mine .*(in use)' || fail "edel preset list does not mark mine in use: $(value own_preset_list)"
	# Classic: the buttons go right, the key they had having moved into mine.
	bottom=$(count 'edel-shell-ui: panel edel-panel along the bottom')
	right=$(count 'edel-compositor: window buttons on the right')
	guest 'own preset classic'
	wait_more 'edel-shell-ui: panel edel-panel along the bottom' "$bottom" ||
		fail "layout.preset=classic did not bring Classic's panel along the bottom"
	wait_more 'edel-compositor: window buttons on the right' "$right" ||
		fail "Classic did not put the buttons on the right"
	shot own-classic 640 790 "$panel" >/dev/null || fail "Classic's panel is not at 640,790 in the panel's colour"
	# Mine again: Hive's bar on top, the buttons on the left.
	top=$(count 'edel-shell-ui: panel edel-panel along the top')
	left=$(count 'edel-compositor: window buttons on the left')
	guest 'own preset mine'
	wait_more 'edel-shell-ui: panel edel-panel along the top' "$top" ||
		fail "layout.preset=mine did not bring Hive's bar back on top"
	wait_more 'edel-compositor: window buttons on the left' "$left" ||
		fail "layout.preset=mine did not put the buttons on the left"
	shot own-mine 640 12 "$panel" >/dev/null || fail "mine's bar is not at 640,12 in the panel's colour"
	# Settings' Layout page: one card per preset, mine last, logged where
	# each card lies once the window is settled.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings layout'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 ||
		fail "Settings did not open on its Layout page: $(value windows)"
	i=0
	places=none
	while [ "$places" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the preset cards lie: $(value settings_layout_log)"
		guest 'settings layout log'
		places=$(value settings_layout_log | sed -n 's/.*layout presets places //p' | tr ',;' '  ' |
			awk '{ s = ""; for (i = 1; i < NF; i += 2) s = s " " $i; print s }')
		[ -n "$places" ] || places=none
		[ "$places" = none ] && sleep 1
	done
	case "$places" in
	*" zen tablet phone mine") ;;
	*) fail "Settings' Layout page does not list mine after phone: $places" ;;
	esac
	python3 ci/qmp.py screendump "$dir/settings-own-presets.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" 30 || fail "Super+Q did not close Settings"
	# Mine is in use, so delete is refused, and says how to pick another.
	asked own_preset_delete 'own preset delete'
	refused=$(value own_preset_delete)
	case "$refused" in
	'1 '*'is the preset in use'*) ;;
	*) fail "edel preset delete mine while in use was not refused: $refused" ;;
	esac
	guest 'own preset classic'
	asked own_preset_delete 'own preset delete'
	value own_preset_delete | grep -q '^0 ' || fail "edel preset delete mine with Classic in use failed: $(value own_preset_delete)"
	guest 'own preset clean'
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Own presets (M5.17): settings-own-presets.png is in the edel-images artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: edel preset save mine wrote [presets.mine] from Hive with the buttons on the left and left [layout] as preset = \"mine\" with nothing moving on screen (Hive's bar stayed on top); Classic put the buttons on the right and mine again put Hive's bar and the left buttons back; Settings' Layout page logged a card per preset with mine after phone, kept as settings-own-presets.png; edel preset delete refused mine while it was in use, saying so, and deleted it once Classic was in use"
}

# app_windows_surface: waits until the state file gives the app windows
# surface (an app's row of pictures or its own menu) a size, which it lacks,
# as 0x0, until its first frame, and sets sx, sy, sw and sh to where it lies.
app_windows_surface() {
	i=0
	until at=$(value layers | grep -o 'edel-app-windows@[0-9]*,[0-9]*,[1-9][0-9]*x[1-9][0-9]*'); do
		i=$((i + 1))
		[ "$i" -lt 50 ] || return 1
		sleep 0.2
	done
	read -r sx sy sw sh <<-EOF
		$(echo "$at" | sed 's/edel-app-windows@//; s/[,x]/ /g')
	EOF
}

case_force_quit() {
	# Force quit (M8.53b): the test client stuck, title stuck, app id
	# edel-stuck, stops reading anything once told; a click on it makes
	# the compositor ping it, and after 5 s without an answer its title
	# bar says Not responding (not-responding.png) and shell-ui is told.
	# A right click on its cell, the apps widget's last, leads the app's
	# menu with Force quit, whose click ends its process.
	places=$(count 'edel-shell-ui: panel places')
	opened=$(count 'edel-compositor: mapped window stuck')
	guest 'stuck window'
	wait_more 'edel-compositor: mapped window stuck' "$opened" || fail "the window stuck did not open"
	set -- $(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window stuck at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	[ -n "${4:-}" ] || fail "no place for the window stuck"
	wx=$(($1 + $3 / 2)) wy=$(($2 + $4 / 2))
	wait_more 'edel-shell-ui: panel places' "$places" || fail "the panel did not make room for the window stuck's app"
	place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.* apps \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	read -r x w <<-EOF
		$place
	EOF
	[ -n "${w:-}" ] || fail "Classic's panel places name no apps widget"
	# The last cell's middle: the widget's edge is 4 px, a cell 40.
	cell=$((x + w - 24))
	guest 'stuck now'
	sleep 1
	stuck=$(count 'edel-compositor: edel-stuck not responding')
	python3 ci/qmp.py click "$wx" "$wy"
	wait_more 'edel-compositor: edel-stuck not responding' "$stuck" 15 || fail "a click on the stuck window at $wx,$wy found it answering after 15 s"
	wait_for 'edel-shell-ui: edel-stuck not responding' || fail "shell-ui was not told edel-stuck does not respond"
	python3 ci/qmp.py screendump "$dir/not-responding.png"
	menus=$(count 'edel-shell-ui: app menu rows')
	python3 ci/qmp.py rightclick "$cell" 774
	wait_more 'edel-shell-ui: app menu rows' "$menus" || fail "a right click on the last cell at $cell,774 opened no app menu"
	rows=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app menu rows' | tail -n 1 | sed 's/.*app menu rows //')
	case "$rows" in
	'Force quit|'*) ;;
	*) fail "the stuck app's menu does not lead with Force quit: $rows" ;;
	esac
	app_windows_surface || fail "the state file lists no app menu surface: $(value layers)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app windows places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where the app menu's rows lie: $line"
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	set -- $(echo "$line" | sed -n 's/.*row0 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the app menu has no first row: $line"
	python3 ci/qmp.py screendump "$dir/force-quit.png"
	closed=$(count 'edel-compositor: unmapped window stuck')
	python3 ci/qmp.py click $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	wait_for 'edel-compositor: force quit edel-stuck, pid ' || fail "Force quit at $((cx + $1 + $3 / 2)),$((cy + $2 + $4 / 2)) ended nothing"
	wait_more 'edel-compositor: unmapped window stuck' "$closed" || fail "the stuck window stayed after Force quit"
	echo "PASS: the stuck window's app went unanswered 5 s after a click and its title bar said so (not-responding.png); its menu led with Force quit (force-quit.png), which ended it"
}

case_task_manager() {
	# The Task Manager (M8.109) opens with Ctrl+Shift+Escape, lists the apps
	# by name for a screen reader, and costs next to nothing; the kernel
	# answers its question for each app's connections, which needs no
	# right. Hidden, it reads nothing; the same keys bring it back rather
	# than open a second one, and closing it ends it. Kept as
	# task-manager.png.
	reader=edel-task-manager
	opened=$(count 'edel-compositor: mapped window Task Manager')
	python3 ci/qmp.py key ctrl-shift-esc
	wait_more 'edel-compositor: mapped window Task Manager' "$opened" || fail "Ctrl+Shift+Escape opened no Task Manager"
	asked=$(count 'DESKTOP-TEST: task_manager_cpu_ms ')
	guest 'task manager'
	wait_more 'DESKTOP-TEST: task_manager_cpu_ms ' "$asked" 40 || fail "the service did not measure the Task Manager"
	shown_ms=$(value task_manager_cpu_ms)
	manager_own=$(value task_manager_own_mib)
	over=0
	rows=''
	check "the Task Manager's own memory" "$manager_own" task_manager_own_mib MiB
	check "the Task Manager's processor time in 10 s" "$shown_ms" task_manager_shown_ms ms
	[ "$over" = 0 ] || fail "the Task Manager is over its budget; the lines above say which"
	python3 ci/qmp.py screendump "$dir/task-manager.png"
	[ "$(value task_manager_diag)" = tcp_diag ] || fail "the kernel's tcp_diag did not come when the Task Manager asked for the apps' connections, so it shows no network use by app"
	a11y_tree "$reader" 6
	for name in Processor Memory Disk Network; do
		printf '%s\n' "$tree" | grep -q "button: $name" || fail "a screen reader finds no $name tile in the Task Manager: $tree"
	done
	minimized=$(count 'edel-compositor: minimized window Task Manager')
	python3 ci/qmp.py key meta_l-h
	wait_more 'edel-compositor: minimized window Task Manager' "$minimized" || fail "Super+H did not minimize the Task Manager"
	sleep 2
	asked=$(count 'DESKTOP-TEST: task_manager_cpu_ms ')
	guest 'task manager'
	wait_more 'DESKTOP-TEST: task_manager_cpu_ms ' "$asked" 40 || fail "the service did not measure the hidden Task Manager"
	hidden_ms=$(value task_manager_cpu_ms)
	[ "${hidden_ms:-1000}" -le 50 ] || fail "the hidden Task Manager used $hidden_ms ms of the processor in 10 s; it should read nothing"
	opened=$(count 'edel-compositor: mapped window Task Manager')
	restored=$(count 'edel-compositor: restored window Task Manager')
	python3 ci/qmp.py key ctrl-shift-esc
	wait_more 'edel-compositor: restored window Task Manager' "$restored" || fail "Ctrl+Shift+Escape did not bring the minimized Task Manager back"
	[ "$(count 'edel-compositor: mapped window Task Manager')" = "$opened" ] || fail "Ctrl+Shift+Escape opened a second Task Manager"
	closed=$(count 'edel-compositor: unmapped window Task Manager')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Task Manager' "$closed" || fail "Super+Q did not close the Task Manager"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Task Manager (M8.109): ${manager_own:-?} MiB of its own, ${shown_ms:-?} ms of the processor in 10 s while open, $hidden_ms ms while minimized." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: Ctrl+Shift+Escape opened the Task Manager (task-manager.png) and brought it back once minimized; it held ${manager_own:-?} MiB of its own and used ${shown_ms:-?} ms of the processor in 10 s, $hidden_ms ms while minimized; the kernel answered for the apps' connections, and Super+Q closed it"
}

case_own_terminal() {
	# Our terminal (M8.117), started as the launcher starts it: its shell
	# gives a prompt, a command typed on the keyboard runs, a screen reader
	# finds its parts, Ctrl+Shift+D puts a second shell beside the first,
	# and a file dropped into that one has its path typed. It keeps to its
	# budgets, and Super+Q, with nothing running in it, closes it without a
	# question. Kept as own-terminal.png.
	reader=edel-terminal
	opened=$(count 'edel-compositor: window .* belongs to app .*\.Terminal')
	guest 'own terminal'
	wait_more 'edel-compositor: window .* belongs to app .*\.Terminal' "$opened" || fail "edel-terminal opened no window: $(value own_terminal_log)"
	wait_for 'DESKTOP-TEST: own_terminal_shells 1$' || fail "the terminal started no shell: $(value own_terminal_log)"
	python3 ci/qmp.py type 'ls /etc/edel-no-such; echo typed-here >/tmp/own-terminal'
	python3 ci/qmp.py key ret
	asked=$(count 'DESKTOP-TEST: own_terminal_own_mib ')
	guest 'own terminal cost'
	wait_more 'DESKTOP-TEST: own_terminal_own_mib ' "$asked" 40 || fail "the service did not measure the terminal"
	[ "$(value own_terminal_typed)" = typed-here ] || fail "a command typed in the terminal did not run: $(value own_terminal_typed)"
	terminal_own=$(value own_terminal_own_mib)
	idle_ms=$(value own_terminal_cpu_ms)
	open_ms=$(value own_terminal_open_ms)
	over=0
	rows=''
	check "the terminal's own memory" "$terminal_own" terminal_own_mib MiB
	check "the terminal's processor time in 10 s with nothing to do" "$idle_ms" terminal_idle_ms ms
	[ "$over" = 0 ] || fail "the terminal is over its budget; the lines above say which"
	a11y_tree "$reader" 6
	for name in 'New tab' 'Split right' 'Split down' Search Menu; do
		printf '%s\n' "$tree" | grep -q "button: $name" || fail "a screen reader finds no $name button in the terminal: $tree"
	done
	python3 ci/qmp.py key ctrl-shift-d
	i=0
	until [ "$(value own_terminal_shells)" = 2 ]; do
		i=$((i + 1))
		[ "$i" -lt 15 ] || fail "Ctrl+Shift+D did not put a second shell beside the first: $(value own_terminal_shells)"
		guest 'own terminal shells'
		sleep 1
	done
	python3 ci/qmp.py screendump "$dir/own-terminal.png"
	# A file dragged from the desktop has its path typed, and the terminal
	# has the keyboard after it with no click.
	shown=$(count 'edel-shell-ui: desktop files places .*Notes.txt')
	guest 'desktop files'
	wait_more 'edel-shell-ui: desktop files places .*Notes.txt' "$shown" || fail "no file stands on the desktop to drag into the terminal"
	python3 ci/qmp.py type 'cp '
	python3 ci/qmp.py carry 60 140 800 400
	i=0
	until [ "$(value own_terminal_dropped)" = hello ]; do
		i=$((i + 1))
		[ "$i" -lt 15 ] || fail "a file dropped into the terminal was not copied by the command typed round it: $(value own_terminal_dropped)"
		[ "$i" != 1 ] || { sleep 1 && python3 ci/qmp.py type '/tmp/own-dropped' && python3 ci/qmp.py key ret; }
		guest 'own terminal dropped'
		sleep 1
	done
	guest 'desktop files gone'
	closed=$(count 'DESKTOP-TEST: own_terminal_closed')
	python3 ci/qmp.py key meta_l-q
	wait_more 'DESKTOP-TEST: own_terminal_closed' "$closed" || fail "Super+Q did not close the terminal"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "The terminal (M8.117): ${terminal_own:-?} MiB of its own, ${idle_ms:-?} ms of the processor in 10 s with nothing to do, its shell there ${open_ms:-?} ms after the start." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: our terminal opened (own-terminal.png), its shell there $open_ms ms after the start; a typed command ran, a screen reader found its buttons, Ctrl+Shift+D split it, a file dropped from the desktop was taken by the command typed round it, and Super+Q closed it; it held ${terminal_own:-?} MiB of its own and used ${idle_ms:-?} ms of the processor in 10 s with nothing to do"
}

# own_files_hold LIST WHAT: waits until ci's folder holds LIST, its files
# that still have their words, each with a `;`, and how many are in the trash.
own_files_hold() {
	i=0
	until [ "$(value own_files_list)" = "$1" ]; do
		i=$((i + 1))
		[ "$i" -lt 15 ] || fail "$2: the folder holds '$(value own_files_list)', not '$1'"
		guest 'own files list'
		sleep 1
	done
}

case_own_files() {
	# Our own files app (M10.29), asked over the bus to show a file, as a
	# browser's "Show in folder" does: the bus starts it, the file is chosen,
	# and with the keyboard alone it is renamed, copied, put in the trash and
	# brought back, each looked at in the folder itself. A screen reader finds
	# its parts, it keeps to its budgets, and Super+Q closes it. Kept as
	# own-files.png.
	reader=edel-files
	opened=$(count 'edel-compositor: window .* belongs to app .*\.Files')
	guest 'own files'
	wait_more 'edel-compositor: window .* belongs to app .*\.Files' "$opened" || fail "nothing opened for a file another app wanted shown: $(value own_files_asked)"
	a11y_tree "$reader" 8
	for name in 'button: New tab' 'button: Search' 'button: Menu' 'label: Documents' 'list item: one.txt'; do
		printf '%s\n' "$tree" | grep -q "$name" || fail "a screen reader finds no $name in the files app: $tree"
	done
	python3 ci/qmp.py key f2
	sleep 1
	python3 ci/qmp.py type two
	python3 ci/qmp.py key ret
	own_files_hold 'two.txt; trashed 0' 'F2 and a new name'
	python3 ci/qmp.py key ctrl-c
	python3 ci/qmp.py key ctrl-v
	own_files_hold 'two (2).txt;two.txt; trashed 0' 'Ctrl+C and Ctrl+V'
	python3 ci/qmp.py screendump "$dir/own-files.png"
	python3 ci/qmp.py key delete
	own_files_hold 'two.txt; trashed 1' 'Delete'
	python3 ci/qmp.py key ctrl-z
	own_files_hold 'two (2).txt;two.txt; trashed 0' 'Ctrl+Z'
	asked=$(count 'DESKTOP-TEST: own_files_own_mib ')
	guest 'own files cost'
	wait_more 'DESKTOP-TEST: own_files_own_mib ' "$asked" 40 || fail "the service did not measure the files app"
	files_own=$(value own_files_own_mib)
	files_idle=$(value own_files_cpu_ms)
	over=0
	rows=''
	check "the files app's own memory" "$files_own" files_own_mib MiB
	check "the files app's processor time in 10 s with nothing to do" "$files_idle" files_idle_ms ms
	[ "$over" = 0 ] || fail "the files app is over its budget; the lines above say which"
	[ "$(value own_files_service)" = 0 ] || fail "what answers other apps over the bus still runs with nobody asking"
	closed=$(count 'edel-compositor: unmapped window own-files')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window own-files' "$closed" || fail "Super+Q did not close the files app"
	guest 'own files gone'
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Our files app (M10.29): ${files_own:-?} MiB of its own, ${files_idle:-?} ms of the processor in 10 s with nothing to do." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: our files app opened with the file another app asked for (own-files.png); by keyboard it was renamed, copied, put in the trash and brought back; a screen reader found its parts; it held ${files_own:-?} MiB of its own and used ${files_idle:-?} ms of the processor in 10 s with nothing to do, and Super+Q closed it"
}

case_app_windows() {
	# Classic groups by app (asked by Alimardon on 2026-10-14): its panel
	# holds the apps widget after the menu, the pinned apps first. Of the
	# apps it pins (browser, files, editor, terminal, store, settings) the VM has
	# only foot, the terminal, and Settings, so foot's cell comes first. With two foot
	# windows a click on it shows each one's picture in a row (M8.107),
	# which the compositor draws; the pointer on the second shows that
	# window on the desktop, and a click brings it forward. With a third
	# window the row opens again, its cross closes that window and leaves
	# the row, and Escape closes the row. Kept as app-windows.png.
	places_name apps || fail "Classic's panel holds no apps widget: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
	place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.* apps \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	read -r x w <<-EOF
		$place
	EOF
	[ "${w:-0}" -ge 40 ] || fail "Classic's apps widget is ${w:-no} px wide, too narrow for foot's 40 px cell"
	cell=$((x + 24))
	for n in 1 2; do
		opened=$(count 'edel-compositor: mapped window foot')
		python3 ci/qmp.py key meta_l-t
		wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T did not open foot window $n"
	done
	shown=$(count 'edel-shell-ui: app windows shown')
	pictures=$(count 'edel-compositor: picture of ')
	python3 ci/qmp.py click "$cell" 774
	wait_more 'edel-shell-ui: app windows shown' "$shown" || fail "a click on foot's cell at $cell,774 with two foot windows did not list them"
	listed=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app windows shown' | tail -n 1 | sed -n 's/.*shown, \([0-9]*\) windows.*/\1/p')
	[ "${listed:-0}" -ge 2 ] || fail "the app windows menu lists ${listed:-no} windows, not two or more"
	app_windows_surface || fail "the state file lists no app windows surface: $(value layers)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app windows places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where the app windows menu's rows lie: $line"
	# The card is centred in its surface, which adds its shadow's room.
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	set -- $(echo "$line" | sed -n 's/.*row1 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${1:-}" ] || fail "the app windows menu has no second row: $line"
	wait_more 'edel-compositor: picture of ' "$((pictures + 1))" || fail "the compositor did not draw both windows' pictures in the row"
	peeked=$(count 'edel-compositor: peek at ')
	python3 ci/qmp.py move $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	wait_more 'edel-compositor: peek at ' "$peeked" || fail "the pointer on the second picture did not show its window on the desktop"
	sleep 0.5
	python3 ci/qmp.py screendump "$dir/app-windows.png"
	chosen=$(count 'edel-shell-ui: app window chosen')
	hidden=$(count 'edel-shell-ui: app windows hidden')
	python3 ci/qmp.py click $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	wait_more 'edel-shell-ui: app window chosen' "$chosen" || fail "a click on the menu's second row at $((cx + $1 + $3 / 2)),$((cy + $2 + $4 / 2)) chose no window"
	wait_more 'edel-shell-ui: app windows hidden' "$hidden" || fail "the app windows menu stayed open after a window was chosen"
	wait_for 'edel-compositor: peek ended' || fail "the window shown on the desktop stayed so after the row closed"
	# Again with a third window: its cross closes it and leaves the row,
	# and Escape closes the row with no window chosen.
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py key meta_l-t
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T did not open the third foot window"
	shown=$(count 'edel-shell-ui: app windows shown')
	places=$(count 'edel-shell-ui: app windows places')
	python3 ci/qmp.py click "$cell" 774
	wait_more 'edel-shell-ui: app windows shown' "$shown" || fail "a second click on foot's cell did not list its windows again"
	wait_more 'edel-shell-ui: app windows places' "$places" || fail "shell-ui did not say where the three windows' pictures lie"
	# The row stands on its panel's left end, so a third window only
	# widens it: the surface is read again for its place.
	app_windows_surface || fail "the state file lists no app windows surface for three windows: $(value layers)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app windows places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*places card \([0-9]*\)x\([0-9]*\).*close2 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4 \5 \6/p')
	[ -n "${1:-}" ] || fail "the row has no cross for the third window: $line"
	gone=$(count 'edel-compositor: unmapped window foot')
	hidden=$(count 'edel-shell-ui: app windows hidden')
	python3 ci/qmp.py click $((sx + (sw - $1) / 2 + $3 + $5 / 2)) $((sy + (sh - $2) / 2 + $4 + $6 / 2))
	wait_more 'edel-shell-ui: app window asked to close' 0 || fail "a click on the third picture's cross asked no window to close: $line"
	wait_more 'edel-compositor: unmapped window foot' "$gone" || fail "the third foot window stayed after its cross in the row was pressed"
	[ "$(count 'edel-shell-ui: app windows hidden')" = "$hidden" ] || fail "the row closed with the window, though two were left"
	hidden=$(count 'edel-shell-ui: app windows hidden')
	chosen=$(count 'edel-shell-ui: app window chosen')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: app windows hidden' "$hidden" || fail "Escape did not close the app windows menu"
	[ "$(count 'edel-shell-ui: app window chosen')" = "$chosen" ] || fail "Escape chose a window"
	# The app's own menu (M8.53): a right click on foot's cell lists its
	# two windows, then New window, Unpin from panel (Classic pins the
	# terminal), App settings and Close all windows, kept as
	# app-own-menu.png (own-bars keeps app-menu.png);
	# Close all windows closes both.
	menus=$(count 'edel-shell-ui: app menu rows')
	python3 ci/qmp.py rightclick "$cell" 774
	wait_more 'edel-shell-ui: app menu rows' "$menus" || fail "a right click on foot's cell at $cell,774 opened no app menu"
	rows=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app menu rows' | tail -n 1 | sed 's/.*app menu rows //')
	for want in 'New window' 'Unpin from panel' 'App settings' 'Close all windows'; do
		case "|$rows|" in
		*"|$want|"*) ;;
		*) fail "foot's app menu has no $want row: $rows" ;;
		esac
	done
	# The Close row's place, counted from the rows' words.
	n=$(echo "$rows" | tr '|' '\n' | grep -n -x 'Close all windows' | cut -d: -f1)
	n=$((n - 1))
	app_windows_surface || fail "the state file lists no app menu surface: $(value layers)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: app windows places' | tail -n 1)
	set -- $(echo "$line" | sed -n 's/.*places card \([0-9]*\)x\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where the app menu's rows lie: $line"
	cx=$((sx + (sw - $1) / 2)) cy=$((sy + (sh - $2) / 2))
	set -- $(echo "$line" | sed -n "s/.*row$n \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p")
	[ -n "${1:-}" ] || fail "the app menu has no row $n for Close all windows: $line"
	python3 ci/qmp.py screendump "$dir/app-own-menu.png"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py click $((cx + $1 + $3 / 2)) $((cy + $2 + $4 / 2))
	wait_for 'edel-shell-ui: app menu chose close Terminal, 2 windows' || fail "a click on Close all windows at $((cx + $1 + $3 / 2)),$((cy + $2 + $4 / 2)) closed nothing"
	wait_more 'edel-compositor: unmapped window foot' "$((closed + 1))" || fail "Close all windows did not close both foot windows"
	# The app icon style (M8.21 part g): EdelTest, the image's test theme,
	# draws foot as a magenta square, so foot's cell turns magenta once
	# shell-ui follows appearance.icon_theme; the compositor follows too.
	# A theme the machine lacks is refused with the ones it has, and Reset
	# gives Edel's icons back. Kept as icon-theme.png.
	followed=$(count 'edel-shell-ui: app icons from "EdelTest"')
	guest 'icons test'
	wait_more 'edel-shell-ui: app icons from "EdelTest"' "$followed" || fail "shell-ui did not follow appearance.icon_theme = \"EdelTest\""
	wait_for 'edel-compositor: app icons from "EdelTest"' || fail "the compositor did not follow appearance.icon_theme = \"EdelTest\""
	shot icon-theme "$cell" 774 ff00ff >/dev/null || fail "foot's cell at $cell,774 is not EdelTest's magenta icon (icon-theme.png)"
	guest 'icons bad'
	wait_for 'DESKTOP-TEST: icons_bad ' || fail "icons bad did not run in the VM"
	bad=$(value icons_bad)
	case $bad in
	*'is not an icon theme this machine has'*EdelTest*) ;;
	*) fail "an unknown icon theme was not refused with the list: $bad" ;;
	esac
	followed=$(count 'edel-shell-ui: app icons from "Edel"')
	guest 'icons default'
	wait_more 'edel-shell-ui: app icons from "Edel"' "$followed" || fail "shell-ui did not go back to Edel's icons"
	shot icon-default "$cell" 774 '!ff00ff' >/dev/null || fail "foot's cell stayed magenta after the reset"
	echo "PASS: Classic's panel lists apps, foot's cell first at $cell; with two foot windows a click on it listed $listed windows by their pictures (app-windows.png), the pointer on the second showed it on the desktop, a click brought it forward and closed the row, a third window closed by its cross with the row left open, and Escape closed the row with nothing chosen; EdelTest's icon drew foot's cell magenta (icon-theme.png), NoSuchTheme was refused with the list, and the reset gave it back"
}

case_taskbar() {
	# Windows-like (M5.4c): edel settings set layout.preset=windows-like
	# gives shell-ui one taskbar along the bottom, the menu button
	# at its left edge, the search field beside it and the apps in its
	# centre. Of the apps it pins (files, browser, terminal, mail, music, store,
	# settings) the VM has only foot, the terminal, and Settings, so foot's cell comes first: a click
	# starts foot, a second minimizes it, a third brings it back. Kept as
	# preset-windows-like.png.
	panel=$(token panel)
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now windows-like')
	guest 'preset windows-like'
	wait_more 'edel-shell-ui: follows the settings: the preset is now windows-like' "$followed" ||
		fail "edel settings set layout.preset=windows-like was not followed by shell-ui"
	wait_for 'edel-shell-ui: panel places menu 0\+[0-9]+, search [0-9]+\+188, apps [0-9]+\+[0-9]+' ||
		fail "Windows-like's bar does not start with the menu button and the search field before the apps"
	# The open windows' apps join the pinned ones as shell-ui learns of
	# them; foot's cell stays first.
	sleep 1
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: panel places menu 0+[0-9]*, search [0-9]*+188, apps \([0-9]*\)+\([0-9]*\).*/\1 \2/p' | tail -n 1)
	read -r x w <<-EOF
		$place
	EOF
	[ "$w" -ge 48 ] || fail "the apps widget is $w px wide, too narrow for foot's 40 px cell"
	# The apps sit in the bar's centre, the 1280 px screen's.
	[ $((x + w / 2 - 640)) -le 1 ] && [ $((640 - x - w / 2)) -le 1 ] ||
		fail "the apps, at $x and $w px wide, are not centred on the bar"
	shot preset-windows-like 1000 790 "$panel" >/dev/null || fail "Windows-like's bar is not at 1000,790 in the panel's colour"
	cell=$((x + 24))
	opened=$(count 'edel-compositor: mapped window foot')
	launched=$(count 'edel-shell-ui: launched Terminal \(foot\)')
	python3 ci/qmp.py click "$cell" 774
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "a click on foot's cell at $cell,774 did not start foot"
	wait_more 'edel-shell-ui: launched Terminal \(foot\)' "$launched" || fail "foot's cell did not start foot's own command"
	minimized=$(count 'edel-compositor: minimized window foot')
	python3 ci/qmp.py click "$cell" 774
	wait_more 'edel-compositor: minimized window foot' "$minimized" || fail "a second click on foot's cell did not minimize foot"
	# It goes into its cell and comes back out of it (M8.52b): shell-ui
	# told the compositor where the cell is, within the apps widget.
	into=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: window foot minimizes into the panel at' | tail -n 1 | sed 's/.* at \([0-9]*\),.*/\1/')
	[ -n "$into" ] && [ "$into" -ge "$x" ] && [ "$into" -lt $((x + w)) ] ||
		fail "foot did not minimize into its cell in the apps widget at $x, $w px wide: '$into'"
	restored=$(count 'edel-compositor: restored window foot')
	rose=$(count 'edel-compositor: window foot restores from the panel at')
	python3 ci/qmp.py click "$cell" 774
	wait_more 'edel-compositor: restored window foot' "$restored" || fail "a third click on foot's cell did not bring foot back"
	wait_more 'edel-compositor: window foot restores from the panel at' "$rose" || fail "foot did not come back out of its cell"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot, which should have had the keyboard"
	back=$(count 'edel-shell-ui: follows the settings: the preset is now classic')
	guest 'preset default'
	wait_more 'edel-shell-ui: follows the settings: the preset is now classic' "$back" ||
		fail "unsetting layout.preset did not bring Classic back"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Windows-like (M5.4c): preset-windows-like.png is in the edel-images artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: Windows-like's taskbar lay along the bottom with the menu button at its left edge, the search field and the apps centred at $x, $w px wide; foot's cell started foot, minimized it and brought it back, and unsetting the preset brought Classic back"
}

case_dock() {
	# Mac-like (M5.4d): edel settings set layout.preset=mac-like gives
	# shell-ui a bar along the top and a dock along the bottom, a
	# card in the panel's colour as wide as its apps, centred, 60 px high
	# and 8 px above the screen's bottom (732 to 792), and moves the
	# window buttons to the left. Of the apps it pins the VM has foot, so
	# foot's cell comes first; a click there starts foot. Kept as
	# preset-mac-like.png.
	panel=$(token panel)
	followed=$(count 'edel-shell-ui: follows the settings: the preset is now mac-like')
	docks=$(count 'edel-shell-ui: panel edel-dock along the bottom')
	left=$(count 'edel-compositor: window buttons on the left')
	guest 'preset mac-like'
	wait_more 'edel-shell-ui: follows the settings: the preset is now mac-like' "$followed" ||
		fail "edel settings set layout.preset=mac-like was not followed by shell-ui"
	wait_more 'edel-shell-ui: panel edel-dock along the bottom' "$docks" || fail "Mac-like has no dock along the bottom"
	wait_more 'edel-compositor: window buttons on the left' "$left" || fail "Mac-like did not move the window buttons to the left"
	wait_for 'edel-shell-ui: panel places apps 8\+[0-9]+$' || fail "the dock does not hold the apps 8 px from its start"
	# The open windows' apps join the pinned ones as shell-ui learns of
	# them, and the dock grows to hold them.
	sleep 1
	w=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: panel places apps 8+\([0-9]*\)$/\1/p' | tail -n 1)
	x=$((640 - (w + 16) / 2))
	shot preset-mac-like 640 12 "$panel" >/dev/null || fail "Mac-like's bar is not at 640,12 in the panel's colour"
	shot preset-mac-like $((x + 3)) 762 "$panel" >/dev/null ||
		fail "the dock, $((w + 16)) px wide, does not start at $((x + 3)),762 in the panel's colour"
	shot preset-mac-like $((x - 3)) 762 "$background" >/dev/null || fail "$((x - 3)),762, left of the dock, is not the background"
	shot preset-mac-like 640 797 "$background" >/dev/null || fail "640,797, under the dock, is not the background"
	# Foot's cell, 52 px, 4 px into the apps, which start 8 px in.
	cell=$((x + 8 + 4 + 26))
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py click "$cell" 762
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "a click on foot's cell in the dock at $cell,762 did not start foot"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot"
	back=$(count 'edel-shell-ui: follows the settings: the preset is now classic')
	right=$(count 'edel-compositor: window buttons on the right')
	guest 'preset default'
	wait_more 'edel-shell-ui: follows the settings: the preset is now classic' "$back" ||
		fail "unsetting layout.preset did not bring Classic back"
	wait_more 'edel-compositor: window buttons on the right' "$right" || fail "back on Classic, the window buttons did not go back to the right"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Mac-like (M5.4d): preset-mac-like.png is in the edel-images artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: Mac-like put a bar along the top, a dock $((w + 16)) px wide centred at $x,732 above an 8 px gap, and the window buttons on the left; foot's cell in the dock started foot, and unsetting the preset brought Classic back"
}

case_pins() {
	# The apps widget's pins (M5.31d): ci's file holds one dock along the
	# bottom with the apps widget and panels.pinned = ["terminal", "settings"],
	# which shell-ui follows at once: "pinned apps terminal, settings", and
	# the dock's places line apps 8+W, whose two first cells are foot and
	# Settings, 52 px each (the dock's height less 8) and 4 px in from the
	# apps' 8 px start, so cell k's middle lies at X + 38 + 52 k, X being the
	# dock's left edge in the state file's edel-dock layer. The dock's middle
	# row is Y + H / 2. Dragging Settings' middle onto foot's left quarter
	# pins it first: "pinned settings at 0", "pinned apps settings, terminal",
	# and ci's file holds panels.pinned = ["settings", "terminal"]. Dragged 150
	# px up, off the dock, Settings is unpinned: "unpinned settings", "pinned
	# apps terminal", and the file holds panels.pinned = ["terminal"]. Then the
	# case's two lines come out of the file, and Classic's panel is back.
	docks=$(count 'edel-shell-ui: panel places apps 8\+')
	pins=$(count 'edel-shell-ui: pinned apps terminal, settings$')
	guest 'pins line'
	wait_more 'edel-shell-ui: pinned apps terminal, settings$' "$pins" ||
		fail "panels.pinned = [\"terminal\", \"settings\"] did not reach shell-ui"
	wait_more 'edel-shell-ui: panel places apps 8\+' "$docks" || fail "the dock did not hold the apps widget"
	i=0
	until value layers | grep -qE 'edel-dock@[0-9]+,[0-9]+,[0-9]+x[0-9]+'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no dock: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-dock@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-dock@//; s/[,x]/ /g')
	dx=$1 dy=$2 dh=$4
	y=$((dy + dh / 2))
	first=$((dx + 38)) second=$((dx + 38 + 52)) quarter=$((dx + 8 + 4 + 13))
	landed=$(count 'edel-shell-ui: pinned settings at 0$')
	pinned=$(count 'edel-shell-ui: pinned apps settings, terminal$')
	python3 ci/qmp.py drag "$second" "$y" "$quarter" "$y"
	wait_more 'edel-shell-ui: pinned settings at 0$' "$landed" ||
		fail "dragging Settings' cell at $second,$y onto foot's left quarter at $quarter,$y did not pin it first"
	wait_more 'edel-shell-ui: pinned apps settings, terminal$' "$pinned" || fail "the apps widget does not show settings, terminal after the drag"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q ';pinned = \["settings", "terminal"\]' ||
		fail "ci's settings file does not hold panels.pinned = [\"settings\", \"terminal\"]: $(value settings_file)"
	# Off the dock by 150 px: the first cell is Settings now.
	unpinned=$(count 'edel-shell-ui: unpinned settings$')
	back=$(count 'edel-shell-ui: pinned apps terminal$')
	python3 ci/qmp.py drag "$first" "$y" "$first" $((y - 150))
	wait_more 'edel-shell-ui: unpinned settings$' "$unpinned" ||
		fail "dragging Settings 150 px up, off the dock, did not unpin it"
	wait_more 'edel-shell-ui: pinned apps terminal$' "$back" || fail "the apps widget does not show terminal alone after the unpin"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q ';pinned = \["terminal"\]' ||
		fail "ci's settings file does not hold panels.pinned = [\"terminal\"]: $(value settings_file)"
	# Back as the case found it: both lines out, and Classic's panel again.
	classic=$(count 'edel-shell-ui: panels now bottom \(10 widgets\)')
	guest 'pins reset'
	wait_more 'edel-shell-ui: panels now bottom \(10 widgets\)' "$classic" ||
		fail "taking the case's lines out did not bring Classic's panel back"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -qE 'pinned =|list =' &&
		fail "ci's settings file still holds the pins or the dock: $(value settings_file)"
	echo "PASS: panels.pinned = [\"terminal\", \"settings\"] put two pins on the dock's apps widget at once (\"pinned apps terminal, settings\"); dragging Settings' cell onto foot's left quarter pinned it first and wrote panels.pinned = [\"settings\", \"terminal\"]; dragging it 150 px up unpinned it and wrote panels.pinned = [\"terminal\"]; taking the case's lines out brought Classic's panel back"
}

case_panels() {
	# The panels as a setting (M5.4e, followed without a restart by
	# M5.31b): panels.list with one panel along the bottom holding only
	# the clock is followed by shell-ui at once, "panels now bottom (1
	# widgets)", so 20,776, inside the menu button's first square, is the
	# panel's colour; unsetting it brings Classic's panel back, of 10
	# widgets, and no restart of shell-ui happens. Kept as panels-clock.png.
	# Then a floating large bar (M5.31c) holds the menu and the clock, 48 px
	# high, 8 px in from each side and 8 px above the bottom.
	panel=$(token panel)
	started=$(count 'edel-compositor: started edel-shell-ui')
	clock=$(count 'edel-shell-ui: panels now bottom \(1 widgets\)')
	guest 'panels clock'
	wait_more 'edel-shell-ui: panels now bottom \(1 widgets\)' "$clock" ||
		fail "edel settings set panels.list did not reach shell-ui's panel"
	wait_for 'edel-shell-ui: panel places clock [0-9]+\+[0-9]+$' || fail "shell-ui's panel does not hold the clock alone"
	shot panels-clock 20 776 "$panel" >/dev/null || fail "20,776 is not the panel's colour: the menu button is still there"
	floats=$(count 'edel-shell-ui: panels now bottom \(2 widgets\)')
	guest 'panels floating'
	wait_more 'edel-shell-ui: panels now bottom \(2 widgets\)' "$floats" ||
		fail "edel settings set a floating large bar did not reach shell-ui's panel"
	# The screen is 1280x800 (Virtual-1, as case_outputs reads it): a bar of
	# 48 px at 8,Y, 16 px narrower than the screen, ends 8 px above its bottom.
	screen_w=1280 screen_h=800
	i=0
	until value layers | grep -qE "edel-panel@8,[0-9]+,$((screen_w - 16))x48"; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the floating bar is not 48 px high and $((screen_w - 16)) px wide at 8 px in: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-panel@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-panel@//; s/[,x]/ /g')
	fx=$1 fy=$2 fw=$3 fh=$4
	[ "$fx" = 8 ] && [ "$fh" = 48 ] && [ $((fy + fh)) = $((screen_h - 8)) ] ||
		fail "the floating bar is at $fx,$fy, $fw x $fh: it should be 8 px in, 48 px high and end 8 px above the bottom"
	classic=$(count 'edel-shell-ui: panel places menu 0\+')
	classic_panel=$(count 'edel-shell-ui: panels now bottom \(10 widgets\)')
	guest 'panels default'
	wait_more 'edel-shell-ui: panels now bottom \(10 widgets\)' "$classic_panel" ||
		fail "edel settings reset panels.list did not bring Classic's panel back"
	wait_more 'edel-shell-ui: panel places menu 0\+' "$classic" || fail "unsetting panels.list did not bring Classic's menu button back"
	[ "$(count 'edel-compositor: started edel-shell-ui')" = "$started" ] ||
		fail "panels.list started shell-ui again, which it no longer does"
	echo "PASS: panels.list with only the clock replaced Classic's panel at once, without a restart; a floating large bar stood at $fx,$fy, $fw x $fh, 8 px in from the sides and the bottom; unsetting panels.list brought Classic's panel back"
}

# last_places: the text of the newest panel places line, after its prefix.
last_places() {
	tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed 's/.*edel-shell-ui: panel places //'
}

# open_panel_menu_at_space: a right click on the panel's empty space, past the
# window list's end by 40 px (or in the widest gap a widget leaves), then the
# wait for the panel menu's surface and its places line. It leaves the menu
# open: sx, sy, sw and sh are its surface, cw and ch its card and menu its
# places line, which menu_middle reads. open_editor_from_menu and the dock
# step of case_panel_edit both open it this way.
open_panel_menu_at_space() {
	places=$(last_places)
	[ -n "$places" ] || fail "shell-ui logged no panel places line"
	x=$(echo "$places" | tr ',' '\n' | awk '
		{ split($2, p, "+"); s[NR] = p[1] + 0; e[NR] = s[NR] + p[2] + 0; if ($1 == "windows") wend = e[NR] }
		END {
			cand = wend + 40; covered = 0
			for (i = 1; i <= NR; i++) if (cand >= s[i] && cand < e[i]) covered = 1
			if (!covered && wend > 0) { printf "%d", cand; exit }
			widest = 0
			for (i = 2; i <= NR; i++) if (s[i] - e[i - 1] > widest) { widest = s[i] - e[i - 1]; mid = e[i - 1] + widest / 2 }
			printf "%d", mid
		}')
	shown=$(count 'edel-shell-ui: panel menu shown')
	python3 ci/qmp.py rightclick "$x" 780
	wait_more 'edel-shell-ui: panel menu shown' "$shown" ||
		fail "a right click on the panel at $x,780 did not open the panel menu"
	i=0
	until value layers | grep -q 'edel-panel-menu@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no panel menu surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-panel-menu@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-panel-menu@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	menu=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel menu places' | tail -n 1)
	read -r cw ch <<-EOF
		$(echo "$menu" | sed -n 's/.*card \([0-9]*\)x\([0-9]*\),.*/\1 \2/p')
	EOF
	[ -n "$ch" ] || fail "the panel menu's places line is not what CI reads: $menu"
}

# menu_middle NAME: the middle of the panel menu's part NAME on the screen,
# as its places line names it ('row edit', 'style dock'), in mx and my. The
# card lies centred in the surface, which has the shadow's room round it.
menu_middle() {
	name=$1
	read -r rx ry rw rh <<-EOF
		$(echo "$menu" | sed -n "s/.*$name \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p")
	EOF
	[ -n "$rh" ] || fail "the panel menu's places line has no $name: $menu"
	mx=$((sx + (sw - cw) / 2 + rx + rw / 2))
	my=$((sy + (sh - ch) / 2 + ry + rh / 2))
}

# open_editor_from_menu: a click on the middle of the panel menu's Edit
# panels row, after open_panel_menu_at_space. Waits for the drawer's first
# drawing and for the panel's new places line, which is the drawing with its
# widgets as tiles. case_panel_edit opens the editor this way twice.
open_editor_from_menu() {
	open_panel_menu_at_space
	menu_middle 'row edit'
	editor=$(count 'edel-shell-ui: panel editor shown')
	tiles=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click $mx $my
	wait_more 'edel-shell-ui: panel editor shown' "$editor" ||
		fail "the panel menu's Edit panels row at $mx,$my did not open the editor"
	wait_more 'edel-shell-ui: panel places' "$tiles" ||
		fail "the panels did not draw their widgets as tiles while the editor is open"
}

case_panel_edit() {
	# Edit panels (M5.31b, parts 2a and 2b): a right click on the panel's
	# empty space opens the panel menu (layer edel-panel-menu), whose row
	# Edit panels opens the drawer above the panel, and every widget shows as
	# a tile on the panel, so the tray, which shows nothing here, has a tile
	# of more than 0 px. Escape closes the drawer without writing anything
	# (kept as panel-edit-open.png). Then the editor opens the same way again:
	# a drag of the clock from its middle to 4 px right of the menu's left
	# edge moves it to the start of the panel (`panel editor moved clock`,
	# then `panel places clock 0+`, kept as panel-edit.png); Done writes
	# panels.list with start = ["clock", "menu", ...] into ci's settings
	# file and shows the Undo bar, which holds the clock's pixels at the
	# start (kept as panel-edit-done.png); Undo writes the panels back as
	# they were, taking the line out again when there was none (the
	# panel's last places line ends with the clock). The drawer's and the
	# bar's places come from their own log lines, the surfaces from the
	# state file's layers. Last, the panel menu's Style row: its Dock
	# segment writes style = "dock" and the panel becomes a dock (edel-dock,
	# kept as panel-menu-dock.png), and its Undo bar takes it back to a bar.
	open_editor_from_menu
	python3 ci/qmp.py screendump "$dir/panel-edit-open.png"
	wait_for 'edel-shell-ui: panel places .*tray [0-9]+\+[1-9][0-9]*' ||
		fail "the editor did not give the tray a tile: $(last_places)"
	tile=$(last_places | sed -n 's/.*tray [0-9]*+\([0-9]*\).*/\1/p')
	undone=$(count 'edel-shell-ui: panel editor undone')
	hidden=$(count 'edel-shell-ui: panel editor hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: panel editor undone' "$undone" ||
		fail "Escape did not close the panel editor without writing anything"
	wait_more 'edel-shell-ui: panel editor hidden' "$hidden" ||
		fail "the panel editor stayed open after Escape"

	# The second opening: the clock moves to the start of the panel.
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	had=no
	value settings_file | grep -q 'list = ' && had=yes
	open_editor_from_menu
	places=$(last_places)
	# A leading ", " so the first entry matches as the others do.
	clock=$(echo ", $places" | sed -n 's/.*, clock \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	menu=$(echo ", $places" | sed -n 's/.*, menu \([0-9]*\)+[0-9]*.*/\1/p')
	read -r cx cw <<-EOF
		$clock
	EOF
	[ -n "$cw" ] && [ -n "$menu" ] || fail "the editor's places line does not give the clock and the menu: $places"
	moved=$(count 'edel-shell-ui: panel editor moved clock')
	first=$(count 'edel-shell-ui: panel places clock 0\+')
	python3 ci/qmp.py drag $((cx + cw / 2)) 780 $((menu + 4)) 780
	wait_more 'edel-shell-ui: panel editor moved clock' "$moved" ||
		fail "dragging the clock to $((menu + 4)),780 did not move it: $(last_places)"
	wait_more 'edel-shell-ui: panel places clock 0\+' "$first" ||
		fail "shell-ui's panel does not put the clock first after the move: $(last_places)"
	python3 ci/qmp.py screendump "$dir/panel-edit.png"

	# Done: the drawer's Done button is found as Undo's is, from its places line.
	i=0
	until value layers | grep -q 'edel-editor@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no drawer surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-editor@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-editor@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	drawer=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel editor places' | tail -n 1)
	read -r cw ch <<-EOF
		$(echo "$drawer" | sed -n 's/.*card \([0-9]*\)x\([0-9]*\),.*/\1 \2/p')
	EOF
	read -r dx dy dw dh <<-EOF
		$(echo "$drawer" | sed -n 's/.*done \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	EOF
	[ -n "$dh" ] || fail "the drawer's places line is not what CI reads: $drawer"
	mx=$((sx + (sw - cw) / 2 + dx + dw / 2))
	my=$((sy + (sh - ch) / 2 + dy + dh / 2))
	done=$(count 'edel-shell-ui: panel editor done, panels.list written')
	hidden=$(count 'edel-shell-ui: panel editor hidden')
	bar=$(count 'edel-shell-ui: panels undo bar shown')
	places_before=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click "$mx" "$my"
	wait_more 'edel-shell-ui: panel editor done, panels.list written' "$done" ||
		fail "Done at $mx,$my did not write panels.list: $(tr -d '\r' <"$log" | grep -a 'panel editor done' | tail -n 1)"
	wait_more 'edel-shell-ui: panel editor hidden' "$hidden" || fail "the drawer stayed open after Done"
	wait_more 'edel-shell-ui: panels undo bar shown' "$bar" || fail "Done did not show the Undo bar"
	i=0
	until value layers | grep -q 'edel-panels-undo@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no Undo bar surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-panels-undo@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-panels-undo@//; s/[,x]/ /g')
	bx=$1 by=$2 bw=$3 bh=$4
	bar_places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panels undo bar places' | tail -n 1)
	read -r cw ch <<-EOF
		$(echo "$bar_places" | sed -n 's/.*card \([0-9]*\)x\([0-9]*\),.*/\1 \2/p')
	EOF
	read -r ux uy uw uh <<-EOF
		$(echo "$bar_places" | sed -n 's/.*undo \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	EOF
	[ -n "$uh" ] || fail "the Undo bar's places line is not what CI reads: $bar_places"
	mx=$((bx + (bw - cw) / 2 + ux + uw / 2))
	my=$((by + (bh - ch) / 2 + uy + uh / 2))
	# The bar goes after 10 s unless the pointer rests on it: rest it on
	# Undo while the checks below run.
	python3 ci/qmp.py move "$mx" "$my"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'list = .*start = \["clock", "menu"' ||
		fail "ci's settings file does not hold panels.list with start = [\"clock\", \"menu\": $(value settings_file)"
	wait_more 'edel-shell-ui: panel places' "$places_before" || fail "the panel did not draw again after Done"

	# The clock's pixels at the start, with the editor shut: its place is the
	# start, and its box is drawn, not the panel's colour alone.
	now=$(last_places)
	read -r kx kw <<-EOF
		$(echo "$now" | sed -n 's/^clock \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	EOF
	[ -n "$kw" ] || fail "the panel's places line after Done does not start with the clock: $now"
	python3 ci/qmp.py screendump "$dir/panel-edit-done.png"
	[ "$(python3 ci/qmp.py uniform "$dir/panel-edit-done.png" "$kx" 765 "$kw" 30)" = varied ] ||
		fail "the clock's box at $kx,765 is the panel's colour alone: shell-ui did not draw the clock at the start"

	# Undo: the line goes back as it was, and the panel shows the clock last.
	if [ "$had" = yes ]; then what='panels.list written'; else what='panels.list taken out'; fi
	undone=$(count "edel-shell-ui: panels undone, $what")
	gone=$(count 'edel-shell-ui: panels undo bar hidden')
	places_before=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click "$mx" "$my"
	wait_more "edel-shell-ui: panels undone, $what" "$undone" ||
		fail "Undo at $mx,$my did not write the panels back: $(tr -d '\r' <"$log" | grep -a 'panels undone' | tail -n 1)"
	wait_more 'edel-shell-ui: panels undo bar hidden' "$gone" || fail "the Undo bar stayed up after Undo"
	wait_more 'edel-shell-ui: panel places' "$places_before" || fail "the panel did not draw again after Undo"
	last=$(last_places)
	echo "$last" | grep -qE ', clock [0-9]+\+[0-9]+$' ||
		fail "the panel's last places line does not end with the clock after Undo: $last"
	if [ "$had" = no ]; then
		filed=$(count 'DESKTOP-TEST: settings_file ')
		guest 'settings file'
		wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
		value settings_file | grep -q 'start = \["clock"' &&
			fail "ci's settings file still holds the clock first after Undo: $(value settings_file)"
	fi
	# The panel menu's Style row: the panel is a bar again after Undo, so a
	# right click on its empty space opens the menu, and its Dock segment,
	# clicked at its middle, writes the dock and shows it as edel-dock.
	open_panel_menu_at_space
	menu_middle 'style dock'
	changed=$(count 'edel-shell-ui: panel menu changed style dock, panels.list written')
	python3 ci/qmp.py click "$mx" "$my"
	wait_more 'edel-shell-ui: panel menu changed style dock, panels.list written' "$changed" ||
		fail "the panel menu's Dock segment at $mx,$my did not write the dock: $(tr -d '\r' <"$log" | grep -a 'panel menu' | tail -n 1)"
	i=0
	until value layers | grep -q 'edel-dock@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no dock surface: $(value layers)"
		sleep 0.2
	done
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'style = "dock"' ||
		fail "ci's settings file does not hold style = \"dock\": $(value settings_file)"
	python3 ci/qmp.py screendump "$dir/panel-menu-dock.png"

	# Undo on the dock's Undo bar: the panels go back to the bar, and the
	# line says dock no more.
	bar=$(count 'edel-shell-ui: panels undo bar shown')
	i=0
	until value layers | grep -q 'edel-panels-undo@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no Undo bar surface after the dock: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-panels-undo@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-panels-undo@//; s/[,x]/ /g')
	bx=$1 by=$2 bw=$3 bh=$4
	bar_places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panels undo bar places' | tail -n 1)
	read -r cw ch <<-EOF
		$(echo "$bar_places" | sed -n 's/.*card \([0-9]*\)x\([0-9]*\),.*/\1 \2/p')
	EOF
	read -r ux uy uw uh <<-EOF
		$(echo "$bar_places" | sed -n 's/.*undo \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	EOF
	[ -n "$uh" ] || fail "the dock's Undo bar places line is not what CI reads: $bar_places"
	mx=$((bx + (bw - cw) / 2 + ux + uw / 2))
	my=$((by + (bh - ch) / 2 + uy + uh / 2))
	undone=$(count "edel-shell-ui: panels undone, $what")
	gone=$(count 'edel-shell-ui: panels undo bar hidden')
	places_before=$(count 'edel-shell-ui: panel places')
	python3 ci/qmp.py click "$mx" "$my"
	wait_more "edel-shell-ui: panels undone, $what" "$undone" ||
		fail "Undo at $mx,$my did not take the dock back: $(tr -d '\r' <"$log" | grep -a 'panels undone' | tail -n 1)"
	wait_more 'edel-shell-ui: panels undo bar hidden' "$gone" || fail "the Undo bar stayed up after the dock's Undo"
	wait_more 'edel-shell-ui: panel places' "$places_before" || fail "the panel did not draw again after the dock's Undo"
	i=0
	until value layers | grep -q 'edel-panel@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the panel is not a bar again after Undo: $(value layers)"
		sleep 0.2
	done
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'style = "dock"' &&
		fail "ci's settings file still holds the dock after Undo: $(value settings_file)"

	echo "PASS: Edit panels: a right click opened the menu and its Edit panels row the drawer, whose tray had a tile $tile px wide; Escape closed it without writing; a second opening moved the clock to the start, and Done wrote panels.list with it first and showed the Undo bar, which shows the clock at the start, then Undo put the panels back (\"$what\"); the panel menu's Dock segment made the panel a dock (edel-dock, style = \"dock\" in ci's file), and its Undo bar took it back to a bar"
}

case_dockhide() {
	# A dock that hides while covered (M5.4f): panels.list with one dock
	# along the bottom, hide = "covered", holding the apps. Uncovered, it
	# shows; a 1200x740 window over it hides it, so its left end shows
	# the window's colour; the pointer at the screen's bottom edge brings
	# it back, and away from it the dock hides again. Kept as
	# dock-shown.png, dock-hidden.png and dock-back.png.
	panel=$(token panel)
	dock=$(count 'edel-shell-ui: panels now bottom \(1 widgets\)')
	guest 'dock hiding'
	wait_more 'edel-shell-ui: panels now bottom \(1 widgets\)' "$dock" ||
		fail "setting a hiding dock in panels.list did not reach shell-ui"
	wait_for 'edel-shell-ui: panel places apps 8\+[0-9]+$' || fail "the dock does not hold the apps"
	sleep 1
	w=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: panel places apps 8+\([0-9]*\)$/\1/p' | tail -n 1)
	x=$((640 - (w + 16) / 2 + 3))
	python3 ci/qmp.py move 640 300
	shot dock-shown "$x" 762 "$panel" >/dev/null || fail "the uncovered dock is not at $x,762 in the panel's colour"
	opened=$(count 'edel-compositor: mapped window big')
	guest 'big window'
	wait_more 'edel-compositor: mapped window big' "$opened" || fail "the window big did not open"
	shot dock-hidden "$x" 762 884488 >/dev/null || fail "with big over it, $x,762 is not big's colour: the dock did not hide"
	python3 ci/qmp.py move 640 799
	shot dock-back "$x" 762 "$panel" >/dev/null || fail "the pointer at the bottom edge did not bring the dock back"
	python3 ci/qmp.py move 640 300
	shot dock-hidden "$x" 762 884488 >/dev/null || fail "the pointer away from the dock did not let it hide again"
	closed=$(count 'edel-compositor: unmapped window big')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window big' "$closed" || fail "Super+Q did not close big"
	classic_panel=$(count 'edel-shell-ui: panels now bottom \(10 widgets\)')
	guest 'panels default'
	wait_more 'edel-shell-ui: panels now bottom \(10 widgets\)' "$classic_panel" ||
		fail "unsetting panels.list did not bring Classic's panel back"
	echo "PASS: a dock with hide = \"covered\" showed while uncovered, hid under big, came back with the pointer at the bottom edge and hid again when it left"
}

case_snap() {
	# Windows snap to the screen's edges (M8.49): the test client snap,
	# 400x300, dragged by its bar until the pointer touches the top edge
	# is maximized; dragged from there to the left edge, an outline shows
	# the left half while the button is held (snap-held.png) and the
	# window takes that half when let go (snap-left.png); dragged away
	# from the edge it has its own size again.
	python3 ci/qmp.py screendump "$dir/snap-before.png"
	under=$(python3 ci/qmp.py pixel "$dir/snap-before.png" 300 600)
	opened=$(count 'edel-compositor: mapped window snap')
	guest 'snap window'
	wait_more 'edel-compositor: mapped window snap' "$opened" || fail "the window snap did not open"
	set -- $(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window snap at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	[ -n "${4:-}" ] || fail "no place for the window snap"
	x=$(($1 + $3 / 2)) y=$(($2 - 14))
	# The resize arrows (Alimardon's report of 2026-12-24: the pointer
	# stayed an arrow over a window's edges): 4 px outside each edge and
	# corner, the way it resizes; they stay through a drag and go again
	# over the window.
	left=$(($1 - 4)) right=$(($1 + $3 + 4)) up=$(($2 - 32)) down=$(($2 + $4 + 4))
	middle=$(($2 + $4 / 2))
	for at in "$left $middle ew" "$left $up nwse" "$x $up ns" "$right $up nesw" \
		"$right $middle ew" "$left $down nesw" "$x $down ns" "$right $down nwse"; do
		# shellcheck disable=SC2086 # three words
		set -- $at
		arrows=$(count "edel-compositor: pointer $3-resize")
		python3 ci/qmp.py move "$1" "$2"
		wait_more "edel-compositor: pointer $3-resize" "$arrows" ||
			fail "the pointer at $1,$2, on an edge of the window snap, is not $3-resize: $(tr -d '\r' <"$log" | grep -a 'edel-compositor: pointer' | tail -n 1)"
	done
	python3 ci/qmp.py screendump "$dir/snap-arrows.png"
	back=$(count 'edel-compositor: pointer back from the resize arrows')
	python3 ci/qmp.py press "$right" "$down"
	python3 ci/qmp.py move $((right + 40)) $((down + 30))
	sleep 1
	python3 ci/qmp.py release
	wait_for 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,440x330' ||
		fail "dragging the window snap's corner did not make it 440x330: $(value windows)"
	[ "$(count 'edel-compositor: pointer back from the resize arrows')" = "$back" ] ||
		fail "the resize arrows went away while the window snap was resized"
	own=$(count 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300')
	python3 ci/qmp.py drag $((right + 40)) $((down + 30)) "$right" "$down"
	wait_more 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300' "$own" ||
		fail "the window snap did not take its 400x300 back: $(value windows)"
	python3 ci/qmp.py move "$x" "$middle"
	wait_more 'edel-compositor: pointer back from the resize arrows' "$back" ||
		fail "the resize arrows stayed over the inside of the window snap"
	# snapped ZONE: the frame of the last "window snap snapped ZONE" line,
	# as fx fy fw fh.
	snapped() {
		set -- $(tr -d '\r' <"$log" | sed -n "s/.*edel-compositor: window snap snapped $1 at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p" | tail -n 1)
		fx=$1 fy=$2 fw=$3 fh=$4
	}
	tops=$(count 'edel-compositor: window snap snapped top ')
	python3 ci/qmp.py drag "$x" "$y" 640 0
	wait_more 'edel-compositor: window snap snapped top ' "$tops" || fail "the window snap dragged to the top edge did not snap: $(value windows)"
	snapped top
	[ "$fx" = 0 ] && [ "$fw" = 1280 ] || fail "the window snap at the top is not the screen's width: $fx,$fy ${fw}x$fh"
	# Drawn at its new size too: until then a press on the rest of its bar
	# would miss it.
	wait_for 'DESKTOP-TEST: windows .*snap@[0-9],[0-9]*,12[0-9][0-9]x' || fail "the window snap is not at the left edge after snapping to the top: $(value windows)"
	python3 ci/qmp.py screendump "$dir/snap-top.png"
	# Counted before the press: the snap's line can come as soon as the
	# button is let go, before the next command runs.
	lefts=$(count 'edel-compositor: window snap snapped left ')
	python3 ci/qmp.py press 640 $((fy + 14))
	for to in 560 400 240 80 0; do
		python3 ci/qmp.py move "$to" 400
		sleep 0.1
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/snap-held.png"
	python3 ci/qmp.py release
	held=$(python3 ci/qmp.py pixel "$dir/snap-held.png" 300 600)
	[ "$held" != "$under" ] || fail "no outline over the left half while the window was held at the left edge: $held at 300,600, as before the window opened (snap-held.png)"
	wait_more 'edel-compositor: window snap snapped left ' "$lefts" || fail "the window snap let go at the left edge did not snap: $(value windows)"
	snapped left
	[ "$fx" = 0 ] && [ "$fw" = 640 ] || fail "the window snap at the left edge is not the left half: $fx,$fy ${fw}x$fh"
	sleep 1
	python3 ci/qmp.py screendump "$dir/snap-left.png"
	# A windows line from before counts for nothing: snap was 400x300
	# when it opened, so only a new one says the drag gave it back.
	own=$(count 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300')
	python3 ci/qmp.py drag 320 $((fy + 14)) 640 300
	wait_more 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300' "$own" || fail "the window snap dragged away from the left edge did not get its 400x300 back: $(value windows)"
	# The keys (M8.49c), snap floating and focused: Super+Shift+Left the
	# left half, Up its top quarter, Down the half again, Right its own
	# size back.
	own=$(count 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300')
	for step in 'left:snapped left ' 'up:snapped top-left ' 'down:snapped left ' 'right:back to its own size'; do
		key=${step%%:*} said="edel-compositor: window snap ${step#*:}"
		seen=$(count "$said")
		python3 ci/qmp.py key "meta_l-shift-$key"
		wait_more "$said" "$seen" || fail "Super+Shift+$key did not give \"$said\": $(tr -d '\r' <"$log" | grep -a 'edel-compositor: window snap' | tail -n 1)"
	done
	wait_more 'DESKTOP-TEST: windows .*snap@[0-9]*,[0-9]*,400x300' "$own" || fail "the window snap is not 400x300 again after Super+Shift+Right: $(value windows)"
	# Super+Alt+Shift+Right: snap takes the right half and the other
	# windows shown share the left; Super+Shift+Down gives each its own
	# size back.
	seen=$(count 'edel-compositor: arranged [0-9]* windows right, snap first')
	python3 ci/qmp.py key meta_l-alt-shift-right
	wait_more 'edel-compositor: arranged [0-9]* windows right, snap first' "$seen" || fail "Super+Alt+Shift+Right arranged nothing: $(value windows)"
	arranged=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: arranged \([0-9]*\) windows right.*/\1/p' | tail -n 1)
	wait_for 'DESKTOP-TEST: windows .*snap@6[34][0-9],' || fail "snap is not on the right half after arranging: $(value windows)"
	sleep 1
	python3 ci/qmp.py screendump "$dir/snap-arranged.png"
	others=$(value windows | grep -o '[a-z0-9-]*@[0-9]*,' | grep -v '^snap@' | sed 's/@.*//')
	for other in $others; do
		set -- $(value windows | sed -n "s/.* $other@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p")
		[ -n "${4:-}" ] || continue
		seen=$(count "edel-compositor: window $other back to its own size")
		python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
		python3 ci/qmp.py key meta_l-shift-down
		wait_more "edel-compositor: window $other back to its own size" "$seen" || fail "Super+Shift+Down did not give the arranged window $other its own size back"
	done
	# The shared line (M8.49b): snap on the left half and another window
	# on the right share the line at 640, so dragging it to 800 resizes
	# both (snap-line.png); then each gets its own size back, Left from
	# the right half and Right from the left one. snap goes first, still
	# on the right half, and each window is clicked 30 px in from its
	# lower right corner, clear of the windows at their own size; were
	# the other snapped right first, it would cover snap and take the
	# click.
	other=$(echo "$others" | head -n 1)
	if [ -n "$other" ]; then
		for pair in "snap:left" "$other:right"; do
			name=${pair%%:*} way=${pair#*:}
			set -- $(value windows | sed -n "s/.* $name@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p")
			[ -n "${4:-}" ] || fail "no place for the window $name before sharing a line: $(value windows)"
			seen=$(count "edel-compositor: window $name snapped $way ")
			python3 ci/qmp.py click $(($1 + $3 - 30)) $(($2 + $4 - 30))
			python3 ci/qmp.py key "meta_l-shift-$way"
			wait_more "edel-compositor: window $name snapped $way " "$seen" || fail "Super+Shift+$way did not snap $name to the $way half"
		done
		shared=$(count 'edel-compositor: windows .* share the line at 800$')
		python3 ci/qmp.py drag 640 400 800 400
		wait_more 'edel-compositor: windows .* share the line at 800$' "$shared" ||
			fail "dragging the line snap and $other share did not resize both: $(tr -d '\r' <"$log" | grep -a 'edel-compositor: window' | tail -n 2)"
		sleep 1
		python3 ci/qmp.py screendump "$dir/snap-line.png"
		# The other goes back first: snap's own size is about half the
		# screen, so snap back at it would cover the other's middle.
		for pair in "$other:left" "snap:right"; do
			name=${pair%%:*} way=${pair#*:}
			set -- $(value windows | sed -n "s/.* $name@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p")
			seen=$(count "edel-compositor: window $name back to its own size")
			python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
			python3 ci/qmp.py key "meta_l-shift-$way"
			wait_more "edel-compositor: window $name back to its own size" "$seen" || fail "Super+Shift+$way did not give $name its own size back after sharing a line"
		done
	fi
	# The slides (M8.52b): weston-presentation-shm's window, focused as it
	# opens, snapped to the left half and put back four times while it
	# times 5 s of frames; at Lite too each move slides over 100 ms, and
	# the frames' p99 stays within frame_p99_extra_ms of their median.
	mapped=$(count 'edel-compositor: mapped window ')
	timed=$(count 'DESKTOP-TEST: frame_slide_count ')
	guest 'frames sliding'
	wait_more 'edel-compositor: mapped window ' "$mapped" || fail "weston-presentation-shm's window did not open"
	sleep 0.5
	lefts=$(count 'edel-compositor: window .* snapped left ')
	kept=$(count 'edel-compositor: window presentation-shm.* keeps its size ')
	for i in 1 2 3 4; do
		python3 ci/qmp.py key meta_l-shift-left
		sleep 0.4
		python3 ci/qmp.py key meta_l-shift-right
		sleep 0.4
	done
	wait_more 'DESKTOP-TEST: frame_slide_count ' "$timed" 30 || fail "the service did not time the frames while a window slid"
	[ "$(count 'edel-compositor: window .* snapped left ')" -ge $((lefts + 4)) ] ||
		fail "Super+Shift+Left snapped no window four times while the frames were timed: $(tr -d '\r' <"$log" | grep -a 'edel-compositor: window .* snapped' | tail -n 2)"
	# It draws at its own size, so each snap slides it there rather than
	# stretching it (M8.52d), and putting it back only slides.
	[ "$(count 'edel-compositor: window presentation-shm.* keeps its size ')" -ge $((kept + 4)) ] ||
		fail "weston-presentation-shm's window, kept at its size, did not slide on each snap: $(tr -d '\r' <"$log" | grep -a 'edel-compositor: window presentation-shm.* \(morph\|keeps\)' | tail -n 2)"
	p99=$(value frame_slide_p99_ms)
	p50=$(value frame_slide_p50_ms)
	slid=$(extra "$p99" "$p50")
	limit=$(budget frame_p99_extra_ms)
	awk -v m="$slid" -v b="$limit" 'BEGIN { exit !(m != "" && m <= b) }' ||
		fail "the frames while a window slid took ${p99:-none} ms at p99 against ${p50:-none} ms at the median, ${slid:-none} ms late, over the budget of $limit ms"
	# Back on snap, which Super+Q closes: a click on its lower part, clear
	# of the other windows.
	set -- $(value windows | sed -n 's/.* snap@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "${4:-}" ] || fail "no place for the window snap after the slides: $(value windows)"
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 - 20))
	closed=$(count 'edel-compositor: unmapped window snap')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window snap' "$closed" || fail "Super+Q did not close snap"
	echo "PASS: the pointer showed the resize arrows on each edge and corner of the window snap and while its corner was dragged (snap-arrows.png); the window snap dragged to the top edge filled the screen's width (snap-top.png), held at the left edge showed the left half ($held at 300,600, $under before, snap-held.png), let go took it (snap-left.png), and dragged away came back to 400x300; Super+Shift+Left, Up, Down and Right stepped it to the left half, its top quarter, the half and back; Super+Alt+Shift+Right arranged $arranged windows with snap on the right half (snap-arranged.png), and Super+Shift+Down gave each other its own size back; snap and $other on the two halves shared the line, dragged to 800 (snap-line.png); a window of a fixed size snapped and put back four times slid, not stretched, with frames p99 $p99 ms against $p50 ms at the median over $(value frame_slide_count) frames, $slid ms late, within $limit ms"
}

case_fullscreen() {
	# Fullscreen (M5.20): a test client that asks for fullscreen before
	# it is shown covers the whole 1280x800 screen, panel too, in its
	# colour with no title bar, and the windows line ends its entry in !;
	# Super+F takes it out, back to its own size with the panel, and in
	# again; Super+Q closes it. Then Super+F does the same for foot.
	# Kept as fullscreen.png and fullscreen-left.png.
	panel=$(token panel)
	# A window that draws on every frame (M7.7c) opens first, under full,
	# so the frames it gets show whether a game hides it.
	mapped=$(count 'edel-compositor: mapped window busy')
	guest 'busy window'
	wait_more 'edel-compositor: mapped window busy' "$mapped" || fail "the window busy did not open"
	opened=$(count 'edel-compositor: window full fullscreen')
	guest 'full window'
	wait_more 'edel-compositor: window full fullscreen' "$opened" || fail "the window full did not go fullscreen"
	wait_for 'DESKTOP-TEST: windows .* full@0,0,1280x800!' || fail "the windows line does not show full at 0,0 1280x800, fullscreen: $(value windows)"
	shot fullscreen 640 790 33aa66 >/dev/null || fail "640,790, where the panel is, is not full's colour"
	shot fullscreen 4 4 33aa66 >/dev/null || fail "the top left corner is not full's colour"
	# Direct scanout (M7.7): full draws in shared memory, so it cannot go
	# straight to the screen, and the compositor says why.
	wait_for 'edel-compositor: scanout=unavailable for window full on ' ||
		fail "the compositor did not say whether full goes straight to the screen"
	# Game mode (M7.7): the VM has no battery, so power.game_mode's
	# plugged-in has it on; the virtual screen has no variable refresh,
	# which the compositor said when it lit it, and the compositor offers
	# tearing-control-v1. Super+G turns game mode off and on again, each
	# shown in shell-ui's pop-up over the fullscreen window, the first
	# kept as game-mode.png; the state file follows.
	value vrr | grep -q 'edel-compositor: screen [^ ]* has no variable refresh' ||
		fail "the compositor did not say the screen has no variable refresh: $(value vrr)"
	case " $(value globals) " in
	*" wp_tearing_control_manager_v1 "*) ;;
	*) fail "the compositor does not offer wp_tearing_control_manager_v1; wayland-info listed: $(value globals)" ;;
	esac
	# A game plays (M7.7c): full is fullscreen with game mode on, so the
	# compositor and shell-ui step aside and the state file says so. The
	# desktop's CPU over 30 s and the busy window's frames show it.
	wait_for 'edel-compositor: a game is playing; the desktop steps aside' || fail "the compositor did not say a game plays"
	wait_for 'edel-shell-ui: a game is playing; the timers stop' || fail "shell-ui did not stop its timers for the game"
	# Full power for the game (M7.7b): the VM counts as plugged in and its
	# kernel offers no power profiles, so shell-ui says it asks for none.
	wait_for 'edel-shell-ui: a game is playing on the charger, but this computer has no power profiles' ||
		fail "shell-ui did not say the VM has no power profile for the game"
	state_now && grep -q '^playing = true' "$dir/state-now.toml" || fail "the state file does not say playing = true"
	n=$(count 'DESKTOP-TEST: busy_frames ')
	guest 'desktop cpu'
	wait_more 'DESKTOP-TEST: busy_frames ' "$n" 50 || fail "desktop cpu did not answer with a game playing"
	percent=$(value desktop_cpu_percent)
	set -- $(value busy_frames)
	on_before=${1:-0} on_after=${2:-0}
	limit=$(budget desktop_behind_game_cpu_percent)
	awk -v p="$percent" -v b="$limit" 'BEGIN { exit !(p != "" && p < b) }' ||
		fail "with a game playing the compositor and shell-ui used ${percent:-?} percent of a CPU over 30 s, over the budget of $limit percent"
	[ "$((on_after - on_before))" -le 1 ] || fail "the busy window got $((on_after - on_before)) frames in 30 s behind a game"
	# An update waits for the game, so it does not take the machine from it.
	guest 'update during game'
	update_log 'a game is playing, so this waits until it ends' || fail "edel update did not wait for the game: $(value update)"
	game=$(count 'edel-compositor: game mode off \(Super\+G\)')
	# Only the start of shell-ui's line is matched: the compositor writes
	# to the same console at that moment, and its words can land inside
	# shell-ui's line (seen on #473: "osd shown, edel-compositor: key game
	# mode off").
	shown=$(count 'edel-shell-ui: osd shown')
	python3 ci/qmp.py key meta_l-g
	wait_more 'edel-compositor: game mode off \(Super\+G\)' "$game" || fail "Super+G did not turn game mode off"
	wait_more 'edel-shell-ui: osd shown' "$shown" || fail "shell-ui did not show game mode off"
	shot game-mode 4 4 33aa66 >/dev/null || fail "full did not stay under the game mode pop-up"
	state_now && grep -q '^game_mode = false' "$dir/state-now.toml" || fail "the state file does not say game_mode = false"
	# The game ended (M7.7c): the compositor says so and the update goes on.
	wait_for 'edel-compositor: the game ended; the desktop is back' || fail "the compositor did not say the game ended"
	update_log 'the game ended; going on' || fail "edel update did not go on once the game ended: $(value update)"
	# With game mode off the desktop is back; this CPU number is the before
	# of the desktop's cost, and it has no gate.
	n=$(count 'DESKTOP-TEST: busy_frames ')
	guest 'desktop cpu'
	wait_more 'DESKTOP-TEST: busy_frames ' "$n" 50 || fail "desktop cpu did not answer with game mode off"
	percent_off=$(value desktop_cpu_percent)
	set -- $(value busy_frames)
	off_before=${1:-0} off_after=${2:-0}
	game=$(count 'edel-compositor: game mode on \(Super\+G\)')
	python3 ci/qmp.py key meta_l-g
	wait_more 'edel-compositor: game mode on \(Super\+G\)' "$game" || fail "Super+G did not turn game mode on again"
	left=$(count 'edel-compositor: window full not fullscreen')
	python3 ci/qmp.py key meta_l-f
	wait_more 'edel-compositor: window full not fullscreen' "$left" || fail "Super+F did not take full out of fullscreen"
	wait_for 'DESKTOP-TEST: windows .* full@[0-9]+,[0-9]+,300x200( |$)' || fail "full did not go back to 300x200: $(value windows)"
	shot fullscreen-left 640 790 "$panel" >/dev/null || fail "the panel did not come back at 640,790"
	again=$(count 'edel-compositor: window full fullscreen')
	python3 ci/qmp.py key meta_l-f
	wait_more 'edel-compositor: window full fullscreen' "$again" || fail "Super+F did not make full fullscreen again"
	closed=$(count 'edel-compositor: unmapped window full')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window full' "$closed" || fail "Super+Q did not close full"
	shot fullscreen-left 640 790 "$panel" >/dev/null || fail "the panel did not come back after full closed"
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py key meta_l-t
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T did not open foot"
	went=$(count 'edel-compositor: window foot fullscreen')
	python3 ci/qmp.py key meta_l-f
	wait_more 'edel-compositor: window foot fullscreen' "$went" || fail "Super+F did not make foot fullscreen"
	wait_for 'DESKTOP-TEST: windows .* foot@0,0,1280x800!' || fail "foot does not cover the screen: $(value windows)"
	shot fullscreen 640 790 "!$panel" >/dev/null || fail "the panel still shows over fullscreen foot"
	left=$(count 'edel-compositor: window foot not fullscreen')
	python3 ci/qmp.py key meta_l-f
	wait_more 'edel-compositor: window foot not fullscreen' "$left" || fail "Super+F did not take foot out of fullscreen"
	shot fullscreen-left 640 790 "$panel" >/dev/null || fail "the panel did not come back after foot left fullscreen"
	closed=$(count 'edel-compositor: unmapped window foot')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window foot' "$closed" || fail "Super+Q did not close foot"
	guest 'busy close'
	# Each game's smoothness (M7.7d): a fullscreen window that draws on
	# every frame plays for 15 s in game mode; when it closes the
	# compositor logs its record and edel report shows its frames, within
	# 2 percent of the ones it drew at the screen's size.
	opened=$(count 'edel-compositor: window game fullscreen')
	guest 'game window'
	wait_more 'edel-compositor: window game fullscreen' "$opened" || fail "the window game did not go fullscreen"
	sleep 15
	kept=$(count 'edel-compositor: game edel.test.game: ')
	guest 'game close'
	wait_more 'edel-compositor: game edel.test.game: ' "$kept" || fail "the compositor logged no record of the game"
	n=$(count 'DESKTOP-TEST: game_frames ')
	guest 'game report'
	wait_more 'DESKTOP-TEST: game_frames ' "$n" || fail "game report did not answer"
	set -- $(value game_frames)
	shown=${1:-0} drawn=${2:-0}
	awk -v s="$shown" -v d="$drawn" 'BEGIN { x = s - d; if (x < 0) x = -x; exit !(d > 0 && x <= d * 0.02) }' ||
		fail "edel report shows $shown frames of the game, and it drew $drawn at the screen's size, more than 2 percent apart"
	record=$(tr -d '\r' <"$log" | grep -a -o 'edel-compositor: game edel.test.game: .*' | tail -n 1)
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "A game's smoothness (M7.7d): ${record#edel-compositor: }; edel report shows $shown frames, the game drew $drawn." >>"$GITHUB_STEP_SUMMARY"
		echo "Behind a fullscreen game (M7.7c): the compositor and shell-ui used $percent percent of a CPU over 30 s in game mode, $percent_off percent with it off; the hidden window got $((on_after - on_before)) frames, $((off_after - off_before)) with it off." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: full asked for fullscreen and covered the screen, panel too; Super+G turned game mode off and on, shown in the pop-up; Super+F took it out and back; foot went fullscreen and back with Super+F; behind a fullscreen game (M7.7c) the compositor and shell-ui used $percent percent of a CPU over 30 s, $percent_off percent with game mode off, the hidden window got $((on_after - on_before)) frames, $((off_after - off_before)) with it off, and edel update waited for the game; a game's record (M7.7d) showed $shown frames in edel report against the $drawn it drew"
}

case_wakeups() {
	# Idle wakeups (M7.16a): with the desktop idle, the compositor and
	# shell-ui together wake the processor at most desktop_idle_wakeups_per_second
	# times a second, counted as voluntary context switches over 60 s (a close
	# proxy: every wakeup takes the processor out of its deepest rest). Runs
	# right after one-screen, with no window open. The service answers
	# each part's number and the total last.
	n=$(count 'DESKTOP-TEST: desktop_wakeups_per_second ')
	guest 'wakeups'
	wait_more 'DESKTOP-TEST: desktop_wakeups_per_second ' "$n" 90 || fail "wakeups did not answer within 90 s"
	comp=$(value wakeups_compositor)
	shell=$(value wakeups_shell_ui)
	total=$(value desktop_wakeups_per_second)
	limit=$(budget desktop_idle_wakeups_per_second)
	awk -v p="$total" -v b="$limit" 'BEGIN { exit !(p != "" && p <= b) }' ||
		fail "the desktop woke the processor $total times a second while idle (compositor ${comp:-?}, shell-ui ${shell:-?}), over the budget of $limit"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Idle wakeups (M7.16a): the compositor woke the processor $comp times a second and shell-ui $shell, $total together, over 60 s with the desktop idle (budget $limit)." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: with the desktop idle for 60 s the compositor woke the processor $comp times a second and shell-ui $shell, $total together, within the budget of $limit a second"
}

case_memory() {
	# Compressed memory (M7.15): the service times 10 s of frames with the
	# desktop idle, then fills a tmpfs with text to all the available
	# memory and three quarters of the free swap, which fits only by
	# swapping to zram, while it times 10 s more. The fill must pass the
	# memory that was available, zram must hold some of it, and the frames
	# with memory full may be at most memory_full_p99_ms slower at p99 than
	# with it idle, so the machine stays responsive past its memory.
	n=$(count 'DESKTOP-TEST: memory_fill ')
	guest 'fill memory'
	wait_more 'DESKTOP-TEST: memory_fill ' "$n" 120 || fail "the memory fill did not finish within 120 s"
	line=$(value memory_fill)
	set -- $line
	filled=${1#filled_mib=} available=${2#available_mib=} mem=${3#mem_mib=} used=${4#zram_used_kib=} calm=${5#calm_p99_ms=} full=${6#full_p99_ms=}
	[ "${filled:-0}" -gt "${available:-0}" ] || fail "the fill wrote ${filled:-no} MiB, not past the ${available:-unknown} MiB of memory available ($line)"
	[ "${used:-0}" -gt 0 ] || fail "zram held nothing while memory was full ($line)"
	limit=$(budget memory_full_p99_ms)
	awk -v c="$calm" -v f="$full" -v b="$limit" 'BEGIN { exit !(c != "" && f != "" && f - c <= b) }' ||
		fail "with memory full the frames took ${full:-none} ms at p99 against ${calm:-none} ms idle, more than $limit ms slower ($line)"
	echo "PASS: ${filled} MiB filled past the ${available} MiB available of ${mem} MiB, zram held ${used} KiB, and the frames had p99 $full ms against $calm ms idle, within $limit ms"
}

case_device_power() {
	# Devices save power (M7.16d): PCI devices may sleep (graphics and the
	# management engine are left to their drivers), the SATA links rest
	# between commands where the controller offers it (the VM's AHCI does
	# not, so its hosts say unsupported, and a rule that did not run still
	# shows the old policy), the sound
	# chip sleeps after 10 s of silence, the NMI watchdog is off, and
	# Wi-Fi rests between packets (power save 3). The service reads them
	# from /sys, /proc and NetworkManager's config and prints them, so a
	# change to features/power or features/network that drops one shows here.
	n=$(count 'DESKTOP-TEST: device_power ')
	m=$(count 'DESKTOP-TEST: wifi_power ')
	guest 'device power'
	wait_more 'DESKTOP-TEST: device_power ' "$n" 20 || fail "the service did not read the devices' power settings"
	wait_more 'DESKTOP-TEST: wifi_power ' "$m" 20 || fail "the service did not read Wi-Fi's power save"
	power=$(value device_power)
	wifi=$(value wifi_power)
	set -- $power
	pci=${1#pci=} sata=${2#sata=} hda=${3#hda=} nmi=${4#nmi=}
	auto=${pci%%/*} all=${pci#*/}
	[ "$auto" = "$all" ] && [ "$all" -gt 0 ] ||
		fail "not every PCI device may sleep: $auto of $all have power/control auto ($power)"
	case "$sata" in
	none | med_power_with_dipm | unsupported | med_power_with_dipm,unsupported) ;;
	*) fail "a SATA link has the policy $sata, not med_power_with_dipm ($power)" ;;
	esac
	[ "$hda" = 10 ] || fail "the sound chip's power_save is $hda, not 10 s ($power)"
	[ "$nmi" = 0 ] || fail "the NMI watchdog is on ($power)"
	[ "$wifi" = 3 ] || fail "Wi-Fi's power save is ${wifi:-none}, not 3"
	echo "PASS: $auto of $all PCI devices may sleep (power/control auto), SATA links $sata, the sound chip sleeps after $hda s, the NMI watchdog is off, Wi-Fi's power save is $wifi"
}

case_screen_off() {
	# Screens off (M7.16b): with power.screen_off_minutes at 1, shell-ui asks
	# the compositor to turn every screen off after a minute without input.
	# The state file says screens_off and the kernel's CRTCs are all
	# inactive (DPMS is printed, not required). A key press turns them on again
	# within 10 s, and the frames for 5 s after that hold the frame budget
	# (the first presented frame carries the modeset, so it is left out).
	screens_line() {
		n=$(count 'DESKTOP-TEST: screens ')
		guest 'screens'
		wait_more 'DESKTOP-TEST: screens ' "$n" 20 || fail "the service did not read the screens"
		value screens
	}
	guest 'screen off soon'
	wait_for 'DESKTOP-TEST: ran screen off soon: 0' 20 || fail "the service did not set power.screen_off_minutes to 1"
	i=0
	while :; do
		line=$(screens_line)
		case "$line" in
		*off=true*active=0) break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 17 ] || fail "the screens did not go off after a minute idle (${line:-none})"
		sleep 5
	done
	python3 ci/qmp.py key shift
	i=0
	while :; do
		line=$(screens_line)
		case "$line" in
		*off=false*active=*1*) break ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "the screens did not come back on at a key press (${line:-none})"
		sleep 1
	done
	n=$(count 'DESKTOP-TEST: frame_wake_p99_ms ')
	guest 'frames after wake'
	wait_more 'DESKTOP-TEST: frame_wake_p99_ms ' "$n" 30 || fail "the service did not time the frames after the screens came back on"
	p99=$(value frame_wake_p99_ms)
	p50=$(value frame_wake_p50_ms)
	late=$(extra "$p99" "$p50")
	limit=$(budget frame_p99_extra_ms)
	awk -v m="$late" -v b="$limit" 'BEGIN { exit !(m != "" && m <= b) }' ||
		fail "the frames for 5 s after the screens came back on took ${p99:-none} ms at p99 against ${p50:-none} ms at the median, ${late:-none} ms late, over the budget of $limit ms"
	guest 'screen off reset'
	wait_for 'DESKTOP-TEST: ran screen off reset: 0' 20 || fail "the service did not reset power.screen_off_minutes"
	echo "PASS: the screens went off after a minute without input (the CRTCs inactive, the state file's screens_off true), a key press turned them on again (a CRTC active), and the frames for 5 s after waking had p99 $p99 ms against $p50 ms at the median, $late ms late, within the budget of $limit ms"
}

case_saver() {
	# The battery saver (M8.31): with power.saver at on, shell-ui decides the
	# saver is on and tells the compositor, which holds drawing at the Lite
	# tier (its log and the state file say so). The VM has no power profile,
	# so shell-ui says so and asks for none. With the key back at its
	# default, auto, and no battery in the VM, the saver goes off and the
	# compositor draws at its own tier again.
	guest 'saver on'
	wait_for 'DESKTOP-TEST: ran saver on: 0' 20 || fail "the service did not set power.saver to on"
	wait_for 'edel-shell-ui: battery saver on' || fail "shell-ui did not turn the battery saver on for power.saver=on"
	wait_for 'edel-compositor: battery saver on: tier lite' || fail "the compositor did not hold drawing at the Lite tier for the battery saver"
	wait_for 'edel-shell-ui: the battery saver is on, but this computer has no power profiles' || fail "shell-ui did not say the VM has no power profile for the battery saver"
	state_now && grep -q '^saver = true' "$dir/state-now.toml" && grep -q '^tier = "lite"' "$dir/state-now.toml" ||
		fail "the state file does not say saver = true and tier = \"lite\""
	n=$(count 'edel-shell-ui: battery saver off')
	m=$(count 'edel-compositor: battery saver off: tier')
	guest 'saver default'
	wait_for 'DESKTOP-TEST: ran saver default: 0' 20 || fail "the service did not reset power.saver"
	wait_more 'edel-shell-ui: battery saver off' "$n" || fail "shell-ui did not turn the battery saver off after power.saver was reset"
	wait_more 'edel-compositor: battery saver off: tier' "$m" || fail "the compositor did not give drawing its own tier back"
	state_now && grep -q '^saver = false' "$dir/state-now.toml" || fail "the state file does not say saver = false"
	echo "PASS: power.saver on turned the battery saver on in shell-ui and held the compositor at the Lite tier (the state file's saver = true, tier = \"lite\"), and shell-ui said the VM has no power profile for it; the default turned it off again (saver = false) and the compositor drew at its own tier"
}

case_clipboard() {
	# Clipboard history (M7.13): the test client clip copies a text on the
	# key 1 and another on 2, which shell-ui keeps in memory; Super+V opens
	# the list on the pointer's screen, kept as clipboard.png, and Down and
	# Return choose the first text copied, which shell-ui sets as the
	# selection and the compositor pastes into clip with Ctrl+V, so clip
	# prints it. With clipboard.history off nothing is kept and the list is
	# empty; a lock and unlock empties it too.
	mapped=$(count 'edel-compositor: mapped window clip')
	guest 'clip window'
	wait_more 'edel-compositor: mapped window clip' "$mapped" || fail "the window clip did not open"
	kept=$(count 'edel-shell-ui: clipboard kept a text of 17 bytes')
	python3 ci/qmp.py key 1
	wait_more 'edel-shell-ui: clipboard kept a text of 17 bytes' "$kept" || fail "shell-ui kept nothing of clip's first copy: $(tr -d '\r' <"$log" | grep -a 'clipboard' | tail -n 3)"
	kept=$(count 'edel-shell-ui: clipboard kept a text of 18 bytes, 2 kept')
	python3 ci/qmp.py key 2
	wait_more 'edel-shell-ui: clipboard kept a text of 18 bytes, 2 kept' "$kept" || fail "shell-ui did not keep clip's second copy: $(tr -d '\r' <"$log" | grep -a 'clipboard' | tail -n 3)"
	shown=$(count 'edel-shell-ui: clipboard history shown, 2 items')
	python3 ci/qmp.py key meta_l-v
	wait_for 'edel-compositor: clipboard history' || fail "Super+V did not reach the compositor's clipboard_history"
	wait_more 'edel-shell-ui: clipboard history shown, 2 items' "$shown" || fail "Super+V did not show the list of two"
	i=0
	until value layers | grep -q 'edel-clipboard@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no clipboard surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-clipboard@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-clipboard@//; s/[,x]/ /g')
	# The heading's middle, right of its word, is the card's own colour.
	shot clipboard $(($1 + $3 / 2)) $(($2 + 22)) "$(token panel)" >/dev/null ||
		fail "the list's card at $(($1 + $3 / 2)),$(($2 + 22)) is not the panel's colour"
	pasted=$(count 'edel-compositor: pasted into window clip')
	python3 ci/qmp.py key down
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: pasted into window clip' "$pasted" || fail "Return in the list pasted nothing into clip"
	i=0
	until guest 'clip log' && sleep 0.5 && value clip | grep -q 'pasted first copied text'; do
		i=$((i + 1))
		[ "$i" -lt 20 ] || fail "clip did not print the first text pasted: $(value clip)"
	done
	# Off: nothing is kept and the list is empty.
	off=$(count 'edel-shell-ui: clipboard history off')
	guest 'clipboard off'
	wait_more 'edel-shell-ui: clipboard history off' "$off" || fail "shell-ui did not follow clipboard.history = false"
	python3 ci/qmp.py key 1
	empty=$(count 'edel-shell-ui: clipboard history shown, 0 items')
	python3 ci/qmp.py key meta_l-v
	wait_more 'edel-shell-ui: clipboard history shown, 0 items' "$empty" || fail "with clipboard.history off the list was not empty"
	python3 ci/qmp.py screendump "$dir/clipboard-off.png"
	python3 ci/qmp.py key esc
	wait_for 'edel-shell-ui: clipboard history hidden' || fail "Escape did not close the list"
	on=$(count 'edel-shell-ui: clipboard history on')
	guest 'clipboard on'
	wait_more 'edel-shell-ui: clipboard history on' "$on" || fail "shell-ui did not follow clipboard.history coming back"
	# A lock and unlock empty it.
	kept=$(count 'edel-shell-ui: clipboard kept a text')
	python3 ci/qmp.py key 2
	wait_more 'edel-shell-ui: clipboard kept a text' "$kept" || fail "shell-ui kept nothing once clipboard.history was on again"
	guest 'lock password'
	wait_for 'DESKTOP-TEST: ran lock password: 0' || fail "ci's password could not be set"
	emptied=$(count 'edel-shell-ui: clipboard history emptied, the screen locked')
	locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$locked" || fail "Super+L did not lock the screen"
	wait_more 'edel-shell-ui: clipboard history emptied, the screen locked' "$emptied" || fail "the lock did not empty the list"
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" || fail "ci's password did not unlock the screen"
	empty=$(count 'edel-shell-ui: clipboard history shown, 0 items')
	python3 ci/qmp.py key meta_l-v
	wait_more 'edel-shell-ui: clipboard history shown, 0 items' "$empty" || fail "the list was not empty after the lock"
	python3 ci/qmp.py key esc
	closed=$(count 'edel-compositor: unmapped window clip')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window clip' "$closed" || fail "Super+Q did not close clip"
	echo "PASS: two copies kept, Super+V listed them (clipboard.png), Return pasted the first into clip; off kept nothing; the lock emptied the list"
}

# late_why LINE: from the game stand-in's line, how much of the
# processors' time the host took from the VM while it timed its frames
# (steal_percent, the test service), so a late p99 between frames shows
# the runner's part. The line is long, so the cases wait for its end, the
# steal, as the serial console may still be writing it.
late_why() {
	steal=$(echo "$1" | sed -n 's/.*steal_percent=\([0-9.]*\).*/\1/p')
	echo "${steal:-unknown} percent of the processors' time taken by the host"
}

# our_work SEEN: waits for the compositor's record of the timed game
# stand-in, the SEENth and later (M7.7e), and sets work_median, work_slow
# and work_frames from its end: how long the compositor itself took to
# draw each frame of the game's screen, the median and the slowest 1
# percent in ms, over how many frames.
our_work() {
	wait_more 'edel-compositor: game edel-testclient: ' "$1" 10 || fail "the compositor logged no record of the timed game stand-in"
	record=$(tr -d '\r' <"$log" | grep -a -o 'edel-compositor: game edel-testclient: .*' | tail -n 1)
	work_median=$(echo "$record" | sed -n 's/.*our work per frame median \([0-9.]*\) ms.*/\1/p')
	work_slow=$(echo "$record" | sed -n 's/.*our work per frame median [0-9.]* ms, slowest 1% \([0-9.]*\) ms.*/\1/p')
	work_frames=$(echo "$record" | sed -n 's/.* over \([0-9]*\) frames$/\1/p')
	[ -n "$work_median" ] && [ -n "$work_slow" ] && [ -n "$work_frames" ] || fail "the compositor's record of the timed game stand-in lacks its work per frame: $record"
}

# smooth_games: how many times a case times the game: at most twice, the
# better counting, or as often as smooth-compare.sh asks (SMOOTH_GAMES),
# every one kept as a "CASE MS" line in $dir/smooth-times and none judged.
smooth_games() {
	seq 1 "${SMOOTH_GAMES:-2}"
}

# smooth_over CASE WHY: both games of CASE were over the limit. Where
# desktop-part.sh runs the case (SMOOTH_COMPARE=1), it is noted and the
# part goes on: a slow runner puts any version over (2026-12-22), so
# smooth-compare.sh then plays this version and a fixed smooth one
# in turn on this runner and judges. Run by hand, the case fails here.
smooth_over() {
	[ "${SMOOTH_COMPARE:-}" = 1 ] || fail "$2"
	echo "$1" >>"$dir/smooth-over"
	echo "OVER: $2; compared with the reference once the part is done"
}

case_smoothness() {
	# The smoothness gate (M7.7e): a game stand-in, fullscreen and drawing on
	# every frame, with game mode on (the VM has no battery), times 1200
	# frames as the screen presented them, after its first 0.5 s, the
	# window's open animation, which the client keeps apart and reports
	# (smooth.rs), and the compositor times its own work on each frame of
	# the game's screen, from starting to draw it to handing it to the
	# display, which its record of the game ends with (games.rs). The
	# slowest 1 percent of our work may come at most game_work_p99_extra_ms
	# after its median: that is the stutter our drawing adds. Its median is
	# the runner's pace, as CI's VM draws in software (about 11 ms a frame
	# of 1280x800 under llvmpipe on 2026-11-03), so it is reported, not
	# judged.
	# The time between the frames is reported, not judged: the VM's screen
	# has no refresh of its own, so it is the runner's pace, and a shared
	# runner's hiccups put its p99 2.6 to 5.1 ms after the median on code
	# that passes elsewhere (ci/budgets.toml says how much). The share of
	# frames that went straight to the screen must not fall below
	# game_direct_percent_floor. A run over a budget is measured once more
	# and the better run counts; when both are over the limit, smooth_over
	# says what happens. No screenshot is taken while frames are timed, as
	# one stalls the VM.
	limit=$(budget game_work_p99_extra_ms)
	floor=$(budget game_direct_percent_floor)
	best=''
	for run in $(smooth_games); do
		playing=$(count 'edel-compositor: a game is playing; the desktop steps aside')
		ended=$(count 'edel-compositor: the game ended; the desktop is back')
		kept=$(count 'edel-compositor: game edel-testclient: ')
		n=$(count 'DESKTOP-TEST: smooth (none: |.* steal_percent=([0-9]+[.][0-9]|unknown)$)')
		guest 'smooth game'
		wait_more 'edel-compositor: a game is playing; the desktop steps aside' "$playing" 30 ||
			fail "the game stand-in did not play as a game (run $run)"
		wait_more 'DESKTOP-TEST: smooth (none: |.* steal_percent=([0-9]+[.][0-9]|unknown)$)' "$n" 90 || fail "the game stand-in gave no result within 90 s (run $run)"
		line=$(value smooth)
		case $line in
		frames=*) ;;
		*) fail "the game stand-in failed (run $run): $line" ;;
		esac
		wait_more 'edel-compositor: the game ended; the desktop is back' "$ended" 10 ||
			fail "the desktop did not come back after the game stand-in ended (run $run)"
		our_work "$kept"
		late=$(awk -v p="$work_slow" -v m="$work_median" 'BEGIN { printf "%.2f", p - m }')
		echo "smoothness $late" >>"$dir/smooth-times"
		frames=$(echo "$line" | sed -n 's/.*frames=\([0-9]*\).*/\1/p')
		median=$(echo "$line" | sed -n 's/.*median_ms=\([0-9.]*\).*/\1/p')
		p99=$(echo "$line" | sed -n 's/.*p99_ms=\([0-9.]*\).*/\1/p')
		slowest=$(echo "$line" | sed -n 's/.*slowest_ms=\([0-9.]*\).*/\1/p')
		direct=$(echo "$line" | sed -n 's/.*direct=\([0-9]*\).*/\1/p')
		discarded=$(echo "$line" | sed -n 's/.*discarded=\([0-9]*\).*/\1/p')
		settle=$(echo "$line" | sed -n 's/.*opening_intervals=\([0-9]*\) opening_worst_ms=\([0-9.]*\).*/\1 intervals of the first 0.5 s apart, the slowest \2 ms/p')
		[ -n "$frames" ] && [ -n "$median" ] && [ -n "$p99" ] && [ -n "$direct" ] || fail "the game stand-in's line lacks a number (run $run): $line"
		extra=$(awk -v p="$p99" -v m="$median" 'BEGIN { printf "%.1f", p - m }')
		share=$(awk -v d="$direct" -v f="$frames" 'BEGIN { printf "%.1f", d * 100 / (f + 1) }')
		echo "smoothness run $run: our work per frame median $work_median ms, slowest 1 percent $work_slow ms ($late ms after the median) over $work_frames frames; between frames median $median ms, p99 $p99 ms ($extra ms slower than the median), slowest $slowest ms, $direct of $((frames + 1)) frames straight to the screen ($share percent), $discarded discarded; ${settle:-no start kept apart}; $(late_why "$line")"
		# The better run: the less our slowest frames came after our median.
		if [ -z "$best" ] || awk -v p="$late" -v q="${best%% *}" 'BEGIN { exit !(p < q) }'; then
			best="$late $slowest $share $discarded $median $p99 $work_median $work_frames $extra $work_slow"
		fi
		set -- $best
		[ -z "${SMOOTH_GAMES:-}" ] && awk -v p="$1" -v b="$limit" -v s="$3" -v f="$floor" 'BEGIN { exit !(p != "" && p <= b && s >= f) }' && break
	done
	set -- $best
	if [ -n "${SMOOTH_GAMES:-}" ]; then
		echo "PASS: timed $SMOOTH_GAMES games for smooth-compare.sh"
		return 0
	fi
	awk -v s="$3" -v f="$floor" 'BEGIN { exit !(s != "" && s >= f) }' ||
		fail "fewer of a game's frames went straight to the screen than the budget: $3 percent (floor $floor percent)"
	if ! awk -v p="$1" -v b="$limit" 'BEGIN { exit !(p != "" && p <= b) }'; then
		smooth_over smoothness "our work on a game's frames is worse than its budget in both runs: the better run's slowest 1 percent of our work took ${10} ms, $1 ms after its median $7 ms (budget $limit ms) over $8 frames"
		return 0
	fi
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Smoothness (M7.7e): our work on a game's frames median $7 ms, slowest 1 percent ${10} ms, $1 ms after the median (budget $limit ms) over $8 frames; between frames median $5 ms, p99 $6 ms ($9 ms after the median, the runner's pace, not judged), slowest $2 ms, $3 percent straight to the screen (floor $floor percent), $4 discarded." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: a fullscreen game stand-in in game mode: our work on its frames took median $7 ms, slowest 1 percent ${10} ms, $1 ms after the median (budget $limit ms) over $8 frames; between frames p99 $6 ms, $9 ms slower than the median $5 ms, slowest $2 ms, $3 percent straight to the screen (floor $floor percent)"
}

case_frame_rate() {
	# The frame rate overlay (M8.27): over a fullscreen game stand-in in
	# game mode (the VM has no battery), Super+Shift+G shows the compositor's
	# panel of the game's frame rate, frame time and slowest 1 percent with
	# a graph in the upper left corner, kept as frame-rate.png, the rest of
	# the screen the game's colour; nothing is put into the game. With it
	# on, the smoothness gate's game is timed again and the slowest 1
	# percent of our work on its frames, the overlay's drawing included, may
	# come at most game_work_p99_extra_ms after its median (the frames are composited now, so the
	# direct share is not asked); a run over is measured once more.
	# Super+Shift+G hides it again.
	limit=$(budget game_work_p99_extra_ms)
	playing=$(count 'edel-compositor: a game is playing; the desktop steps aside')
	guest 'frame rate game'
	wait_more 'edel-compositor: a game is playing; the desktop steps aside' "$playing" 30 ||
		fail "the game stand-in did not play as a game"
	on=$(count 'edel-compositor: the frame rate overlay on [(]Super[+]Shift[+]G[)]')
	shows=$(count 'edel-compositor: the frame rate overlay shows ')
	python3 ci/qmp.py key meta_l-shift-g
	wait_more 'edel-compositor: the frame rate overlay on [(]Super[+]Shift[+]G[)]' "$on" || fail "Super+Shift+G did not turn the frame rate overlay on"
	wait_more 'edel-compositor: the frame rate overlay shows ' "$shows" 20 || fail "the overlay showed no numbers over the game"
	numbers=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: the frame rate overlay shows ' | tail -n 1)
	case "$numbers" in
	*'shows '[0-9]*' fps, '[0-9]*.[0-9]' ms   1% '[0-9]*.[0-9]' ms') ;;
	*) fail "the overlay's numbers do not read as a frame rate, a frame time and the slowest 1 percent: $numbers" ;;
	esac
	# The stand-in draws its colour and the colour's inverse on alternate
	# frames (--busy), so either is the game; a picture can catch either.
	corner=$(shot frame-rate 100 24 '!7a3fb0') && [ "$corner" != 85c04f ] ||
		fail "the upper left corner shows the game, not the overlay (frame-rate.png)"
	shot frame-rate 640 600 '7a3fb0|85c04f' >/dev/null || fail "the middle of the screen is not the game's colour with the overlay on (frame-rate.png)"
	ended=$(count 'edel-compositor: the game ended; the desktop is back')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: the game ended; the desktop is back' "$ended" 10 || fail "Super+Q did not end the game stand-in"
	best=''
	for run in $(smooth_games); do
		playing=$(count 'edel-compositor: a game is playing; the desktop steps aside')
		ended=$(count 'edel-compositor: the game ended; the desktop is back')
		kept=$(count 'edel-compositor: game edel-testclient: ')
		n=$(count 'DESKTOP-TEST: smooth (none: |.* steal_percent=([0-9]+[.][0-9]|unknown)$)')
		guest 'smooth game'
		wait_more 'edel-compositor: a game is playing; the desktop steps aside' "$playing" 30 ||
			fail "the timed game stand-in did not play as a game (run $run)"
		wait_more 'DESKTOP-TEST: smooth (none: |.* steal_percent=([0-9]+[.][0-9]|unknown)$)' "$n" 90 || fail "the timed game stand-in gave no result within 90 s (run $run)"
		line=$(value smooth)
		median=$(echo "$line" | sed -n 's/.*median_ms=\([0-9.]*\).*/\1/p')
		p99=$(echo "$line" | sed -n 's/.*p99_ms=\([0-9.]*\).*/\1/p')
		[ -n "$median" ] && [ -n "$p99" ] || fail "the timed game stand-in failed (run $run): $line"
		wait_more 'edel-compositor: the game ended; the desktop is back' "$ended" 10 ||
			fail "the desktop did not come back after the timed game stand-in ended (run $run)"
		our_work "$kept"
		late=$(awk -v p="$work_slow" -v m="$work_median" 'BEGIN { printf "%.2f", p - m }')
		echo "frame-rate $late" >>"$dir/smooth-times"
		settle=$(echo "$line" | sed -n 's/.*opening_intervals=\([0-9]*\) opening_worst_ms=\([0-9.]*\).*/\1 intervals of the first 0.5 s apart, the slowest \2 ms/p')
		extra=$(awk -v p="$p99" -v m="$median" 'BEGIN { printf "%.1f", p - m }')
		echo "frame rate overlay on, run $run: our work per frame median $work_median ms, slowest 1 percent $work_slow ms ($late ms after the median) over $work_frames frames; between frames median $median ms, p99 $p99 ms ($extra ms slower than the median); ${settle:-no start kept apart}; $(late_why "$line")"
		if [ -z "$best" ] || awk -v p="$late" -v q="${best%% *}" 'BEGIN { exit !(p < q) }'; then
			best="$late $work_median $work_frames $p99 $extra $work_slow"
		fi
		[ -z "${SMOOTH_GAMES:-}" ] && awk -v p="${best%% *}" -v b="$limit" 'BEGIN { exit !(p <= b) }' && break
	done
	set -- $best
	over=''
	[ -n "${SMOOTH_GAMES:-}" ] || awk -v p="$1" -v b="$limit" 'BEGIN { exit !(p <= b) }' || over=1
	[ -z "$over" ] ||
		smooth_over frame-rate "with the frame rate overlay on, the slowest 1 percent of our work on a game's frames took $6 ms, $1 ms after its median $2 ms, in the better of two runs (budget $limit ms) over $3 frames"
	off=$(count 'edel-compositor: the frame rate overlay off [(]Super[+]Shift[+]G[)]')
	python3 ci/qmp.py key meta_l-shift-g
	wait_more 'edel-compositor: the frame rate overlay off [(]Super[+]Shift[+]G[)]' "$off" || fail "Super+Shift+G did not turn the frame rate overlay off"
	[ -z "$over" ] || return 0
	if [ -n "${SMOOTH_GAMES:-}" ]; then
		echo "PASS: timed $SMOOTH_GAMES games with the frame rate overlay on for smooth-compare.sh"
		return 0
	fi
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Frame rate overlay (M8.27): ${numbers#*shows }; with it on our work on a game's frames took median $2 ms, slowest 1 percent $6 ms, $1 ms after the median (budget $limit ms) over $3 frames; between frames p99 $4 ms, $5 ms after the median (not judged)." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: Super+Shift+G showed the frame rate overlay over a fullscreen game in game mode (${numbers#*shows }, frame-rate.png), and with it on our work on a game's frames took median $2 ms, slowest 1 percent $6 ms, $1 ms after the median (budget $limit ms) over $3 frames; Super+Shift+G hid it"
}

case_keyring() {
	# The keyring (M7.18): the session starts oo7's daemon, opened with no
	# prompt by the key the login handed it; a secret stored as ci through
	# the Secret Service and one by a Flatpak app through the Secret portal,
	# the daemon and the portal stopped and started again as a login does,
	# the secrets, kept in ci's home, read back the same.
	asked=$(count 'DESKTOP-TEST: keyring_running ')
	guest 'keyring running'
	wait_more 'DESKTOP-TEST: keyring_running ' "$asked" || fail "the service did not look for the keyring"
	[ "$(value keyring_running)" = yes ] || fail "the session did not start oo7-daemon, or it ended; what was there: $(value keyring_diag)"
	asked=$(count 'DESKTOP-TEST: keyring_store ')
	guest 'keyring store'
	wait_more 'DESKTOP-TEST: keyring_store ' "$asked" 60 || fail "the service did not store a secret"
	case "$(value keyring_store)" in
	"0 "* | 0) ;;
	*) fail "oo7-cli store failed as ci: $(value keyring_store); what was there: $(value keyring_diag)" ;;
	esac
	# A Flatpak app's secret goes through the Secret portal into the app's
	# own keyring file, opened by a key the portal keeps in ci's keyring.
	asked=$(count 'DESKTOP-TEST: keyring_app_store ')
	guest 'keyring app store'
	wait_more 'DESKTOP-TEST: keyring_app_store ' "$asked" 90 || fail "the service did not store a secret for Test A"
	case "$(value keyring_app_store)" in
	"0 default.keyring"*) ;;
	*) fail "Test A's secret-tool did not keep a secret through the Secret portal: $(value keyring_app_store); what was there: $(value keyring_diag)" ;;
	esac
	asked=$(count 'DESKTOP-TEST: keyring_stopped ')
	guest 'keyring stop'
	wait_more 'DESKTOP-TEST: keyring_stopped ' "$asked" || fail "the service did not stop the keyring"
	[ "$(value keyring_stopped)" = yes ] || fail "oo7-daemon did not stop"
	asked=$(count 'DESKTOP-TEST: keyring_started ')
	guest 'keyring start'
	wait_more 'DESKTOP-TEST: keyring_started ' "$asked" 30 || fail "the service did not start the keyring again"
	[ "$(value keyring_started)" = yes ] || fail "edel boot keyring did not start oo7-daemon again"
	asked=$(count 'DESKTOP-TEST: keyring_lookup ')
	guest 'keyring lookup'
	wait_more 'DESKTOP-TEST: keyring_lookup ' "$asked" 60 || fail "the service did not read the secret back"
	got=$(value keyring_lookup | sed 's/ *$//')
	[ "$got" = edel-keyring-test ] || fail "the keyring, started again, did not give back the secret: $got"
	asked=$(count 'DESKTOP-TEST: keyring_app_lookup ')
	guest 'keyring app lookup'
	wait_more 'DESKTOP-TEST: keyring_app_lookup ' "$asked" 90 || fail "the service did not read Test A's secret back"
	got=$(value keyring_app_lookup | sed 's/ *$//')
	[ "$got" = edel-keyring-app ] || fail "Test A, with the keyring and the portal started again, did not get its secret back: $got"
	echo "PASS: the session started oo7, opened with no prompt by the session's key; a secret stored as ci through the Secret Service and one Test A stored through the Secret portal read back the same after the daemon and the portal stopped and started again with that key"
}

# files_case WHAT: the guest's edel-files-test, whose every FAIL line fails
# the case.
files_case() {
	before=$(count "ran files $1: ")
	guest "files $1"
	wait_more "ran files $1: " "$before" 240 || fail "the test of $1 did not end: $(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: files //p' | tail -n 5)"
	tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: files /  /p' | tail -n 12
	tr -d '\r' <"$log" | grep 'DESKTOP-TEST: files ' | tail -n 1 | grep -q 'files 0 failed$' || fail "$2; the FAIL lines above say what"
}

case_disks() {
	# A USB stick (M8.118): plugged in while the session runs, it is a
	# place the person opens, writes on and ejects, and the file they wrote
	# is on it after; the computer's own disk is never one, nor is anybody
	# but the person at the machine let in. Then locked with a password,
	# and pulled out while it is open.
	stick=$dir/usb-stick-used.img
	rm -f "$stick"
	cp out/desktop-test/usb-stick.img "$stick"
	python3 ci/qmp.py plug holiday "$PWD/$stick"
	files_case "disk HOLIDAY" "a USB disk does not open as it should"
	grep -aq 'from edel' "$stick" || fail "what the person wrote on the USB disk is not on it after it was ejected"
	files_case "locked HOLIDAY" "a disk locked with a password does not open as it should"
	python3 ci/qmp.py unplug holiday
	files_case "gone LOCKED" "a disk pulled out while it is open leaves something behind"
	# Windows disks (NTFS): one that Windows closed is written on. One
	# marked for a check and one of a Windows that sleeps open for reading
	# only, and not a byte of them changes.
	stick=$dir/usb-windows-used.img
	rm -f "$stick"
	cp out/desktop-test/usb-windows.img "$stick"
	python3 ci/qmp.py plug windows "$PWD/$stick"
	files_case "windows WINDOWS" "a Windows disk does not open as it should"
	grep -aq 'from edel' "$stick" || fail "what the person wrote on the Windows disk is not on it after it was ejected"
	for name in unchecked asleep; do
		stick=$dir/usb-$name-used.img
		rm -f "$stick"
		cp "out/desktop-test/usb-$name.img" "$stick"
		python3 ci/qmp.py plug "$name" "$PWD/$stick"
		files_case "unfinished $(echo "$name" | tr a-z A-Z)" "a Windows disk that is not finished ($name) does not open for reading only"
		cmp "$stick" "out/desktop-test/usb-$name.img" || fail "opening the Windows disk that is not finished ($name) changed it"
	done
	echo "PASS: a USB disk plugged in shows up, opens, takes a file and is ejected with it; the computer's own disk stays closed, and so does the stick for anybody not at the machine; locked, it opens with its password alone, and pulled out while open it leaves nothing; a Windows disk is written on, and only read, unchanged, when its Windows sleeps or it is marked for a check"
}

case_servers() {
	# Files on servers (M8.118), and a zip as a folder.
	rm -f "$dir/dav-port"
	python3 ci/dav-serve.py "$dir/dav-port" &
	dav=$!
	i=0
	while [ ! -s "$dir/dav-port" ] && [ "$i" -lt 50 ]; do
		sleep 0.2
		i=$((i + 1))
	done
	files_case "servers $(cat "$dir/dav-port")" "a server or a zip does not open as it should"
	kill "$dav"
	echo "PASS: a file went to an SFTP, an FTP, a Windows and a WebDAV server and came back the same, and a zip opened like a folder"
}

case_portal() {
	# The settings portal (M5.5a): an app asking xdg-desktop-portal for
	# the colour scheme and the accent hears shell-ui's answer, from the
	# tokens: prefer light, 2, the release's default (M5.12a), and the
	# light accent as three numbers from 0 to 1, each cut to two places.
	guest 'portal read'
	wait_for 'DESKTOP-TEST: portal accent-color ' 60 || fail "the service did not hear back from the portal"
	scheme=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: portal color-scheme //p' | tail -n 1)
	accent=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: portal accent-color //p' | tail -n 1)
	case "$scheme" in
	"(<uint32 2>,)"*) ;;
	*) fail "the portal's colour scheme is not prefer light: $scheme" ;;
	esac
	hex=$(token accent)
	want=$(echo "$hex" | awk '{
		for (i = 0; i < 3; i++) {
			v = 0
			for (j = 1; j <= 2; j++) v = v * 16 + index("0123456789abcdef", substr($0, 2 * i + j, 1)) - 1
			printf "%s0\\.%02d[0-9]*", (i ? ", " : ""), int(v / 255 * 100)
		}
	}')
	echo "$accent" | grep -qE "^\\(<\\($want\\)>,\\)" ||
		fail "the portal's accent is not the tokens' #$hex: $accent"
	echo "PASS: an app asking xdg-desktop-portal heard shell-ui's answer: colour scheme $scheme and accent $accent"
}

case_touch() {
	# Touch mode (M9.6): a 2-in-1's tablet-mode switch on uinput, which
	# edel-testclient --tablet-mode turns on as root for 10 s and off (the
	# test service's `tablet on`). The compositor hears it and tells
	# shell-ui, which tells apps through the settings portal: an app's
	# ReadOne of io.github.alimardon123.edel touch-mode is true while the
	# switch is on and false after, and Settings, open meanwhile, grows its
	# rows for touch and back. Kept as touch.png, Settings in touch mode.
	touch_read false
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'touch window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Sound page"
	on=$(count 'edel-compositor: tablet mode on')
	told=$(count 'edel-shell-ui: touch mode on told to apps')
	off=$(count 'edel-shell-ui: touch mode off told to apps')
	guest 'tablet on'
	wait_more 'edel-compositor: tablet mode on' "$on" || touch_fail "the compositor did not hear the tablet-mode switch"
	wait_more 'edel-shell-ui: touch mode on told to apps' "$told" || touch_fail "shell-ui did not tell apps touch mode is on"
	touch_read true
	touch_rows 'rows sized for touch$' || touch_fail "Settings did not size its rows for touch"
	python3 ci/qmp.py screendump "$dir/touch.png"
	wait_more 'edel-shell-ui: touch mode off told to apps' "$off" 20 || touch_fail "shell-ui did not tell apps touch mode is off when the switch went off"
	touch_read false
	touch_rows 'rows sized for a pointer$' || touch_fail "Settings did not size its rows for a pointer again"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	echo "PASS: the tablet-mode switch turned touch mode on and off: the portal's io.github.alimardon123.edel touch-mode read true, then false, and Settings sized its rows for touch and back (touch.png); $(value touch_log)"
}

case_taps() {
	# Touch screens (M9.5): a touch screen on uinput (edel-testclient
	# --taps, the test service's `taps X,Y`) taps as a mouse clicks. Two
	# test clients, tapa and tapb, open; a tap on a part of tapa that tapb
	# does not cover focuses tapa, and a tap on each one's close button,
	# the bar's rightmost 28 px, closes it, as the state file and the
	# compositor's unmap lines show.
	opened=$(count 'edel-compositor: mapped window tapb')
	guest 'tap windows'
	wait_more 'edel-compositor: mapped window tapb' "$opened" 30 || fail "the test clients tapa and tapb did not open"
	state_now || fail "the state file could not be read"
	taps_place tapa || fail "tapa has no place of its own to tap: $(cat "$dir/taps.now")"
	read -r x y w h at how <"$dir/taps.now"
	tap "$at"
	tries=0
	until state_now && taps_place tapa && [ "$(cut -d' ' -f6 "$dir/taps.now")" = focused ]; do
		tries=$((tries + 1))
		[ "$tries" -lt 5 ] || fail "a tap at $at did not focus tapa: $(cat "$dir/taps.now")"
		sleep 1
	done
	for name in tapa tapb; do
		state_now || fail "the state file could not be read"
		taps_place "$name" || fail "$name has no place: $(cat "$dir/taps.now")"
		read -r x y w h spot how <"$dir/taps.now"
		closed=$(count "edel-compositor: unmapped window $name")
		tap "$((x + w - 13)),$((y - 14))"
		wait_more "edel-compositor: unmapped window $name" "$closed" ||
			fail "a tap on $name's close button at $((x + w - 13)),$((y - 14)) did not close it"
	done
	echo "PASS: a touch screen's tap at $at focused tapa, and taps on tapa's and tapb's close buttons closed them; $(value taps_done)"
}

# tap X,Y: the touch screen taps there and the test waits until it has.
tap() {
	tapped=$(count 'DESKTOP-TEST: taps_done ')
	guest "taps $1"
	wait_more 'DESKTOP-TEST: taps_done ' "$tapped" 30 || fail "the touch screen did not tap $1"
	case "$(value taps_done)" in
	"0 tapped $1"*) ;;
	*) fail "the touch screen could not tap $1: $(value taps_done)" ;;
	esac
}

# taps_place NAME: writes NAME's x, y, width and height from the last
# state file (state_now), a point on it no other window covers as X,Y,
# and focused or unfocused, into $dir/taps.now; fails when it has none.
taps_place() {
	python3 - "$dir/state-now.toml" "$1" >"$dir/taps.now" <<-'EOF'
		import sys, tomllib
		windows = tomllib.load(open(sys.argv[1], "rb")).get("windows", [])
		mine = [w for w in windows if w["title"] == sys.argv[2]]
		if not mine:
		    print(f"no window {sys.argv[2]} in {[w['title'] for w in windows]}")
		    sys.exit(1)
		me = mine[0]
		others = [w for w in windows if w is not me and w["workspace"] == me["workspace"]]
		# A window's title bar, 28 px above it, covers too.
		def covered(x, y):
		    return any(o["x"] <= x < o["x"] + o["width"] and o["y"] - 28 * o.get("title_bar", False) <= y < o["y"] + o["height"] for o in others)
		# Every 8 px across the window, as a newer window cascades only
		# 32 px over it and leaves just a strip along its top and left.
		spots = [(me["x"] + a, me["y"] + b) for b in range(8, me["height"], 8) for a in range(8, me["width"], 8)]
		free = [s for s in spots if not covered(*s)]
		at = f"{free[0][0]},{free[0][1]}" if free else "none"
		print(me["x"], me["y"], me["width"], me["height"], at, "focused" if me["focused"] else "unfocused")
		sys.exit(0 if free else 1)
	EOF
}

# touch_read WANT: the settings portal's touch-mode must read WANT (true or
# false) within 10 tries a second apart. Its count is its own, not i,
# which wait_more sets: a shared one would start again on every try.
touch_read() {
	tries=0
	while :; do
		asked=$(count 'DESKTOP-TEST: touch_mode ')
		guest 'touch read'
		wait_more 'DESKTOP-TEST: touch_mode ' "$asked" || touch_fail "the service did not hear back from the portal"
		case "$(value touch_mode)" in
		"(<$1>,)"*) return 0 ;;
		esac
		tries=$((tries + 1))
		[ "$tries" -lt 10 ] || touch_fail "the portal's touch-mode is not $1: $(value touch_mode)"
		sleep 1
	done
}

# touch_rows PATTERN: Settings' latest `rows sized` line, read through the
# test service (its log's lines joined by `|`), must match PATTERN within
# 10 tries a second apart.
touch_rows() {
	tries=0
	while :; do
		asked=$(count 'DESKTOP-TEST: touch_log ')
		guest 'touch log'
		wait_more 'DESKTOP-TEST: touch_log ' "$asked" || return 1
		value touch_log | sed 's/; tablet: .*//' | tr '|' '\n' | sed 's/ *$//' |
			grep 'rows sized' | tail -n 1 | grep -qE "$1" && return 0
		tries=$((tries + 1))
		[ "$tries" -lt 10 ] || return 1
		sleep 1
	done
}

touch_fail() {
	fail "$1; Settings and the test client said: $(value touch_log)"
}

case_own_bars() {
	# Apps' own title bars (M6.16): a GTK or libadwaita app reads the header
	# bars' button layout from the settings portal, so it puts its buttons
	# where ours are, and its window glyphs come from the Edel icon theme.
	# The release's layout is Classic's, the buttons on the right; with
	# layout.window_buttons = left they go to the left, and the reset puts
	# them back. Each change is told to apps by shell-ui, which logs it.
	layout_of() {
		tr -d '\r' <"$log" | sed -n "s/.*DESKTOP-TEST: portal button-layout (<'\([^']*\)'>,).*/\1/p" | tail -n 1
	}
	# headerbar_line LAYOUT: waits until the header bar window's latest line
	# gives the decoration layout LAYOUT and a close button. The window prints
	# a line each time GTK lays its header bar out anew, so this asks for the
	# latest one up to 30 times, a second apart.
	headerbar_line() {
		i=0
		while [ "$i" -lt 30 ]; do
			guest 'headerbar log'
			sleep 1
			headerbar=$(value headerbar_log)
			echo "$headerbar" | grep -q "layout $1 close [^n]" && return 0
			i=$((i + 1))
		done
		fail "the header bar window did not lay out with the layout $1: ${headerbar:-nothing}"
	}
	# headerbar_place: from the latest line, the close button's box in its
	# window (cx, cy, cw, ch, from the window's corner) and the glyph's file
	# (icon); from the compositor's windows, the window's place on the screen
	# (wx, wy, ww, wh). Fails when one of them is missing.
	headerbar_place() {
		set -- $(echo "$headerbar" | sed -n 's/.* close \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\) .*/\1 \2 \3 \4/p')
		cx=$1 cy=$2 cw=$3 ch=$4
		icon=$(echo "$headerbar" | sed -n 's/.* icon //p')
		wait_for 'DESKTOP-TEST: windows .*headerbar@' 20 ||
			fail "the compositor's windows hold no headerbar window: $(value windows)"
		set -- $(value windows | grep -o 'headerbar@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | head -n 1 | sed 's/headerbar@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\)/\1 \2 \3 \4/')
		wx=$1 wy=$2 ww=$3 wh=$4
		for v in "$cx" "$cy" "$cw" "$ch" "$wx" "$wy" "$ww" "$wh"; do
			[ -n "$v" ] || fail "the header bar's close button or window has no place: $headerbar; windows: $(value windows)"
		done
	}
	# cross_drawn FILE WHEN: the close button's cross is drawn in the
	# screenshot FILE: the button's middle, where the arms meet, is darker
	# than the bar 12 px above it by more than 80 in a channel, and 5 px
	# above the middle, between the arms, is the bar again (within 30), so
	# the glyph is neither missing nor a filled box, as GTK drew stroked
	# glyphs (M6.16).
	cross_drawn() {
		mx=$((wx + cx + cw / 2)) my=$((wy + cy + ch / 2))
		bar=$(python3 ci/qmp.py pixel "$1" "$mx" $((my - 12)))
		mid=$(python3 ci/qmp.py pixel "$1" "$mx" "$my")
		gap=$(python3 ci/qmp.py pixel "$1" "$mx" $((my - 5)))
		apart() {
			python3 -c 'import sys; a, b = (bytes.fromhex(x) for x in sys.argv[1:3]); print(max(abs(p - q) for p, q in zip(a, b)))' "$1" "$2"
		}
		[ "$(apart "$mid" "$bar")" -gt 80 ] ||
			fail "no cross at the close button's middle $mx,$my $2: $mid against the bar's $bar ($1)"
		[ "$(apart "$gap" "$bar")" -lt 30 ] ||
			fail "the close glyph is filled between its arms at $mx,$((my - 5)) $2: $gap against the bar's $bar ($1)"
	}
	# adw_line WORD: waits until the libadwaita window's latest line says
	# contrast WORD (M6.18), asking up to 30 times, a second apart.
	adw_line() {
		i=0
		while [ "$i" -lt 30 ]; do
			guest 'headerbar adw log'
			sleep 1
			adwaita=$(value adwaita_log)
			case "$adwaita" in
			*"contrast $1"*) return 0 ;;
			esac
			i=$((i + 1))
		done
		fail "the libadwaita window did not report contrast $1: ${adwaita:-nothing}"
	}
	# adw_place BEFORE: from the compositor's windows, the libadwaita window's
	# place on the screen (wx, wy, ww, wh). The windows line is printed only
	# when the windows change, so a window that has just mapped is read once
	# the count of its lines has grown past BEFORE, counted before the
	# window was started; with BEFORE 0 it is read from the last line, the
	# window being up already (M6.18).
	adw_place() {
		wait_more 'DESKTOP-TEST: windows .*adwaita@' "$1" 20 ||
			fail "the compositor's windows hold no adwaita window: $(value windows)"
		set -- $(value windows | grep -o 'adwaita@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | head -n 1 | sed 's/adwaita@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\)/\1 \2 \3 \4/')
		wx=$1 wy=$2 ww=$3 wh=$4
		for v in "$wx" "$wy" "$ww" "$wh"; do
			[ -n "$v" ] || fail "the libadwaita window has no place: windows: $(value windows)"
		done
	}
	# adw_bar FILE: the colour of the libadwaita window's header bar in the
	# screenshot FILE, 40 px in and 12 px down from the window's corner.
	adw_bar() {
		python3 ci/qmp.py pixel "$1" $((wx + 40)) $((wy + 12))
	}
	# near A B: whether two hex colours differ by at most 4 in every channel.
	near() {
		python3 -c 'import sys; a, b = (bytes.fromhex(x) for x in sys.argv[1:3]); sys.exit(0 if max(abs(p - q) for p, q in zip(a, b)) <= 4 else 1)' "$1" "$2"
	}
	# bar_is FILE WANT WHEN: screendumps FILE and wants the libadwaita
	# window's header bar in it to be WANT (M6.18).
	bar_is() {
		python3 ci/qmp.py screendump "$1"
		got=$(adw_bar "$1")
		near "$got" "$2" ||
			fail "the libadwaita window's header bar is $got, not $2, $3 ($1) (an unfocused window's bar takes the backdrop colour, the background token $(raw_token background))"
	}
	guest 'portal buttons'
	wait_for 'DESKTOP-TEST: portal button-layout ' 60 || fail "the service did not hear back from the portal about the button layout"
	first=$(layout_of)
	[ "$first" = ':minimize,maximize,close' ] ||
		fail "the portal's button layout is not the default :minimize,maximize,close: $first"
	guest 'icon theme'
	wait_for 'DESKTOP-TEST: icon theme ' 20 || fail "the service did not list the Edel icon theme"
	icons=$(value 'icon theme')
	for glyph in window-close window-minimize window-maximize window-restore; do
		echo "$icons" | grep -q "$glyph-symbolic.svg" ||
			fail "the Edel icon theme has no $glyph-symbolic.svg: $icons"
	done
	told=$(count 'edel-shell-ui: button layout close,minimize,maximize: told to apps')
	guest 'buttons left'
	wait_more 'edel-shell-ui: button layout close,minimize,maximize: told to apps' "$told" 30 ||
		fail "shell-ui did not tell apps the buttons moved to the left: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: button layout' | tail -n 1)"
	asked=$(count 'DESKTOP-TEST: portal button-layout ')
	guest 'portal buttons'
	wait_more 'DESKTOP-TEST: portal button-layout ' "$asked" 60 || fail "the service did not hear back from the portal"
	left=$(layout_of)
	[ "$left" = 'close,minimize,maximize:' ] ||
		fail "the portal's button layout is not close,minimize,maximize: after layout.window_buttons = left: $left"
	# A GTK 4 header bar window (M6.16): with the buttons on the left, its
	# close button lies in the left half of its window and is drawn, and
	# GTK draws its glyph from the Edel icon theme's file.
	mapped=$(count 'edel-compositor: mapped window headerbar')
	guest 'headerbar'
	wait_more 'edel-compositor: mapped window headerbar' "$mapped" 60 ||
		fail "the GTK 4 header bar window did not map: $(value windows)"
	headerbar_line 'close,minimize,maximize:'
	headerbar_place
	[ "$icon" = /usr/share/icons/Edel/scalable/ui/window-close-symbolic.svg ] ||
		fail "GTK draws the close glyph from $icon, not the Edel icon theme's file"
	[ $((cx + cw / 2)) -lt $((ww / 2)) ] ||
		fail "the close button lies at x $((cx + cw / 2)) in a window $ww wide, not on the left: $headerbar"
	python3 ci/qmp.py screendump "$dir/headerbar-left.png"
	cross_drawn "$dir/headerbar-left.png" 'on the left'
	told=$(count 'edel-shell-ui: button layout :minimize,maximize,close told to apps')
	guest 'buttons default'
	wait_more 'edel-shell-ui: button layout :minimize,maximize,close told to apps' "$told" 30 ||
		fail "shell-ui did not tell apps the buttons went back to the right: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: button layout' | tail -n 1)"
	asked=$(count 'DESKTOP-TEST: portal button-layout ')
	guest 'portal buttons'
	wait_more 'DESKTOP-TEST: portal button-layout ' "$asked" 60 || fail "the service did not hear back from the portal"
	back=$(layout_of)
	[ "$back" = ':minimize,maximize,close' ] ||
		fail "the portal's button layout did not go back to the default: $back"
	# With the buttons back on the right, GTK follows the portal's change
	# while the window runs: the close button lies in the right half.
	headerbar_line ':minimize,maximize,close'
	headerbar_place
	[ $((cx + cw / 2)) -gt $((ww / 2)) ] ||
		fail "the close button lies at x $((cx + cw / 2)) in a window $ww wide, not on the right: $headerbar"
	python3 ci/qmp.py screendump "$dir/headerbar-right.png"
	cross_drawn "$dir/headerbar-right.png" 'on the right after the reset'
	guest 'headerbar off'
	# An app's menu (2026-12-11): a click on a GTK window's menu button
	# shows its menu, which the compositor must configure and place, and a
	# click elsewhere in the window closes it, the menu's grab ending. Before
	# this, no pop-up was ever configured, so apps waited for their menus and
	# took no more input (Alimardon's text editor "froze").
	mapped=$(count 'edel-compositor: mapped window menu')
	windows=$(count 'DESKTOP-TEST: windows .*menu@')
	guest 'headerbar menu'
	wait_more 'edel-compositor: mapped window menu' "$mapped" 60 ||
		fail "the menu window did not map: $(value windows)"
	menu_log() {
		i=0
		while [ "$i" -lt 30 ]; do
			guest 'headerbar menu log'
			sleep 1
			case "$(value menu_log)" in
			*"$1"*) return 0 ;;
			esac
			i=$((i + 1))
		done
		fail "the menu window did not print $1: $(value menu_log)"
	}
	menu_log 'menu button '
	wait_more 'DESKTOP-TEST: windows .*menu@' "$windows" 20 ||
		fail "the compositor's windows hold no menu window: $(value windows)"
	set -- $(value windows | grep -o 'menu@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | head -n 1 | sed 's/menu@\([0-9]*\),\([0-9]*\),\([0-9]*\)x\([0-9]*\)/\1 \2 \3 \4/')
	wx=$1 wy=$2 ww=$3 wh=$4
	set -- $(value menu_log | sed -n 's/.*menu button \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	bx=$1 by=$2 bw=$3 bh=$4
	for v in "$wx" "$wy" "$ww" "$wh" "$bx" "$by" "$bw" "$bh"; do
		[ -n "$v" ] || fail "the menu window or its button has no place: $(value menu_log); windows: $(value windows)"
	done
	python3 ci/qmp.py click $((wx + bx + bw / 2)) $((wy + by + bh / 2))
	menu_log 'menu shown'
	sleep 1
	python3 ci/qmp.py screendump "$dir/app-menu.png"
	python3 ci/qmp.py click $((wx + ww / 2)) $((wy + wh - 40))
	menu_log 'menu closed'
	# The shell takes the keys from an open menu (M8.76): with the menu
	# open, Super opens the launcher, which must close the menu and get
	# the keys, so Escape closes it; and Super+L locks, the menu closes,
	# and ci's password typed at the lock unlocks. Before it the menu's
	# grab kept every key, the password going to the app behind the lock.
	menus() { value menu_log | grep -o "$1" | wc -l; }
	open_menu() {
		n=$(menus 'menu shown')
		python3 ci/qmp.py click $((wx + bx + bw / 2)) $((wy + by + bh / 2))
		i=0
		while [ "$(menus 'menu shown')" -le "$n" ]; do
			i=$((i + 1))
			[ "$i" -lt 30 ] || fail "the menu button did not open the menu again: $(value menu_log)"
			guest 'headerbar menu log'
			sleep 1
		done
	}
	menu_closed() {
		i=0
		while [ "$(menus 'menu closed')" -le "$1" ]; do
			i=$((i + 1))
			[ "$i" -lt 30 ] || fail "$2: $(value menu_log)"
			guest 'headerbar menu log'
			sleep 1
		done
	}
	open_menu
	closed=$(menus 'menu closed')
	shown=$(count 'edel-shell-ui: launcher shown')
	ended=$(count 'edel-compositor: app menus closed for the shell')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher over the app's menu"
	wait_more 'edel-compositor: app menus closed for the shell' "$ended" ||
		fail "the launcher took the keyboard without closing the app's menu"
	menu_closed "$closed" "the app's menu stayed open under the launcher"
	sleep 1
	python3 ci/qmp.py screendump "$dir/launcher-over-menu.png"
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not reach the launcher opened over the app's menu"
	guest 'lock password'
	wait_for 'DESKTOP-TEST: ran lock password: 0' || fail "ci's password could not be set"
	open_menu
	closed=$(menus 'menu closed')
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	placed=$(count 'edel-shell-ui: lock places ')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" || fail "Super+L did not lock over the app's menu"
	wait_more 'edel-shell-ui: lock places ' "$placed" 30 || fail "shell-ui did not draw the lock over the app's menu"
	menu_closed "$closed" "the app's menu stayed open behind the lock"
	sleep 1
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" ||
		fail "ci's password typed at a lock opened over the app's menu did not unlock"
	guest 'headerbar off'
	# A dialog belongs to its app (M8.74): a window with a modal dialog is
	# one entry in the panel's window list, not two, as Text Editor's Save
	# As showed beside it as an app of its own.
	# In tiling (M8.54) the dialog floats at its own size, centred on its
	# parent, as Save As over a tiled Text Editor must, not stretched to a
	# tile of its own.
	tiling=$(count 'edel-compositor: windows now tiling')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now tiling' "$tiling" ||
		fail "Super+Y did not tile the workspace for the dialog"
	mapped=$(count 'edel-compositor: mapped window dialog')
	modal=$(count 'edel-compositor: window (dialog)? ?modal yes')
	guest 'headerbar dialog'
	wait_more 'edel-compositor: mapped window dialog' "$mapped" 60 || fail "the dialog of edel-testheader --dialog did not map"
	# GTK marks its modal dialog through xdg-dialog-v1 (M8.54b).
	wait_more 'edel-compositor: window (dialog)? ?modal yes' "$modal" 10 || fail "GTK did not mark the dialog modal: is xdg-dialog-v1 offered?"
	wait_for 'DESKTOP-TEST: windows .*parent@.*dialog@|DESKTOP-TEST: windows .*dialog@.*parent@' ||
		fail "the service did not list the parent and its dialog: $(value windows)"
	sleep 1
	placed=$(value windows)
	python3 - "$placed" <<-'EOF' || fail "in tiling the dialog is not at its own size, centred on its parent: $placed"
		import re, sys
		win = {n: tuple(map(int, rest)) for n, *rest in re.findall(r"(\w+)@(\d+),(\d+),(\d+)x(\d+)", sys.argv[1])}
		px, py, pw, ph = win["parent"]
		dx, dy, dw, dh = win["dialog"]
		assert dw < 400 and dh < 300, ("the dialog was stretched", win["dialog"])
		assert abs((dx + dw / 2) - (px + pw / 2)) <= 4, ("not centred across", win)
		assert abs((dy + dh / 2) - (py + ph / 2)) <= 30, ("not centred down", win)
	EOF
	listed=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: windows listed ' | tail -n 1)
	case $listed in
	*'parent'*) ;;
	*) fail "the window list does not hold the dialog's parent: $listed" ;;
	esac
	case $listed in
	*', dialog'* | *': dialog'*) fail "the window list holds the dialog as a window of its own: $listed" ;;
	esac
	guest 'headerbar off'
	# A window that cannot be resized keeps its own size in tiling (M8.54).
	mapped=$(count 'edel-compositor: mapped window fixed')
	guest 'headerbar fixed'
	wait_more 'edel-compositor: mapped window fixed' "$mapped" 60 || fail "the window of edel-testheader --fixed did not map"
	wait_for 'DESKTOP-TEST: windows .*fixed@' ||
		fail "the service did not list the fixed window: $(value windows)"
	sleep 1
	placed=$(value windows)
	python3 - "$placed" <<-'EOF' || fail "in tiling the window that cannot be resized was stretched: $placed"
		import re, sys
		win = {n: tuple(map(int, rest)) for n, *rest in re.findall(r"(\w+)@(\d+),(\d+),(\d+)x(\d+)", sys.argv[1])}
		_, _, w, h = win["fixed"]
		assert w < 400 and h < 300, win["fixed"]
	EOF
	guest 'headerbar off'
	# A window that may grow no bigger than 360x240 is that size in its
	# tile, centred there, not stretched to the tile (M8.54b).
	mapped=$(count 'edel-compositor: mapped window most')
	guest 'most window'
	wait_more 'edel-compositor: mapped window most' "$mapped" 60 || fail "the window of edel-testclient --most did not map"
	tries=0
	until value windows | grep -q 'most@[0-9]*,[0-9]*,360x240'; do
		tries=$((tries + 1))
		[ "$tries" -lt 25 ] || fail "in tiling the window no bigger than 360x240 was not 360x240: $(value windows)"
		sleep 0.2
	done
	guest 'most off'
	floated=$(count 'edel-compositor: windows now floating')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now floating' "$floated" ||
		fail "Super+Y did not float the workspace again after the dialog"
	# What is dragged is drawn under the pointer (M8.59): a drag from the
	# window titled drag carries a #cc3366 square, held 8 px above and left
	# of the pointer, so 44 px past the pointer, clear of the cursor, it shows. Kept as
	# drag-icon.png.
	mapped=$(count 'edel-compositor: mapped window drag at')
	guest 'headerbar drag'
	wait_more 'edel-compositor: mapped window drag at' "$mapped" 60 || fail "the window of edel-testheader --drag did not map"
	sleep 1
	set -- $(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window drag at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	x=$(($1 + $3 / 2)) y=$(($2 + $4 / 2))
	shown=$(count 'edel-compositor: drag icon shown')
	python3 ci/qmp.py press "$x" "$y"
	n=1
	while [ "$n" -le 10 ]; do
		python3 ci/qmp.py move $((x + n * 20)) $((y + n * 12))
		sleep 0.05
		n=$((n + 1))
	done
	wait_more 'edel-compositor: drag icon shown' "$shown" || fail "a drag from the window titled drag showed no icon"
	got=$(shot drag-icon $((x + 244)) $((y + 164)) cc3366) ||
		fail "the drag icon is not drawn under the pointer: #$got at $((x + 244)),$((y + 164))"
	python3 ci/qmp.py release
	# The window menu (M8.60): a right click on our title bar opens it at
	# the pointer, and Escape closes it.
	sleep 1
	set -- $(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window drag at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	asked=$(count 'edel-compositor: window menu asked for drag at ')
	shown=$(count 'edel-shell-ui: window menu shown at ')
	python3 ci/qmp.py rightclick $(($1 + 40)) $(($2 - 14))
	wait_more 'edel-compositor: window menu asked for drag at ' "$asked" || fail "a right click on the title bar of the window titled drag asked for no window menu"
	wait_more 'edel-shell-ui: window menu shown at ' "$shown" || fail "shell-ui did not show the window menu"
	hidden=$(count 'edel-shell-ui: window menu hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: window menu hidden' "$hidden" || fail "Escape did not close the window menu"
	# Move to next workspace, the fourth row, sends the window to
	# workspace 2 and shows it; there Move to previous workspace, the
	# fifth, brings it back to 1 (M8.60b).
	for row in next previous; do
		shown=$(count 'edel-shell-ui: window menu shown at ')
		python3 ci/qmp.py rightclick $(($1 + 40)) $(($2 - 14))
		wait_more 'edel-shell-ui: window menu shown at ' "$shown" || fail "shell-ui did not show the window menu again for Move to $row workspace"
		downs=3
		[ "$row" = previous ] && downs=4
		while [ "$downs" -gt 0 ]; do
			python3 ci/qmp.py key down
			downs=$((downs - 1))
		done
		to=2
		[ "$row" = previous ] && to=1
		moved=$(count "edel-compositor: window drag to workspace $to")
		listed=$(count 'DESKTOP-TEST: windows ')
		python3 ci/qmp.py key ret
		wait_more "edel-compositor: window drag to workspace $to" "$moved" || fail "Move to $row workspace in the window menu did not move the window titled drag to workspace $to"
		# The window shows on the workspace it went to, perhaps placed
		# elsewhere there, so its title bar is looked up again, once the
		# windows are listed anew (not at all when nothing in the list
		# changed, so that wait may run out).
		wait_more 'DESKTOP-TEST: windows ' "$listed" 5 || true
		tries=0
		until place=$(value windows | tr ' ' '\n' | sed -n 's/^drag@\([0-9]*\),\([0-9]*\),.*/\1 \2/p') && [ -n "$place" ]; do
			tries=$((tries + 1))
			[ "$tries" -lt 25 ] || fail "the window titled drag is not shown on workspace $to: $(value windows)"
			sleep 0.2
		done
		set -- $place
		sleep 0.5
	done
	guest 'headerbar off'
	# An app with its own header bar is told it may open the window menu
	# (and go fullscreen): GTK then asks for it on a right click there,
	# kept as window-menu.png; Maximize, the second row, chosen with Down
	# and Return, maximizes it.
	mapped=$(count 'edel-compositor: mapped window headerbar at')
	guest 'headerbar caps'
	wait_more 'edel-compositor: mapped window headerbar at' "$mapped" 60 || fail "edel-testheader did not map"
	# GTK is told of all four things it may do: maximize, minimize,
	# fullscreen and the window menu, 4 bytes each (M8.60b).
	n=$(count 'DESKTOP-TEST: headerbar_caps ')
	guest 'headerbar caps line'
	wait_more 'DESKTOP-TEST: headerbar_caps ' "$n" 20 || fail "the service did not read GTK's capabilities"
	case "$(value headerbar_caps)" in
	*'wm_capabilities(array[16])'*) ;;
	*) fail "GTK was not told it may maximize, minimize, go fullscreen and open the window menu: $(value headerbar_caps)" ;;
	esac
	sleep 1
	set -- $(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window headerbar at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	asked=$(count 'edel-compositor: window menu asked for headerbar at ')
	shown=$(count 'edel-shell-ui: window menu shown at ')
	python3 ci/qmp.py rightclick $(($1 + $3 / 2 + 60)) $(($2 + 20))
	wait_more 'edel-compositor: window menu asked for headerbar at ' "$asked" || fail "a right click on the GTK header bar asked for no window menu: is WindowMenu offered?"
	wait_more 'edel-shell-ui: window menu shown at ' "$shown" || fail "shell-ui did not show the window menu over the GTK window"
	sleep 0.5
	python3 ci/qmp.py screendump "$dir/window-menu.png"
	chose=$(count 'edel-shell-ui: window menu chose maximize')
	python3 ci/qmp.py key down
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: window menu chose maximize' "$chose" || fail "Down and Return in the window menu did not choose Maximize"
	i=0
	until value windows | grep -qE 'headerbar@[0-9]+,[0-9]+,12[0-9][0-9]x'; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "Maximize from the window menu did not maximize the window: $(value windows)"
		sleep 0.2
	done
	guest 'headerbar off'
	# A libadwaita window (M6.18), its header bar in our colours: Flatpak
	# apps may read gtk.css, which shell-ui writes from the tokens and the
	# settings, so the person's override, which shell-ui writes too (no
	# file in /etc/skel holds it), must show it.
	guest 'flatpak override'
	wait_for 'DESKTOP-TEST: flatpak_override ' 30 || fail "the service did not print the Flatpak override"
	value flatpak_override | grep -q 'xdg-config/gtk-4.0:ro' ||
		fail "Flatpak apps may not read gtk.css: $(value flatpak_override)"
	# The light scheme: a libadwaita window takes the light title_bar.
	mapped=$(count 'edel-compositor: mapped window adwaita')
	windows=$(count 'DESKTOP-TEST: windows .*adwaita@')
	guest 'headerbar adw'
	wait_more 'edel-compositor: mapped window adwaita' "$mapped" 60 ||
		fail "the libadwaita window did not map: $(value windows)"
	adw_line normal
	adw_place "$windows"
	sleep 1
	bar_is "$dir/adwaita-light.png" "$(raw_token title_bar)" 'in the light scheme'
	# High contrast reaches the open window with no restart: shell-ui tells
	# apps, and libadwaita's header bar takes the high-contrast title_bar.
	told=$(count 'edel-shell-ui: contrast told to apps')
	guest 'contrast high'
	wait_more 'edel-shell-ui: contrast told to apps' "$told" 30 ||
		fail "shell-ui did not tell apps about high contrast: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: contrast' | tail -n 1)"
	adw_line high
	sleep 1
	bar_is "$dir/adwaita-contrast.png" "$(raw_token title_bar colour.light.contrast)" 'with high contrast, with no restart'
	# High contrast taken out again, which the open window hears too.
	told=$(count 'edel-shell-ui: contrast told to apps')
	guest 'contrast default'
	wait_more 'edel-shell-ui: contrast told to apps' "$told" 30 ||
		fail "shell-ui did not tell apps that high contrast was taken out: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: contrast' | tail -n 1)"
	adw_line normal
	# The person's own header bar colours (M6.18): the window is closed,
	# shell-ui writes gtk.css again, and the window opened below reads it.
	guest 'headerbar off'
	# An account with no override file, as one made before M6.18: shell-ui's
	# next pass, the colours below, gives Flatpak apps gtk.css again.
	guest 'flatpak override drop'
	printed=$(count 'DESKTOP-TEST: flatpak_override ')
	guest 'flatpak override'
	wait_more 'DESKTOP-TEST: flatpak_override ' "$printed" 30 || fail "the service did not print the Flatpak override after dropping it"
	! value flatpak_override | grep -q 'xdg-config/gtk-4.0' ||
		fail "flatpak override --user --reset left the person's global override: $(value flatpak_override)"
	shared=$(count 'edel-shell-ui: Flatpak apps may read gtk.css')
	written=$(count "edel-shell-ui: apps' colours written")
	guest 'title colours'
	wait_more "edel-shell-ui: apps' colours written" "$written" 30 ||
		fail "shell-ui did not write apps' colours for the person's title_bar: $(tr -d '\r' <"$log" | grep -a "apps' colours" | tail -n 1)"
	wait_more 'edel-shell-ui: Flatpak apps may read gtk.css' "$shared" 30 ||
		fail "shell-ui did not give Flatpak apps gtk.css again on an account without the override: $(tr -d '\r' <"$log" | grep -a 'Flatpak apps' | tail -n 1)"
	printed=$(count 'DESKTOP-TEST: flatpak_override ')
	guest 'flatpak override'
	wait_more 'DESKTOP-TEST: flatpak_override ' "$printed" 30 || fail "the service did not print the Flatpak override again"
	value flatpak_override | grep -q 'xdg-config/gtk-4.0:ro' ||
		fail "an account without the override did not get gtk.css again: $(value flatpak_override)"
	mapped=$(count 'edel-compositor: mapped window adwaita')
	windows=$(count 'DESKTOP-TEST: windows .*adwaita@')
	guest 'headerbar adw'
	wait_more 'edel-compositor: mapped window adwaita' "$mapped" 60 ||
		fail "the libadwaita window did not map again: $(value windows)"
	adw_line normal
	adw_place "$windows"
	sleep 1
	bar_is "$dir/adwaita-own-light.png" f0b8cc 'with appearance.colours.light.title_bar set'
	# The dark scheme: the person's dark title_bar. The window is up already
	# and keeps its place, so its last windows line is read (adw_place 0).
	said=$(count 'edel-compositor: colour scheme dark')
	guest 'scheme dark'
	wait_more 'edel-compositor: colour scheme dark' "$said" 30 ||
		fail "appearance.mode=dark did not reach the compositor's log"
	sleep 2
	adw_place 0
	bar_is "$dir/adwaita-own-dark.png" 4a2a6a 'in the dark scheme with appearance.colours.dark.title_bar set'
	# Back to the light scheme, the window closed and the colours taken out.
	said=$(count 'edel-compositor: colour scheme light')
	guest 'scheme default'
	wait_more 'edel-compositor: colour scheme light' "$said" 30 ||
		fail "taking appearance.mode out did not bring the light scheme back"
	guest 'headerbar off'
	guest 'colours default'
	echo "PASS: apps' own title bars read the button layout from the portal: $first by default, $left with layout.window_buttons = left, $back after the reset; the Edel icon theme holds the window glyphs; a GTK 4 header bar window put its close button on the left and then on the right with the setting, drawn from the Edel icon theme's window-close-symbolic.svg (headerbar-left.png, headerbar-right.png); a GTK window's menu opened on a click and closed on a click elsewhere (app-menu.png); a libadwaita window's header bar took the light title_bar, high contrast's live, and the person's own colour in light and in dark, and Flatpak apps may read gtk.css, an account without the override getting it again (adwaita-light.png, adwaita-contrast.png, adwaita-own-light.png, adwaita-own-dark.png)"
}

case_capture() {
	# Screenshots and screen sharing (M6.3): an app asking xdg-desktop-portal
	# for a screenshot is asked about first in shell-ui's Access dialog,
	# which the portal asks as shell-ui's screenshot backend is of version 2
	# (M8.21 part 21f); Allow is clicked, and the app gets the URI of a PNG
	# that shell-ui copied from the compositor (its log says so, once per
	# client) into ci's own runtime folder, mode 600, with no /tmp/out.png,
	# where grim used to leave every picture for anyone to read. Asking to
	# share the screen gets a stream of the screen's size, 1280x800 here.
	before=$(count 'DESKTOP-TEST: capture_screenshot .*screenshot (URI|failed)')
	guest 'capture screenshot'
	wait_for 'edel-shell-ui: access places ' 30 ||
		fail "the screenshot portal showed no Access dialog: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: access' | tail -n 1)"
	# Allow's rectangle in the surface's own logical pixels, from shell-ui,
	# and the surface's place on the screen, from the compositor's state
	# file (it centres the dialog in the area the panels leave).
	places=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: access places card [0-9]*x[0-9]*, deny [0-9]*+[0-9]*+[0-9]*x[0-9]*, allow \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	[ -n "$places" ] || fail "shell-ui did not say where the dialog's buttons lie: $(tr -d '\r' <"$log" | grep -a 'access places' | tail -n 1)"
	i=0
	until value layers | grep -q 'edel-access@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no access dialog surface: $(value layers)"
		sleep 0.2
	done
	at=$(value layers | grep -o 'edel-access@[0-9]*,[0-9]*' | sed 's/edel-access@//; s/,/ /')
	set -- $at $places
	allow_x=$(($1 + $3 + $5 / 2))
	allow_y=$(($2 + $4 + $6 / 2))
	# The dialog kept for the record, once its Allow button is drawn (the
	# accent, not the background).
	shot access "$allow_x" "$allow_y" "!$background" >/dev/null || true
	python3 ci/qmp.py click "$allow_x" "$allow_y"
	wait_for 'edel-shell-ui: access allowed for ' 10 ||
		fail "clicking Allow did not answer the dialog: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: access ' | tail -n 1)"
	poll_result 'capture screenshot result' 'DESKTOP-TEST: capture_screenshot .*screenshot (URI|failed)' "$before" ||
		fail "the screenshot portal did not answer in 30 s after Allow"
	shot=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: capture_screenshot .*screenshot URI \(file:[^ ]*\).*/\1/p' | tail -n 1)
	if [ -z "$shot" ]; then
		guest 'capture debug'
		wait_for 'DESKTOP-TEST: capture_debug portals ' 30 || true
		fail "the screenshot portal gave no picture: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: capture_screenshot ' | tail -n 1); $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: capture_debug \|edel-shell-ui: .*screenshot' | tail -n 32 | tr '\n' '|')"
	fi
	case "$shot" in
	file:///run/user/[0-9]*/edel/screenshots/screenshot-*.png) ;;
	*) fail "the screenshot is at $shot, not in ci's runtime folder /run/user/UID/edel/screenshots" ;;
	esac
	guest 'capture file'
	wait_for 'DESKTOP-TEST: capture_file ' 20 || fail "the service did not say what the screenshot file holds"
	file=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: capture_file //p' | tail -n 1)
	case "$file" in
	*" missing") fail "the screenshot's file is not there: $file" ;;
	esac
	bytes=$(echo "$file" | awk '{ print $2 }')
	magic=$(echo "$file" | awk '{ print $3 }')
	[ "$magic" = 89504e47 ] || fail "the screenshot is not a PNG (its first bytes are $magic): $file"
	[ "$bytes" -gt 1024 ] || fail "the screenshot is $bytes bytes, under 1 KB: $file"
	mode=$(echo "$file" | awk '{ print $4, $5 }')
	[ "$mode" = "600 ci" ] || fail "the screenshot's mode and owner are \"$mode\", not 600 ci: $file"
	case "$file" in
	*" out.png absent") ;;
	*) fail "/tmp/out.png exists, so a screenshot went where other people can read it: $file" ;;
	esac
	grep -aq 'edel-shell-ui: screenshot saved, ' "$log" || fail "shell-ui did not say it saved the screenshot"
	grep -aq 'edel-compositor: screen copied for ' "$log" || fail "the compositor logged no screen copy"
	guest 'capture screencast'
	wait_for 'DESKTOP-TEST: capture_screencast ' 60 || fail "the service did not hear back from the screencast portal"
	stream=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: capture_screencast .*screencast stream \([0-9][0-9]*\) \([0-9]*x[0-9]*\).*/\1 \2/p' | tail -n 1)
	[ -n "$stream" ] || fail "the screencast gave no stream: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: capture_screencast ' | tail -n 1)"
	size=${stream#* }
	[ "$size" = 1280x800 ] || fail "the screencast's stream is $size, not the screen's 1280x800"
	echo "PASS: a screenshot portal call showed shell-ui's Access dialog (access.png), and after Allow gave $shot, a PNG of $bytes bytes, mode 600 and ci's own, that shell-ui copied from the compositor, with no /tmp/out.png; a screencast gave stream ${stream% *} of $size"
}

# poll_result COMMAND PATTERN BEFORE: asks the service with COMMAND until
# PATTERN has more lines than BEFORE (up to 30 s), for a call that answers
# only once someone has acted.
poll_result() {
	i=0
	while :; do
		guest "$1"
		wait_more "$2" "$3" 2 && return 0
		i=$((i + 1))
		[ "$i" -lt 15 ] || return 1
	done
}

case_lock() {
	# The lock screen (M5.10): Super+L asks shell-ui to lock, the
	# compositor shows nothing of the session but each screen's lock
	# surface, whose bottom is the tokens' lock_backdrop_deep where the panel
	# was, and a click where a window was reaches no window. A wrong
	# password is said, and ci's own, typed without Return and sent by a
	# click on the go button, unlocks. Its power button opens a menu of
	# three rows, suspend, restart and shutdown, which Escape closes; no
	# row is clicked. Then (M5.10c4) ci's test player, Night Drive by
	# Lumen, shows its card once it plays, and the card's play button,
	# read from the lock places line, pauses it, which the player prints.
	# Kept as lock.png, lock-power.png, lock-parts.png, lock-minimal.png,
	# lock-player.png and lock-go.png.
	guest 'lock password'
	wait_for 'DESKTOP-TEST: ran lock password: 0' || fail "ci's password could not be set"
	before=$(value windows)
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	# The lock's places line, waited for whole (it ends with the power
	# button), as the screen can be drawn before the line is logged.
	placed=$(count 'edel-shell-ui: lock places .*, power [0-9]+[+][0-9]+[+][0-9]+x[0-9]{2}')
	python3 ci/qmp.py key meta_l-l
	wait_for 'edel-compositor: screen locked$' || fail "Super+L did not lock the screen"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up its lock screen"
	wait_more 'edel-shell-ui: lock places .*, power [0-9]+[+][0-9]+[+][0-9]+x[0-9]{2}' "$placed" ||
		fail "shell-ui did not log the lock's places: $(tr -d '\r' <"$log" | grep -a 'lock places' | tail -n 1)"
	deep=$(token lock_backdrop_deep)
	shot lock 640 790 "$deep" >/dev/null ||
		fail "the locked screen at 640,790 is not the lock's #$deep but $(python3 ci/qmp.py pixel "$dir/lock.png" 640 790)"
	# Nor does a shortcut act over the lock, but for the next keyboard
	# layout, which a password may need (M8.108).
	opened=$(count 'edel-compositor: (opened default|launcher|tray|overview shown)')
	layouts=$(count 'edel-compositor: keyboard layout now')
	python3 ci/qmp.py key meta_l-t meta_l-e meta_l-w meta_l-shift-b meta_l
	python3 ci/qmp.py key meta_l-spc
	wait_more 'edel-compositor: keyboard layout now' "$layouts" 10 || fail "Super+Space did not change the keyboard layout on the lock screen"
	[ "$(count 'edel-compositor: (opened default|launcher|tray|overview shown)')" = "$opened" ] || fail "a desktop's shortcut acted over the lock screen"
	# The power button (M5.10c): its place is read from the last lock places
	# line, a click on its middle opens the menu, whose three rows are
	# logged on that line, and Escape closes the menu again.
	power=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1 | sed -n 's/.*, power \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$power" ] || fail "shell-ui did not say where the lock's power button lies"
	set -- $power
	shown=$(count 'edel-shell-ui: power menu shown, 3 rows')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: power menu shown, 3 rows' "$shown" || fail "the power button did not open its menu"
	wait_for 'edel-shell-ui: lock places .*, menu .*, suspend [0-9].*, restart [0-9].*, shutdown [0-9]' ||
		fail "the power menu's rows are not on the lock places line: $(tr -d '\r' <"$log" | grep -a 'lock places' | tail -n 1)"
	shot lock-power 640 790 "$deep" >/dev/null || true
	python3 ci/qmp.py key esc
	wait_for 'edel-shell-ui: power menu hidden$' || fail "Escape did not close the power menu"
	# A shell-ui that keeps failing while the screen is locked (M6.17): it
	# is killed six times, each before it has run 10 s, and the compositor,
	# which gives up after five such failures while unlocked, goes on
	# starting it, as nothing else unlocks the screen; shell-ui puts its
	# lock up again, and ci's password below still unlocks it.
	kept=$(count 'edel-compositor: edel-shell-ui .* keeps failing, but the screen is locked')
	k=0
	while [ "$k" -lt 6 ]; do
		started=$(count 'edel-compositor: started edel-shell-ui, pid')
		# The lock lines before the last kill: the shell-ui started after
		# it must lock again.
		locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
		guest 'kill panel'
		wait_more 'edel-compositor: started edel-shell-ui, pid' "$started" 40 ||
			fail "the compositor did not start shell-ui again while the screen was locked (kill $((k + 1)) of 6)"
		k=$((k + 1))
	done
	wait_more 'edel-compositor: edel-shell-ui .* keeps failing, but the screen is locked' "$kept" 5 ||
		fail "the compositor did not say it keeps starting shell-ui for the lock"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" 60 ||
		fail "shell-ui, started again while the screen was locked, did not put its lock screen back up"
	# The lock's parts (M5.10c5): a list in the settings file is read when
	# the screen locks, so ci unlocks, sets the list (`lock parts`), locks
	# again and reads the last places line: the clock at the top left (x
	# below 100) and a message at the bottom, its bottom 24 px above the
	# screen's edge (800 - 24). Kept as lock-parts.png. The list is reset
	# (`lock parts reset`) while this lock holds; the player card below runs
	# in it, so the list holds the player too: a list leaves out what it
	# does not name, and the parts are read when the screen locks.
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_for 'edel-compositor: screen unlocked$' ||
		fail "ci's password did not unlock the screen before the lock's parts"
	guest 'lock parts'
	wait_for 'DESKTOP-TEST: ran lock parts: 0' || fail "ci's lock parts could not be set"
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	# The places line of this lock, not the last lock's: it comes once the
	# new lock is laid out, a little after the locked line.
	placed=$(count 'edel-shell-ui: lock places .*, power [0-9]*[+][0-9]*[+][0-9]*x[0-9][0-9]')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen with the parts"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen with the parts"
	wait_more 'edel-shell-ui: lock places .*, power [0-9]*[+][0-9]*[+][0-9]*x[0-9][0-9]' "$placed" ||
		fail "shell-ui did not say where the lock's parts lie"
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1)
	clock=$(echo "$places" | sed -n 's/.*, clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "shell-ui did not say where the lock's clock lies: $places"
	set -- $clock
	[ "$1" -lt 100 ] || fail "the lock's clock at $1,$2 is not at the top left: $places"
	message=$(echo "$places" | sed -n 's/.*, message0 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$message" ] || fail "shell-ui did not say where the lock's message lies: $places"
	set -- $message
	[ $(($2 + $4)) -le $((800 - 24)) ] ||
		fail "the lock's message at $1,$2 ${3}x$4 reaches the screen's bottom: $places"
	shot lock-parts 640 790 "$deep" >/dev/null ||
		fail "the locked screen with the parts at 640,790 is not the lock's #$deep"
	guest 'lock parts reset'
	wait_for 'DESKTOP-TEST: ran lock parts reset: 0' || fail "ci's lock parts could not be reset"
	# The widgets' colour (M5.33d): ci unlocks, `lock colour` sets the wallpaper
	# to black and a clock at the top left in the accent, the screen locks again,
	# and the clock's box holds more than 100 pixels of the accent token and fewer
	# than 20 of the text colour. Kept as lock-colour.png. `lock colour reset`
	# takes both out again while this lock holds, before the look below unlocks.
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" ||
		fail "ci's password did not unlock the screen before the lock's colour"
	guest 'lock colour'
	wait_for 'DESKTOP-TEST: ran lock colour: 0' || fail "ci's lock colour could not be set"
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	placed=$(count 'edel-shell-ui: lock places .*, power [0-9]*[+][0-9]*[+][0-9]*x[0-9][0-9]')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen with the colour"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen with the colour"
	wait_more 'edel-shell-ui: lock places .*, power [0-9]*[+][0-9]*[+][0-9]*x[0-9][0-9]' "$placed" ||
		fail "shell-ui did not say where the lock's parts lie with the colour"
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1)
	clock=$(echo "$places" | sed -n 's/.*, clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "shell-ui did not say where the lock's clock lies: $places"
	set -- $clock
	accent=$(token accent)
	ink=$(token backdrop_text)
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/lock-colour.png"
		drawn=$(python3 ci/qmp.py where "$dir/lock-colour.png" "$1" "$2" "$3" "$4" "$accent" | awk '{print $3}')
		[ "${drawn:-0}" -gt 100 ] && break
		i=$((i + 1))
		[ "$i" -lt 10 ] ||
			fail "the lock's clock at $1,$2 ${3}x$4 has ${drawn:-0} pixels of the accent #$accent (lock-colour.png)"
		sleep 1
	done
	text=$(python3 ci/qmp.py where "$dir/lock-colour.png" "$1" "$2" "$3" "$4" "$ink" | awk '{print $3}')
	[ "${text:-0}" -lt 20 ] ||
		fail "the lock's clock at $1,$2 ${3}x$4 has ${text} pixels of the text colour #$ink, not the accent (lock-colour.png)"
	guest 'lock colour reset'
	wait_for 'DESKTOP-TEST: ran lock colour reset: 0' || fail "ci's lock colour could not be reset"
	# The lock's look (M5.10c5c): ci unlocks, `lock look` sets the minimal
	# look over the blurred wallpaper, and the screen locks again: shell-ui
	# logs a blurred backdrop, the last places line has no count (the look
	# leaves it out) and the pixel at 640,790 is no longer the deep colour.
	# Kept as lock-minimal.png. Then ci unlocks, `lock look reset` takes the
	# look back, and the screen locks again for the player card below.
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" ||
		fail "ci's password did not unlock the screen before the lock's look"
	guest 'lock look'
	wait_for 'DESKTOP-TEST: ran lock look: 0' || fail "ci's lock look could not be set"
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen with the look"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen with the look"
	wait_for 'edel-shell-ui: lock backdrop [0-9]+x[0-9]+ blurred$' ||
		fail "shell-ui made no blurred lock backdrop: $(tr -d '\r' <"$log" | grep -a 'lock backdrop' | tail -n 3)"
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1)
	case "$places" in
	*", count "*) fail "the minimal look still shows the count: $places" ;;
	esac
	shot lock-minimal 640 790 "!$deep" >/dev/null ||
		fail "the minimal look's lock screen at 640,790 is still the lock's #$deep"
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test\n'
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" ||
		fail "ci's password did not unlock the screen after the lock's look"
	guest 'lock look reset'
	wait_for 'DESKTOP-TEST: ran lock look reset: 0' || fail "ci's lock look could not be reset"
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen after the look was reset"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen after the look was reset"
	# The player card (M5.10c4): the test player plays, the card shows once
	# it does, and a click on its play button, read from the last lock
	# places line, reaches the player, which pauses and prints it, as
	# case_player checks.
	guest mpris
	wait_for 'edel-shell-ui: lock player shown, Night Drive by Lumen$' ||
		fail "the lock screen did not show the test player: $(tr -d '\r' <"$log" | grep -a 'lock places' | tail -n 1)"
	play=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1 | sed -n 's/.* play \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$play" ] || fail "shell-ui did not say where the lock's play button lies: $(tr -d '\r' <"$log" | grep -a 'lock places' | tail -n 1)"
	set -- $play
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	i=0
	until guest 'mpris log' && value mpris | grep -q 'play pause'; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "a click on the lock's play button did not reach the player: $(value mpris)"
		sleep 1
	done
	shot lock-player 640 790 "$deep" >/dev/null || true
	guest 'mpris off'
	# A click where a window lies reaches no window: nothing moves and
	# nothing comes forward.
	python3 ci/qmp.py click 400 300
	sleep 1
	[ "$(value windows)" = "$before" ] || fail "a click on the lock screen changed the windows: $before, then $(value windows)"
	shot lock-clicked 640 790 "$deep" >/dev/null || fail "after a click the lock screen is gone"
	wrong=$(count 'edel-shell-ui: lock: wrong password$')
	python3 ci/qmp.py type 'not-it\n'
	wait_more 'edel-shell-ui: lock: wrong password$' "$wrong" || fail "a wrong password was not said to be wrong"
	shot lock-wrong 640 790 "$deep" >/dev/null || fail "a wrong password unlocked the screen"
	# The wrong one's wait ends before the right one is typed. The right
	# password is typed without Return: the go button is clicked at the
	# middle of the place shell-ui logs, after its middle is checked to be
	# the tokens' accent (8 px left of the middle, clear of the arrow).
	sleep 3
	python3 ci/qmp.py type 'edel-desktop-test'
	go=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1 | sed -n 's/.*, go \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$go" ] || fail "shell-ui did not say where the lock's go button lies"
	set -- $go
	shot lock-go $(($1 + $3 / 2 - 8)) $(($2 + $4 / 2)) "$(token accent)" >/dev/null ||
		fail "the lock's go button at $(($1 + $3 / 2 - 8)),$(($2 + $4 / 2)) is not the accent #$(token accent)"
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_for 'edel-shell-ui: lock: checking a password of 17 letters$' ||
		fail "the lock screen did not get the 17 letters typed: $(tr -d '\r' <"$log" | grep -a 'lock: checking' | tail -n 1)"
	wait_for 'edel-compositor: screen unlocked$' || fail "ci's password did not unlock the screen"
	shot lock-gone 640 790 "$(token panel)" >/dev/null || fail "after unlocking, the panel is not back at 640,790"
	# Settings' Lock screen page (M5.10c5c): Magazine's card is clicked, which
	# writes lock_screen.look = "magazine"; the next lock draws the
	# wallpaper blurred behind its parts, as shell-ui logs it. Kept as
	# lock-magazine.png, and the look is taken out again at the end.
	opened=$(count 'edel-compositor: mapped window Settings')
	# The test image carries no wallpaper, so the test picture goes up
	# for Magazine's blurred background; `lock magazine reset` takes it out.
	pictured=$(count 'DESKTOP-TEST: ran wallpaper picture: 0')
	guest 'wallpaper picture'
	wait_more 'DESKTOP-TEST: ran wallpaper picture: 0' "$pictured" || fail "ci's wallpaper could not be set for Magazine"
	guest 'settings lock'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 ||
		fail "Settings did not open on the Lock screen page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) .*/\1 \2/p' | tail -n 1)
	set -- $place
	x=$1 y=$2
	card=none
	i=0
	while [ "$card" = none ]; do
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not log where the magazine card lies: $(value settings_lock_log)"
		guest 'settings lock log'
		text=$(value settings_lock_log)
		# The places are NAME X+Y+WxH pairs, then `, reset X+Y+WxH`; the
		# commas and the log's `;` line ends become spaces first.
		card=$(echo "$text" | sed -n 's/.*lock_screen group places //p' | tr ',;' '  ' |
			awk '{ for (i = 1; i < NF; i += 2) if ($i == "magazine") { print $(i + 1); exit } }' |
			sed 's/[+x]/ /g')
		[ -n "$card" ] || card=none
		[ "$card" = none ] && sleep 1
	done
	set -- $card
	cx=$((x + $1 + $3 / 2)) cy=$((y + $2 + $4 / 2))
	backdrop=$(count 'edel-shell-ui: lock backdrop .* blurred$')
	python3 ci/qmp.py click "$cx" "$cy"
	i=0
	until guest 'settings file' && value settings_file | grep -q 'look = "magazine"'; do
		i=$((i + 1))
		[ "$i" -lt 10 ] || fail "a click on the magazine card did not write lock_screen.look: $(value settings_file)"
		sleep 1
	done
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen with magazine's look"
	wait_more 'edel-shell-ui: lock backdrop .* blurred$' "$backdrop" ||
		fail "the lock did not draw magazine's background blurred: $(tr -d '\r' <"$log" | grep -a 'lock backdrop' | tail -n 1)"
	shot lock-magazine 640 790 "$deep" >/dev/null || true
	# Unlocked as above: ci's password typed, the go button clicked.
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test'
	go=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1 | sed -n 's/.*, go \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$go" ] || fail "shell-ui did not say where the lock's go button lies (magazine)"
	set -- $go
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" || fail "ci's password did not unlock the magazine lock"
	guest 'lock magazine reset'
	wait_for 'DESKTOP-TEST: ran lock magazine reset: 0' || fail "ci's lock look could not be reset"
	echo "PASS: Super+L locked the screen with #$deep where the panel was, the power button opened a menu of three rows that Escape closed, a list of widgets put the clock at the top left and a message at the bottom, the test player's card showed on the lock and its play button paused the player, a click reached no window, a wrong password was refused and ci's own, typed and sent by a click on the go button, unlocked it; the minimal look over the blurred wallpaper showed a blurred backdrop with no count; Settings' Lock screen page chose Magazine (lock_screen.look = \"magazine\"), and the next lock drew the wallpaper blurred behind it; the clock of a list took the accent over black and no text colour, and lock colour reset took both out (lock-colour.png)"
}

# editor_places: the lock screen's edit mode's last whole places line,
# one that ends with Done's place; a line still being written when the
# log is read ends early, so the read is tried again for up to 3 s.
editor_places() {
	# The last places line of the edit mode: the lock's by default, or the
	# desktop's with `desktop` (M8.21 part 21j2).
	who=${1:-lock}
	i=0
	while :; do
		line=$(tr -d '\r' <"$log" | grep -a "edel-shell-ui: $who editor places " | tail -n 1)
		case "$line" in
		*", done "*x[0-9]*) echo "$line"; return ;;
		esac
		i=$((i + 1))
		[ "$i" -lt 10 ] || { echo "$line"; return; }
		sleep 0.3
	done
}

case_lock_looks() {
	# The looks side by side on the lock (M5.10c7h): Super+L on the locked
	# screen asks for the edit after unlock, as a right press does, so ci's
	# password opens the looks switcher. Right shows the next look in the
	# middle, magazine, and Return makes it the look in use, which ci's own
	# file then holds under [lock_screen]. The look's lines are taken out
	# again, so the cases after it see classic, and the screen is unlocked.
	guest 'lock password'
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen"
	# Each wait counts lines from here on, as the cases before log the same.
	asked=$(count 'edel-shell-ui: lock: password to edit')
	shown=$(count 'edel-shell-ui: lock looks shown, [0-9]+ looks, classic in the middle')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-shell-ui: lock: password to edit' "$asked" ||
		fail "Super+L on the lock did not ask for the edit: $(tr -d '\r' <"$log" | grep -a 'lock' | tail -n 3)"
	python3 ci/qmp.py type 'edel-desktop-test'
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: lock looks shown, [0-9]+ looks, classic in the middle' "$shown" ||
		fail "the looks did not open after unlock: $(tr -d '\r' <"$log" | grep -a 'lock' | tail -n 3)"
	shows=$(count 'edel-shell-ui: lock looks shows magazine')
	python3 ci/qmp.py key right
	wait_more 'edel-shell-ui: lock looks shows magazine' "$shows" ||
		fail "Right did not show the next look: $(tr -d '\r' <"$log" | grep -a 'lock looks' | tail -n 3)"
	python3 ci/qmp.py screendump "$dir/lock-looks.png"
	chosen=$(count 'edel-shell-ui: lock look magazine chosen')
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: lock look magazine chosen' "$chosen" ||
		fail "Return did not choose magazine: $(tr -d '\r' <"$log" | grep -a 'lock look' | tail -n 3)"
	guest 'settings file'
	value settings_file | grep -q 'look = "magazine"' ||
		fail "ci's settings file does not use the look magazine: $(value settings_file)"
	# The lines the look wrote come out again, so classic applies.
	guest 'lock parts mine default'
	guest 'settings file'
	value settings_file | grep -q 'look = ' &&
		fail "the look line was not taken out: $(value settings_file)"
	return 0
}

case_lock_edit() {
	# The lock screen's edit mode (M5.10c6b): ci's bus call, the one Settings'
	# Edit lock screen makes, opens it over the desktop, live, with each part
	# of the lock screen as a tile and a drawer of the parts not shown. The
	# clock is dragged from its middle to the top right (shell-ui logs the
	# anchor it snapped to), a message is dragged from the drawer to the
	# bottom middle of the lock's picture (drawn smaller above the drawer,
	# so 640,480 is its bottom third), and Done writes lock_screen.widgets
	# into ci's file. The
	# next lock must place the clock at the top right and show a message.
	# Kept as lock-editor.png, and the list is reset at the end. The part card
	# (M5.10c6c2) is the last part: a click on the clock opens its card, a click
	# on Analog makes the clock analog, Escape closes the card and Done writes
	# it (lock-card.png is kept over the lock).
	guest 'lock editor'
	wait_for 'edel-shell-ui: lock editor shown' ||
		fail "the lock screen's edit mode did not open: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	places=$(editor_places)
	clock=$(echo "$places" | sed -n 's/.*, part[0-9]* clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "the edit mode did not say where the clock lies: $places"
	set -- $clock
	python3 ci/qmp.py drag $(($1 + $3 / 2)) $(($2 + $4 / 2)) $((1280 - 24 - $3 / 2)) $((24 + $4 / 2 + 40))
	wait_for 'edel-shell-ui: lock editor moved clock to top_right' ||
		fail "the clock did not move to the top right: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	places=$(editor_places)
	message=$(echo "$places" | sed -n 's/.*, tile[0-9]* message \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$message" ] || fail "the drawer does not offer a message tile: $places"
	set -- $message
	python3 ci/qmp.py drag $(($1 + $3 / 2)) $(($2 + $4 / 2)) 640 480
	wait_for 'edel-shell-ui: lock editor added message' ||
		fail "the message tile was not added: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	python3 ci/qmp.py screendump "$dir/lock-editor.png"
	places=$(editor_places)
	done_at=$(echo "$places" | sed -n 's/.*, done \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$done_at" ] || fail "the edit mode did not say where Done lies: $places"
	set -- $done_at
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_for 'edel-shell-ui: lock editor done, lock_screen.looks written; lock_screen.look written' ||
		fail "Done did not save a look of its own: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	guest 'settings file'
	value settings_file | grep -q 'look = "classic-2"' ||
		fail "ci's settings file does not use the look classic-2: $(value settings_file)"
	value settings_file | grep -q 'at = "top_right", widget = "clock"' ||
		fail "ci's settings file does not hold the clock at the top right: $(value settings_file)"
	value settings_file | grep -q 'widget = "message"' ||
		fail "ci's settings file does not hold the message: $(value settings_file)"
	# The next lock reads the file: the clock on the right, the message below.
	# Its places line is waited for whole (it ends with the corner's power
	# button), as the log can be read while a line is still arriving.
	placed=$(count 'edel-shell-ui: lock places .*, power [0-9]+[+][0-9]+[+][0-9]+x[0-9]{2}')
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen after the edit"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen after the edit"
	wait_more 'edel-shell-ui: lock places .*, power [0-9]+[+][0-9]+[+][0-9]+x[0-9]{2}' "$placed" ||
		fail "the lock after the edit did not say where its parts lie"
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1)
	clock=$(echo "$places" | sed -n 's/.*, clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "the lock after the edit has no clock: $places"
	set -- $clock
	[ "$1" -gt 640 ] || fail "the lock's clock at $1,$2 is not at the top right: $places"
	echo "$places" | grep -q ', message0 ' || fail "the lock after the edit shows no message: $places"
	unlocked=$(count 'edel-compositor: screen unlocked$')
	python3 ci/qmp.py type 'edel-desktop-test'
	go=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1 | sed -n 's/.*, go \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$go" ] || fail "shell-ui did not say where the lock's go button lies (after the edit)"
	set -- $go
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-compositor: screen unlocked$' "$unlocked" || fail "ci's password did not unlock the screen after the edit"
	# The keyboard (M5.10c6c): the edit mode opens again, Tab focuses a part,
	# Right nudges it three times, and Escape leaves without writing, so
	# ci's file keeps the line Done wrote.
	guest 'settings file'
	looks_before=$(value settings_file | grep -o 'looks = .*')
	[ -n "$looks_before" ] || fail "ci's settings file holds no lock_screen.looks line: $(value settings_file)"
	opened=$(count 'edel-shell-ui: lock editor shown')
	guest 'lock editor'
	wait_more 'edel-shell-ui: lock editor shown' "$opened" ||
		fail "the edit mode did not open again: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	focused=$(count 'edel-shell-ui: lock editor focus ')
	python3 ci/qmp.py key tab
	wait_more 'edel-shell-ui: lock editor focus ' "$focused" ||
		fail "Tab did not focus a part of the lock screen: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	nudged=$(count 'edel-shell-ui: lock editor nudged ')
	python3 ci/qmp.py key right
	python3 ci/qmp.py key right
	python3 ci/qmp.py key right
	wait_more 'edel-shell-ui: lock editor nudged ' $((nudged + 2)) ||
		fail "the arrow keys did not move the focused part three times: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	undone=$(count 'edel-shell-ui: lock editor undone')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: lock editor undone' "$undone" ||
		fail "Escape did not leave the edit mode: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	guest 'settings file'
	[ "$(value settings_file | grep -o 'looks = .*')" = "$looks_before" ] ||
		fail "Escape changed ci's lock_screen.looks line: $(value settings_file)"
	# The part card (M5.10c6c2): a click on the clock opens its card beside it,
	# a click on Analog's segment makes the clock analog (lock-card.png is kept
	# with the card over the lock), Escape closes the card and the edit mode
	# stays open, and Done writes the face into ci's file.
	opened=$(count 'edel-shell-ui: lock editor shown')
	guest 'lock editor'
	wait_more 'edel-shell-ui: lock editor shown' "$opened" ||
		fail "the edit mode did not open for the clock's card: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	places=$(editor_places)
	clock=$(echo "$places" | sed -n 's/.*, part[0-9]* clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "the edit mode did not say where the clock lies: $places"
	set -- $clock
	shown=$(count 'edel-shell-ui: lock editor card clock shown')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: lock editor card clock shown' "$shown" ||
		fail "a click on the clock did not open its card: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock editor card places ' | tail -n 1)
	analog=$(echo "$places" | sed -n 's/.*, face_analog \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$analog" ] || fail "the clock's card does not say where Analog lies: $places"
	set -- $analog
	made=$(count 'edel-shell-ui: lock editor clock face analog')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: lock editor clock face analog' "$made" ||
		fail "Analog did not make the clock analog: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	python3 ci/qmp.py screendump "$dir/lock-card.png"
	hidden=$(count 'edel-shell-ui: lock editor card hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: lock editor card hidden' "$hidden" ||
		fail "Escape did not close the card: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	places=$(editor_places)
	done_at=$(echo "$places" | sed -n 's/.*, done \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$done_at" ] || fail "the edit mode did not say where Done lies after the card: $places"
	set -- $done_at
	written=$(count 'edel-shell-ui: lock editor done, lock_screen.looks written')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: lock editor done, lock_screen.looks written' "$written" ||
		fail "Done did not write the clock's face: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	guest 'settings file'
	value settings_file | grep -q 'face = "analog"' ||
		fail "ci's settings file does not hold the clock's analog face: $(value settings_file)"
	# The look (M5.10c6c3): Magazine is written into ci's file before the edit (M5.10c7e: the
	# Looks tab is gone), a right click on the lock's backdrop asks for the
	# edit after unlock, ci's password unlocks and opens it. Done keeps the
	# look, which the file holds with no parts line (lock-editor-looks.png
	# is kept). Escape would leave it as it was.
	guest 'lock magazine set'
	wait_for 'DESKTOP-TEST: ran lock magazine set: 0' || fail "ci's lock look could not be set to magazine"
	locked=$(count 'edel-shell-ui: screen locked, [0-9]+ screens')
	compositor_locked=$(count 'edel-compositor: screen locked$')
	python3 ci/qmp.py key meta_l-l
	wait_more 'edel-compositor: screen locked$' "$compositor_locked" ||
		fail "Super+L did not lock the screen for the look"
	wait_more 'edel-shell-ui: screen locked, [0-9]+ screens' "$locked" ||
		fail "shell-ui did not put up the lock screen for the look"
	asked=$(count 'edel-shell-ui: lock: password to edit')
	python3 ci/qmp.py rightclick 100 400
	wait_more 'edel-shell-ui: lock: password to edit' "$asked" ||
		fail "a right click on the lock screen's backdrop did not ask for the edit: $(tr -d '\r' <"$log" | grep -a 'lock:' | tail -n 3)"
	python3 ci/qmp.py type 'edel-desktop-test'
	places=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: lock places .*, power [0-9]*+[0-9]*+[0-9]*x[0-9][0-9]' | tail -n 1)
	go=$(echo "$places" | sed -n 's/.*, go \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$go" ] || fail "shell-ui did not say where the lock's go button lies for the edit: $places"
	set -- $go
	# Since M5.10c7h the password opens the looks side by side first, with
	# Magazine in the middle; C (Customize) opens the edit on it.
	asked_edit=$(count 'edel-shell-ui: lock looks asked for from the lock screen')
	shown_looks=$(count 'edel-shell-ui: lock looks shown, [0-9]+ looks, magazine in the middle')
	opened=$(count 'edel-shell-ui: lock editor shown')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: lock looks asked for from the lock screen' "$asked_edit" ||
		fail "ci's password did not ask for the looks after unlock: $(tr -d '\r' <"$log" | grep -a 'lock' | tail -n 3)"
	wait_more 'edel-shell-ui: lock looks shown, [0-9]+ looks, magazine in the middle' "$shown_looks" ||
		fail "the looks did not show with magazine in the middle: $(tr -d '\r' <"$log" | grep -a 'lock looks' | tail -n 3)"
	python3 ci/qmp.py key c
	wait_more 'edel-shell-ui: lock editor shown' "$opened" ||
		fail "the edit mode did not open after the password: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	python3 ci/qmp.py screendump "$dir/lock-editor-looks.png"
	places=$(editor_places)
	done_at=$(echo "$places" | sed -n 's/.*, done \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$done_at" ] || fail "the edit mode did not say where Done lies for the look: $places"
	set -- $done_at
	looked=$(count 'edel-shell-ui: lock editor done, nothing to write')
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_more 'edel-shell-ui: lock editor done, nothing to write' "$looked" ||
		fail "Done did not keep the look: $(tr -d '\r' <"$log" | grep -a 'lock editor' | tail -n 3)"
	guest 'settings file'
	value settings_file | grep -q 'look = "magazine"' ||
		fail "ci's settings file does not hold look = \"magazine\": $(value settings_file)"
	value settings_file | grep -q '^widgets = ' &&
		fail "ci's settings file still holds a widgets line with the look: $(value settings_file)"
	# Done wrote ci's own file, so the lines are taken out of it.
	guest 'lock parts mine default'
	wait_for 'DESKTOP-TEST: ran lock parts mine default: 0' || fail "ci's lock parts could not be taken out of ci's file"
	echo "PASS: the edit mode moved the clock to the top right and added a message, which Done saved as the look classic-2, used by the next lock and in ci's file; the keyboard nudged a part and left without writing; a click on the clock opened its card, Analog made the clock analog, Escape closed the card and Done saved face = analog into classic-2; a right click on the lock asked for the edit, ci's password opened it, Magazine was the look before the edit and Done kept it with no parts line"
}

case_scheme() {
	# Light and dark (M5.5c): edel settings set appearance.mode=dark
	# gives the compositor the tokens' [colour], drawing the title bars
	# and the background again, and shell-ui follows, its panel and
	# portal too (M6.17); the portal tells apps already open with
	# SettingChanged, which xdg-desktop-portal passes on. Unset, it is
	# light again, the release's default (M5.12a). Kept as
	# scheme-dark.png and scheme-light.png. shell-ui follows both without
	# starting again (M6.17): a notification sent before is still listed
	# in the notification centre after, and the compositor starts no
	# shell-ui meanwhile.
	sent=$(count 'ci-test: Hello from CI')
	guest 'notify one'
	wait_more 'ci-test: Hello from CI' "$sent" || fail "shell-ui did not log the notification sent before the scheme changed"
	started=$(count 'edel-compositor: started edel-shell-ui')
	guest 'portal watch'
	# One read first starts xdg-desktop-portal, as a part's earlier case
	# may not have, so it already watches shell-ui's portal when the
	# scheme changes below and passes on both changes (M6.17).
	asked=$(count 'DESKTOP-TEST: portal accent-color ')
	guest 'portal read'
	wait_more 'DESKTOP-TEST: portal accent-color ' "$asked" 60 || fail "the service did not hear back from the portal"
	opened=$(count 'edel-compositor: mapped window keys')
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' "$opened" || fail "the test client keys did not open"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window keys at \([0-9]*\),\([0-9]*\) .*/\1 \2/p' | tail -n 1)
	read -r x y <<-EOF
		$place
	EOF
	for scheme in dark light; do
		if [ "$scheme" = dark ]; then
			table=colour
			command='scheme dark'
		else
			table=colour.light
			command='scheme default'
		fi
		said=$(count "edel-compositor: colour scheme $scheme")
		followed=$(count "edel-shell-ui: follows the settings: the colour scheme is now $scheme")
		guest "$command"
		wait_more "edel-compositor: colour scheme $scheme" "$said" ||
			fail "the compositor did not take the $scheme scheme"
		wait_more "edel-shell-ui: follows the settings: the colour scheme is now $scheme" "$followed" ||
			fail "shell-ui did not follow the $scheme scheme"
		shot "scheme-$scheme" 640 790 "$(token panel "$table")" >/dev/null ||
			fail "the panel at 640,790 is not the $scheme scheme's #$(token panel "$table")"
		shot "scheme-$scheme-bar" $((x + 5)) $((y - 24)) "$(token title_bar_focused "$table")" >/dev/null ||
			fail "keys' title bar at $((x + 5)),$((y - 24)) is not the $scheme scheme's #$(token title_bar_focused "$table")"
		shot "scheme-$scheme-background" 4 4 "$(token background "$table")" >/dev/null ||
			fail "the background at 4,4 is not the $scheme scheme's #$(token background "$table")"
		asked=$(count 'DESKTOP-TEST: portal accent-color ')
		guest 'portal read'
		wait_more 'DESKTOP-TEST: portal accent-color ' "$asked" 60 || fail "the service did not hear back from the portal"
		read=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: portal color-scheme //p' | tail -n 1)
		want=1
		[ "$scheme" = dark ] || want=2
		case "$read" in
		"(<uint32 $want>,)"*) ;;
		*) fail "in the $scheme scheme the portal's colour scheme is not $want: $read" ;;
		esac
	done
	guest 'portal signals'
	wait_for 'DESKTOP-TEST: portal signals ' || fail "the service did not print the portal's signals"
	signals=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: portal signals //p' | tail -n 1)
	for want in 2 1; do
		echo "$signals" | grep -q "member=SettingChanged string \"org.freedesktop.appearance\" string \"color-scheme\" variant uint32 $want" ||
			fail "xdg-desktop-portal did not tell apps the colour scheme changed to $want: $signals"
	done
	closed=$(count 'edel-compositor: unmapped window keys')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window keys' "$closed" || fail "Super+Q did not close keys"
	# Followed, not started again (M6.17): the same shell-ui still lists the
	# notification sent before both changes.
	[ "$(count 'edel-compositor: started edel-shell-ui')" = "$started" ] ||
		fail "the compositor started shell-ui again for a change of the colour scheme"
	set -- $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 |
		sed -n 's/.*clock \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "${1:-}" ] || fail "shell-ui did not say where its clock lies after the scheme changed"
	shown=$(count 'edel-shell-ui: notification centre shown')
	python3 ci/qmp.py click $(($1 + $2 / 2)) 780
	wait_more 'edel-shell-ui: notification centre shown' "$shown" ||
		fail "a click on the clock did not open the notification centre after the scheme changed"
	listed=$(tr -d '\r' <"$log" | sed -n 's/.*edel-shell-ui: notification centre shown, \([0-9]*\) notification.*/\1/p' | tail -n 1)
	[ "${listed:-0}" -ge 1 ] ||
		fail "the notification centre lists no notification after the scheme changed: shell-ui lost them"
	hidden=$(count 'edel-shell-ui: notification centre hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: notification centre hidden' "$hidden" || fail "Escape did not close the notification centre"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Light and dark (M5.5c): scheme-dark.png and scheme-light.png are in the edel-desktop-test artifact." >>"$GITHUB_STEP_SUMMARY"
	fi
	echo "PASS: appearance.mode=dark turned the panel, keys' title bar and the background to the dark tokens, the portal said prefer dark (1) and xdg-desktop-portal passed SettingChanged on to apps; unset, all of it went back to light (2), the release's default; shell-ui followed both without starting again, and still listed $listed notifications"
}

# case_sun (M7.14): the colour scheme follows the sun. With location.place
# at Asia/Tashkent and the clock at 08:00 UTC (day there), the compositor
# arms for sunset and the panel is light; moving the clock to 18:00 UTC
# (night) turns the compositor and shell-ui dark with no restart; taking
# the place out and the clock back brings light again. Kept as sun-day.png
# and sun-night.png.
case_sun() {
	# edel-clock sets the clock once at boot, in the background, and prints
	# one line either way; waiting for it means a late set cannot undo the
	# date -s below.
	wait_for 'edel-clock: (set the clock|warning)' 120 || fail "edel-clock did not say whether it set the clock"
	guest 'sun day'
	said=$(count 'edel-compositor: colour scheme follows the sun, dark in')
	guest 'sun place'
	wait_more 'edel-compositor: colour scheme follows the sun, dark in' "$said" ||
		fail "with a place set at its daytime, the compositor did not arm for sunset"
	shot sun-day 640 790 "$(token panel colour.light)" >/dev/null ||
		fail "the panel at 640,790 by day is not the light scheme's #$(token panel colour.light)"
	asked=$(count 'DESKTOP-TEST: sun_get ')
	guest 'sun get'
	wait_more 'DESKTOP-TEST: sun_get ' "$asked" || fail "the service did not answer edel settings get appearance.mode"
	value sun_get | grep -q 'Dark at [0-9][0-9]:[0-9][0-9]' ||
		fail "edel settings get appearance.mode does not say when it turns dark: $(value sun_get)"
	dark_words=$(value sun_get | grep -oE 'Dark at [0-9:]+' | head -n 1)
	said=$(count 'edel-compositor: colour scheme dark')
	followed=$(count 'edel-shell-ui: follows the settings: the colour scheme is now dark')
	guest 'sun night'
	wait_more 'edel-compositor: colour scheme dark' "$said" 30 ||
		fail "moving the clock past sunset did not turn the compositor dark"
	wait_more 'edel-shell-ui: follows the settings: the colour scheme is now dark' "$followed" 30 ||
		fail "shell-ui did not follow the sun's dark"
	shot sun-night 640 790 "$(token panel colour)" >/dev/null ||
		fail "the panel at 640,790 at night is not the dark scheme's #$(token panel colour)"
	asked=$(count 'DESKTOP-TEST: sun_get ')
	guest 'sun get'
	wait_more 'DESKTOP-TEST: sun_get ' "$asked" || fail "the service did not answer edel settings get appearance.mode at night"
	value sun_get | grep -q 'Light at [0-9][0-9]:[0-9][0-9]' ||
		fail "edel settings get appearance.mode does not say when it turns light: $(value sun_get)"
	light_words=$(value sun_get | grep -oE 'Light at [0-9:]+' | head -n 1)
	said=$(count 'edel-compositor: colour scheme light')
	guest 'sun reset'
	wait_more 'edel-compositor: colour scheme light' "$said" 30 ||
		fail "taking the place out and the clock back did not bring light back"
	echo "PASS: with location.place at Tashkent and the clock at 08:00 UTC the panel was light (sun-day.png) and edel settings get said \"$dark_words\"; moving the clock to 18:00 UTC turned the compositor and shell-ui dark with no restart (sun-night.png), where edel settings get said \"$light_words\""
}

terminal_colours() {
	python3 - "$@" <<-'EOF'
		import sys
		sys.path.insert(0, "ci")
		from qmp import read_png

		# foot's 16 colours in the order the tokens name them (M6.13).
		NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
		         "bright_black", "bright_red", "bright_green", "bright_yellow",
		         "bright_blue", "bright_magenta", "bright_cyan", "bright_white"]
		png, x, y, w = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
		background = tuple(int(sys.argv[5][i:i + 2], 16) for i in (0, 2, 4))
		want = [tuple(int(v[i:i + 2], 16) for i in (0, 2, 4)) for v in sys.argv[6:22]]

		def close(a, b):
		    return all(abs(p - q) <= 6 for p, q in zip(a, b))

		def hexof(colour):
		    return "%02x%02x%02x" % colour

		_, height, rows = read_png(png)

		def blocks(row):
		    # Each run of one colour, 8 px or more, across the window, that is
		    # not the background: foot's blocks, left to right, with their x.
		    found, start = [], x
		    for i in range(x + 1, x + w + 1):
		        if i == x + w or rows[row][i] != rows[row][start]:
		            colour = rows[row][start]
		            if i - start >= 8 and not close(colour, background):
		                found.append((colour, start))
		            start = i
		    return found

		# Row 1 is 14 px below the window's top edge, inside the first text row
		# (foot's padding is the tokens' gap, 8 px); row 2 starts where row 1's first block ends,
		# walking down its column, and is sampled 6 px below that.
		row1 = y + 14
		first = blocks(row1)
		if not first:
		    print("no colour blocks on the row %d" % row1)
		    sys.exit(1)
		column = first[0][1] + 2
		colour = rows[row1][column]
		row2 = row1
		while row2 < height - 1 and rows[row2][column] == colour:
		    row2 += 1
		row2 += 6

		errors = []
		for label, row, offset in (("row 1", row1, 0), ("row 2", row2, 8)):
		    got = blocks(row)
		    if len(got) != 8:
		        errors.append("%s has %d colour blocks, 8 expected" % (label, len(got)))
		        continue
		    for i, (colour, start) in enumerate(got):
		        if not close(colour, want[offset + i]):
		            errors.append("%s at x %d is %s, the tokens say %s" % (
		                NAMES[offset + i], start, hexof(colour), hexof(want[offset + i])))
		if errors:
		    print("; ".join(errors))
		    sys.exit(1)
	EOF
}

# terminal_shot PNG X Y W TABLE: takes a screendump, and checks foot's
# colours in it against TABLE's (terminal_colours), up to ten times a
# second apart, as foot may still be drawing or repainting. Prints the
# last miss when none matches.
terminal_shot() {
	i=0
	while :; do
		python3 ci/qmp.py screendump "$1"
		miss=$(terminal_colours "$1" "$2" "$3" "$4" "$(raw_token background "$5")" $(for name in black red green yellow blue magenta cyan white bright_black bright_red bright_green bright_yellow bright_blue bright_magenta bright_cyan bright_white; do raw_token "$name" "$5"; done)) && return 0
		i=$((i + 1))
		[ "$i" -lt 10 ] || break
		sleep 1
	done
	echo "$miss"
	return 1
}

case_terminal() {
	# The terminal in our look (M6.13): foot, the desktop's terminal, opens
	# a window with its 16 colours as blocks, 8 normal then 8 bright on two
	# text rows, and each block is the tokens' colour at its place on the
	# screen. Then appearance.mode=dark: shell-ui writes foot's dark theme
	# file and tells foot to repaint (SIGUSR1), and the blocks are the dark
	# scheme's. Kept as terminal-light.png and terminal-dark.png.
	said=$(count 'edel-compositor: mapped window colours')
	guest 'terminal colours'
	wait_more 'edel-compositor: mapped window colours' "$said" || fail "foot did not open its colours window: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window colours at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	read -r x y w h <<-EOF
		$place
	EOF
	miss=$(terminal_shot "$dir/terminal-light.png" "$x" "$y" "$w" colour.light.terminal) ||
		fail "foot's 16 colours are not the light scheme's tokens at $x,$y: $miss"
	said=$(count 'edel-shell-ui: terminal theme dark')
	guest 'scheme dark'
	wait_more 'edel-shell-ui: terminal theme dark' "$said" || fail "shell-ui did not write foot's dark theme file"
	miss=$(terminal_shot "$dir/terminal-dark.png" "$x" "$y" "$w" colour.terminal) ||
		fail "foot's 16 colours are not the dark scheme's tokens after appearance.mode=dark: $miss"
	guest 'scheme default'
	guest 'terminal off'
	echo "PASS: foot drew its 16 colour blocks in the light scheme's terminal tokens (terminal-light.png), and after appearance.mode=dark, shell-ui wrote its dark theme and foot repainted in the dark tokens (terminal-dark.png)"
}

case_accent() {
	# The accent and the colours (M5.12b1): appearance.accent=#ff0000
	# turns the switcher's shown pill and the portal's accent red, and
	# appearance.colours.light.panel the panel's colour, at once; reset
	# takes both back. Kept as accent-red.png, panel-colour.png and
	# colours-default.png.
	# Super+1 shows the first workspace, whose pill lies at x + 29.
	python3 ci/qmp.py key meta_l-1
	# Counted before the change, so a line logged at once is not missed.
	said=$(count 'edel-compositor: accent #ff0000')
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	placed=$(count 'edel-shell-ui: panel places')
	guest 'accent red'
	wait_more 'edel-compositor: accent #ff0000' "$said" ||
		fail "appearance.accent=#ff0000 did not reach the compositor's log"
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the new accent"
	# The places laid out again in the new look, not the last ones before it.
	wait_more 'edel-shell-ui: panel places' "$placed" ||
		fail "shell-ui did not lay its panel out again in the new look"
	place=$(panel_places | sed -n 's/.*workspaces \([0-9]*\)+.*/\1/p')
	[ -n "$place" ] || fail "shell-ui did not say where the workspace switcher lies"
	shot accent-red $((place + 29)) 780 ff0000 >/dev/null ||
		fail "the switcher's shown pill at $((place + 29)),780 is not red after appearance.accent=#ff0000"
	asked=$(count 'DESKTOP-TEST: portal accent-color ')
	guest 'portal read'
	wait_more 'DESKTOP-TEST: portal accent-color ' "$asked" 60 || fail "the service did not hear back from the portal"
	accent=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: portal accent-color //p' | tail -n 1)
	case "$accent" in
	*"(1.0, 0.0, 0.0)"*) ;;
	*) fail "the portal's accent is not red after appearance.accent=#ff0000: $accent" ;;
	esac
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	guest 'panel colour'
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the panel colour"
	shot panel-colour 640 790 d8e0f0 >/dev/null ||
		fail "the panel at 640,790 is not d8e0f0 after appearance.colours.light.panel"
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	guest 'colours default'
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the settings after the colours were taken out"
	shot colours-default 640 790 "$(token panel)" >/dev/null ||
		fail "the panel at 640,790 is not the light panel #$(token panel) after reset"
	shot colours-default-accent $((place + 29)) 780 "$(token accent)" >/dev/null ||
		fail "the switcher's shown pill is not the light accent #$(token accent) after reset"
	echo "PASS: appearance.accent=#ff0000 turned the workspace pill and the portal's accent red and appearance.colours.light.panel the panel's colour, at once; reset brought both back"
}

case_contrast() {
	# High contrast (M6.9): appearance.contrast = high lays the light
	# scheme's high-contrast colours over the release's, so the panel at
	# 640,790 is that table's panel colour; taking the key out brings the
	# release's back. Counted before each change, as case_accent does.
	said=$(count 'edel-compositor: contrast high')
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	guest 'contrast high'
	wait_more 'edel-compositor: contrast high' "$said" ||
		fail "appearance.contrast=high did not reach the compositor's log"
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow high contrast"
	shot contrast 640 790 "$(raw_token panel colour.light.contrast)" >/dev/null ||
		fail "the panel at 640,790 is not the high-contrast panel #$(raw_token panel colour.light.contrast) after appearance.contrast=high"
	said=$(count 'edel-compositor: contrast normal')
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	guest 'contrast default'
	wait_more 'edel-compositor: contrast normal' "$said" ||
		fail "taking appearance.contrast out did not reach the compositor's log"
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "shell-ui did not follow the settings after high contrast was taken out"
	shot contrast-normal 640 790 "$(token panel)" >/dev/null ||
		fail "the panel at 640,790 is not the light panel #$(token panel) after reset"
	echo "PASS: appearance.contrast=high turned the panel at 640,790 to the high-contrast panel #$(raw_token panel colour.light.contrast), and taking it out brought the light panel #$(token panel) back"
}

case_wallpaper() {
	# The wallpaper (M5.10c4b): appearance.wallpaper set to the test
	# picture (160x100, its left half #c0563a, its right half #3a8fc0)
	# draws it behind the windows, scaled to fill the 1280x800 screen
	# (Virtual-1), so the screen's top left is #c0563a and its top right
	# #3a8fc0; set to a colour, that colour; reset, the default, which
	# the test image has no picture for (no wallpapers feature), so the
	# background colour. The compositor logs what it shows, `wallpaper
	# WHAT`, and the first picture on each screen; the overview's backdrop
	# is the picture too (M5.10c4c). Kept as wallpaper-picture.png,
	# wallpaper-colour.png, wallpaper-gone.png and wallpaper-backdrop.png.
	logged=$(count 'edel-compositor: wallpaper /')
	shown=$(count 'edel-compositor: wallpaper on Virtual-1 1280x800')
	guest 'wallpaper picture'
	wait_more 'edel-compositor: wallpaper /' "$logged" || fail "the compositor did not take the picture from appearance.wallpaper"
	wait_more 'edel-compositor: wallpaper on Virtual-1 1280x800' "$shown" || fail "the compositor did not draw the picture on Virtual-1 at 1280x800"
	shot wallpaper-picture 4 4 c0563a >/dev/null ||
		fail "the wallpaper's top left at 4,4 is not #c0563a (wallpaper-picture.png)"
	shot wallpaper-picture-right 1276 4 3a8fc0 >/dev/null ||
		fail "the wallpaper's top right at 1276,4 is not #3a8fc0 (wallpaper-picture-right.png)"
	# The overview over the picture (M5.10c4c): its backdrop is the picture,
	# blurred on the Full and Balanced tiers and sharp on Lite, which CI's
	# llvmpipe runs at; dimmed in both. The top right corner lies far from
	# the strip and the frames, so it shows the picture's blue, dimmed.
	shown=$(count 'edel-compositor: overview shown$')
	backdrops=$(count 'edel-compositor: overview backdrop on Virtual-1 ')
	hidden=$(count 'edel-compositor: overview hidden$')
	python3 ci/qmp.py key meta_l-w
	wait_more 'edel-compositor: overview shown$' "$shown" || fail "Super+W did not show the overview over the wallpaper"
	wait_more 'edel-compositor: overview backdrop on Virtual-1 ' "$backdrops" || fail "the overview did not make its backdrop from the wallpaper picture"
	tier=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: overview backdrop on Virtual-1 ' | tail -n 1 | sed 's/.* //')
	backdrop=$(shot wallpaper-backdrop 1276 4 "!$(token background)") ||
		fail "the overview's backdrop at 1276,4 is the background colour, not the picture (wallpaper-backdrop.png)"
	[ "$backdrop" != 000000 ] || fail "the overview's backdrop at 1276,4 is black (wallpaper-backdrop.png)"
	python3 ci/qmp.py key esc
	wait_more 'edel-compositor: overview hidden$' "$hidden" || fail "Escape did not leave the overview over the wallpaper"
	# Each workspace its own wallpaper (M5.12b5): with the test picture as
	# Appearance's, workspace 2 gets the colour #336699 from
	# workspaces.wallpapers (`["", "#336699"]`), logged on the reload as
	# `wallpaper on workspace 2: colour #336699`. Super+2 shows it at both
	# top corners, which no window reaches (earlier cases may leave one on
	# workspace 2, over the centre); Super+1 shows the picture again at its
	# left half. The list is taken out last, which
	# gives workspace 2 Appearance's picture back.
	logged=$(count 'edel-compositor: wallpaper on workspace 2: colour #336699')
	guest 'wallpaper workspace 2'
	wait_more 'edel-compositor: wallpaper on workspace 2: colour #336699' "$logged" || fail "the compositor did not take workspace 2's colour #336699 from workspaces.wallpapers"
	shown=$(count 'edel-compositor: workspace 2$')
	python3 ci/qmp.py key meta_l-2
	wait_more 'edel-compositor: workspace 2$' "$shown" || fail "Super+2 did not show workspace 2"
	shot wallpaper-workspace-2 1276 4 336699 >/dev/null ||
		fail "workspace 2's top right at 1276,4 is not its wallpaper colour #336699 (wallpaper-workspace-2.png)"
	shot wallpaper-workspace-2-corner 4 4 336699 >/dev/null ||
		fail "workspace 2's top left at 4,4 is not its wallpaper colour #336699 (wallpaper-workspace-2-corner.png)"
	shown=$(count 'edel-compositor: workspace 1$')
	python3 ci/qmp.py key meta_l-1
	wait_more 'edel-compositor: workspace 1$' "$shown" || fail "Super+1 did not show workspace 1"
	shot wallpaper-workspace-1 4 4 c0563a >/dev/null ||
		fail "workspace 1's top left at 4,4 is not Appearance's picture, #c0563a (wallpaper-workspace-1.png)"
	logged=$(count 'edel-compositor: wallpaper on workspace 2: /')
	guest 'wallpaper workspaces default'
	wait_more 'edel-compositor: wallpaper on workspace 2: /' "$logged" || fail "taking workspaces.wallpapers out did not give workspace 2 Appearance's picture back"
	logged=$(count 'edel-compositor: wallpaper colour #336699')
	guest 'wallpaper colour'
	wait_more 'edel-compositor: wallpaper colour #336699' "$logged" || fail "the compositor did not take the colour #336699 from appearance.wallpaper"
	shot wallpaper-colour 4 4 336699 >/dev/null ||
		fail "the background at 4,4 is not the wallpaper colour #336699 (wallpaper-colour.png)"
	# A person's own pair (M5.10c4d): the test pair ci-light.png (#d08a2e)
	# and ci-dark.png (#2e6fd0) as appearance.wallpaper and
	# appearance.wallpaper_dark, with the mode dark, then light. The
	# compositor logs the picture it takes for each mode.
	logged=$(count 'edel-compositor: wallpaper .*/ci-dark[.]png$')
	guest 'wallpaper pair'
	wait_more 'edel-compositor: wallpaper .*/ci-dark[.]png$' "$logged" || fail "the compositor did not take ci-dark.png for dark mode from appearance.wallpaper_dark"
	shot wallpaper-pair-dark 4 4 2e6fd0 >/dev/null ||
		fail "the pair's dark picture at 4,4 is not #2e6fd0 (wallpaper-pair-dark.png)"
	logged=$(count 'edel-compositor: wallpaper .*/ci-light[.]png$')
	guest 'wallpaper pair light'
	wait_more 'edel-compositor: wallpaper .*/ci-light[.]png$' "$logged" || fail "the compositor did not take ci-light.png for light mode from appearance.wallpaper"
	shot wallpaper-pair-light 4 4 d08a2e >/dev/null ||
		fail "the pair's light picture at 4,4 is not #d08a2e (wallpaper-pair-light.png)"
	# The dark picture and the mode go; the light picture stays for the
	# reset below, which logs none, as the picture is then the default's.
	logged=$(count 'edel-compositor: wallpaper .*/ci-light[.]png$')
	guest 'wallpaper pair reset'
	wait_more 'edel-compositor: wallpaper .*/ci-light[.]png$' "$logged" || fail "taking appearance.wallpaper_dark out did not show the light picture again"
	logged=$(count 'edel-compositor: wallpaper none')
	guest 'wallpaper default'
	wait_more 'edel-compositor: wallpaper none' "$logged" || fail "resetting appearance.wallpaper did not give no picture (wallpaper none)"
	shot wallpaper-gone 4 4 "$(token background)" >/dev/null ||
		fail "with no wallpaper the background at 4,4 is not #$(token background) (wallpaper-gone.png)"
	echo "PASS: appearance.wallpaper drew the test picture behind the windows, its left half #c0563a and right half #3a8fc0 on the 1280x800 screen, then the colour #336699; then the pair ci-light.png and ci-dark.png, #2e6fd0 in dark mode and #d08a2e in light (appearance.wallpaper_dark, M5.10c4d); then, reset, the background colour; the overview's backdrop was the picture, $tier, and its top right corner at 1276,4 was $backdrop, neither the background nor black (wallpaper-backdrop.png)"
}

# glass_step COMMAND [BLUR]: runs COMMAND in the VM and waits for what the
# change of the glass makes: shell-ui follows the settings (the tokens
# changed) and draws its panel, and with BLUR, the glass is made at
# that blur on 1280x800 (M5.12b3). The change and the panel are logged
# after each count, so a run before this one does not satisfy the wait.
glass_step() {
	followed=$(count 'edel-shell-ui: follows the settings: the colours changed')
	places=$(count 'edel-shell-ui: panel places')
	glassed=$(count "edel-shell-ui: glass blur ${2:-x} on 1280x800")
	guest "$1"
	wait_more 'edel-shell-ui: follows the settings: the colours changed' "$followed" ||
		fail "'$1' was not followed by shell-ui (the colours changed)"
	wait_more 'edel-shell-ui: panel places' "$places" ||
		fail "shell-ui did not draw its panel after '$1'"
	[ -z "${2:-}" ] ||
		wait_more "edel-shell-ui: glass blur $2 on 1280x800" "$glassed" ||
		fail "shell-ui did not make the glass at blur $2 on 1280x800 after '$1'"
	# The places are logged as the panel is drawn, before its buffer is on
	# screen; a second lets the frame land.
	sleep 1
}

case_glass() {
	# The glass (M5.12b3, ADR-002's glass decision): appearance.panel_opacity
	# 40 makes the bar see-through, and appearance.blur sets how strongly the
	# wallpaper blurs behind it. The test picture's left half is #c0563a and
	# its right half #3a8fc0 (wallpaper picture), so the bar's pixel just
	# right of their meeting, 642,790, is the right half's colour under the
	# panel's colour at 40 percent when sharp (blur 0), and when blur is 100
	# the left half's colour mixes into it. Each change is followed by
	# shell-ui, which logs the glass it made. Kept as glass-sharp.png and glass.png.
	panel=$(token panel)
	logged=$(count 'edel-compositor: wallpaper on Virtual-1 1280x800')
	guest 'wallpaper picture'
	wait_more 'edel-compositor: wallpaper on Virtual-1 1280x800' "$logged" ||
		fail "the compositor did not draw the picture on Virtual-1 at 1280x800"
	glass_step 'glass sharp' 0
	sharp=$(shot glass-sharp 642 790 '!000000') ||
		fail "the bar at 642,790 is not drawn (glass-sharp.png)"
	glass_step 'glass on' 100
	frosted=$(shot glass 642 790 '!000000') ||
		fail "the bar at 642,790 is not drawn (glass.png)"
	# The sharp pixel is the right half under the panel at 40 percent, a
	# little of the left half in it where the upscale mixes the halves (a
	# bicubic filter reaches 0.3 px over the edge), so it is within 16 in
	# each channel and nearer the right half than the left. The frosted one
	# must differ from the sharp one by 8 or more in some channel.
	verdict=$(python3 - "$sharp" "$frosted" "$panel" <<-'EOF'
		import sys
		def rgb(h):
		    return [int(h[i:i + 2], 16) for i in (0, 2, 4)]
		def over(panel, under):
		    return [0.4 * p + 0.6 * u for p, u in zip(panel, under)]
		def near(a, b):
		    return max(abs(x - y) for x, y in zip(a, b))
		sharp, frosted, panel = rgb(sys.argv[1]), rgb(sys.argv[2]), rgb(sys.argv[3])
		right, left = over(panel, rgb("3a8fc0")), over(panel, rgb("c0563a"))
		if near(sharp, right) > 16 or near(sharp, right) > near(sharp, left):
		    print("not sharp")
		elif near(sharp, frosted) < 8:
		    print("not frosted")
		else:
		    print("ok")
		EOF
	)
	[ "$verdict" = ok ] ||
		fail "the bar at 642,790 is #$sharp with blur 0 (glass-sharp.png) and #$frosted with blur 100 (glass.png); sharp should be the right half #3a8fc0 under the panel at 40 percent, and frosted should differ from it by 8 or more in a channel: $verdict"
	glass_step 'glass default'
	none=$(count 'edel-compositor: wallpaper none')
	guest 'wallpaper default'
	wait_more 'edel-compositor: wallpaper none' "$none" ||
		fail "resetting appearance.wallpaper did not give no picture (wallpaper none)"
	echo "PASS: appearance.panel_opacity 40 with blur 0 drew the bar at 642,790 #$sharp, the right half #3a8fc0 under the panel at 40 percent (glass-sharp.png), and blur 100 drew #$frosted there, the left half's colour mixed in (glass.png); glass default brought the release's opaque bar back, and the wallpaper went"
}

case_desktop_widgets() {
	# The desktop's widgets (M8.21 part 21j1, M5.33c): appearance.widgets puts
	# the clock over the wallpaper and under the windows, drawn by shell-ui on
	# the background layer. With the wallpaper a plain colour, nothing of the
	# clock shows until it is on. Once it is, shell-ui logs where the clock
	# stands (`clock X+Y+WxH`), and the text colour shows in that box. A person
	# is refused by edel settings set with its message, and reset takes the
	# clock away again. The desktop's widgets' editor (M8.21 part 21j2) moves
	# the clock to the top left, and Done writes it. Kept as desktop-off.png,
	# desktop-clock.png, desktop-editor.png and desktop-gone.png.
	colour=$(count 'edel-compositor: wallpaper colour #336699')
	guest 'wallpaper colour'
	wait_more 'edel-compositor: wallpaper colour #336699' "$colour" ||
		fail "the compositor did not draw the colour #336699 (wallpaper colour)"
	ink=$(token backdrop_text)
	python3 ci/qmp.py screendump "$dir/desktop-off.png"
	blank=$(python3 ci/qmp.py where "$dir/desktop-off.png" 880 0 400 240 "$ink" | awk '{print $3}')
	[ "${blank:-0}" -lt 20 ] ||
		fail "with no desktop widgets, ${blank} pixels of the text colour #$ink show in the top right (desktop-off.png)"
	shown=$(count 'edel-shell-ui: desktop widgets on Virtual-1 ')
	guest 'desktop clock'
	wait_more 'edel-shell-ui: desktop widgets on Virtual-1 ' "$shown" ||
		fail "shell-ui did not place the desktop's clock on Virtual-1 (desktop widgets on)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: desktop widgets on Virtual-1 ' | tail -n 1)
	rect=$(echo "$line" | sed -n 's/.*clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$rect" ] || fail "shell-ui's desktop line has no clock rectangle: $line"
	set -- $rect
	wait_for 'DESKTOP-TEST: layers .*edel-desktop@' ||
		fail "the desktop's clock is not a layer surface: $(value layers)"
	i=0
	while :; do
		python3 ci/qmp.py screendump "$dir/desktop-clock.png"
		drawn=$(python3 ci/qmp.py where "$dir/desktop-clock.png" "$1" "$2" "$3" "$4" "$ink" | awk '{print $3}')
		[ "${drawn:-0}" -gt 200 ] && break
		i=$((i + 1))
		[ "$i" -lt 10 ] ||
			fail "the desktop clock at $1,$2 ${3}x$4 has ${drawn:-0} pixels of the text colour #$ink (desktop-clock.png)"
		sleep 1
	done
	# The desktop's widgets editor (M8.21 part 21j2): ci's bus call, the one
	# Settings' Edit makes, opens the lock screen's edit mode over the usable
	# area the panels leave, its strip the clock and the date. The clock is
	# dragged to the top left, Done writes appearance.widgets into ci's file,
	# and shell-ui draws the clock there, left of 640. Kept as
	# desktop-editor.png.
	on_before=$(count 'edel-shell-ui: desktop widgets on Virtual-1 ')
	editor_shown=$(count 'edel-shell-ui: desktop editor shown')
	guest 'desktop editor'
	wait_for 'edel-shell-ui: desktop editor shown' ||
		fail "the desktop's edit mode did not open: $(tr -d '\r' <"$log" | grep -a 'desktop editor' | tail -n 3)"
	places=$(editor_places desktop)
	height=$(echo "$places" | sed -n 's/.* places screen 1280x\([0-9]*\),.*/\1/p')
	[ "${height:-800}" -lt 800 ] ||
		fail "the desktop's edit mode covers the whole screen, not the usable area: $places"
	clock=$(echo "$places" | sed -n 's/.*, part[0-9]* clock \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$clock" ] || fail "the desktop's edit mode did not say where the clock lies: $places"
	set -- $clock
	python3 ci/qmp.py drag $(($1 + $3 / 2)) $(($2 + $4 / 2)) $((24 + $3 / 2)) $((24 + $4 / 2))
	wait_for 'edel-shell-ui: desktop editor moved clock to top_left' ||
		fail "the clock did not move to the top left: $(tr -d '\r' <"$log" | grep -a 'desktop editor' | tail -n 3)"
	python3 ci/qmp.py screendump "$dir/desktop-editor.png"
	places=$(editor_places desktop)
	done_at=$(echo "$places" | sed -n 's/.*, done \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	[ -n "$done_at" ] || fail "the desktop's edit mode did not say where Done lies: $places"
	set -- $done_at
	python3 ci/qmp.py click $(($1 + $3 / 2)) $(($2 + $4 / 2))
	wait_for 'edel-shell-ui: desktop editor done, appearance.widgets written' ||
		fail "Done did not write appearance.widgets: $(tr -d '\r' <"$log" | grep -a 'desktop editor' | tail -n 3)"
	wait_more 'edel-shell-ui: desktop widgets on Virtual-1 ' "$on_before" ||
		fail "shell-ui did not draw the clock where Done put it"
	guest 'settings file'
	value settings_file | grep -q 'at = "top_left".*widget = "clock"' ||
		fail "ci's settings file does not hold the clock at the top left: $(value settings_file)"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: desktop widgets on Virtual-1 ' | tail -n 1)
	x=$(echo "$line" | sed -n 's/.*clock \([0-9]*\)+.*/\1/p')
	[ -n "$x" ] && [ "$x" -lt 640 ] ||
		fail "the desktop's clock is not left of 640 after Done: $line"
	# The line the editor wrote comes out again, as the lock case takes its
	# lines out: the machine's clock at the top right stands again, and the
	# reset below takes it away.
	on_before=$(count 'edel-shell-ui: desktop widgets on Virtual-1 ')
	guest 'desktop mine default'
	wait_more 'edel-shell-ui: desktop widgets on Virtual-1 ' "$on_before" ||
		fail "the editor's line did not come out of ci's file"
	line=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: desktop widgets on Virtual-1 ' | tail -n 1)
	x=$(echo "$line" | sed -n 's/.*clock \([0-9]*\)+.*/\1/p')
	[ -n "$x" ] && [ "$x" -ge 640 ] ||
		fail "the machine's clock is not back at the right once the editor's line came out: $line"
	guest 'desktop bad'
	wait_for 'DESKTOP-TEST: desktop_bad ' || fail "desktop bad did not run in the VM"
	bad=$(value desktop_bad)
	case "$bad" in
	*'does not stand on the desktop'*) ;;
	*) fail "a person was not refused on the desktop: $bad" ;;
	esac
	guest 'desktop default'
	sleep 1
	# Where the machine's clock stood, as the first desktop line gave it,
	# with the pointer that clicked Done moved out of that box.
	set -- $rect
	python3 ci/qmp.py move 640 600
	python3 ci/qmp.py screendump "$dir/desktop-gone.png"
	gone=$(python3 ci/qmp.py where "$dir/desktop-gone.png" "$1" "$2" "$3" "$4" "$ink" | awk '{print $3}')
	[ "${gone:-0}" -lt 20 ] ||
		fail "after reset, ${gone} pixels of the text colour #$ink still show where the clock was (desktop-gone.png)"
	guest 'wallpaper default'
	echo "PASS: appearance.widgets set to the clock drew it at $1,$2 ${3}x$4 with $drawn pixels of the text colour #$ink (desktop-clock.png), the editor moved it to the top left and Done wrote it (desktop-editor.png), a person was refused with its message, and reset took the clock away (desktop-gone.png)"
}

case_buttons() {
	# Window buttons on either side (M5.4b): with layout.window_buttons =
	# "left", close is the bar's leftmost 28 px square, then minimize and
	# maximize, and a click there closes the window; unset, they go back
	# to the preset's right. Kept as buttons-left.png.
	focused=$(token title_bar_focused)
	guest 'buttons left'
	wait_for 'edel-compositor: window buttons on the left' ||
		fail "the compositor did not follow layout.window_buttons = \"left\""
	opened=$(count 'edel-compositor: mapped window keys')
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' "$opened" || fail "the test client keys did not open"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window keys at \([0-9]*\),\([0-9]*\) .*/\1 \2/p' | tail -n 1)
	read -r x y <<-EOF
		$place
	EOF
	shot buttons-left $((x + 5)) $((y - 24)) "$focused" >/dev/null ||
		fail "keys at $x,$y has no focused title bar at $((x + 5)),$((y - 24))"
	closed=$(count 'edel-compositor: unmapped window keys')
	python3 ci/qmp.py click $((x + 13)) $((y - 14))
	wait_more 'edel-compositor: unmapped window keys' "$closed" ||
		fail "a click on the bar's leftmost square at $((x + 13)),$((y - 14)) did not close keys"
	guest 'buttons default'
	wait_for 'edel-compositor: window buttons on the right' ||
		fail "unsetting layout.window_buttons did not bring the buttons back to the right"
	# Each button as a setting (M5.18a): layout.minimize_button = false
	# takes minimize off every bar, so its square, the third from the
	# right, is the bar's colour, and unset, it comes back.
	guest 'no minimize'
	wait_for 'edel-compositor: title bar buttons close, maximize$' ||
		fail "the compositor did not follow layout.minimize_button = false"
	opened=$(count 'edel-compositor: mapped window keys')
	guest 'shortcut window'
	wait_more 'edel-compositor: mapped window keys' "$opened" || fail "the test client keys did not open again"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window keys at \([0-9]*\),\([0-9]*\) \([0-9]*\)x.*/\1 \2 \3/p' | tail -n 1)
	read -r x y w <<-EOF
		$place
	EOF
	# Maximize's outline first: waiting for its ink also waits out the
	# window's opening animation, which may show the bar's colour anywhere.
	ink=$(token title_text)
	shot buttons-no-minimize $((x + w - 46)) $((y - 14)) "$ink" >/dev/null ||
		fail "maximize's outline at $((x + w - 46)),$((y - 14)) is not the title's #$ink: maximize went too"
	shot buttons-no-minimize $((x + w - 70)) $((y - 14)) "$focused" >/dev/null ||
		fail "with layout.minimize_button = false, minimize's square at $((x + w - 70)),$((y - 14)) is not the bar's #$focused"
	# Super+M maximizes it (M5.18a): its entry in the windows line spans
	# the screen's width; again, and it has its size back.
	# It morphs there over the slide's time (M8.52d): the compositor logs
	# the morph's frames, the last at the maximized size.
	morphed=$(count 'edel-compositor: window keys morphed in')
	python3 ci/qmp.py key meta_l-m
	i=0
	until value windows | grep -qE 'keys@[0-9]+,[0-9]+,12[0-9][0-9]x'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+M did not maximize keys: $(value windows)"
		sleep 0.2
	done
	wait_more 'edel-compositor: window keys morphed in' "$morphed" || fail "maximizing keys did not morph it"
	morph=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: window keys morphed in' | tail -n 1)
	echo "$morph" | grep -qE 'morphed in ([2-9]|[1-9][0-9]+) frames to 12[0-9][0-9]x' ||
		fail "keys' morph drew fewer than 2 frames or did not end at the maximized size: $morph"
	python3 ci/qmp.py key meta_l-m
	i=0
	while value windows | grep -qE 'keys@[0-9]+,[0-9]+,12[0-9][0-9]x'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+M again did not give keys its size back: $(value windows)"
		sleep 0.2
	done
	closed=$(count 'edel-compositor: unmapped window keys')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window keys' "$closed" || fail "Super+Q did not close keys"
	guest 'minimize default'
	wait_for 'edel-compositor: title bar buttons close, minimize, maximize' ||
		fail "unsetting layout.minimize_button did not bring minimize back"
	echo "PASS: layout.window_buttons = \"left\" put close at the bar's left end, a click there closed keys at $x,$y, unsetting it brought the buttons back to the right, layout.minimize_button = false took minimize off the bar until it was unset, and Super+M maximized keys, morphing there ($(echo "$morph" | sed 's/.*morphed in //')), and gave it its size back"
}

# window_list_on and window_list_off: Classic shows apps, not windows
# (2026-10-14), so the cases that check the window list widget put it in
# the panel first, as panels.list, and take the line out again after;
# each waits up to 10 s for shell-ui's places line to name the widget.
places_name() {
	i=0
	until tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | grep -q " $1 [0-9]"; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || return 1
		sleep 0.2
	done
}
window_list_on() {
	guest 'panels windows'
	places_name windows || fail "panels.list with the window list did not put it in the panel: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
}
window_list_off() {
	guest 'panels default'
	places_name apps || fail "Classic's apps did not come back after panels.list was taken out: $(tr -d '\r' <"$log" | grep -a 'panel places' | tail -n 1)"
}

# list_until TEST: waits up to 10 s for shell-ui's last places line to
# give its window list a width W for which [ W TEST ] holds, and prints
# the list's x and W.
list_until() {
	i=0
	while :; do
		place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.*windows \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
		[ "${place#* }" $1 ] 2>/dev/null && break
		i=$((i + 1))
		[ "$i" -lt 50 ] || break
		sleep 0.2
	done
	echo "$place"
	[ "${place#* }" $1 ] 2>/dev/null
}

# accent_line: waits up to 10 s for the accent line of the
# focused window's button, which lies at row 791, 2 px high and 14 px
# wide, in the middle of its button, inside the window list, whose place
# it reads afresh at each try from shell-ui's last places line, and
# prints the line's middle column and the list's x and width.
accent_line() {
	i=0
	while :; do
		place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.*windows \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
		if [ -n "$place" ]; then
			python3 ci/qmp.py screendump "$dir/windows.png"
			last=$(python3 ci/qmp.py findlast "$dir/windows.png" 791 "${place% *}" "$((${place% *} + ${place#* }))" "$accent")
			if [ "$last" != none ]; then
				echo "$((last - 6)) $place"
				return 0
			fi
		fi
		i=$((i + 1))
		[ "$i" -lt 50 ] || return 1
		sleep 0.2
	done
}

case_windows() {
	# The panel's window list (M5.2h, M5.29): a button for each window on
	# the screen, as wide as its icon and title, at most 200 px, together
	# at most 45% of the panel (576 px), 2 px at each end and between
	# them. Launching away adds one at the end, lit, with the accent line
	# 2 px high and 14 px wide in the middle of its button, 4 px above the
	# foot of a 30 px button in the middle of the 40 px panel that starts
	# at 760: row 791. The button's width is not computed here, as it
	# follows the title's width in the font; it is read from where the
	# line lies, the line being the list's last accent at that row.
	panel=$(token panel)
	accent=$(token accent)
	window_list_on
	opened=$(count 'edel-compositor: mapped window away')
	# Counted before: earlier cases left such windows lines too.
	listed=$(count 'DESKTOP-TEST: windows [0-9]+ .*away@[0-9]+,[0-9]+,200x150$')
	guest 'away window'
	wait_more 'edel-compositor: mapped window away' "$opened" || fail "the test client away did not open: $(value windows)"
	wait_more 'DESKTOP-TEST: windows [0-9]+ .*away@[0-9]+,[0-9]+,200x150$' "$listed" || fail "away is not on top in the state file: $(value windows)"
	n=$(value windows | cut -d' ' -f1)
	line=$(accent_line) || fail "the window list holds no accent line at row 791 for away, the last of $n windows"
	read -r cx x w <<-EOF
		$line
	EOF
	# The list is within its share of the panel, and away's button, whose
	# line lies in its middle, hugs its short title: the list ends 2 px
	# after the button, so the button is twice the distance from the
	# line to there, between 56 and 100 px for a four letter title.
	[ "$w" -le 576 ] || fail "the window list is $w px wide, over 45% of the panel"
	half=$((x + w - 2 - cx))
	[ $((2 * half)) -ge 56 ] && [ $((2 * half)) -le 100 ] ||
		fail "away's button is about $((2 * half)) px wide, not 56 to 100 for its icon and four letters; the list is $x+$w, the line at $cx"
	# Its title bar's minimize button, the third square from the right,
	# hides it; its button stays, with no mark.
	read -r ax ay aw <<-EOF
		$(value windows | sed -n 's/.*away@\([0-9]*\),\([0-9]*\),\([0-9]*\)x150$/\1 \2 \3/p')
	EOF
	python3 ci/qmp.py click $((ax + aw - 69)) $((ay - 14))
	wait_for 'edel-compositor: minimized window away' || fail "away's minimize button at $((ax + aw - 69)),$((ay - 14)) did not minimize it"
	wait_for 'DESKTOP-TEST: windows [0-9]+ .*away@[0-9]+,[0-9]+,200x150-$' || fail "the state file does not say away is minimized: $(value windows)"
	shot windows 640 393 '!7744aa' >/dev/null || fail "away is still drawn at 640,393"
	shot windows "$cx" 791 "$panel" >/dev/null || fail "away's button still has a mark at $cx,791"
	# A click on its button brings it back, focused; 22 px left of the
	# line, which the cursor would cover.
	python3 ci/qmp.py click $((cx - 22)) 780
	wait_for 'edel-compositor: restored window away' || fail "a click on away's button at $((cx - 22)),780 did not bring it back"
	shot windows "$cx" 791 "$accent" >/dev/null || fail "away's button has no accent line after it came back"
	shot windows 640 393 7744aa >/dev/null || fail "away is not drawn at 640,393 after it came back"
	# Closed, its button goes: the list is narrower than it was.
	guest 'away off'
	place=$(list_until "-lt $w") ||
		fail "the window list is still $w px wide after away closed: $place"
	window_list_off
	# A minimized window drawn with OpenGL still gets a frame each second
	# (M8.72), so it answers: asked to end while minimized, it ends. Before
	# it, it waited for a frame callback inside its buffer swap until it was
	# shown again, and the panel's Close was taken for not responding.
	mapped=$(count 'edel-compositor: mapped window simple-egl')
	guest 'egl on'
	wait_more 'edel-compositor: mapped window simple-egl' "$mapped" 60 || fail "weston-simple-egl did not map"
	minimized=$(count 'edel-compositor: minimized window simple-egl')
	python3 ci/qmp.py key meta_l-h
	wait_more 'edel-compositor: minimized window simple-egl' "$minimized" || fail "Super+H did not minimize weston-simple-egl"
	sleep 3
	asked=$(count 'DESKTOP-TEST: egl_stop ')
	guest 'egl stop'
	wait_more 'DESKTOP-TEST: egl_stop ' "$asked" 30 || fail "the service did not say whether weston-simple-egl ended"
	[ "$(value egl_stop)" = ended ] ||
		fail "a minimized window drawn with OpenGL did not end when asked: it gets no frame callback while minimized"
	echo "PASS: a minimized window drawn with OpenGL kept getting frames and ended when asked (M8.72)"
	echo "PASS: away's opening added a button of $((2 * half)) px to the panel's window list with the accent line, its title bar's minimize button hid it and left the button unmarked, a click on the button brought it back, and closing it took the button away"
}

case_completion() {
	# Tab completion (M5.26): bash, ci's login shell where the completion
	# feature is, completes edel's commands and a key one part at a time.
	before=$(count 'DESKTOP-TEST: complete ')
	guest complete
	wait_more 'DESKTOP-TEST: complete ' $((before + 2)) || fail "no completion answers: $(value complete)"
	[ "$(value login_shell)" = /bin/bash ] || fail "ci's login shell is \"$(value login_shell)\", not bash"
	answers=$(tr -d '\r' <"$log" | sed -n 's/.*DESKTOP-TEST: complete //p' | tail -n 3 | tr '\n' '|')
	[ "$answers" = "loader yes|settings|layout.|" ] ||
		fail "bash completed \"$answers\", not loader yes, settings and layout."
	echo "PASS: ci's login shell is bash, bash-completion loaded edel's completion, edel se completed to settings and edel settings set lay to layout."
}

case_rollback() {
	# The dev box (M7.17) is made before the update, on /data, and must be
	# there and still run on slot A after the fallback.
	asked=$(count 'DESKTOP-TEST: dev_box_make ')
	guest 'dev box make'
	wait_more 'DESKTOP-TEST: dev_box_make ' "$asked" 600 || fail "the dev box was not made within 600 s"
	case "$(value dev_box_make)" in
	'0 dev '*) ;;
	*) fail "distrobox create with the add-on's defaults did not make the box dev as ci: $(value dev_box_make)" ;;
	esac
	guest 'break update'
	wait_for 'DESKTOP-TEST: rollback: (slot B has|FAIL)' "${DESKTOP_ROLLBACK_TIMEOUT:-240}" ||
		fail "the test service did not install the broken update: $(tr -d '\r' <"$log" | grep -a 'rollback' | tail -n 3)"
	value rollback: | grep -q '^FAIL' && fail "$(value rollback:)"
	# Two boots: slot B, broken, then slot A once the guard gave up on B.
	wait_for 'DESKTOP-TEST: rollback: (PASS|FAIL)' "${DESKTOP_ROLLBACK_TIMEOUT:-240}" ||
		fail "the VM did not come back on slot A: $(tr -d '\r' <"$log" | grep -a -E 'rollback|edel guard|running:' | tail -n 6)"
	value rollback: | grep -q '^PASS' || fail "$(value rollback:)"
	tr -d '\r' <"$log" 2>/dev/null | grep -q 'DESKTOP-TEST: rollback: slot B runs' ||
		fail "slot B never ran, so its fallback proves nothing"
	# Slot A's boot after the fallback checks the box itself, as it reads
	# no commands.
	wait_for 'DESKTOP-TEST: dev_box_check ' 300 || fail "the service did not check the dev box after the fallback"
	case "$(value dev_box_check)" in
	'dev '*'box ok') ;;
	*) fail "after the update and the fallback to slot A the dev box is gone or does not run: $(value dev_box_check)" ;;
	esac
	echo "PASS: an update whose compositor fails was installed into slot B; slot B never showed a frame, the guard let the watchdog restart it and the VM came back on slot A, with slot B switched off, and the dev box made before the update still ran"
}

case_tiling() {
	# Through the settings file, as Settings and people will: the compositor
	# follows it and re-lays the windows out at once. foot is the master on
	# the left, one the stack on the right, 8 px apart and from the edges.
	guest 'tiling on'
	wait_for 'DESKTOP-TEST: ran tiling on: 0' ||
		fail "edel settings set layout.tiling=true did not run in the VM"
	wait_for 'edel-compositor: windows now tiling' ||
		fail "the compositor did not follow layout.tiling = true"
	wait_for 'DESKTOP-TEST: windows 2 foot@9,36,[0-9]+x[0-9]+ one@645,36,626x715' ||
		fail "foot and one are not tiled side by side: $(value windows)"
	# The new layout showed whole (M8.75): each tile kept its old place
	# until it had drawn its new size, and all moved together, in time.
	wait_for 'edel-compositor: layout shown whole after [0-9]+ ms, 2 tiles, [0-9]+ resized, 0 late' ||
		fail "the tiles did not show their new layout together, each drawn at its new size: $(tr -d '\r' <"$log" | grep -a 'layout shown whole' | tail -n 1)"
	tiled=$(value windows)
	python3 - "$tiled" <<-'EOF' || fail "the tiled windows overlap: $tiled"
		import re, sys
		frames = [(int(x) - 1, int(y) - 28, int(w) + 2, int(h) + 29)
		          for x, y, w, h in re.findall(r"@(\d+),(\d+),(\d+)x(\d+)", sys.argv[1])]
		(ax, ay, aw, ah), (bx, by, bw, bh) = frames
		assert ax + aw <= bx or bx + bw <= ax or ay + ah <= by or by + bh <= ay, frames
	EOF
	# A window opening in tiling draws its first frame at its tile's size
	# (M8.55): the first configure already carries it, so the window never
	# shows at the size it asked for and is then resized.
	guest 'tile window'
	wait_for 'edel-compositor: window third drew its first frame at ' ||
		fail "a window opened in tiling did not show: $(value windows)"
	first=$(tr -d '\r' <"$log" | grep -a 'edel-compositor: window third drew its first frame at ' | tail -n 1)
	python3 - "$first" <<-'EOF' || fail "the window opened in tiling drew its first frame at another size than its tile: $first"
		import re, sys
		drew, tile = re.search(r"at (\d+x\d+), its tile (\d+x\d+)", sys.argv[1]).groups()
		assert drew == tile, (drew, tile)
	EOF
	tiled_two=$(count 'DESKTOP-TEST: windows 2 foot@9,36,[0-9]+x[0-9]+ one@645,36,626x715')
	guest 'tile window off'
	wait_more 'DESKTOP-TEST: windows 2 foot@9,36,[0-9]+x[0-9]+ one@645,36,626x715' "$tiled_two" ||
		fail "foot and one did not take the screen back after the third window closed: $(value windows)"
	# Each tile keeps its title bar: their left ends, as in titlebar.
	bar=$(token title_bar)
	focused=$(token title_bar_focused)
	colour=$(shot tiling 14 12 "$bar|$focused") ||
		fail "foot's tile's bar is #$colour at 14,12, not a title bar colour"
	colour=$(shot tiling 650 12 "$bar|$focused") ||
		fail "one's tile's bar is #$colour at 650,12, not a title bar colour"
	# Super+Y: this workspace floats again, each window where it was.
	python3 ci/qmp.py key meta_l-y
	wait_for 'edel-compositor: windows now floating' || fail "Super+Y did not switch back to floating"
	wait_for 'DESKTOP-TEST: windows 2 foot@440,250,400x286 one@722,145,300x200' ||
		fail "back in floating, foot and one are not where they floated: $(value windows)"
	echo "PASS: edel settings set layout.tiling=true tiled foot and one side by side with their title bars ($tiled), and Super+Y floated them back where they were"
}

case_shape() {
	# The shape (M5.12b2b), through the settings file as Settings writes it:
	# gaps of 12 between tiles and at the edges, a 3 px border and a red
	# focused border. Tiled, a frame is its window grown by 3 px at the sides
	# and bottom and by 30 px on top (the bar's 28 px and the border's top),
	# so foot and one are 12 px apart as frames, and one, the one with the
	# keyboard, has red on its left border, halfway down.
	bar=$(token title_bar)
	focused=$(token title_bar_focused)
	guest 'shape on'
	wait_for 'DESKTOP-TEST: ran shape on: 0' ||
		fail "edel settings set appearance.gaps=12 and the border did not run in the VM"
	wait_for 'edel-compositor: shape gaps 12/12, border 3, title bar 28' ||
		fail "the compositor did not follow the shape: appearance.gaps and border_width"
	# Super+Y tiles this workspace whatever layout.tiling says (the tiling
	# case leaves the file at true with the workspace floated by Super+Y).
	tiling=$(count 'edel-compositor: windows now tiling')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now tiling' "$tiling" ||
		fail "Super+Y did not tile the workspace for the shape"
	wait_for 'DESKTOP-TEST: windows 2 foot@15,42,[0-9]+x[0-9]+ one@649,42,616x703' ||
		fail "foot and one are not tiled inside 12 px gaps and a 3 px border: $(value windows)"
	tiled=$(value windows)
	geometry=$(python3 - "$tiled" <<-'EOF'
		import re, sys
		win = {n: tuple(map(int, rest)) for n, *rest in re.findall(r"(\w+)@(\d+),(\d+),(\d+)x(\d+)", sys.argv[1])}
		frames = sorted((x - 3, y - 30, x + w + 3, y + h + 3) for x, y, w, h in win.values())
		(_, _, a_right, _), (b_left, _, _, _) = frames[0], frames[1]
		gap = b_left - a_right
		assert gap == 12, "the frames are %d px apart, not 12: %s" % (gap, frames)
		one = frames[1]
		print((a_right + b_left) // 2, one[0] + 1, (one[1] + one[3]) // 2)
	EOF
	) || fail "the tiled frames are not 12 px apart with the 3 px border: $tiled"
	set -- $geometry
	gap_x=$1 edge_x=$2 edge_y=$3
	# The gap shows the background, not either window or its bar.
	gap=$(shot shape "$gap_x" 300 "!$foot") ||
		fail "the gap between foot and one at $gap_x,300 is #$gap, not the background"
	case "$gap" in
	"$bar" | "$focused" | cc3333) fail "the gap between foot and one at $gap_x,300 is #$gap, a window's own colour" ;;
	esac
	# One has the keyboard: its left border, 1 px inside its frame, is red.
	edge=$(shot shape "$edge_x" "$edge_y" ff0000) ||
		fail "one's focused border at $edge_x,$edge_y is #$edge, not ff0000 (appearance.colours.window_border_focused)"
	# Back to the seed's shape: 8 px gaps, 1 px border, the release's
	# border colours, and floating again.
	floated=$(count 'edel-compositor: windows now floating')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now floating' "$floated" ||
		fail "Super+Y did not float the windows again after the shape"
	shaped=$(count 'edel-compositor: shape gaps 8/8, border 1, title bar 28')
	guest 'shape default'
	wait_for 'DESKTOP-TEST: ran shape default: 0' ||
		fail "edel settings reset of the shape did not run in the VM"
	wait_more 'edel-compositor: shape gaps 8/8, border 1, title bar 28' "$shaped" ||
		fail "the compositor did not go back to shape gaps 8/8, border 1 after shape default"
	echo "PASS: appearance.gaps 12 and border_width 3 put foot and one 12 px apart as frames with a 3 px border, one's red focused border at $edge_x,$edge_y, and shape default gave the release's shape back"
}

# near HEX R G B: whether the colour HEX (rrggbb) has each channel within 4
# of R, G and B, in decimal, as a screenshot's pixel has after rounding.
near() {
	near_r=$(printf '%d' "0x$(echo "$1" | cut -c1-2)")
	near_g=$(printf '%d' "0x$(echo "$1" | cut -c3-4)")
	near_b=$(printf '%d' "0x$(echo "$1" | cut -c5-6)")
	[ "$near_r" -ge $(($2 - 4)) ] && [ "$near_r" -le $(($2 + 4)) ] &&
		[ "$near_g" -ge $(($3 - 4)) ] && [ "$near_g" -le $(($3 + 4)) ] &&
		[ "$near_b" -ge $(($4 - 4)) ] && [ "$near_b" -le $(($4 + 4)) ]
}

case_depth() {
	# The depth (M5.12b3), through the machine's settings file as Settings
	# writes it: both windows at 90 percent opacity. Window one is #cc3333
	# over the wallpaper colour #336699 (wallpaper colour), so its middle,
	# clear of foot, is that blend at 90 percent: 189, 56 and 61, each
	# within 4. A window's shadow lies round it, never under it (M8.52a),
	# so only the wallpaper lies under one. depth
	# default takes the keys out, and the compositor logs 100/100 again.
	# Kept as depth.png.
	logged=$(count 'edel-compositor: wallpaper colour #336699')
	guest 'wallpaper colour'
	wait_more 'edel-compositor: wallpaper colour #336699' "$logged" ||
		fail "the compositor did not take the colour #336699 from appearance.wallpaper"
	shown=$(count 'edel-compositor: depth windows 90/90 %')
	guest 'depth on'
	wait_for 'DESKTOP-TEST: ran depth on: 0' ||
		fail "edel settings set appearance.window_opacity=90 did not run in the VM"
	wait_more 'edel-compositor: depth windows 90/90 %' "$shown" ||
		fail "the compositor did not follow appearance.window_opacity=90 and window_opacity_unfocused=90"
	# One's middle, from the windows line: its place and half its size.
	place=$(python3 - "$(value windows)" <<-'EOF'
		import re, sys
		for name, x, y, w, h in re.findall(r"(\w+)@(\d+),(\d+),(\d+)x(\d+)", sys.argv[1]):
		    if name == "one":
		        print(int(x) + int(w) // 2, int(y) + int(h) // 2)
		        break
		else:
		    sys.exit("no one in the windows line")
		EOF
	) || fail "window one is not on the screen: $(value windows)"
	set -- $place
	mid_x=$1 mid_y=$2
	# The frame after the change may not be on screen yet, so a few tries.
	i=0
	while :; do
		colour=$(shot depth "$mid_x" "$mid_y" '!336699') || true
		near "$colour" 189 56 61 && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || break
		sleep 1
	done
	near "$colour" 189 56 61 ||
		fail "one's middle at $mid_x,$mid_y is #$colour, not the blend of #cc3333 over #336699 at 90 percent, #bd383d (189 56 61) within 4 (depth.png)"
	reset=$(count 'edel-compositor: depth windows 100/100 %')
	guest 'depth default'
	wait_more 'edel-compositor: depth windows 100/100 %' "$reset" ||
		fail "the compositor did not go back to depth windows 100/100 after depth default"
	gone=$(count 'edel-compositor: wallpaper none')
	guest 'wallpaper default'
	wait_more 'edel-compositor: wallpaper none' "$gone" ||
		fail "the compositor did not take the wallpaper back to none after wallpaper default"
	echo "PASS: appearance.window_opacity 90 put one's middle at $mid_x,$mid_y at #$colour, the blend of #cc3333 over #336699 at 90 percent, and depth default gave the release's 100 back"
}

case_text() {
	# The text (M5.12b5), through the machine's settings file as Settings
	# writes it: appearance.text_size = 150 scales every size of letters by
	# half, rounded half up, so the title font and shell-ui's panel text are
	# drawn at the sizes the tokens give at 150 percent (computed here from
	# design/tokens.toml, not written). The title font then changes to Noto
	# Sans; a family this system lacks (Nonesuch) keeps Noto Sans, logged;
	# text default brings the release's font and size back.
	title=$(size_token title_text)
	panel=$(size_token panel_text)
	wanted_title=$(((title * 150 + 50) / 100))
	wanted_panel=$(((panel * 150 + 50) / 100))
	guest 'text size 150'
	wait_for 'DESKTOP-TEST: ran text size 150: 0' ||
		fail "edel settings set appearance.text_size=150 did not run in the VM"
	wait_for "edel-compositor: text Inter Variable at $wanted_title px" ||
		fail "the compositor did not draw its title bars at $wanted_title px after text size 150: $(count 'edel-compositor: text')"
	wait_for "edel-shell-ui: text Inter Variable at $wanted_panel px" ||
		fail "shell-ui did not draw its panel text at $wanted_panel px after text size 150"
	python3 ci/qmp.py screendump "$dir/text-150.png"
	guest 'text font Noto Sans'
	wait_for 'edel-compositor: text Noto Sans at' ||
		fail "the compositor did not load Noto Sans for the title bars: $(count 'edel-compositor: no font')"
	guest 'text font Nonesuch'
	wait_for 'no font called "Nonesuch"' ||
		fail "the compositor did not say it has no font called Nonesuch"
	wait_for 'title bars keep "Noto Sans"' ||
		fail "the title bars did not keep Noto Sans after Nonesuch"
	guest 'text default'
	wait_for "edel-compositor: text Inter Variable at $title px" ||
		fail "text default did not bring the release's title font and size back"
	echo "PASS: text size 150 drew the title bars at $wanted_title px and shell-ui's panel text at $wanted_panel px (text-150.png), text font Noto Sans took the title font, Nonesuch kept Noto Sans, and text default gave Inter Variable at $title px back"
}

case_cursor() {
	# The cursor and the icons (M5.12b5 part A), through the machine's file as
	# Settings writes it: appearance.cursor_size = 48 and icon_size = 150. The
	# compositor logs its cursor at 48 px, and draws the arrow at that size
	# (the release's default theme is the drawn arrow, as the pointer case
	# logs). shell-ui follows with a new `icons at` line (M6.17): the panel's
	# icon is 30 px at 150 percent, capped at 26 px under its 30 px button.
	# The pointer's tip is at 100,700, and the arrow's body reaches 20 px
	# below the tip at 24 px, so 106,723, 23 px below it, is black only at 48
	# px: the arrow's point there is inside the body, 1.8 units from its
	# outline, clear of the white edge. CI's session draws the cursor in
	# software (EDEL_SOFTWARE_CURSOR=1), so the screendump holds it.
	icons=$(count 'edel-shell-ui: icons at')
	guest 'cursor big'
	wait_for 'edel-compositor: cursor default at 48 px' ||
		fail "the compositor did not take appearance.cursor_size = 48: $(count 'edel-compositor: cursor')"
	wait_more 'edel-shell-ui: icons at' "$icons" ||
		fail "shell-ui did not follow the icons at 150 percent: $(count 'edel-shell-ui: icons at') icons lines"
	python3 ci/qmp.py move 100 700
	shot cursor-big 106 723 000000 >/dev/null ||
		fail "no 48 px cursor at 100,700: 106,723 is not black, so the arrow does not reach past the 24 px one"
	guest 'cursor default'
	wait_for 'edel-compositor: cursor default at 24 px' ||
		fail "cursor default did not bring the release's 24 px cursor back: $(count 'edel-compositor: cursor')"
	# The Arabic and Hindi faces (M5.12b5 part A): fontconfig names a family
	# for each script, so the image has a face to draw them with.
	guest 'fonts scripts'
	wait_for 'DESKTOP-TEST: fonts_hi ' ||
		fail "fonts scripts did not run in the VM"
	ar=$(value fonts_ar)
	hi=$(value fonts_hi)
	[ -n "$ar" ] || fail "the image has no font for Arabic"
	[ -n "$hi" ] || fail "the image has no font for Hindi"
	echo "PASS: cursor size 48 drew the arrow past the 24 px one at 106,723 (cursor-big.png) and logged cursor default at 48 px, shell-ui followed the icons at 150 percent, cursor default gave 24 px back, and the image has fonts for Arabic ($ar) and Hindi ($hi)"
}

case_styles() {
	# Tiling styles (M5.16a): layout.tiling_style = "split" changes how
	# tiling lays windows out and leaves a floating workspace floating. On
	# workspace 4, empty, four windows open floating; Super+Y tiles them
	# as split: s1 on the left half, s2 top right, s3 and s4 sharing the
	# bottom right quarter side by side. Super+Shift+Left swaps s4, the
	# focused one, with s3; stack then lays the same windows out as master
	# and stack, live.
	python3 ci/qmp.py key meta_l-4
	wait_for 'edel-compositor: workspace 4$' || fail "Super+4 did not show workspace 4"
	guest 'style split'
	wait_for 'edel-compositor: tiling style split' ||
		fail "the compositor did not follow layout.tiling_style = \"split\""
	guest 'four windows'
	i=0
	until value windows | grep -qE ' s4@[0-9]+,'; do
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "four test windows did not open: $(value windows)"
		sleep 0.2
	done
	floated=$(value windows)
	python3 ci/qmp.py key meta_l-y
	wait_for 'edel-compositor: windows now tiling' || fail "Super+Y did not tile workspace 4"
	# places WINDOWS: each of s1 to s4 as name x y w h, from the windows line.
	places() {
		echo "$1" | grep -oE 's[1-4]@[0-9]+,[0-9]+,[0-9]+x[0-9]+' | tr '@,x' '   '
	}
	split_ok() {
		places "$(value windows)" | awk '
			{ x[$1] = $2; y[$1] = $3; w[$1] = $4; h[$1] = $5 }
			END {
				ok = x["s1"] < x["s2"] && h["s1"] > 2 * h["s2"] &&
				     y["s3"] > y["s2"] && y["s3"] == y["s4"] && x["s3"] == x["s2"] &&
				     x["s4"] > x["s3"] && w["s3"] < w["s2"]
				exit !ok
			}'
	}
	i=0
	until split_ok; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "with split, s1 to s4 are not halved in turn: $(value windows)"
		sleep 0.2
	done
	split=$(value windows)
	echo "$floated" | grep -qE 's1@[0-9]+,[0-9]+,200x150' ||
		fail "the style tiled a floating workspace before Super+Y: $floated"
	closed=$(count 'edel-compositor: swapped s4 and s3')
	python3 ci/qmp.py key meta_l-shift-left
	wait_more 'edel-compositor: swapped s4 and s3' "$closed" ||
		fail "Super+Shift+Left did not swap s4 with s3, the window to its left: $(value windows)"
	guest 'style stack'
	wait_for 'edel-compositor: tiling style stack' ||
		fail "the compositor did not follow layout.tiling_style = \"stack\""
	stack_ok() {
		places "$(value windows)" | awk '
			{ x[$1] = $2; y[$1] = $3 }
			END { exit !(x["s1"] < x["s2"] && x["s2"] == x["s3"] && x["s3"] == x["s4"] && y["s2"] < y["s4"] && y["s4"] < y["s3"]) }'
	}
	i=0
	until stack_ok; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "with stack, s2 to s4 are not stacked on the right, s4 above s3: $(value windows)"
		sleep 0.2
	done
	stacked=$(value windows)
	guest 'four off'
	guest 'style default'
	python3 ci/qmp.py key meta_l-y
	python3 ci/qmp.py key meta_l-1
	# The layout button's menu (M5.16b): a right click opens it above the
	# button in the menus' colour with stack in use; a click on its second
	# row, Split, writes layout.tiling_style to ci's file and the
	# compositor follows, while workspace 1 still floats.
	panel=$(token panel)
	toggle=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.*layout \([0-9]*\)+.*/\1/p')
	[ -n "$toggle" ] || fail "shell-ui did not say where its layout button lies"
	shown=$(count 'edel-shell-ui: styles menu shown, stack in use')
	python3 ci/qmp.py rightclick $((toggle + 18)) 780
	wait_more 'edel-shell-ui: styles menu shown, stack in use' "$shown" ||
		fail "a right click on the layout button at $((toggle + 18)),780 did not open the styles menu"
	i=0
	until value layers | grep -q 'edel-styles@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no styles menu: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-styles@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-styles@//; s/[,x]/ /g')
	# A row of 36 px for each style, stack, split, scroll and full, with
	# 8 px round them, and the shadow's room, if the tier draws one, round
	# the card.
	room=$((($4 - 16 - 4 * 36) / 2))
	mx=$(($1 + $3 / 2)) my=$(($2 + room + 8 + 36 + 18))
	shot styles $((mx + 40)) $(($2 + room + 4)) "$panel" >/dev/null ||
		fail "the styles menu at $1,$2 ${3}x$4 is not in the menus' #$panel"
	tiled=$(count 'edel-compositor: windows now tiling')
	chosen=$(count 'edel-compositor: tiling style split')
	python3 ci/qmp.py click "$mx" "$my"
	wait_more 'edel-compositor: tiling style split' "$chosen" ||
		fail "a click on the menu's Split row at $mx,$my did not choose split"
	guest 'settings file'
	sleep 1
	value settings_file | grep -q 'tiling_style = "split"' ||
		fail "ci's settings file does not hold the chosen style: $(value settings_file)"
	[ "$(count 'edel-compositor: windows now tiling')" = "$tiled" ] ||
		fail "choosing a style tiled the floating workspace"
	# The keyboard's way in (M6.9): Super+Shift+Y opens the same menu with
	# the keyboard on it, and Escape closes it.
	opened=$(count 'edel-shell-ui: styles menu opened from the keyboard')
	hidden=$(count 'edel-shell-ui: styles menu hidden')
	python3 ci/qmp.py key meta_l-shift-y
	wait_more 'edel-shell-ui: styles menu opened from the keyboard' "$opened" ||
		fail "Super+Shift+Y did not open the styles menu"
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: styles menu hidden' "$hidden" ||
		fail "Escape did not close the styles menu Super+Shift+Y opened"
	styled=$(count 'edel-compositor: tiling style stack')
	guest 'style mine default'
	wait_more 'edel-compositor: tiling style stack' "$styled" || fail "taking layout.tiling_style out of ci's file did not bring stack back"
	echo "PASS: the layout button's right-click menu showed stack in use, its Split row wrote layout.tiling_style = \"split\" and the compositor followed with workspace 1 still floating, and Super+Shift+Y opened the menu from the keyboard and Escape closed it"
	echo "PASS: layout.tiling_style = \"split\" left workspace 4 floating ($floated), Super+Y tiled four windows halved in turn ($split), Super+Shift+Left swapped s4 and s3, and stack laid them out as master and stack at once ($stacked)"
}

case_scroll() {
	# The scroll style (M5.16c): on workspace 4, empty, tiled with
	# layout.tiling_style = "scroll", four windows open as columns half
	# the screen wide; the newest is whole and the first off screen to
	# the left. Super+Left three times brings the first whole; a click on
	# the last in the panel's window list scrolls back to it.
	python3 ci/qmp.py key meta_l-4
	styled=$(count 'edel-compositor: tiling style scroll')
	guest 'style scroll'
	wait_more 'edel-compositor: tiling style scroll' "$styled" ||
		fail "the compositor did not follow layout.tiling_style = \"scroll\""
	tiled=$(count 'edel-compositor: windows now tiling')
	python3 ci/qmp.py key meta_l-y
	wait_more 'edel-compositor: windows now tiling' "$tiled" || fail "Super+Y did not tile workspace 4"
	guest 'four windows'
	# column NAME: the window's x and width from the windows line.
	column() {
		value windows | grep -oE " $1@-?[0-9]+,[0-9]+,[0-9]+x" | sed -E 's/.*@(-?[0-9]+),[0-9]+,([0-9]+)x/\1 \2/'
	}
	# whole NAME: its column lies on the 1280 px screen.
	whole() {
		set -- $(column "$1") "" ""
		[ -n "$1" ] && [ "$1" -ge 0 ] && [ $(($1 + $2)) -le 1280 ]
	}
	# gone NAME: its column lies off the screen's left edge.
	gone() {
		set -- $(column "$1") "" ""
		[ -n "$1" ] && [ $(($1 + $2)) -le 0 ]
	}
	i=0
	until whole s4 && gone s1; do
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "with scroll, s4 is not whole with s1 off screen: $(value windows)"
		sleep 0.2
	done
	opened=$(value windows)
	python3 ci/qmp.py key meta_l-left meta_l-left meta_l-left
	i=0
	until whole s1; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+Left three times did not bring s1 whole: $(value windows)"
		sleep 0.2
	done
	# The window list's fourth button, s4, the last: the list's place from
	# the panel's log; a click 14 px from the list's end is in it, as the
	# button is wider than that.
	window_list_on
	asked=$(count 'DESKTOP-TEST: places ')
	guest 'panel places'
	wait_more 'DESKTOP-TEST: places ' "$asked" || fail "the service did not say where the panel's widgets lie"
	set -- $(value places | sed -n 's/.*windows \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "$1" ] || fail "shell-ui did not say where its window list lies"
	python3 ci/qmp.py click $(($1 + $2 - 14)) 780
	i=0
	until whole s4; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "a click on s4 in the window list did not scroll back to it: $(value windows)"
		sleep 0.2
	done
	back=$(value windows)
	window_list_off
	guest 'four off'
	guest 'style default'
	python3 ci/qmp.py key meta_l-y
	python3 ci/qmp.py key meta_l-1
	echo "PASS: with scroll, four windows opened as columns with s4 whole and s1 off screen ($opened), Super+Left three times brought s1 whole, and a click on s4 in the window list scrolled back to it ($back)"
}

case_everyday() {
	# The protocols everyday apps expect (M5.23): wayland-info's list, as
	# a plain client is offered it, holds all five; a window that locks
	# the pointer hears the mouse's motion while the pointer stays put;
	# one that keeps the screen on is counted in the state file, and no
	# longer once it closes.
	asked=$(count 'DESKTOP-TEST: sandbox ')
	guest globals
	wait_more 'DESKTOP-TEST: sandbox ' "$asked" || fail "the service did not list the globals"
	plain=" $(value plain) "
	for g in zwp_pointer_constraints_v1 zwp_relative_pointer_manager_v1 zwp_primary_selection_device_manager_v1 zwp_idle_inhibit_manager_v1 xdg_activation_v1; do
		case "$plain" in *" $g "*) ;; *) fail "the compositor does not offer $g:$plain" ;; esac
	done
	opened=$(count 'edel-compositor: mapped window lock')
	guest 'lock window'
	wait_more 'edel-compositor: mapped window lock' "$opened" || fail "the window that locks the pointer did not open"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*edel-compositor: mapped window lock at \([0-9]*\),\([0-9]*\) .*/\1 \2/p' | tail -n 1)
	set -- $place
	python3 ci/qmp.py move $(($1 + 200)) $(($2 + 150))
	wait_for 'DESKTOP-TEST: lock locked' || fail "the pointer over the window did not lock"
	python3 ci/qmp.py nudge 40 20
	wait_for 'DESKTOP-TEST: lock relative ' || fail "the window that locked the pointer heard no relative motion"
	opened=$(count 'edel-compositor: mapped window idle')
	guest 'idle window'
	wait_more 'edel-compositor: mapped window idle' "$opened" || fail "the window that keeps the screen on did not open"
	i=0
	until [ "$(value idle_inhibitors)" = 1 ]; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the state file does not count the window that keeps the screen on: $(value idle_inhibitors)"
		guest idle
		sleep 0.4
	done
	guest 'everyday off'
	i=0
	until [ "$(value idle_inhibitors)" = 0 ]; do
		i=$((i + 1))
		[ "$i" -lt 25 ] || fail "the state file still counts a closed window as keeping the screen on: $(value idle_inhibitors)"
		guest idle
		sleep 0.4
	done
	echo "PASS: the compositor offers pointer constraints, relative pointer, primary selection, idle inhibit and xdg-activation; a locked pointer gave its window the mouse's motion, and a window keeping the screen on was counted until it closed"
}

case_sandbox() {
	# Only the shell may use the shell's protocols (M5.22): a plain test
	# client is offered the layer shell, the window list, the workspaces
	# and edel-shell-v1; one that connects through a socket it made with
	# wp_security_context_v1, as Flatpak does for its apps, is offered
	# none of the four, and still the core it draws with.
	asked=$(count 'DESKTOP-TEST: sandbox ')
	guest globals
	wait_more 'DESKTOP-TEST: sandbox ' "$asked" || fail "the service did not list the globals"
	plain=" $(value plain) "
	sandboxed=" $(value sandbox) "
	for g in zwlr_layer_shell_v1 zwlr_foreign_toplevel_manager_v1 ext_workspace_manager_v1 edel_shell_v1; do
		case "$plain" in *" $g "*) ;; *) fail "a plain client is not offered $g:$plain" ;; esac
		case "$sandboxed" in *" $g "*) fail "a sandboxed client is offered $g:$sandboxed" ;; esac
	done
	case "$sandboxed" in *" sandboxed globals "*" wl_compositor "*) ;; *) fail "the sandboxed client saw no wl_compositor:$sandboxed" ;; esac
	echo "PASS: a client in a security context is offered none of the layer shell, the window list, the workspaces and edel-shell-v1, which a plain client is"
}

case_activation() {
	# xdg-activation (the whole-system review of 2026-10-25): a window in
	# a security context, as a Flatpak app, that asks to come forward with
	# a token of its own, with no click or key behind it, stays behind
	# the window being typed in, and the compositor says why; the person's
	# own program asking the same way still comes forward.
	refused=$(count 'edel-compositor: pull-sandboxed asked to come forward without a click or a key')
	asked=$(count 'DESKTOP-TEST: activation plain after ')
	guest activation
	wait_more 'DESKTOP-TEST: activation plain after ' "$asked" 60 || fail "the service did not report the activations"
	for kind in sandboxed plain; do
		case "$(value "activation $kind before")" in
		*typing-$kind\**) ;;
		*) fail "the typing window did not take the keyboard before the $kind ask: $(value "activation $kind before")" ;;
		esac
	done
	case "$(value 'activation sandboxed after')" in
	*typing-sandboxed\**) ;;
	*) fail "a sandboxed window took the keyboard with a token of its own: $(value 'activation sandboxed after')" ;;
	esac
	wait_more 'edel-compositor: pull-sandboxed asked to come forward without a click or a key' "$refused" 5 ||
		fail "the compositor did not say why it kept pull-sandboxed back"
	case "$(value 'activation plain after')" in
	*pull-plain\**) ;;
	*) fail "a plain window asking to come forward did not get the keyboard: $(value 'activation plain after')" ;;
	esac
	echo "PASS: a sandboxed window asking to come forward on its own stayed behind the window being typed in, and the compositor said why; a plain one came forward"
}

case_dmabuf() {
	# Apps draw on the GPU (M5.19): the compositor offers
	# zwp_linux_dmabuf_v1, version 4 with feedback, in the formats its
	# renderer imports, at least one.
	case " $(value globals) " in
	*" zwp_linux_dmabuf_v1 "*) ;;
	*) fail "the compositor does not offer zwp_linux_dmabuf_v1; wayland-info listed: $(value globals)" ;;
	esac
	line=$(value dmabuf | grep -o 'apps may hand over GPU buffers in [0-9]* formats')
	[ -n "$line" ] || fail "the compositor offers no GPU buffer formats: $(value dmabuf)"
	echo "PASS: the compositor offers zwp_linux_dmabuf_v1: $line"
}

case_pointer() {
	globals=$(value globals)
	for protocol in zwp_tablet_manager_v2 wp_cursor_shape_manager_v1 wp_fractional_scale_manager_v1 wp_viewporter zxdg_decoration_manager_v1; do
		case " $globals " in
		*" $protocol "*) ;;
		*) fail "the compositor does not offer $protocol; wayland-info listed: $globals" ;;
		esac
	done
	# The pointer's tip at 100,700, on the background: the arrow's black
	# body below and right of it, nothing left of it.
	python3 ci/qmp.py move 100 700
	shot pointer 102 709 000000 >/dev/null || fail "no cursor at the pointer: 102,709 is not black"
	shot pointer 97 700 "$background" >/dev/null || fail "97,700, left of the cursor, is not the background"
	echo "PASS: the cursor is where the pointer is, and the compositor offers tablets, cursor shapes, fractional scale and viewporter"
}

# state_now: asks the VM for the state file (guest 'state now') and leaves
# one whole copy of it in $dir/state-now.toml, read between the VM's two
# markers (M5.2k, M5.2l); false when the VM does not answer.
state_now() {
	seen=$(count 'DESKTOP-TEST: ran state now: 0')
	guest 'state now'
	wait_more 'DESKTOP-TEST: ran state now: 0' "$seen" || return 1
	tr -d '\r' <"$log" | awk '/DESKTOP-TEST: state_begin/ { buf = "" } /DESKTOP-TEST: state / { sub(/.*DESKTOP-TEST: state /, ""); buf = buf $0 "\n" } /DESKTOP-TEST: state_end/ { last = buf } END { printf "%s", last }' >"$dir/state-now.toml"
}

# outputs_show A B: asks the VM for the state file (state_now) until
# Virtual-1 shows workspace A and Virtual-2 workspace B, up to 5 tries a
# second apart (M5.2k); what it last read is left in $outputs_now.
outputs_show() {
	i=0
	while :; do
		state_now || return 1
		python3 - "$dir/state-now.toml" "$1" "$2" >"$dir/outputs.now" <<-'EOF'
			import sys, tomllib
			outputs = {o["name"]: o.get("workspace") for o in tomllib.load(open(sys.argv[1], "rb")).get("outputs", [])}
			want = {"Virtual-1": int(sys.argv[2]), "Virtual-2": int(sys.argv[3])}
			print(f"Virtual-1 shows {outputs.get('Virtual-1')}, Virtual-2 shows {outputs.get('Virtual-2')}")
			sys.exit(0 if all(outputs.get(n) == w for n, w in want.items()) else 1)
		EOF
		status=$?
		outputs_now=$(cat "$dir/outputs.now")
		[ "$status" -eq 0 ] && return 0
		i=$((i + 1))
		[ "$i" -lt 5 ] || return 1
		sleep 1
	done
}

# screen_two_off: turns the second screen off with
# displays.Virtual-2.enabled = false, as the outputs case ends, so the
# cases after it see one 1280x800 screen.
screen_two_off() {
	guest 'screen 2 off'
	wait_for 'DESKTOP-TEST: ran screen 2 off: 0' ||
		fail "edel settings set displays.Virtual-2.enabled=false did not run in the VM"
	wait_for 'edel-compositor: output Virtual-2 off' ||
		fail "the compositor did not turn Virtual-2 off"
}

# one-screen (M6.17): the second screen off, for a part of the cases
# that does not run outputs, so its cases see the one screen, and the
# pointer in its middle, that they see after outputs in a single run.
case_one_screen() {
	screen_two_off
	python3 ci/qmp.py move 640 400
	echo "PASS: displays.Virtual-2.enabled = false turned the second screen off, and the pointer is in the middle of the first"
}

# release-pictures (M8.7): every layout preset in light and dark, at
# scale 1 and 2, one screendump each as release-PRESET-SCHEME-SCALE.png
# for the release checklist to attach to a draft release. The presets
# are the files in presets/, Classic first and the rest sorted, so a new
# preset file needs no edit here, only its `preset NAME` line in the
# test service (edel-desktop-test). No window is opened, and everything is
# put back to Classic, light and scale 1 at the end.
case_release_pictures() {
	presets=$(for f in presets/*.toml; do basename "$f" .toml; done | grep -vx classic | sort)
	cur_preset=classic cur_scheme=light cur_scale=1
	pictures=0
	# use_preset NAME: layout.preset = NAME (Classic is preset default),
	# and shell-ui's follow line when it changes.
	use_preset() {
		[ "$1" != "$cur_preset" ] || return 0
		said=$(count "edel-shell-ui: follows the settings: the preset is now $1")
		if [ "$1" = classic ]; then guest 'preset default'; else guest "preset $1"; fi
		wait_more "edel-shell-ui: follows the settings: the preset is now $1" "$said" ||
			fail "shell-ui did not follow the $1 preset"
		cur_preset=$1
	}
	# use_scheme NAME: appearance.mode = dark, or reset for light, and the
	# compositor's colour scheme line when it changes.
	use_scheme() {
		[ "$1" != "$cur_scheme" ] || return 0
		said=$(count "edel-compositor: colour scheme $1")
		if [ "$1" = dark ]; then guest 'scheme dark'; else guest 'scheme default'; fi
		wait_more "edel-compositor: colour scheme $1" "$said" ||
			fail "the compositor did not give the $1 scheme"
		cur_scheme=$1
	}
	# use_scale N: displays.Virtual-1.scale = N (1 is reset), and the
	# compositor's output line when it changes.
	use_scale() {
		[ "$1" != "$cur_scale" ] || return 0
		said=$(count "edel-compositor: output Virtual-1 scale $1\$")
		if [ "$1" = 1 ]; then guest 'scale default'; else guest "scale $1"; fi
		wait_more "edel-compositor: output Virtual-1 scale $1\$" "$said" ||
			fail "the compositor did not follow displays.Virtual-1.scale = $1"
		cur_scale=$1
	}
	for p in classic $presets; do
		use_preset "$p"
		for s in light dark; do
			use_scheme "$s"
			for k in 1 2; do
				use_scale "$k"
				sleep 2
				python3 ci/qmp.py screendump "$dir/release-$p-$s-$k.png"
				pictures=$((pictures + 1))
			done
		done
	done
	use_preset classic
	use_scheme light
	use_scale 1
	echo "PASS: the release's pictures: every preset in light and dark at scale 1 and 2, $pictures screendumps (release-PRESET-SCHEME-SCALE.png)"
}

case_desktop_menu() {
	# The empty desktop answers the mouse (M8.107): a left drag from 40,60
	# to 180,640, left of every window, shows a selection box from the
	# tokens (desktop-select.png) that goes when the button is let go, and
	# a right click at 60,560 opens a menu there (desktop-menu.png) that
	# Escape closes. The menu's rows are named to a screen reader. QEMU's
	# tablet counts places in 32768ths, so far down one may be a pixel off.
	bare=$(shot desktop-bare 100 300 '!000001')
	boxes=$(count 'edel-compositor: desktop selection 40,60 140x58[01]$')
	python3 ci/qmp.py press 40 60
	# The button may come from another device than the pointer's places: a
	# slow machine is given time to hear it before the pointer moves on.
	sleep 1
	for to in "80 200" "140 400" "180 640"; do
		# shellcheck disable=SC2086 # two numbers
		python3 ci/qmp.py move $to
		sleep 0.1
	done
	box=$(shot desktop-select 100 300 "!$bare") || fail "a left drag over the empty desktop drew no selection box: 100,300 stayed #$bare"
	python3 ci/qmp.py release
	wait_more 'edel-compositor: desktop selection 40,60 140x58[01]$' "$boxes" || fail "the selection was not 40,60 140x580: $(tr -d '\r' <"$log" | grep -a 'desktop selection' | tail -n 1)"
	shot desktop-bare 100 300 "$bare" >/dev/null || fail "the selection box stayed after the button was let go"
	menus=$(count 'edel-shell-ui: desktop menu shown at 60,56[01]$')
	python3 ci/qmp.py rightclick 60 560
	wait_more 'edel-shell-ui: desktop menu shown at 60,56[01]$' "$menus" || fail "a right click on the empty desktop opened no menu at 60,560"
	shot desktop-menu 200 556 "$(token panel)" >/dev/null || fail "200,556, the menu's bottom margin, is not the panel's colour"
	a11y_tree
	tr -d '\r' <"$log" | grep -q 'list item: Display settings' || fail "a screen reader does not find the menu's Display settings"
	gone=$(count 'edel-shell-ui: desktop menu hidden$')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: desktop menu hidden$' "$gone" || fail "Escape did not close the desktop's menu"
	echo "PASS: a left drag on the empty desktop drew a selection box ($box at 100,300, $bare before and after, desktop-select.png), and a right click opened the desktop's menu there (desktop-menu.png), read by a screen reader and closed by Escape"
}

case_desktop_files() {
	# The Desktop folder's files (M8.51), left of every window: a folder,
	# then two files by name, down the first column. A box over the two
	# selects them alone, as Delete then trashes two (desktop-files.png is
	# before it), Ctrl+Z brings them back, Notes.txt dragged onto Work goes
	# into it, and a right click on Plan.txt opens its menu.
	files='edel-shell-ui: desktop files places [0-9]*x[0-9]*: '
	all="${files}Work 12[+]12[+]96x96, Notes.txt 12[+]108[+]96x96, Plan.txt 12[+]204[+]96x96\$"
	shown=$(count "$all")
	guest 'desktop files'
	wait_more "$all" "$shown" || fail "the three files do not stand down the first column: $(tr -d '\r' <"$log" | grep -a 'desktop files places' | tail -n 1)"
	bare=$(shot desktop-files 16 140 '!000001')
	python3 ci/qmp.py drag 150 290 40 140
	shot desktop-files 16 140 "!$bare" >/dev/null || fail "a box over Notes.txt and Plan.txt lit neither: 16,140 stayed #$bare"
	a11y_tree
	tr -d '\r' <"$log" | grep -q 'list item: Plan.txt' || fail "a screen reader does not find Plan.txt on the desktop"
	gone=$(count 'edel-shell-ui: desktop files moved to Trash 2$')
	python3 ci/qmp.py key delete
	wait_more 'edel-shell-ui: desktop files moved to Trash 2$' "$gone" || fail "Delete did not move the two selected files to the Trash"
	wait_for "${files}Work 12[+]12[+]96x96\$" || fail "the trashed files still show on the desktop"
	shown=$(count "$all")
	python3 ci/qmp.py key ctrl-z
	wait_more "$all" "$shown" || fail "Ctrl+Z did not bring the two files back"
	# What came back is selected, both files: a click beside them lets go of
	# that, so one is dragged.
	python3 ci/qmp.py click 60 600
	moved=$(count 'edel-shell-ui: desktop files moved 1$')
	python3 ci/qmp.py carry 60 140 60 40
	wait_more 'edel-shell-ui: desktop files moved 1$' "$moved" || fail "Notes.txt dragged onto Work did not move into it"
	menus=$(count 'edel-shell-ui: file menu shown at 60,23[56]$')
	python3 ci/qmp.py rightclick 60 236
	wait_more 'edel-shell-ui: file menu shown at 60,23[56]$' "$menus" || fail "a right click on Plan.txt opened no menu"
	python3 ci/qmp.py screendump "$dir/desktop-file-menu.png"
	gone=$(count 'edel-shell-ui: file menu hidden$')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: file menu hidden$' "$gone" || fail "Escape did not close the file's menu"
	none=$(count "${files}none\$")
	guest 'desktop files gone'
	wait_more "${files}none\$" "$none" || fail "files deleted from the Desktop folder still show"
	echo "PASS: three files showed as icons (desktop-files.png), a box selected two, Delete trashed them and Ctrl+Z brought them back, one dragged onto a folder moved into it, and a file's menu opened (desktop-file-menu.png)"
}

case_outputs() {
	n=$(tr -d '\r' <"$log" | grep -c 'DESKTOP-TEST: screen output Virtual-[12] [0-9]*x[0-9]* ready' || true)
	[ "$n" = 2 ] || fail "$n screens showed a first frame, not 2: $(grep 'DESKTOP-TEST: screen' "$log" | tr -d '\r')"
	sed -n 's/.*DESKTOP-TEST: state //p' "$log" | tr -d '\r' >"$dir/state.toml"
	python3 - "$dir/state.toml" <<-'EOF' || fail "the state file does not show the two screens side by side"
		import sys, tomllib
		outputs = {o["name"]: o for o in tomllib.load(open(sys.argv[1], "rb"))["outputs"]}
		place = lambda n: (outputs[n]["x"], outputs[n]["y"], outputs[n]["width"], outputs[n]["height"])
		assert place("Virtual-1") == (0, 0, 1280, 800), place("Virtual-1")
		assert place("Virtual-2") == (1280, 0, 1024, 768), place("Virtual-2")
	EOF
	# A window opens on the screen the pointer is on (M5.2g): the mouse
	# takes the pointer over the shared edge onto Virtual-2, where away,
	# 200x150, opens centred in that screen's own area, which has no
	# panel: its frame, 202x179, at 1691,294.
	python3 ci/qmp.py move 1270 400
	python3 ci/qmp.py nudge 300 0
	opened=$(count 'edel-compositor: mapped window away')
	guest 'away window'
	wait_more 'edel-compositor: mapped window away' "$opened" || fail "the test client away did not open"
	wait_for 'DESKTOP-TEST: windows [0-9]+ .*away@1692,322,200x150$' ||
		fail "away did not open centred on Virtual-2, where the pointer is: $(value windows)"
	# In the overview a window's picture dragged onto another screen's
	# frame moves there (M5.2j-b4): away, spread on Virtual-2, onto
	# Virtual-1's frame 1, then back onto Virtual-2's, each logged with
	# the screen; the pointer ends on Virtual-2, and Escape leaves.
	shown=$(count 'edel-compositor: overview shown$')
	python3 ci/qmp.py key meta_l-w
	wait_more 'edel-compositor: overview shown$' "$shown" || fail "Super+W did not show the overview on two screens"
	# The middle of PART in SCREEN's last places line once it has WANT:
	# "x y".
	screen_middle() {
		i=0
		until line=$(tr -d '\r' <"$log" | grep -a "edel-compositor: overview places $1 " | tail -n 1) &&
			echo "$line" | grep -q ", $3 "; do
			i=$((i + 1))
			[ "$i" -lt 25 ] || return 1
			sleep 0.2
		done
		echo "$line" | sed -n "s/.*, $2 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p" |
			awk '{ print int($1 + $3 / 2), int($2 + $4 / 2) }'
	}
	away=$(screen_middle Virtual-2 'window away' 'window away') || fail "the overview does not say where away is spread on Virtual-2"
	one=$(screen_middle Virtual-1 frame1 frame1) || fail "the overview does not say where Virtual-1's frame 1 is"
	moved=$(count 'edel-compositor: window away to workspace 1 on Virtual-1$')
	python3 ci/qmp.py drag $away $one
	wait_more 'edel-compositor: window away to workspace 1 on Virtual-1$' "$moved" ||
		fail "dragging away from $away on Virtual-2 onto Virtual-1's frame 1 at $one did not move it there"
	away=$(screen_middle Virtual-1 'window away' 'window away') || fail "the overview does not show away spread on Virtual-1"
	two=$(screen_middle Virtual-2 frame1 frame1) || fail "the overview does not say where Virtual-2's frame 1 is"
	moved=$(count 'edel-compositor: window away to workspace 1 on Virtual-2$')
	python3 ci/qmp.py drag $away $two
	wait_more 'edel-compositor: window away to workspace 1 on Virtual-2$' "$moved" ||
		fail "dragging away from $away on Virtual-1 onto Virtual-2's frame 1 at $two did not move it there"
	python3 ci/qmp.py screendump "$dir/overview-screens.png"
	hidden=$(count 'edel-compositor: overview hidden$')
	python3 ci/qmp.py key esc
	wait_more 'edel-compositor: overview hidden$' "$hidden" || overview_fail "Escape did not leave the overview on two screens"
	closed=$(count 'edel-compositor: unmapped window away')
	guest 'away off'
	wait_more 'edel-compositor: unmapped window away' "$closed" || fail "away did not close"
	# Each screen's own workspaces (M5.2k), with the pointer still on
	# Virtual-2: on, Super+2 shows workspace 2 there alone, Virtual-1 stays
	# on 1; off, every screen shows the workspace of the pointer's screen,
	# so both show 2, and Super+1 from Virtual-1 brings both back to 1.
	guest 'screens apart on'
	wait_for 'DESKTOP-TEST: ran screens apart on: 0' ||
		fail "workspaces.per_screen = true did not run in the VM"
	wait_for 'edel-compositor: workspaces per screen on' ||
		fail "the compositor did not log that workspaces per screen are on"
	shows=$(count 'edel-compositor: workspace 2 on Virtual-2$')
	python3 ci/qmp.py key meta_l-2
	wait_more 'edel-compositor: workspace 2 on Virtual-2$' "$shows" ||
		fail "Super+2 on Virtual-2 did not show workspace 2 there"
	outputs_show 1 2 || fail "with workspaces per screen on, Super+2 did not show workspace 2 on Virtual-2 alone: $outputs_now"
	# Each screen's own switcher (M5.2o): a panel on every screen holding
	# the switcher alone. Virtual-2's, 1024 wide, is the narrower one, so
	# its places line gives the smaller x. Its switcher shows 1, then 2 as
	# the wide pill, then 3: 25 + 20 + 5 + 32 + 5 is 87, and 3's middle 10
	# past it. A click there shows 3 on Virtual-2 alone.
	placed=$(count 'edel-shell-ui: panel places workspaces ')
	guest 'screens panel'
	wait_for 'DESKTOP-TEST: ran screens panel: 0' || fail "panels.list with a panel on every screen did not run in the VM"
	i=0
	until [ "$(count 'edel-shell-ui: panel places workspaces ')" -ge $((placed + 2)) ]; do
		sleep 0.2
		i=$((i + 1))
		[ "$i" -lt 100 ] || fail "two panels holding the switcher did not show: $(value layers)"
	done
	x2=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places workspaces ' | tail -n 2 | sed 's/.*workspaces \([0-9]*\)+.*/\1/' | sort -n | head -n 1)
	shows=$(count 'edel-compositor: workspace 3 on Virtual-2$')
	python3 ci/qmp.py click $((1280 + x2 + 97)) 748
	wait_more 'edel-compositor: workspace 3 on Virtual-2$' "$shows" ||
		fail "a click on Virtual-2's switcher's 3, at $((1280 + x2 + 97)),748, did not show workspace 3 there"
	outputs_show 1 3 || fail "Virtual-2's switcher should have shown 3 there alone: $outputs_now"
	guest 'screens panel off'
	wait_for 'DESKTOP-TEST: ran screens panel off: 0' || fail "the panels.list reset did not run in the VM"
	guest 'screens apart off'
	wait_for 'DESKTOP-TEST: ran screens apart off: 0' ||
		fail "workspaces.per_screen reset did not run in the VM"
	wait_for 'edel-compositor: workspaces per screen off' ||
		fail "the compositor did not log that workspaces per screen are off"
	outputs_show 3 3 || fail "with workspaces per screen off, both screens should show workspace 3, Virtual-2's: $outputs_now"
	python3 ci/qmp.py move 640 400
	shows=$(count 'edel-compositor: workspace 1$')
	python3 ci/qmp.py key meta_l-1
	wait_more 'edel-compositor: workspace 1$' "$shows" || fail "Super+1 did not show workspace 1"
	outputs_show 1 1 || fail "with workspaces per screen off, Super+1 should bring both screens to workspace 1: $outputs_now"
	screen_two_off
	echo "PASS: two screens lit side by side, Virtual-1 at 0,0 and Virtual-2 at 1280,0 in the settings file's mode 1024x768, a window opened centred on Virtual-2 with the pointer there, in the overview its picture dragged onto Virtual-1's frame moved it there and back onto Virtual-2's, and displays.Virtual-2.enabled = false turned the second off, with workspaces.per_screen on Super+2 showed workspace 2 on Virtual-2 alone, and with it off both screens switched together"
}

case_tray() {
	# The tray (M5.2e, M5.9g): shell-ui serves org.kde.StatusNotifierWatcher on
	# the session's bus. `sni` starts the test item (edel-testclient --sni:
	# titled "edel test", its icon a 22x22 pixmap of #33aa66, its Id
	# edel-testclient), which registers by its object path. A new app waits
	# behind the tray's arrow: shell-ui logs `tray: 1 items`, then `tray: 1
	# behind the arrow`, and the panel's places line gives the tray 34 px
	# (two 2 px margins and the arrow's 30 px cell). A click on the arrow opens
	# the grid above the panel, where the icon lies at the middle of its cell
	# (kept as traygrid.png); dragging it onto the panel keeps it there and
	# writes panels.tray into ci's settings file, and the icon lies
	# at the arrow's place in a 34 px tray with no arrow. The icon is at the
	# middle of its cell in the panel, and a screen reader reads it as a
	# button named by the item's title, a click asks the item to Activate and
	# a right click for its ContextMenu; when the item's app ends, the icon
	# goes. Pointing at the arrow shows its tooltip, Super+Shift+B opens the grid
	# with the keyboard and Escape closes it (M5.9h). Settings' Tray card
	# lists the app in the panel, then, after a reset of the key, behind the
	# arrow, and the panel follows at once. The key is taken out again at the
	# end (`tray reset`).
	panel=$(token panel)
	python3 ci/qmp.py move 640 300
	items=$(count 'edel-shell-ui: tray: 1 items')
	guest 'sni'
	wait_more 'edel-shell-ui: tray: 1 items' "$items" 30 ||
		fail "shell-ui did not log tray: 1 items after the test item registered"
	wait_for 'edel-shell-ui: tray: 1 behind the arrow' ||
		fail "shell-ui did not log tray: 1 behind the arrow: the new app should wait behind the arrow"
	wait_for 'edel-shell-ui: panel places .*tray [0-9]+\+34' ||
		fail "shell-ui's places line does not give the tray 34 px for the arrow"
	place=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.*tray \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	read -r x w <<-EOF
		$place
	EOF
	[ "$w" = 34 ] || fail "the tray is $w px wide in the last places line, not 34"
	# Pointing at the arrow says how many wait behind it (M5.9h): after a
	# rest of 600 ms a tooltip shows the same words. Super+Shift+B opens the grid
	# with the keyboard, which takes the tooltip away, and Escape closes it.
	tip=$(count 'edel-shell-ui: tooltip shown, Hidden icons \(1\)')
	python3 ci/qmp.py move $((x + 17)) 780
	wait_more 'edel-shell-ui: tooltip shown, Hidden icons \(1\)' "$tip" ||
		fail "pointing at the arrow did not show the tooltip Hidden icons (1)"
	opened=$(count 'edel-shell-ui: tray grid opened from the keyboard')
	hidden=$(count 'edel-shell-ui: tooltip hidden')
	python3 ci/qmp.py key meta_l-shift-b
	wait_more 'edel-shell-ui: tray grid opened from the keyboard' "$opened" ||
		fail "Super+Shift+B did not open the tray's grid from the keyboard"
	wait_more 'edel-shell-ui: tooltip hidden' "$hidden" ||
		fail "the tooltip stayed up when the tray's grid opened"
	closed=$(count 'edel-shell-ui: tray grid hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: tray grid hidden' "$closed" ||
		fail "Escape did not close the tray's grid"
	# The arrow, 17 px along the tray in the panel's row, opens the grid.
	shown=$(count 'edel-shell-ui: tray grid shown, 1 icons')
	python3 ci/qmp.py click $((x + 17)) 780
	wait_more 'edel-shell-ui: tray grid shown, 1 icons' "$shown" ||
		fail "a click on the arrow at $((x + 17)),780 did not open the tray's grid"
	# The grid's places, in logical pixels from its card's corner, which
	# the state file's layers line (the card and its shadow's room) places
	# on screen, as quick settings' are found.
	i=0
	until value layers | grep -q 'edel-tray@'; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "the state file lists no tray grid surface: $(value layers)"
		sleep 0.2
	done
	set -- $(value layers | grep -o 'edel-tray@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | sed 's/edel-tray@//; s/[,x]/ /g')
	sx=$1 sy=$2 sw=$3 sh=$4
	grid=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: tray grid places' | tail -n 1)
	read -r cw ch <<-EOF
		$(echo "$grid" | sed -n 's/.*card \([0-9]*\)x\([0-9]*\),.*/\1 \2/p')
	EOF
	read -r ix iy iw ih <<-EOF
		$(echo "$grid" | sed -n 's/.*icon edel-testclient \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p')
	EOF
	[ -n "$ch" ] && [ -n "$ih" ] || fail "the tray grid's places line is not what CI reads: $grid"
	mx=$((sx + (sw - cw) / 2 + ix + iw / 2))
	my=$((sy + (sh - ch) / 2 + iy + ih / 2))
	shot traygrid $mx $my 33aa66 >/dev/null ||
		fail "the test item's icon is not #33aa66 at its middle in the grid, $mx,$my"
	# Dragged from the grid onto the panel's arrow place: kept in the panel,
	# the grid closes (no icon is left behind the arrow) and the key is written.
	closed=$(count 'edel-shell-ui: tray grid hidden')
	python3 ci/qmp.py drag $mx $my $((x + 17)) 780
	wait_for 'edel-shell-ui: tray: edel-testclient kept in the panel' ||
		fail "dragging the icon from $mx,$my onto the panel at $((x + 17)),780 did not keep it there"
	wait_more 'edel-shell-ui: tray grid hidden' "$closed" || fail "the grid did not close once its icon was kept"
	# The grid the press began on is gone, and the pointer has not moved
	# since: move it away so the panel has it again before the clicks below.
	python3 ci/qmp.py move 640 300
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q ';tray = \["edel-testclient"\]' ||
		fail "ci's settings file does not hold panels.tray = [\"edel-testclient\"]: $(value settings_file)"
	# The kept icon takes the arrow's cell: the tray is still 34 px wide, at x.
	shot tray $((x + 17)) 780 33aa66 >/dev/null ||
		fail "the kept icon is not #33aa66 at its middle, $((x + 17)),780"
	shot tray $((x + 3)) 780 "$panel" >/dev/null ||
		fail "the margin beside the icon, $((x + 3)),780, is not the panel's #$panel"
	# A screen reader (M5.1d): the icon is the fourth level of AT-SPI's
	# tree, a button named by the item's title.
	a11y_tree
	echo "$tree" | grep -qx '4 button: edel test' ||
		fail "AT-SPI holds no button named edel test under the panel's tray"
	# A left click asks the item to Activate, a right click for its menu;
	# the item prints what it was asked, at the click's place along the
	# panel.
	python3 ci/qmp.py click $((x + 17)) 780
	python3 ci/qmp.py rightclick $((x + 17)) 780
	i=0
	while :; do
		guest 'sni log'
		wait_for 'DESKTOP-TEST: sni .*activate [0-9]+ 0;context menu [0-9]+ 0;' 3 && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "the test item was not asked to Activate and then for its ContextMenu: $(value sni)"
	done
	# Settings' Tray card (M5.9h): opened on the Panels page, it lists the
	# app in the panel, the choice the drag made. Resetting the key puts it
	# behind the arrow, and the panel and the card follow at once. Super+Q
	# closes Settings again.
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'settings on the bus'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 ||
		fail "Settings did not open for the tray card: $(value windows)"
	i=0
	while :; do
		guest 'settings log'
		wait_for 'DESKTOP-TEST: settings_log .*edel-settings: tray card lists edel-testclient \(in the panel\)' 3 && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "Settings' Tray card does not list edel-testclient in the panel: $(value settings_log)"
	done
	behind=$(count 'edel-shell-ui: tray: 1 behind the arrow')
	guest 'tray reset'
	wait_more 'edel-shell-ui: tray: 1 behind the arrow' "$behind" ||
		fail "resetting panels.tray did not put the app behind the arrow in the panel"
	i=0
	while :; do
		guest 'settings log'
		wait_for 'DESKTOP-TEST: settings_log .*edel-settings: tray card lists edel-testclient \(behind the arrow\)' 3 && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "Settings' Tray card did not follow the reset: $(value settings_log)"
	done
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	python3 ci/qmp.py move 640 300
	items=$(count 'edel-shell-ui: tray: 0 items')
	guest 'sni off'
	wait_more 'edel-shell-ui: tray: 0 items' "$items" 30 ||
		fail "shell-ui did not log tray: 0 items after the test item's app ended"
	# The panel closes up: the layout toggle lies where the tray did.
	shot tray $((x + 17)) 780 '!33aa66' >/dev/null ||
		fail "the icon is still at $((x + 17)),780 after its app ended"
	# The key taken out again, as ci's file had none before the test.
	ran='DESKTOP-TEST: ran tray reset: 0'
	guest 'tray reset'
	wait_for "$ran" || fail "the service did not take panels.tray out of ci's file"
	filed=$(count 'DESKTOP-TEST: settings_file ')
	guest 'settings file'
	wait_more 'DESKTOP-TEST: settings_file ' "$filed" || fail "the service did not read ci's settings file"
	value settings_file | grep -q 'tray = ' &&
		fail "ci's settings file still holds panels.tray after tray reset: $(value settings_file)"
	# Every panel widget's tooltip (M8.50) says what a click does and its
	# shortcut: the floating or tiling toggle, from its place in the panel.
	set -- $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: panel places' | tail -n 1 | sed -n 's/.* layout \([0-9]*\)+\([0-9]*\).*/\1 \2/p')
	[ -n "${2:-}" ] && [ "$2" -gt 0 ] || fail "the panel's places line gives the floating or tiling toggle no place"
	tip=$(count 'edel-shell-ui: tooltip shown, Floating: switch to tiling, Super\+Y')
	python3 ci/qmp.py move $(($1 + $2 / 2)) 780
	wait_more 'edel-shell-ui: tooltip shown, Floating: switch to tiling, Super\+Y' "$tip" ||
		fail "resting on the floating or tiling toggle did not show its tooltip with Super+Y: $(tr -d '\r' <"$log" | grep -a 'tooltip shown' | tail -n 1)"
	sleep 1
	python3 ci/qmp.py screendump "$dir/tooltip-layout.png"
	hidden=$(count 'edel-shell-ui: tooltip hidden')
	python3 ci/qmp.py move 640 300
	wait_more 'edel-shell-ui: tooltip hidden' "$hidden" || fail "the toggle's tooltip stayed when the pointer left the panel"
	echo "PASS: the test item first waited behind the arrow, pointing at the arrow said Hidden icons (1), Super+Shift+B opened the grid and Escape closed it, a click on the arrow opened the grid with its icon at $mx,$my, a drag from there onto the panel kept it in the panel and wrote panels.tray = [\"edel-testclient\"], then the icon lay at $((x + 17)),780 in a 34 px tray and AT-SPI named it edel test, a click and a right click reached its Activate and ContextMenu, Settings' Tray card listed it in the panel, resetting the key put it behind the arrow in the panel and the card at once, the icon went when its app ended, and tray reset took the key out again; resting on the floating or tiling toggle showed Floating: switch to tiling, Super+Y (tooltip-layout.png) and leaving the panel hid it"
}

case_scale() {
	placed=$(value windows)
	back=$(count 'DESKTOP-TEST: windows 1 one@722,145,300x200')
	guest 'scale 2'
	wait_for 'DESKTOP-TEST: ran scale 2: 0' ||
		fail "edel settings set displays.Virtual-1.scale=2 did not run in the VM"
	wait_for 'edel-compositor: output Virtual-1 scale 2' ||
		fail "the compositor did not follow displays.Virtual-1.scale = 2"
	# The screen is 640x400 logical pixels now, its windows' area 640x360
	# over the 40 px the panel takes, half and 0.474 of what it was, so
	# one's frame, last at 721,117 and 302x229, keeps its share: 361,55
	# and 151x109.
	wait_for 'DESKTOP-TEST: windows 1 one@362,83,149x80' ||
		fail "one did not keep its share of the smaller screen: $(value windows)"
	# Its 28 px bar is 56 screen pixels from y 110: row 158 is still the
	# bar, row 168 the window.
	focused=$(token title_bar_focused)
	shot scale 734 158 "$focused" >/dev/null ||
		fail "at scale 2, 734,158 is not one's bar, #$focused: the bar is not 56 pixels high"
	shot scale 734 168 cc3333 >/dev/null || fail "at scale 2, 734,168 is not one's red"
	# Back to scale 1, so the cases after this one see the whole screen.
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	guest 'scale default'
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" ||
		fail "resetting displays.Virtual-1.scale did not bring scale 1 back"
	# And the window is where it was, at its own size.
	wait_more 'DESKTOP-TEST: windows 1 one@722,145,300x200' "$back" ||
		fail "with scale 1 back, one did not go back to where it was: $placed before, $(value windows) now"
	echo "PASS: displays.Virtual-1.scale = 2 applied at once: a 640x400 screen and a title bar 56 pixels high; one kept its share of the screen, and the reset brought scale 1 and its old place back"
}

case_rotation() {
	# A screen on its side (M9.8): displays.Virtual-1.rotation = 90 turns
	# the 1280x800 screen's picture, which the layout takes as 800x1280, so
	# the panel along its bottom lies along the glass's right edge in the
	# screendump, which is the glass's way up. Kept as rotation.png.
	panel=$(token panel)
	guest 'rotation 90'
	wait_for 'DESKTOP-TEST: ran rotation 90: 0' ||
		fail "edel settings set displays.Virtual-1.rotation=90 did not run in the VM"
	wait_for 'edel-compositor: output Virtual-1 turned 90 degrees' ||
		fail "the compositor did not turn Virtual-1 as displays.Virtual-1.rotation = 90 says"
	got=$(shot rotation 1276 400 "$panel") ||
		fail "with the screen turned, 1276,400, the glass's right edge, is #$got, not the panel's #$panel"
	# A change on a turned screen reaches the whole glass: the drivers that
	# copy only what a frame names (virtio, the firmware's framebuffer)
	# left the glass past the turned layout's 800 px width as it was,
	# while the frames named it unturned (third-party/README.md).
	dark=$(token panel colour)
	guest 'scheme dark'
	got=$(shot rotation-dark 1276 400 "$dark") ||
		fail "with the screen turned, dark mode did not reach the glass's right edge: 1276,400 is #$got, not the dark panel's #$dark"
	guest 'scheme default'
	got=$(shot rotation-light 1276 400 "$panel") ||
		fail "with the screen turned, light mode did not come back at the glass's right edge: 1276,400 is #$got, not #$panel"
	turned=$(count 'edel-compositor: output Virtual-1 turned 0 degrees')
	guest 'rotation default'
	wait_more 'edel-compositor: output Virtual-1 turned 0 degrees' "$turned" ||
		fail "resetting displays.Virtual-1.rotation did not turn the screen back"
	shot rotation-back 640 796 "$panel" >/dev/null ||
		fail "after the reset the panel is not along the bottom again"
	echo "PASS: displays.Virtual-1.rotation = 90 turned the screen at once, the panel along the glass's right edge (rotation.png), a change of mode reached that edge too, and the reset turned it back"
}

case_resolution() {
	# Another resolution and back (Alimardon's report of 2026-12-24: the
	# panel went away with the first change and stayed away): the screen
	# stays the same screen, so the panel lies along its bottom at both
	# sizes, and so does a dark one, which shell-ui must draw anew.
	panel=$(token panel)
	guest 'resolution 1024x768'
	wait_for 'DESKTOP-TEST: ran resolution 1024x768: 0' ||
		fail "edel settings set displays.Virtual-1.resolution=1024x768 did not run in the VM"
	wait_for 'edel-compositor: output Virtual-1 now 1024x768' ||
		fail "the compositor did not change Virtual-1 to 1024x768"
	got=$(shot resolution 512 764 "$panel") ||
		fail "at 1024x768 the screen's bottom, 512,764, is #$got, not the panel's #$panel"
	dark=$(token panel colour)
	guest 'scheme dark'
	got=$(shot resolution-dark 512 764 "$dark") ||
		fail "at 1024x768 the panel does not follow dark mode: 512,764 is #$got, not #$dark"
	guest 'scheme default'
	got=$(shot resolution-light 512 764 "$panel") ||
		fail "at 1024x768 the panel does not follow light mode back: 512,764 is #$got, not #$panel"
	guest 'resolution default'
	wait_for 'edel-compositor: output Virtual-1 now 1280x800' ||
		fail "resetting displays.Virtual-1.resolution did not bring 1280x800 back"
	got=$(shot resolution-back 640 796 "$panel") ||
		fail "back at 1280x800 the screen's bottom, 640,796, is #$got, not the panel's #$panel"
	echo "PASS: displays.Virtual-1.resolution = 1024x768 and its reset changed the screen, with the panel along its bottom at both sizes (resolution.png, resolution-back.png)"
}

case_sharp() {
	# Sharp scaling for games (M8.28): a fullscreen game in game mode (on
	# in the VM, which has no battery) draws a checkerboard at half the
	# screen's size, shown at full size through wp_viewporter. The
	# compositor scales it two times pixel for pixel, so each white or
	# black square is two by two of the screen's pixels with nothing
	# blended between them (sharp.png); blurred, the squares would be grey.
	sharp=$(count 'edel-compositor: game on Virtual-1 scaled sharply, 2 times')
	guest 'sharp game'
	wait_more 'edel-compositor: game on Virtual-1 scaled sharply, 2 times' "$sharp" 30 ||
		fail "the compositor did not scale the half-size game sharply: $(tr -d '\r' <"$log" | grep -a 'scaled\|window sharp' | tail -n 3 | tr '\n' ' ')"
	# Screen pixels 200 and 201 are one buffer pixel, (100, 75), black;
	# 202 and 203 the next, white.
	shot sharp 200 150 000000 >/dev/null || fail "200,150 is not the checkerboard's black (sharp.png)"
	for at in 201:000000 202:ffffff 203:ffffff; do
		x=${at%%:*} want=${at#*:}
		got=$(python3 ci/qmp.py pixel "$dir/sharp.png" "$x" 150)
		matches "$got" "$want" || fail "$x,150 is #$got, not #$want: the half-size game was not scaled pixel for pixel (sharp.png)"
	done
	smooth=$(count 'edel-compositor: pictures on Virtual-1 scaled smoothly again')
	guest 'sharp close'
	wait_more 'edel-compositor: pictures on Virtual-1 scaled smoothly again' "$smooth" ||
		fail "the compositor did not go back to smooth scaling after the game closed"
	echo "PASS: a game drawn at half the screen's size was scaled two times pixel for pixel, its checkerboard sharp (sharp.png), and smooth scaling came back when it closed"
}

# input_method_fail MESSAGE: the compositor's lines about the input method
# and fcitx5's own errors and warnings,
# then the failure.
input_method_fail() {
	tr -d '\r' <"$log" | grep -aE 'fcitx5|input method|^[EW][0-9]{4}-' | sed 's/^/DESKTOP-TEST: compositor: /'
	fail "$1"
}

case_input_method() {
	# region.input_method = fcitx5 (M6.8), set live: the compositor starts
	# fcitx5 with the desktop, Super+T opens foot, and fcitx5's Unicode
	# picker (Ctrl+Alt+Shift+U, then the hex digits e9) takes the keys, so
	# the compositor shows its candidate popup above foot.
	guest 'input method on'
	wait_for 'edel-compositor: started fcitx5, pid [0-9]+' 30 ||
		input_method_fail "the compositor did not start fcitx5 after region.input_method = fcitx5"
	opened=$(count 'edel-compositor: mapped window foot')
	python3 ci/qmp.py key meta_l-t
	wait_more 'edel-compositor: mapped window foot' "$opened" || fail "Super+T opened no terminal: $(value windows)"
	sleep 3
	python3 ci/qmp.py key ctrl-alt-shift-u
	python3 ci/qmp.py type e9
	wait_for 'edel-compositor: input method popup shown' 10 ||
		input_method_fail "fcitx5's candidate popup was not shown above foot"
	python3 ci/qmp.py screendump "$dir/input-method.png"
	python3 ci/qmp.py key esc
	python3 ci/qmp.py key meta_l-q
	guest 'input method off'
	wait_for 'edel-compositor: input method off, fcitx5 ended' ||
		input_method_fail "fcitx5 did not end after region.input_method was reset"
	echo "PASS: region.input_method = fcitx5 started fcitx5 with the desktop, Super+T opened foot, fcitx5's Unicode picker took Ctrl+Alt+Shift+U and e9 and its candidate popup was shown above foot (input-method.png), and resetting the key ended fcitx5"
}

case_web_app() {
	# Web apps (M6.4, part 1): `edel web-app add` makes example.org an app of
	# ci's, with a desktop file that runs Firefox with its own profile and
	# app id. The desktop test image has no Firefox, so no window opens here;
	# the launcher lists the new app (one more than before the add), typing
	# example.com shows the Install row first, and `edel web-app remove` takes
	# the file and the list entry back out.
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher before the add"
	before=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher shown' | tail -n 1 | sed 's/.*shown, \([0-9]*\) apps.*/\1/')
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher before the add"
	guest 'web app add'
	wait_for 'DESKTOP-TEST: web_app_add ' 60 || fail "the service did not run edel web-app add"
	[ "$(value web_app_add | cut -d' ' -f1)" = 0 ] || fail "edel web-app add failed: $(value web_app_add)"
	asked=$(count 'DESKTOP-TEST: web_app_list ')
	guest 'web app list'
	wait_more 'DESKTOP-TEST: web_app_list ' "$asked" || fail "the service did not run edel web-app list"
	case "$(value web_app_list)" in
	*'example.org  https://example.org;'*) ;;
	*) fail "edel web-app list does not list example.org: $(value web_app_list)" ;;
	esac
	asked=$(count 'DESKTOP-TEST: web_app_file ')
	guest 'web app file'
	wait_more 'DESKTOP-TEST: web_app_file ' "$asked" || fail "the service did not show the desktop file"
	file=$(value web_app_file)
	case "$file" in
	*'--name edel-web-example-org'*'StartupWMClass=edel-web-example-org;'*'X-Edel-Web-App=https://example.org;'*) ;;
	*) fail "the desktop file does not run Firefox with its own name, class and marker: $file" ;;
	esac
	# Super opens the launcher, which lists the app: one more than before.
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher after the add"
	after=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher shown' | tail -n 1 | sed 's/.*shown, \([0-9]*\) apps.*/\1/')
	[ "$after" = "$((before + 1))" ] || fail "the launcher offers $after apps after the add, not $((before + 1)) (before the add: $before)"
	python3 ci/qmp.py type example
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher after the search for example"
	# A website typed in the launcher: the Install row comes first, and the
	# screen shows it (web-app-row.png). Escape closes it, nothing is installed.
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher for the website"
	python3 ci/qmp.py type example.com
	sleep 1
	python3 ci/qmp.py screendump "$dir/web-app-row.png"
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher after the website"
	asked=$(count 'DESKTOP-TEST: web_app_remove ')
	guest 'web app remove'
	wait_more 'DESKTOP-TEST: web_app_remove ' "$asked" 60 || fail "the service did not run edel web-app remove"
	[ "$(value web_app_remove | cut -d' ' -f1)" = 0 ] || fail "edel web-app remove failed: $(value web_app_remove)"
	asked=$(count 'DESKTOP-TEST: web_app_list ')
	guest 'web app list'
	wait_more 'DESKTOP-TEST: web_app_list ' "$asked" || fail "the service did not list the web apps after the remove"
	case "$(value web_app_list)" in
	*example.org*) fail "example.org is still listed after edel web-app remove: $(value web_app_list)" ;;
	esac
	asked=$(count 'DESKTOP-TEST: web_app_file ')
	guest 'web app file'
	wait_more 'DESKTOP-TEST: web_app_file ' "$asked" || fail "the service did not check the desktop file after the remove"
	case "$(value web_app_file)" in
	*'No such file'*) ;;
	*) fail "the desktop file is still there after edel web-app remove: $(value web_app_file)" ;;
	esac
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher after the remove"
	gone=$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launcher shown' | tail -n 1 | sed 's/.*shown, \([0-9]*\) apps.*/\1/')
	[ "$gone" = "$before" ] || fail "the launcher offers $gone apps after the remove, not $before"
	hidden=$(count 'edel-shell-ui: launcher hidden')
	python3 ci/qmp.py key esc
	wait_more 'edel-shell-ui: launcher hidden' "$hidden" || fail "Escape did not close the launcher after the remove"
	echo "PASS: edel web-app add made example.org an app (its desktop file runs Firefox with --name edel-web-example-org, StartupWMClass and X-Edel-Web-App=https://example.org), the launcher offered $after apps against $before before, typing example.com showed the Install row (web-app-row.png), and edel web-app remove took the file out again, the launcher back at $gone apps"
}

# profile_get NAME KEY: KEY (dotted, such as apps.installed) of
# profiles/NAME.toml, a list one item a line, a boolean as true or false,
# nothing when the profile lacks it; the profile cases read what each
# profile brings from the profile itself (M7.6b).
profile_get() {
	python3 -I - "profiles/$1.toml" "$2" <<-'EOF'
		import sys, tomllib
		value = tomllib.load(open(sys.argv[1], "rb"))
		for part in sys.argv[2].split("."):
		    value = value.get(part) if isinstance(value, dict) else None
		if isinstance(value, list):
		    for item in value:
		        print(item)
		elif isinstance(value, bool):
		    print("true" if value else "false")
		elif value is not None:
		    print(value)
	EOF
}

# without NAME: the assignments that leave out every app profiles/NAME.toml
# brings (apps.installed-=ID, M7.6c), so a case downloads nothing.
without() {
	profile_get "$1" apps.installed | sed 's/^/apps.installed-=/' | tr '\n' ' '
}

# profile_on NAME [ASSIGNMENT...]: names profile NAME with ci an admin and
# the ASSIGNMENTs, through the test service, and applies; fails unless
# both end 0 and edel settings diff is then empty.
profile_on() {
	asked=$(count 'DESKTOP-TEST: profile_diff ')
	guest "profile on $*"
	wait_more 'DESKTOP-TEST: profile_diff ' "$asked" 300 || fail "the service did not name the $1 profile and apply it"
	[ "$(value profile_on | cut -d' ' -f1-2)" = "$1 0" ] || fail "naming the $1 profile or applying it failed: $(value profile_on)"
	[ -z "$(value profile_diff)" ] || fail "with the $1 profile applied, edel settings diff still has changes: $(value profile_diff)"
}

# profile_off [KEY...]: resets the profile, ci's admin and the KEYs, and
# applies; fails unless that ends 0.
profile_off() {
	asked=$(count 'DESKTOP-TEST: profile_off ')
	guest "profile off${*:+ $*}"
	wait_more 'DESKTOP-TEST: profile_off ' "$asked" 120 || fail "the service did not reset the profile"
	[ "$(value profile_off | cut -d' ' -f1)" = 0 ] || fail "resetting the profile or applying failed: $(value profile_off)"
}

case_profiles() {
	# First, the gaming feature's /dev/uinput is ci's, the person at the
	# screen, mode 600 (M8.37), /dev/ntsync the seat group's, mode 660, ci
	# may write both (M7.6b, M8.33), and the base
	# allows 1048576 memory maps (M8.33). Then leave out what a profile brings
	# (M7.6c): with gaming named and ci an admin, `edel settings diff` would
	# install Steam; `apps.installed-=` writes it to system.profiles_without
	# instead, `edel settings apply` ends 0 and the diff no longer names
	# Steam; resetting the profile takes the key out with it.
	asked=$(count 'DESKTOP-TEST: gaming_devices ')
	guest 'gaming devices'
	wait_more 'DESKTOP-TEST: gaming_devices ' "$asked" || fail "the service did not look at /dev/uinput"
	[ "$(value gaming_devices)" = 'ci 600 writable ntsync seat 660 writable maps 1048576' ] ||
		fail "/dev/uinput is not ci's, the person at the screen, with mode 600 (M8.37), /dev/ntsync is not group seat's with mode 660, either not writable by ci, as the gaming add-on's rule, edel-seat and modules-load.d file make them, or vm.max_map_count is not the base's 1048576 (usr/lib/sysctl.d/edel.conf): $(value gaming_devices)"
	asked=$(count 'DESKTOP-TEST: profile_gaming ')
	guest 'profile gaming'
	wait_more 'DESKTOP-TEST: profile_gaming ' "$asked" || fail "the service did not name the gaming profile"
	gaming=$(value profile_gaming)
	[ "${gaming%% *}" = 0 ] || fail "edel settings set system.profiles failed: $gaming"
	case "$gaming" in
	*'install com.valvesoftware.Steam'*) ;;
	*) fail "with gaming named, edel settings diff does not install Steam: $gaming" ;;
	esac
	asked=$(count 'DESKTOP-TEST: profile_without ')
	guest 'profile without'
	wait_more 'DESKTOP-TEST: profile_without ' "$asked" 300 || fail "the service did not take Steam out and apply"
	without=$(value profile_without)
	[ "${without%% *}" = 0 ] || fail "taking Steam out or applying failed: $without"
	case "$without" in
	*Steam*) fail "edel settings diff still installs Steam after it was taken out: $without" ;;
	esac
	case "$(value profile_left)" in
	*com.valvesoftware.Steam*) ;;
	*) fail "system.profiles_without does not name Steam: $(value profile_left)" ;;
	esac
	asked=$(count 'DESKTOP-TEST: profile_default ')
	guest 'profile default'
	wait_more 'DESKTOP-TEST: profile_default ' "$asked" || fail "the service did not reset the profile"
	reset=$(value profile_default)
	[ "${reset%% *}" = 0 ] || fail "edel settings reset system.profiles failed: $reset"
	case "$reset" in
	*Steam*) fail "system.profiles_without stayed after the profile was reset: $reset" ;;
	esac
	echo "PASS: /dev/uinput was ci's, the person at the screen, mode 600, /dev/ntsync group seat's, mode 660, and ci could write both, and vm.max_map_count was 1048576; with gaming named, edel settings diff installed Steam; apps.installed-= wrote it to system.profiles_without, edel settings apply ended 0 and the diff no longer named it; resetting the profile took the key out with it"
}

case_office_fonts() {
	# Office documents keep their layout (M7.6d): the fonts Microsoft
	# Office names are drawn with fonts of the same widths, as fontconfig's
	# metric aliases map them.
	asked=$(count 'DESKTOP-TEST: fonts_office ')
	guest 'fonts office'
	wait_more 'DESKTOP-TEST: fonts_office ' "$asked" || fail "the service did not ask fontconfig for the office fonts"
	got=$(value fonts_office)
	want='Carlito;Liberation Sans;Liberation Serif;Liberation Mono;'
	[ "$got" = "$want" ] || fail "fc-match for Calibri, Arial, Times New Roman and Courier New gave $got, not $want"
	echo "PASS: fc-match drew Calibri with Carlito, and Arial, Times New Roman and Courier New with Liberation Sans, Serif and Mono"
}

case_profile_office() {
	# Office (M7.6b part 3): the profile brings the printing add-on, built
	# into this image and shipped off (ci/desktop/vm.toml), so the other
	# cases' VMs run no cupsd; services.printing = true stands where
	# mounting the add-on turns it on. Its apps are left out, so nothing
	# comes from Flathub. lpstat -r as ci says the scheduler is running,
	# and the reset stops cupsd. It is the printing row of basics-test.
	profile_get office addons.installed | grep -qx printing || fail "profiles/office.toml does not bring the printing add-on"
	# shellcheck disable=SC2046 # one assignment a word
	profile_on office $(without office) services.printing=true
	asked=$(count 'DESKTOP-TEST: printing_status ')
	guest 'printing status'
	wait_more 'DESKTOP-TEST: printing_status ' "$asked" || fail "the service did not ask lpstat"
	running=$(value printing_status)
	case "$running" in
	*'scheduler is running'*'cupsd runs'*) ;;
	*) fail "with the office profile and printing on, lpstat -r as ci does not say the scheduler is running: $running" ;;
	esac
	profile_off services.printing
	asked=$(count 'DESKTOP-TEST: printing_status ')
	guest 'printing status'
	wait_more 'DESKTOP-TEST: printing_status ' "$asked" || fail "the service did not ask lpstat after the reset"
	case "$(value printing_status)" in
	*'no cupsd'*) ;;
	*) fail "after the office profile and printing were reset, cupsd still runs: $(value printing_status)" ;;
	esac
	echo "PASS: with the office profile applied (its apps left out) and printing on, edel settings diff was empty and lpstat -r as ci said: $running; the reset stopped cupsd"
}

case_profile_creative() {
	# Creative (M7.6b part 3): with the seed's own sound.low_latency reset,
	# the profile's key, laid under the file, makes the compositor link
	# ci's PipeWire drop-in again (the sound case reads its quantum);
	# screen capture is the ScreenCast portal, which gives a stream of the
	# screen's size; pens reach apps through zwp_tablet_manager_v2, which
	# gives each tablet plugged in its zwp_tablet_v2 (the VM has none, so a
	# pen stays the seat feature's hardware row). Its apps are left out.
	[ "$(profile_get creative sound.low_latency)" = true ] || fail "profiles/creative.toml does not set sound.low_latency = true"
	off=$(count 'edel-compositor: low latency off')
	guest 'sound latency off'
	wait_more 'edel-compositor: low latency off' "$off" || fail "resetting the seed's sound.low_latency did not take ci's low-latency link out"
	on=$(count 'edel-compositor: low latency on')
	# shellcheck disable=SC2046 # one assignment a word
	profile_on creative $(without creative)
	wait_more 'edel-compositor: low latency on' "$on" || fail "with the creative profile named, the compositor did not link ci's PipeWire drop-in to the low-latency file"
	asked=$(count 'DESKTOP-TEST: sound_latency_link ')
	guest 'sound latency'
	wait_more 'DESKTOP-TEST: sound_latency_link ' "$asked" 10 || fail "the service did not read the low-latency link"
	[ "$(value sound_latency_ours)" = yes ] || fail "with the creative profile, ci's PipeWire drop-in is not linked to the low-latency file: $(value sound_latency_link)"
	asked=$(count 'DESKTOP-TEST: capture_screencast ')
	guest 'capture screencast'
	wait_more 'DESKTOP-TEST: capture_screencast ' "$asked" 60 || fail "the service did not hear back from the ScreenCast portal"
	stream=$(value capture_screencast | sed -n 's/.*screencast stream \([0-9][0-9]*\) \([0-9]*x[0-9]*\).*/\1 \2/p')
	[ -n "$stream" ] || fail "with the creative profile, the ScreenCast portal gave no stream: $(value capture_screencast)"
	[ "${stream#* }" = 1280x800 ] || fail "the screencast's stream is ${stream#* }, not the screen's 1280x800"
	case " $(value globals) " in
	*" zwp_tablet_manager_v2 "*) ;;
	*) fail "the compositor does not offer zwp_tablet_manager_v2, through which pens reach apps; wayland-info listed: $(value globals)" ;;
	esac
	off=$(count 'edel-compositor: low latency off')
	profile_off
	wait_more 'edel-compositor: low latency off' "$off" || fail "resetting the creative profile did not take ci's low-latency link out"
	echo "PASS: with the seed's key reset, the creative profile (its apps left out, the diff empty) linked ci's PipeWire drop-in to the low-latency file, the ScreenCast portal gave stream ${stream% *} of ${stream#* }, the compositor offers zwp_tablet_manager_v2, and the reset took the link out"
}

case_profile_gaming() {
	# Gaming (M7.6b part 3): a stand-in for Steam, the test client as
	# com.valvesoftware.Steam (ci/apps/make-repo.sh), which this host
	# serves as ci's Flathub, is installed by edel settings apply as the
	# profile asks, shows in the launcher, starts from it and maps its
	# window; the compositor offers tearing control. The gaming add-on's
	# devices are the profiles case's.
	app=$(profile_get gaming apps.installed)
	[ "$app" = com.valvesoftware.Steam ] || fail "profiles/gaming.toml brings $app, not Steam alone, which the stand-in stands for"
	profile_get gaming addons.installed | grep -qx gaming || fail "profiles/gaming.toml does not bring the gaming add-on"
	asked=$(count 'DESKTOP-TEST: gaming_standin ')
	guest 'gaming standin'
	wait_more 'DESKTOP-TEST: gaming_standin ' "$asked" || fail "the service did not point ci's Flathub at the stand-in"
	[ "$(value gaming_standin | cut -d' ' -f1)" = 0 ] || fail "adding the stand-in's remote for ci failed: $(value gaming_standin)"
	profile_on gaming
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher"
	launched=$(count 'edel-shell-ui: launched Steam')
	opened=$(count 'edel-compositor: mapped window steam')
	python3 ci/qmp.py type steam
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: launched Steam' "$launched" || fail "the launcher did not list the stand-in for Steam that edel settings apply installed"
	case "$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launched Steam' | tail -n 1)" in
	*flatpak*com.valvesoftware.Steam*) ;;
	*) fail "the stand-in was not started through flatpak run: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launched Steam' | tail -n 1)" ;;
	esac
	wait_more 'edel-compositor: mapped window steam' "$opened" 60 || fail "the stand-in for Steam did not map a window within 60 s"
	python3 ci/qmp.py screendump "$dir/profile-gaming.png"
	closed=$(count 'edel-compositor: unmapped window steam')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window steam' "$closed" || fail "Super+Q did not close the stand-in for Steam"
	case " $(value globals) " in
	*" wp_tearing_control_manager_v1 "*) ;;
	*) fail "the compositor does not offer wp_tearing_control_manager_v1; wayland-info listed: $(value globals)" ;;
	esac
	profile_off
	asked=$(count 'DESKTOP-TEST: gaming_standin_off ')
	guest 'gaming standin off'
	wait_more 'DESKTOP-TEST: gaming_standin_off ' "$asked" 60 || fail "the service did not take the stand-in out"
	case "$(value gaming_standin_off)" in
	*Steam*) fail "the stand-in for Steam is still installed for ci: $(value gaming_standin_off)" ;;
	esac
	echo "PASS: with the gaming profile, edel settings apply installed the stand-in for Steam from ci's Flathub (this host), the diff was then empty, the launcher started it with flatpak run and its window mapped (profile-gaming.png), the compositor offers tearing control, and the reset and clean-up left ci without it"
}

case_profile_developer() {
	# Developer (M7.6b part 4, M7.19): the profile brings the containers
	# add-on, built into this image, and no Flathub app (VSCodium comes in
	# the dev box, the dev-box case). As ci, an admin, podman imports our own container
	# image as edel:ci and runs echo ok in it; the diff is empty.
	profile_get developer addons.installed | grep -qx containers || fail "profiles/developer.toml does not bring the containers add-on"
	[ -s out/desktop-container/edel-container-x86_64.tar.gz ] || fail "out/desktop-container/edel-container-x86_64.tar.gz is missing; ci/build.sh desktop-test builds it"
	# shellcheck disable=SC2046 # one assignment a word
	profile_on developer $(without developer)
	asked=$(count 'DESKTOP-TEST: podman_run ')
	guest 'podman run'
	wait_more 'DESKTOP-TEST: podman_run ' "$asked" 180 || fail "podman did not answer within 180 s"
	ran=$(value podman_run)
	case "$ran" in
	'0 ok '*) ;;
	*) fail "podman run --rm edel:ci echo ok as ci, an admin, did not print ok: $ran" ;;
	esac
	asked=$(count 'DESKTOP-TEST: podman_clean ')
	guest 'podman clean'
	wait_more 'DESKTOP-TEST: podman_clean ' "$asked" 60 || fail "the service did not remove edel:ci"
	profile_off
	echo "PASS: with the developer profile applied, edel settings diff was empty and podman run --rm edel:ci echo ok, our own container image, printed ok as ci, an admin"
}

case_dev_box() {
	# The dev box (M7.17): distrobox, in the containers add-on, makes the
	# default box (its own distrobox.conf names the image) from the image
	# this host serves (ci/dev-box-files.sh), with no other network; a .deb
	# app and an AppImage installed in it show in the launcher by themselves,
	# which then offers two apps more, and the .deb's command runs from the
	# session's own PATH; the box stops once unused (M8.102). The add-on's
	# own Dev box, which makes the box on its first open, and VSCodium, which installs itself in the box on its
	# first open (M7.19), are in the launcher before, as this image builds
	# the add-on in; VSCodium itself is not installed here, as its packages
	# come from the internet, which the VM has not.
	shown=$(count 'edel-shell-ui: launcher shown, ')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown, ' "$shown" || fail "Super did not open the launcher"
	before=$(tr -d '\r' <"$log" | grep -aoE 'launcher shown, [0-9]+ apps' | tail -n 1 | grep -oE '[0-9]+')
	python3 ci/qmp.py key esc
	asked=$(count 'DESKTOP-TEST: dev_box_make ')
	guest 'dev box make'
	wait_more 'DESKTOP-TEST: dev_box_make ' "$asked" 600 || fail "the dev box was not made within 600 s"
	case "$(value dev_box_make)" in
	'0 dev '*) ;;
	*) fail "edel-dev-box, the launcher's Dev box, did not make the box dev with the add-on's defaults as ci: $(value dev_box_make)" ;;
	esac
	asked=$(count 'DESKTOP-TEST: dev_box_apps ')
	guest 'dev box apps'
	wait_more 'DESKTOP-TEST: dev_box_apps ' "$asked" 300 || fail "installing the .deb and the AppImage in the box took over 300 s"
	case "$(value dev_box_apps)" in
	'0 2 '*) ;;
	*) fail "the .deb app and the AppImage did not both install in the box and come to ~/.local/share/applications by themselves: $(value dev_box_apps)" ;;
	esac
	shown=$(count 'edel-shell-ui: launcher shown, ')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown, ' "$shown" || fail "Super did not open the launcher again"
	after=$(tr -d '\r' <"$log" | grep -aoE 'launcher shown, [0-9]+ apps' | tail -n 1 | grep -oE '[0-9]+')
	python3 ci/qmp.py type 'edel hello'
	sleep 1
	python3 ci/qmp.py screendump "$dir/dev-box-launcher.png"
	python3 ci/qmp.py key esc
	[ "$after" = $((before + 2)) ] || fail "the launcher offers $after apps after the box was made and its two apps installed, not $((before + 2)): the add-on's Dev box and VSCodium were there before, and the two are new"
	asked=$(count 'DESKTOP-TEST: dev_box_run ')
	guest 'dev box run'
	wait_more 'DESKTOP-TEST: dev_box_run ' "$asked" 120 || fail "the service did not run the box's apps"
	ran=$(value dev_box_run)
	case "$ran" in
	*'deb=hello from the dev box; app=hello from an AppImage') ;;
	*) fail "the .deb's command from the session's PATH and the AppImage in the box did not both say hello: $ran" ;;
	esac
	# A command-line agent's own box (M8.89, part c2), from the same image.
	asked=$(count 'DESKTOP-TEST: agent_box ')
	guest 'agent box'
	wait_more 'DESKTOP-TEST: agent_box ' "$asked" 180 || fail "the agent's box did not run its command within 180 s"
	boxed=$(value agent_box)
	case "$boxed" in
	'7 nothing folder folder then agent proposes 1 running 0 changes changed BoxWork/marker;'*) ;;
	*) fail "the agent's box must reach nothing of ci's but its copy of the folder, which waits for accept, propose its change, give the command's exit status and stop: $boxed" ;;
	esac
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'agent box page'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the agent box's page: $(value windows)"
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: settings_app_log ')
		guest 'settings app log'
		wait_more 'DESKTOP-TEST: settings_app_log ' "$seen" 10 || true
		value settings_app_log | grep -q 'edel-settings: apps proposal edel.box.standin shows 1' && break
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not list the agent box's one proposed change on its page: $(value settings_app_log)"
		sleep 1
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/agent-box.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	asked=$(count 'DESKTOP-TEST: agent_box_clean ')
	guest 'agent box clean'
	wait_more 'DESKTOP-TEST: agent_box_clean ' "$asked" 60 || fail "the service did not remove the agent's box"
	[ "$(value agent_box_clean)" = '0 0 0' ] || fail "edel-agent-box --remove left the box or its launcher entry: $(value agent_box_clean)"
	asked=$(count 'DESKTOP-TEST: dev_box_rest ')
	guest 'dev box rest'
	wait_more 'DESKTOP-TEST: dev_box_rest ' "$asked" 240 || fail "the service did not say whether the dev box stopped"
	rested=$(value dev_box_rest)
	case "$rested" in
	'0 after '*) ;;
	*) fail "the dev box still runs though nothing in it is used: $rested" ;;
	esac
	asked=$(count 'DESKTOP-TEST: dev_box_clean ')
	guest 'dev box clean'
	wait_more 'DESKTOP-TEST: dev_box_clean ' "$asked" 120 || fail "the service did not remove the box"
	[ "$(value dev_box_clean)" = '0 0' ] || fail "the box, its image or the add-on was not removed: $(value dev_box_clean)"
	echo "PASS: the launcher's Dev box made the default box from the add-on's own distrobox.conf on its first open, the .deb app and the AppImage installed in it took the launcher from $before to $after apps (dev-box-launcher.png), and $(echo "$ran" | sed 's/^path=[^;]*; //'); a stand-in agent in a box of its own (edel-agent-box) reached nothing of ci's home, session or commands but its copy of the one folder allowed, whose change reached the folder only after edel app accept, its proposal showed on its page in Settings (agent-box.png), and the box stopped when its command ended; the unused dev box stopped by itself (${rested#0 })"
}

case_app_command() {
	# The short app command (M10.19): ci finds, installs, lists, updates and
	# removes an app by its plain name, against a small repository made in
	# the VM in place of our own, first as an administrator, whose change
	# goes through apps.installed, then as someone who is none, whose does
	# not (/usr/libexec/edel-app-command-test says each thing that fails).
	asked=$(count 'DESKTOP-TEST: app_command app command: ')
	guest 'app command'
	wait_more 'DESKTOP-TEST: app_command app command: ' "$asked" 300 || fail "the app command's test did not end within 300 s"
	[ "$(value app_command)" = 'app command: 0 failed' ] ||
		fail "the app command: $(tr -d '\r' <"$log" | grep -a 'DESKTOP-TEST: app_command ' | sed 's/.*app_command //' | tr '\n' '|')"
	echo "PASS: ci found, installed, listed and removed an app by its plain name with app, in and out of apps.installed as an administrator and without it as someone who is none; two apps of one title changed nothing, and an undone update stayed until app update named it"
}

case_flatpak() {
	# Flatpak apps (M6.1): `edel settings set` lists io.mpv.Mpv in
	# apps.installed and makes ci an admin, as apps install for admins only,
	# and `edel settings apply` adds Flathub for ci and installs the app with
	# flatpak --user, which the download takes up to 900 s for, and no
	# polkitd runs after. Then mpv runs as ci in the session, and its window
	# maps on the compositor (kept as flatpak-mpv.png). `edel settings diff`
	# has nothing left to apply, and the key taken out again leaves the app
	# installed.
	asked=$(count 'DESKTOP-TEST: flatpak_apply ')
	start=$(date +%s)
	guest 'flatpak apps'
	wait_more 'DESKTOP-TEST: flatpak_apply ' "$asked" 900 ||
		fail "the Flatpak install did not finish in 900 s: edel settings apply never printed its status"
	status=$(value flatpak_apply | cut -d' ' -f1)
	[ "$status" = 0 ] || fail "edel settings apply ended with status $status: $(value flatpak_apply)"
	applied=$(date +%s)
	asked=$(count 'DESKTOP-TEST: flatpak_polkit ')
	guest 'flatpak polkit'
	wait_more 'DESKTOP-TEST: flatpak_polkit ' "$asked" || fail "the service did not check for polkitd"
	[ "$(value flatpak_polkit)" = none ] || fail "polkitd runs after a Flatpak install: $(value flatpak_polkit)"
	asked=$(count 'edel-compositor: mapped window .*mpv')
	guest 'flatpak run'
	wait_more 'edel-compositor: mapped window .*mpv' "$asked" 120 ||
		fail "mpv's window did not map within 120 s of flatpak run; the log is $(tr -d '\r' <"$log" | grep -a 'edel-compositor: mapped window' | tail -n 3 | tr '\n' '|')"
	mapped=$(date +%s)
	python3 ci/qmp.py screendump "$dir/flatpak-mpv.png"
	asked=$(count 'DESKTOP-TEST: flatpak_diff ')
	guest 'flatpak diff'
	wait_more 'DESKTOP-TEST: flatpak_diff ' "$asked" || fail "the service did not run edel settings diff"
	[ -z "$(value flatpak_diff)" ] ||
		fail "edel settings diff still has changes after the install: $(value flatpak_diff)"
	asked=$(count 'DESKTOP-TEST: ran flatpak default: ')
	closed=$(count 'edel-compositor: unmapped window .*mpv')
	guest 'flatpak default'
	wait_more 'DESKTOP-TEST: ran flatpak default: ' "$asked" || fail "the service did not reset apps.installed"
	wait_more 'edel-compositor: unmapped window .*mpv' "$closed" || fail "mpv's window did not close after flatpak default"
	echo "PASS: edel settings apply added Flathub for ci and installed io.mpv.Mpv with flatpak --user in $((applied - start)) s, mpv's window mapped $((mapped - applied)) s after flatpak run (flatpak-mpv.png), edel settings diff had nothing left, no polkitd ran, and the key taken out left the app installed"
}

case_ai_agents() {
	# AI agents (M7.9): the add-on, built into this image, brings its
	# Flatpak apps only while addons.installed names it, through apply's
	# own flatpak --user install, here from stand-ins this host serves as
	# ci's Flathub (ci/apps/make-repo.sh); one starts from the launcher; a
	# stand-in agent cannot run the host's commands and changes the
	# system only by a proposal, which waits for ci's password (M8.89,
	# part c) and which a reset undoes; dropping the add-on
	# leaves the diff empty, no file of it in /etc or /usr/lib/edel and no
	# process of its apps (flatpak ps, seen to list Newelle while it runs).
	# The add-on's only file is its feature file, the image's own list of
	# what it offers.
	python3 -I - features/ai-agents.toml <<-'EOF' || fail "features/ai-agents.toml is not an add-on of the two agents' Flatpak apps alone"
		import sys, tomllib
		f = tomllib.load(open(sys.argv[1], "rb"))
		assert f.get("addon") is True
		assert not f.get("packages") and not f.get("services") and not f.get("programs")
		assert f.get("flatpak") == ["com.jeffser.Alpaca", "io.github.qwersyk.Newelle"], f.get("flatpak")
	EOF
	[ ! -e features/ai-agents ] || fail "features/ai-agents/ exists; the add-on carries no files, so dropping it leaves none"
	asked=$(count 'DESKTOP-TEST: gaming_standin ')
	guest 'gaming standin'
	wait_more 'DESKTOP-TEST: gaming_standin ' "$asked" || fail "the service did not point ci's Flathub at the stand-ins"
	[ "$(value gaming_standin | cut -d' ' -f1)" = 0 ] || fail "adding the stand-ins' remote for ci failed: $(value gaming_standin)"
	# What an agent can reach (M8.92), said before it is on: the feature
	# file's caution under the add-on on Settings' Add-ons page, as a
	# screen reader finds it, and by edel settings set as it adds it.
	caution=$(sed -n 's/^caution = "\(.*\)"$/\1/p' features/ai-agents.toml)
	[ -n "$caution" ] || fail "features/ai-agents.toml has no caution"
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'agents page'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Add-ons page: $(value windows)"
	i=0
	while :; do
		a11y_tree io.github.alimardon123.edel.Settings 30
		# printf, as sh's echo would end the line at the label's "\n".
		printf '%s\n' "$tree" | grep -F 'label: ' | grep -qF "$caution" && break
		i=$((i + 1))
		[ "$i" -lt 5 ] || fail "a screen reader finds no label with the add-on's caution on the Add-ons page (offering it ended with $(value agents_offered)); it finds: $(echo "$tree" | tr '\n' ';')"
		sleep 1
	done
	python3 ci/qmp.py screendump "$dir/agents-caution.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	asked=$(count 'DESKTOP-TEST: agents_diff ')
	guest 'agents on'
	wait_more 'DESKTOP-TEST: agents_diff ' "$asked" 300 || fail "the service did not name the add-on and apply"
	case "$(value agents_plan)" in
	*'install com.jeffser.Alpaca, io.github.qwersyk.Newelle'*) ;;
	*) fail "with ai-agents in addons.installed, edel settings diff does not install its two apps: $(value agents_plan)" ;;
	esac
	[ "$(value agents_on | cut -d' ' -f1)" = 0 ] || fail "naming the add-on or applying failed: $(value agents_on)"
	case "$(value agents_said)" in
	*"ai-agents: $caution"*) ;;
	*) fail "edel settings set addons.installed+=ai-agents does not say what an agent can reach: $(value agents_said)" ;;
	esac
	[ -z "$(value agents_diff)" ] || fail "with the add-on applied, edel settings diff still has changes: $(value agents_diff)"
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher"
	launched=$(count 'edel-shell-ui: launched Newelle')
	opened=$(count 'edel-compositor: mapped window newelle')
	python3 ci/qmp.py type newelle
	python3 ci/qmp.py key ret
	wait_more 'edel-shell-ui: launched Newelle' "$launched" || fail "the launcher did not list the stand-in for Newelle that edel settings apply installed"
	case "$(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launched Newelle' | tail -n 1)" in
	*flatpak*io.github.qwersyk.Newelle*) ;;
	*) fail "the stand-in was not started through flatpak run: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: launched Newelle' | tail -n 1)" ;;
	esac
	wait_more 'edel-compositor: mapped window newelle' "$opened" 60 || fail "the stand-in for Newelle did not map a window within 60 s"
	python3 ci/qmp.py screendump "$dir/ai-agents.png"
	asked=$(count 'DESKTOP-TEST: agents_processes ')
	guest 'agents processes'
	wait_more 'DESKTOP-TEST: agents_processes ' "$asked" 30 || fail "the service did not ask flatpak ps"
	case " $(value agents_processes) " in
	*' io.github.qwersyk.Newelle '*) ;;
	*) fail "with Newelle's window up, flatpak ps as ci does not list it, so the no-process check could not fail: $(value agents_processes)" ;;
	esac
	closed=$(count 'edel-compositor: unmapped window newelle')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window newelle' "$closed" || fail "Super+Q did not close the stand-in for Newelle"
	# Closed by default (M8.89): shell-ui wrote Newelle's override at its
	# first login (it says so only when it writes, so the file is read,
	# not the log), and from its sandbox the stand-in reads nothing of ci's home;
	# the one folder allowed reaches it, and only that one.
	asked=$(count 'DESKTOP-TEST: agent_reach ')
	guest 'agent reach'
	wait_more 'DESKTOP-TEST: agent_reach ' "$asked" 60 || fail "the service did not look from the agent's sandbox"
	[ "$(value agent_reach)" = 'home no folder no' ] || fail "an agent with nothing allowed reaches ci's files: $(value agent_reach)"
	for line in '!home;' 'sockets=!ssh-auth;!gpg-agent;!session-bus;!system-bus;' 'org.freedesktop.Flatpak=none' 'org.freedesktop.secrets=none'; do
		case " $(value agent_override) " in
		*"$line"*) ;;
		*) fail "the stand-in for Newelle's override lacks $line, so it keeps the home, a key, the whole buses, the host's commands or the saved logins: $(value agent_override)" ;;
		esac
	done
	asked=$(count 'DESKTOP-TEST: agent_line ')
	guest 'agent folder'
	wait_more 'DESKTOP-TEST: agent_line ' "$asked" 60 || fail "the service did not allow the folder"
	[ "$(value agent_folder | cut -d' ' -f1)" = 0 ] || fail "edel settings set apps.folder, as ci, failed: $(value agent_folder)"
	case "$(value agent_line)" in
	*'folder ~/Projects,'*) ;;
	*) fail "shell-ui did not give the stand-in for Newelle the folder allowed: $(value agent_line)" ;;
	esac
	[ "$(value agent_copied)" = yes ] || fail "edel app copy did not make the agent's own copy of ~/Projects within 30 s"
	asked=$(count 'DESKTOP-TEST: agent_reach ')
	guest 'agent reach'
	wait_more 'DESKTOP-TEST: agent_reach ' "$asked" 60 || fail "the service did not look from the agent's sandbox again"
	[ "$(value agent_reach)" = 'home no folder yes' ] || fail "with ~/Projects allowed, the agent does not see its copy of that folder alone: $(value agent_reach)"
	# Part b: the agent's changes land after Accept, and Discard drops them.
	asked=$(count 'DESKTOP-TEST: agent_discarded ')
	guest 'agent copy'
	wait_more 'DESKTOP-TEST: agent_discarded ' "$asked" 120 || fail "the service did not change the agent's copy"
	case "$(value agent_changes)" in
	*'added Projects/new.txt'*'changed Projects/agent-marker'* | *'changed Projects/agent-marker'*'added Projects/new.txt'*) ;;
	*) fail "edel app changes does not list what the agent changed in its copy: $(value agent_changes)" ;;
	esac
	[ "$(value agent_untouched)" = yes ] || fail "the agent's changes reached ~/Projects before Accept"
	[ "$(value agent_accept | cut -d' ' -f1)" = 0 ] || fail "edel app accept, as ci, failed: $(value agent_accept)"
	[ "$(value agent_accepted)" = yes ] || fail "edel app accept did not put the agent's changes in ~/Projects"
	[ "$(value agent_discard | cut -d' ' -f1)" = 0 ] || fail "edel app discard, as ci, failed: $(value agent_discard)"
	[ "$(value agent_discarded)" = yes ] || fail "after edel app discard, ~/Projects lost a file or the agent's copy was not made again from it"
	# Part b2: an agent the launcher started that ends with changes left in
	# its copy is told, within the minute the launcher collects it.
	asked=$(count 'DESKTOP-TEST: agent_edit ')
	guest 'agent edit'
	wait_more 'DESKTOP-TEST: agent_edit ' "$asked" 60 || fail "the service did not change the agent's copy again"
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher again"
	opened=$(count 'edel-compositor: mapped window newelle')
	python3 ci/qmp.py type newelle
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: mapped window newelle' "$opened" 60 || fail "the stand-in for Newelle did not map its window again"
	told=$(count 'edel-shell-ui: agent io.github.qwersyk.Newelle notice shown, 1 changes')
	closed=$(count 'edel-compositor: unmapped window newelle')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window newelle' "$closed" || fail "Super+Q did not close the stand-in for Newelle again"
	wait_more 'edel-shell-ui: agent io.github.qwersyk.Newelle notice shown, 1 changes' "$told" 90 || fail "shell-ui did not tell that the agent left a change in its copy within 90 s of it ending: $(tr -d '\r' <"$log" | grep -a 'edel-shell-ui: agent ' | tail -n 1)"
	asked=$(count 'DESKTOP-TEST: agent_line ')
	guest 'agent folder reset'
	wait_more 'DESKTOP-TEST: agent_line ' "$asked" 60 || fail "the service did not take the folder away"
	case "$(value agent_line)" in
	*'folder none,'*) ;;
	*) fail "shell-ui did not take the folder away from the stand-in for Newelle: $(value agent_line)" ;;
	esac
	# Part c: from its sandbox the stand-in cannot run the host's doas
	# edel settings set it once ran; it proposes region.timezone instead,
	# which edel app proposal shows, Settings lists on its page, and which
	# is made only with ci's password and the digest of what was shown.
	asked=$(count 'DESKTOP-TEST: agent_proposal ')
	guest 'agent standin'
	wait_more 'DESKTOP-TEST: agent_proposal ' "$asked" 120 || fail "the stand-in agent did not propose"
	proposal=$(value agent_proposal)
	case "$proposal" in
	0\ *) fail "the stand-in agent ran the host's doas edel settings set from its sandbox: $proposal" ;;
	*' 0 0 tz=other '*'propose region.timezone="Asia/Tashkent"'*'digest '*) ;;
	*) fail "edel app proposal does not show the stand-in agent's proposal, or the time zone changed before it was confirmed: $proposal" ;;
	esac
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'agent proposal page'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on the stand-in agent's page: $(value windows)"
	i=0
	while :; do
		seen=$(count 'DESKTOP-TEST: settings_app_log ')
		guest 'settings app log'
		wait_more 'DESKTOP-TEST: settings_app_log ' "$seen" 10 || true
		value settings_app_log | grep -q 'edel-settings: apps proposal io.github.qwersyk.Newelle shows 1' && break
		i=$((i + 1))
		[ "$i" -lt 30 ] || fail "Settings did not list the agent's one proposed change on its page: $(value settings_app_log)"
		sleep 1
	done
	# Tab walks down to Make these changes, as a person without a mouse
	# does, and the page scrolls to it for the picture. Two presses a look,
	# so that Tab goes at most one button too far.
	i=0
	while :; do
		python3 ci/qmp.py key tab
		i=$((i + 1))
		[ $((i % 2)) -eq 0 ] || continue
		sleep 1
		seen=$(count 'DESKTOP-TEST: settings_app_log ')
		guest 'settings app log'
		wait_more 'DESKTOP-TEST: settings_app_log ' "$seen" 10 || true
		value settings_app_log | grep -q 'edel-settings: apps proposal io.github.qwersyk.Newelle focused' && break
		[ "$i" -lt 120 ] || fail "Tab did not reach Make these changes: $(value settings_app_log)"
	done
	sleep 1
	python3 ci/qmp.py screendump "$dir/agent-proposal.png"
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
	asked=$(count 'DESKTOP-TEST: agent_apply ')
	guest 'agent apply'
	wait_more 'DESKTOP-TEST: agent_apply ' "$asked" 180 || fail "the service did not confirm the proposal"
	applied=$(value agent_apply)
	case "$applied" in
	'wrong 67 tz=other stale 77 tz=other right 0 tz=Asia/Tashkent reset 0 tz=other after '*'proposes no change'*) ;;
	*) fail "a wrong password and a proposal changed after it was shown must leave the time zone, the right password make it, and the reset undo it (exit and zone each): $applied" ;;
	esac
	asked=$(count 'DESKTOP-TEST: agents_processes ')
	guest 'agents off'
	wait_more 'DESKTOP-TEST: agents_processes ' "$asked" 120 || fail "the service did not drop the add-on"
	[ "$(value agents_off | cut -d' ' -f1)" = 0 ] || fail "dropping the add-on or applying failed: $(value agents_off)"
	[ -z "$(value agents_left)" ] || fail "with the add-on dropped, edel settings diff still has changes: $(value agents_left)"
	[ -z "$(value agents_files)" ] || fail "with the add-on dropped, files of it are in /etc or /usr/lib/edel: $(value agents_files)"
	[ "$(value agents_processes)" = none ] || fail "with the add-on dropped, its apps still run: $(value agents_processes)"
	asked=$(count 'DESKTOP-TEST: gaming_standin_off ')
	guest 'gaming standin off'
	wait_more 'DESKTOP-TEST: gaming_standin_off ' "$asked" 60 || fail "the service did not take the stand-ins out"
	echo "PASS: the AI agents add-on's caution stood on the Add-ons page (agents-caution.png) and in what edel settings set said, and it brought nothing until addons.installed named it; then edel settings apply installed the stand-ins for Alpaca and Newelle from ci's Flathub (this host) with the diff then empty, the launcher started Newelle with flatpak run and its window mapped (ai-agents.png), flatpak ps listed it while it ran, from its sandbox it read nothing of ci's home until ~/Projects was allowed and then only its own copy of that folder, whose changes reached the folder only after edel app accept and which edel app discard made again from it, and once it ended with a change left shell-ui told so, its override took away the keys, the buses, the host's commands and the saved logins, from its sandbox the stand-in could not run the host's doas edel settings set, its proposed region.timezone showed in edel app proposal and on its page in Settings (agent-proposal.png) and changed nothing until ci's password confirmed it with the digest shown, a wrong password or a proposal changed after it was shown changed nothing, and the reset undid it, and dropping the add-on left the diff empty, no file of it in /etc or /usr/lib/edel and none of its apps running (flatpak ps)"
}

case_poweroff() {
	# A desktop powers off (2026-10-24), last in its part: with ci's session
	# open and Test A running in Flatpak's sandbox, `poweroff` must end the
	# VM within 60 s. Its portals and sandboxes outlive the login screen,
	# and OpenRC's killprocs hung on one waiting for the stopped document
	# portal; edel-leave ends them first, so the console must show its
	# line. /data itself stays "in use" at its unmount, as the add-ons'
	# images on it lie under /usr until mount-ro makes everything read-only.
	shown=$(count 'edel-shell-ui: launcher shown')
	python3 ci/qmp.py key meta_l
	wait_more 'edel-shell-ui: launcher shown' "$shown" || fail "Super did not open the launcher"
	opened=$(count 'edel-compositor: mapped window test-a')
	python3 ci/qmp.py type test
	python3 ci/qmp.py key ret
	wait_more 'edel-compositor: mapped window test-a' "$opened" 60 || fail "Test A did not map a window to power off with"
	guest 'power off'
	i=0
	while kill -0 "$qemu" 2>/dev/null; do
		i=$((i + 1))
		if [ "$i" -ge 60 ]; then
			tr -d '\r' <"$log" | tail -n 40
			fail "the desktop did not power off within 60 s of poweroff; the console's last lines are above"
		fi
		sleep 1
	done
	said=$(tr -d '\r' <"$log" | grep -a 'edel boot leave: ' | tail -n 1)
	[ -n "$said" ] || fail "the machine powered off without edel-leave ending the sessions (no 'edel boot leave:' line)"
	echo "PASS: with ci's session open and Test A running, poweroff ended the VM in $i s, and edel-leave ended the sessions first ($said)"
}


case_weak() {
	# A weak machine (M8.86), last in part D, after poweroff: the same
	# desktop image booted again from the same disk copy on 2 processors
	# and 2 GiB, with QEMU held to 2 of the runner's cores, and only the
	# measures that say how the machine feels, each against the `weak_`
	# key of the budget the other cases check: boot to the compositor
	# ready, the memory the desktop holds, the frames' p99 beyond the
	# median (the service measures all three at boot, as for the
	# compositor case), and Test A's first window with the page cache
	# dropped (the flatpak case's cold start). KVM on a fast runner
	# gives fewer cores, not an old processor's speed.
	stop_vm
	rm -f "$QMP" "$commands"
	boot_desktop out/desktop-weak.log 2 0,1
	if [ "$found" = 0 ] || grep -q 'DESKTOP-TEST: FAIL' "$log"; then
		tail -n 100 "$log"
		fail "the weak machine's desktop gave no results (out/desktop-weak.log)"
	fi
	asked=$(count 'DESKTOP-TEST: caches_dropped')
	guest 'drop caches'
	wait_more 'DESKTOP-TEST: caches_dropped' "$asked" || fail "the service did not drop the page cache on the weak machine"
	asked=$(count 'DESKTOP-TEST: app_start weak ')
	guest 'app start weak'
	wait_more 'DESKTOP-TEST: app_start weak ' "$asked" 60 || fail "the service did not time Test A's start on the weak machine in 60 s"
	start_ms=$(value 'app_start weak' | cut -d' ' -f1)
	[ "$start_ms" != timeout ] || fail "Test A mapped no window in 30 s on the weak machine: $(value 'app_start weak')"
	over=0
	rows=''
	check 'Boot to the compositor ready' "$(value ready_seconds)" weak_desktop_ready_seconds s
	check 'Memory the desktop holds, session idle' "$(value memory_held_mib)" weak_desktop_held_mib MiB
	check 'Time between frames, p99 beyond the median' "$(extra "$(value frame_p99_ms)" "$(value frame_p50_ms)")" weak_frame_p99_extra_ms ms
	check "Test A's first window, page cache dropped" "$start_ms" weak_flatpak_cold_ms ms
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		cat >>"$GITHUB_STEP_SUMMARY" <<-EOF
			### Weak machine (M8.86)

			The desktop image on 2 processors and 2 GiB, QEMU held to 2 of the runner's cores with KVM: fewer cores, not an old processor's speed.

			| Measure | Measured | Budget | Verdict |
			|---|---|---|---|
			$rows
			Frames: $(value frames), median $(value frame_p50_ms) ms between them; $(value ready_line).

		EOF
	fi
	[ "$over" = 0 ] || fail "the weak machine is over a weak_ budget in ci/budgets.toml"
	echo "PASS: on 2 processors and 2 GiB the compositor was ready in $(value ready_seconds) s, the desktop held $(value memory_held_mib) MiB, the frames' p99 came $(extra "$(value frame_p99_ms)" "$(value frame_p50_ms)") ms after the median and Test A's first window took $start_ms ms, every weak_ budget met"
}

case_descriptors() {
	# Files held open (M8.11, Sway #6310's "too many open files"): ten
	# windows open and close once to warm what the first ones make, then
	# the compositor's and shell-ui's open files are counted, twenty more
	# windows open and close, and they are counted again. A file kept per
	# window would add twenty; the budget allows fewer.
	limit=$(budget window_descriptors_left)
	ten() {
		windows=$(value windows)
		runs=$(count 'DESKTOP-TEST: open_ten_tier ')
		guest 'open ten'
		wait_more 'DESKTOP-TEST: open_ten_tier ' "$runs" 90 || fail "no word from the test service on the ten windows"
		i=0
		while [ "$(value windows)" != "$windows" ]; do
			i=$((i + 1))
			[ "$i" -lt 100 ] || fail "the ten windows did not all close: $(value windows)"
			sleep 0.2
		done
	}
	held() {
		asked=$(count 'DESKTOP-TEST: descriptors ')
		guest 'descriptors'
		wait_more 'DESKTOP-TEST: descriptors ' "$asked" || fail "the service did not count the open files"
		value descriptors
	}
	ten
	sleep 2
	before=$(held)
	ten
	ten
	sleep 2
	after=$(held)
	compositor=$((${after% *} - ${before% *}))
	shell=$((${after#* } - ${before#* }))
	echo "open files: the compositor ${before% *} then ${after% *}, shell-ui ${before#* } then ${after#* }, over twenty windows"
	[ "$compositor" -lt "$limit" ] ||
		fail "the compositor kept $compositor more files open after twenty windows closed (window_descriptors_left is $limit): a file kept per window"
	[ "$shell" -lt "$limit" ] ||
		fail "shell-ui kept $shell more files open after twenty windows closed (window_descriptors_left is $limit): a file kept per window"
	echo "PASS: twenty windows opened and closed left the compositor $compositor and shell-ui $shell more open files, under $limit"
}

case_flash() {
	# Windows that close at once (M8.21, the other projects' bugs review:
	# Cinnamon #340, Sway #7303's crash on close): forty windows open and
	# close one after another, each before the compositor draws a frame of
	# it, every other one before its first configure. The compositor and
	# shell-ui must run on as the same processes, every window that
	# mapped must unmap, and the windows line must be as it was.
	windows=$(value windows)
	pids() {
		asked=$(count 'DESKTOP-TEST: pids ')
		guest 'pids'
		wait_more 'DESKTOP-TEST: pids ' "$asked" || fail "the service did not say the desktop's processes"
		value pids
	}
	before=$(pids)
	mapped=$(count 'edel-compositor: mapped window flash at')
	unmapped=$(count 'edel-compositor: unmapped window flash')
	asked=$(count 'DESKTOP-TEST: flash ')
	guest 'flash'
	wait_more 'DESKTOP-TEST: flash ' "$asked" 60 || fail "no word from the test service on the forty windows"
	[ "$(value flash)" = "flashed 40 exit 0" ] || fail "edel-testclient --flash 40 did not end well: $(value flash)"
	sleep 2
	after=$(pids)
	[ "$after" = "$before" ] ||
		fail "the desktop's processes changed while forty windows opened and closed at once: compositor and shell-ui $before before, $after after"
	maps=$(($(count 'edel-compositor: mapped window flash at') - mapped))
	unmaps=$(($(count 'edel-compositor: unmapped window flash') - unmapped))
	[ "$maps" -ge 1 ] && [ "$maps" = "$unmaps" ] ||
		fail "of the forty windows that closed at once, $maps mapped and $unmaps unmapped"
	[ "$(value windows)" = "$windows" ] || fail "the windows line changed: \"$windows\" before, \"$(value windows)\" after"
	echo "PASS: forty windows closed before a frame of theirs was drawn, every other one before its first configure; the compositor and shell-ui ran on as the same processes ($after), $maps mapped and $unmaps unmapped, and the windows line was as before"
}

case_another_base() {
	# Your apps survive another base (M8.13a), last in its part, after
	# flatpak: ci leaves a setting of mpv's in ~/.var/app/io.mpv.Mpv, the
	# guest syncs, and the power is pulled (QEMU stopped), as a poweroff of
	# this desktop image hung at OpenRC's "Terminating remaining
	# processes" twice on 2026-10-24, which is its own finding, not this
	# case's. The disk then gets a new system: every
	# partition the image holds but the data partition is written again
	# from it, so the root, slot A and the boot's state are ones no system
	# has started, and only the data partition is the first system's. The
	# stand-in base is the same image's root, never started (the default
	# taken, docs/ROADMAP.md); the seam is the data partition, whose
	# layout, user ids and Flatpak installations edel::places owns. The
	# new system must list mpv for ci, map mpv's window with the title the
	# setting gives, and have nothing to apply in edel settings diff.
	asked=$(count 'DESKTOP-TEST: another_base_left ')
	guest 'another base leave'
	wait_more 'DESKTOP-TEST: another_base_left ' "$asked" || fail "the service did not leave mpv's setting"
	value another_base_left | grep -q 'title=edel-another-base' ||
		fail "ci's mpv setting was not written: $(value another_base_left)"
	stop_vm
	image="$dir/edel-desktop-x86_64.img"
	parts=$(sfdisk -d "$image" 2>/dev/null | sed -n 's/^\([^ ]*[0-9]\) : start= *\([0-9]*\), size= *\([0-9]*\),.*/\1 \2 \3/p' | sed "s|^$image||")
	echo "$parts" | grep -q '^4 ' || fail "the image's partition table has no data partition: $parts"
	echo "$parts" | while read -r n start size; do
		[ "$n" != 4 ] || continue
		sfdisk -d "$grown" 2>/dev/null | grep -q "^$grown$n : start= *$start, size= *$size," ||
			{ echo "partition $n is not where the image has it"; exit 1; }
		dd if="$image" of="$grown" bs=4M iflag=skip_bytes,count_bytes oflag=seek_bytes skip=$((start * 512)) \
			seek=$((start * 512)) count=$((size * 512)) conv=notrunc status=none
	done || fail "the new system could not be written over the first one's partitions"
	rm -f "$QMP" "$commands"
	keep_vm=1 run_vm out/desktop-another-base.log 'DESKTOP-TEST: (done|FAIL)' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga none -device virtio-vga,max_outputs=2 \
		-device virtio-keyboard-pci -device virtio-tablet-pci -device virtio-mouse-pci \
		-qmp unix:"$QMP",server=on,wait=off \
		-serial unix:"$commands",server=on,wait=off \
		-drive if=none,id=disk0,format=raw,file="$grown" \
		-device virtio-blk-pci,drive=disk0,bootindex=0
	if [ "$found" = 0 ] || grep -q 'DESKTOP-TEST: FAIL' "$log"; then
		tail -n 100 "$log"
		fail "the new system on the first one's data partition gave no results (out/desktop-another-base.log)"
	fi
	tr -d '\r' <"$log" 2>/dev/null | grep -qa 'edel update: slot A confirmed' || fail "the new system did not confirm its own slot A"
	asked=$(count 'DESKTOP-TEST: another_base_apps ')
	guest 'another base apps'
	wait_more 'DESKTOP-TEST: another_base_apps ' "$asked" 60 || fail "the service did not list ci's apps"
	case " $(value another_base_apps) " in
	*' io.mpv.Mpv '*) ;;
	*) fail "the new system does not list mpv for ci: $(value another_base_apps)" ;;
	esac
	asked=$(count 'edel-compositor: mapped window edel-another-base ')
	guest 'flatpak run'
	wait_more 'edel-compositor: mapped window edel-another-base ' "$asked" 120 ||
		fail "mpv did not map with the title its setting gives within 120 s; the log is $(tr -d '\r' <"$log" | grep -a 'edel-compositor: mapped window' | tail -n 3 | tr '\n' '|')"
	python3 ci/qmp.py screendump "$dir/another-base-mpv.png"
	asked=$(count 'DESKTOP-TEST: flatpak_diff ')
	guest 'flatpak diff'
	wait_more 'DESKTOP-TEST: flatpak_diff ' "$asked" || fail "the service did not run edel settings diff"
	[ -z "$(value flatpak_diff)" ] ||
		fail "edel settings diff has changes on the new system: $(value flatpak_diff)"
	echo "PASS: a new system on the first one's data partition listed mpv for ci, mapped it with the title ci's setting gives (another-base-mpv.png), and edel settings diff had nothing to apply"
}

# backup_said PATTERN [TRIES]: asks the guest for Settings' backup log until a
# line matches PATTERN (grep -E), up to TRIES tries (15 by default) 2 s apart,
# and prints the last matching line; returns 1 when none does. The guest joins
# the log's lines with `;`, so they are split here.
backup_said() {
	# Its own counter: wait_more sets i.
	tries=0
	while :; do
		asked=$(count 'DESKTOP-TEST: backup_log ')
		guest 'backup log'
		wait_more 'DESKTOP-TEST: backup_log ' "$asked" || return 1
		hit=$(value backup_log | tr ';' '\n' | grep -E "$1" | tail -n 1)
		if [ -n "$hit" ]; then
			echo "$hit"
			return 0
		fi
		tries=$((tries + 1))
		[ "$tries" -lt "${2:-15}" ] || return 1
		sleep 2
	done
}

# backup_box NAME: NAME's X Y W H, window-relative in logical px, from the
# newest `backup group places` line (M8.83); nothing when there is none.
backup_box() {
	backup_said 'edel-settings: backup group places day ' | sed -n "s/.* $1 \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p"
}

# open_backup: opens Settings on its Backup page and sets x, y, w and h to
# the window's place, as case_updates does for its page.
open_backup() {
	opened=$(count 'edel-compositor: mapped window Settings')
	guest 'backup window'
	wait_more 'edel-compositor: mapped window Settings' "$opened" 60 || fail "Settings did not open on its Backup page: $(value windows)"
	place=$(tr -d '\r' <"$log" | sed -n 's/.*mapped window Settings.* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	set -- $place
	x=$1 y=$2 w=$3 h=$4
	sleep 3
}

# close_settings: Super+Q on Settings, which must close it.
close_settings() {
	closed=$(count 'edel-compositor: unmapped window Settings')
	python3 ci/qmp.py key meta_l-q
	wait_more 'edel-compositor: unmapped window Settings' "$closed" || fail "Super+Q did not close Settings"
}

case_history() {
	# History in Settings (M8.83), last in part A, as it boots the disk it
	# installed. On this ext4 desktop the Backup page says in one sentence that
	# the machine keeps no history, and its card at the top is the card token's
	# colour, checked as case_updates checks its page. Then edel install puts
	# the running image on the second disk the main boot gave the VM, and that
	# disk boots alone: its page lists two points or more, the newest holding a
	# marker the case deletes, and Choose file's chooser, opened in that point
	# (GTK's, through the portal), brings the file back under its own name,
	# owned by ci. Last, the page at Compact width, 366 px, as power's check does
	# it (settings-backup-compact.png).
	open_backup
	backup_said 'backup page read edel backup list, exit 0, 0 points' >/dev/null ||
		fail "the Backup page did not read edel backup list as no points on ext4: $(value backup_log)"
	backup_said 'edel-settings: backup page says This machine keeps no history of your files' >/dev/null ||
		fail "the Backup page did not say on ext4 that the machine keeps no history: $(value backup_log)"
	shot settings-backup-ext4 $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the Backup page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"
	# The card at the top, the same place and rule as case_updates' check.
	area=$((w - 204))
	clamp=$((area < 704 ? area : 704))
	card_x=$((x + 204 + (area - clamp) / 2 + 32 + clamp - 64 - 40))
	shot settings-backup-ext4 $card_x $((y + 120)) "$(token card)" >/dev/null ||
		fail "the Backup page has no card at the top at $card_x,$((y + 120)) in the card token's #$(token card)"
	close_settings

	# The running image onto the second disk, which the main boot gave the VM
	# as vdb. The service runs edel install in the background; 180 s at most.
	guest 'history install'
	wait_for 'DESKTOP-TEST: history_install ' 180 || fail "edel install onto the second disk did not finish in 180 s"
	case "$(value history_install)" in
	"0 "*) ;;
	*) fail "edel install onto the second disk did not exit 0: $(value history_install)" ;;
	esac

	# The installed disk alone: the main VM stops, and this boot runs the test
	# service on the disk edel install wrote, as the desktop test does on its own.
	stop_vm
	rm -f "$QMP" "$commands"
	desktop_disk=$history_disk
	# What it writes stays, as the restore's restart below needs (M8.84).
	snapshot=
	boot_desktop out/desktop-history.log 4
	if [ "$found" = 0 ] || grep -q 'DESKTOP-TEST: FAIL' "$log"; then
		tail -n 100 "$log"
		fail "the installed disk gave no results (out/desktop-history.log)"
	fi
	wait_for 'edel-data: mounted /data' 60 || fail "the installed disk did not mount /data in 60 s"

	# A point before the marker, the marker, and the point holding it, which
	# the service deletes the marker from.
	guest 'history marker'
	wait_for 'DESKTOP-TEST: history_marker ' 120 || fail "the marker's point was not taken in 120 s"
	marker=$(value history_marker)
	point=${marker%% *}
	case "$marker" in
	"$point gone") ;;
	*) fail "the marker's point is not the newest one: $marker" ;;
	esac

	# The page, opened on the installed disk: at least two points, and a place
	# for each part of its Restore group.
	open_backup
	read_line=$(backup_said 'backup page read edel backup list, exit 0, [0-9]+ points') ||
		fail "the Backup page did not read its points: $(value backup_log)"
	points=$(echo "$read_line" | sed -n 's/.*exit 0, \([0-9]*\) points.*/\1/p')
	[ "${points:-0}" -ge 2 ] || fail "the Backup page lists $points points, not at least 2: $read_line"
	box=$(backup_box file)
	[ -n "$box" ] || fail "the Backup page logged no place for its file row: $(value backup_log)"
	for part in day time folder; do
		[ -n "$(backup_box "$part")" ] || fail "the Backup page logged no $part place: $(value backup_log)"
	done
	shot settings-backup $((x + w - 40)) $((y + h - 40)) "$(token window)" >/dev/null ||
		fail "the Backup page at $((x + w - 40)),$((y + h - 40)) is not the window token's #$(token window)"

	# Choose file: the chooser (the portal's, its title Restore a file from ...)
	# opens in the point, and Ctrl+L, the name and Return take the file.
	set -- $box
	fx=$1 fy=$2 fw=$3 fh=$4
	chooser=$(count 'edel-compositor: mapped window Restore a file')
	python3 ci/qmp.py click $((x + fx + fw / 2)) $((y + fy + fh / 2))
	wait_more 'edel-compositor: mapped window Restore a file' "$chooser" 30 ||
		fail "Choose file did not open the chooser: $(value windows)"
	opened_at=$(backup_said 'edel-settings: backup chooser opened at .* for a file') ||
		fail "the Backup page did not log where its chooser opened: $(value backup_log)"
	case "$opened_at" in
	*"$point"*) ;;
	*) fail "the chooser did not open in the point $point: $opened_at" ;;
	esac
	sleep 2
	python3 ci/qmp.py screendump "$dir/settings-backup-chooser.png"
	python3 ci/qmp.py key ctrl-l
	python3 ci/qmp.py type 'marker-history.txt'
	python3 ci/qmp.py key ret

	# Restore ran as the person, from the point the file came from; the file is
	# back under its own name, with the marker and ci as its owner.
	backup_said "backup restore /home/ci/marker-history.txt from $point, exit 0" >/dev/null ||
		fail "Restore did not bring /home/ci/marker-history.txt back from $point: $(value backup_log)"
	python3 ci/qmp.py screendump "$dir/settings-backup-restored.png"
	asked=$(count 'DESKTOP-TEST: history_check ')
	guest 'history check'
	wait_more 'DESKTOP-TEST: history_check ' "$asked" || fail "the service did not read the restored file"
	[ "$(value history_check)" = 'edel-history-marker owner ci' ] ||
		fail "the restored file is not the marker owned by ci: $(value history_check)"
	close_settings

	# The backup disk (M8.84, part b): ci is made an administrator, as a person
	# is for an erase (doas lets the admin group run edel), then the page offers
	# the USB stick the VM gave it, as /dev/sda. Use this disk... opens the
	# passphrase twice (typed with the keyboard, which reaches the group's
	# controls below the Restore part), Erase asks ci's password in its dialog,
	# and the make erases the stick and sends the first point, which the page
	# then shows as plugged in.
	# A password an app saves before that first backup (M8.84): it opens with
	# a key outside ci's home, which the restore below must bring back too.
	guest 'keyring store'
	wait_for 'DESKTOP-TEST: keyring_store ' 60 || fail "the service did not store a secret before the backup"
	case "$(value keyring_store)" in
	"0 "*) ;;
	*) fail "oo7-cli store failed as ci before the backup: $(value keyring_store)" ;;
	esac
	guest 'backup disk admin on'
	wait_for 'DESKTOP-TEST: backup_disk_admin ' 60 || fail "ci was not made an administrator in 60 s"
	case "$(value backup_disk_admin)" in
	"0 "*) ;;
	*) fail "edel settings apply did not make ci an administrator: $(value backup_disk_admin)" ;;
	esac
	open_backup
	backup_said 'edel-settings: backup disk group offers 1 disks' >/dev/null ||
		fail "the Backup page offered no disk to back up to: $(value backup_log)"
	backup_said 'edel-settings: backup disk places choose ' >/dev/null ||
		fail "the Backup page logged no place for its disk choice: $(value backup_log)"
	# Day has the keyboard; Tab moves it to Time, the file and folder buttons,
	# the disk choice and Use this disk..., which Return presses.
	sleep 2
	python3 ci/qmp.py key tab tab tab tab tab
	python3 ci/qmp.py key ret
	sleep 1
	python3 ci/qmp.py type 'edel-ci-backup'
	python3 ci/qmp.py key tab
	python3 ci/qmp.py type 'edel-ci-backup'
	python3 ci/qmp.py key tab tab
	sleep 1
	python3 ci/qmp.py screendump "$dir/settings-backup-disk-erase.png"
	erase_started=$(date +%s)
	python3 ci/qmp.py key ret
	# The password question is a sheet in Settings' log (M8.112).
	backup_said 'edel-settings: sheet open Erase the backup disk' 30 >/dev/null ||
		fail "Erase and back up did not open its password sheet: $(value backup_log)"
	# The sheet's entry takes the keyboard once it is drawn.
	sleep 1
	python3 ci/qmp.py type 'edel-desktop-test'
	python3 ci/qmp.py key ret
	backup_said 'edel-settings: backup disk make /dev/sda, exit 0' 30 >/dev/null ||
		fail "edel backup disk make /dev/sda did not exit 0 in 120 s: $(value backup_log)"
	made=$(( $(date +%s) - erase_started ))
	backup_said 'edel-settings: backup disk group shows .*, .* · .* GB, last 20.*, plugged yes' >/dev/null ||
		fail "the Backup page does not show the backup disk by its name and size, plugged in with a point: $(value backup_log)"
	python3 ci/qmp.py screendump "$dir/settings-backup-disk.png"
	guest 'backup disk admin off'
	wait_for 'DESKTOP-TEST: backup_disk_off ' 60 || fail "ci was not taken back out of the admin group"
	case "$(value backup_disk_off)" in
	"0") ;;
	*) fail "edel settings reset did not take ci back out of the admin group: $(value backup_disk_off)" ;;
	esac
	close_settings

	# The damage check (M8.85): a file of ci's that no backup holds is damaged
	# on the disk, the check finds it, and shell-ui, started again, tells ci
	# once, in one notification; the Backup page names it.
	guest 'damage'
	wait_for 'DESKTOP-TEST: damage ' 180 || fail "the damage check did not end in 180 s"
	case "$(value damage)" in
	"checked "*", 1 damaged; "*) ;;
	*) fail "the damage check did not find ci's one damaged file: $(value damage)" ;;
	esac
	told=$(count 'edel-shell-ui: damaged notice shown, 1 files')
	guest 'kill panel'
	wait_more 'edel-shell-ui: damaged notice shown, 1 files' "$told" ||
		fail "shell-ui did not tell ci of the damaged file"
	sleep 1
	python3 ci/qmp.py screendump "$dir/damaged-notice.png"
	open_backup
	backup_said 'edel-settings: backup damage group shows .*, 1 files' >/dev/null ||
		fail "the Backup page does not name the damaged file: $(value backup_log)"
	python3 ci/qmp.py screendump "$dir/settings-backup-damaged.png"
	close_settings
	guest 'damage gone'

	# Compact (366 px, maximized, on an empty workspace), as power's check does
	# it: the page fits, with the sidebar folded away.
	python3 ci/qmp.py key meta_l-4
	i=0
	while [ "$(value windows | cut -d" " -f1)" != 0 ]; do
		i=$((i + 1))
		[ "$i" -lt 50 ] || fail "Super+4 did not show an empty workspace: $(value windows)"
		sleep 0.2
	done
	scaled=$(count 'edel-compositor: output Virtual-1 scale 3.5')
	guest 'scale 3.5'
	wait_more 'edel-compositor: output Virtual-1 scale 3.5' "$scaled" || fail "displays.Virtual-1.scale = 3.5 was not followed"
	open_backup
	python3 ci/qmp.py key meta_l-m
	sleep 3
	compact=$(value windows | grep -o 'Settings[^@]*@[0-9]*,[0-9]*,[0-9]*x[0-9]*' | tail -n 1)
	[ -n "$compact" ] || fail "Settings is not in the windows line: $(value windows)"
	set -- $(echo "$compact" | sed 's/.*@//; s/[,x]/ /g')
	cx=$1 cy=$2 cw=$3 ch=$4
	[ "$((cx + cw))" -le 366 ] || fail "the Backup page does not fit at Compact width: Settings reaches $((cx + cw)) px on a 366 px screen ($compact)"
	mid=$(((cy + ch / 2) * 7 / 2))
	shot settings-backup-compact $(((cx + 8) * 7 / 2)) "$mid" "$(token window)" >/dev/null ||
		fail "the Backup page at Compact width has no page margin at its left edge (the sidebar did not fold away?)"
	shot settings-backup-compact $(((cx + cw - 8) * 7 / 2)) "$mid" "$(token window)" >/dev/null ||
		fail "the Backup page at Compact width is cut off at its right edge"
	close_settings
	scaled=$(count 'edel-compositor: output Virtual-1 scale 1$')
	guest 'scale default'
	wait_more 'edel-compositor: output Virtual-1 scale 1$' "$scaled" || fail "unsetting the scale did not bring scale 1 back"
	python3 ci/qmp.py key meta_l-1

	# Everyone back from that backup disk (M8.84, part c), on the same disk
	# once ci is gone from it: live logs in by itself, the Welcome's account
	# page offers the restore, and the passphrase and Return bring ci back and
	# restart, which ends this VM (-no-reboot).
	guest 'nobody'
	wait_for 'DESKTOP-TEST: nobody ' 60 || fail "ci was not taken away in 60 s"
	case "$(value nobody)" in
	"gone "[0-9]*) ;;
	*) fail "the computer still has ci, or no live: $(value nobody)" ;;
	esac
	# Its own counter: welcome_has sets i.
	tries=0
	until welcome_has 'welcome page language'; do
		tries=$((tries + 1))
		[ "$tries" -lt 6 ] || {
			python3 ci/qmp.py screendump "$dir/welcome-restore-failed.png"
			guest 'greeter log'
			sleep 2
			fail "the Welcome did not open for live on a computer nobody has an account on (welcome-restore-failed.png): $(value welcome_log)"
		}
	done
	welcome_window
	sleep 2
	python3 ci/qmp.py key ret
	welcome_has 'welcome page keyboard' || fail "Return did not go on to the keyboard page: $(value welcome_log)"
	sleep 2
	python3 ci/qmp.py key ret
	welcome_has 'welcome page account' || fail "Return did not go on to the account page: $(value welcome_log)"
	welcome_find account 'account places restore' || fail "the account page offers no restore: $(value welcome_log)"
	python3 ci/qmp.py screendump "$dir/welcome-account-restore.png"
	welcome_click account 'account places restore'
	welcome_has 'welcome page restore' || fail "Restore from a backup disk did not open its page: $(value welcome_log)"
	welcome_has 'welcome backup disks 1' || fail "the restore page does not show the backup disk: $(value welcome_log)"
	sleep 2
	python3 ci/qmp.py type 'edel-ci-backup'
	python3 ci/qmp.py screendump "$dir/welcome-restore.png"
	restore_began=$(date +%s)
	python3 ci/qmp.py key ret
	i=0
	while kill -0 "$qemu" 2>/dev/null; do
		i=$((i + 1))
		[ "$i" -lt 180 ] || {
			python3 ci/qmp.py screendump "$dir/welcome-restore-failed.png"
			welcome_has restore || true
			fail "the restore did not end in a restart within 180 s (welcome-restore-failed.png): $(value welcome_log)"
		}
		sleep 1
	done
	restore_s=$(($(date +%s) - restore_began))
	stop_vm
	rm -f "$QMP" "$commands"
	boot_desktop out/desktop-restored.log 4
	if [ "$found" = 0 ] || grep -q 'DESKTOP-TEST: FAIL' "$log"; then
		tail -n 100 "$log"
		fail "ci did not log in to the restored computer (out/desktop-restored.log)"
	fi
	guest 'restored'
	wait_for 'DESKTOP-TEST: restored ' 60 || fail "the service did not say what the restore brought back"
	[ "$(value restored)" = 'ci 1000 password 1 admin 1 left none disk kept' ] ||
		fail "ci is not back as the backup had them, an administrator with a password: $(value restored)"
	guest 'history check'
	wait_for 'DESKTOP-TEST: history_check ' 60 || fail "the service did not read the marker on the restored computer"
	[ "$(value history_check)" = 'edel-history-marker owner ci' ] ||
		fail "ci's file did not come back with the restore: $(value history_check)"
	guest 'keyring lookup'
	wait_for 'DESKTOP-TEST: keyring_lookup ' 60 || fail "the service did not read the saved password on the restored computer"
	saved=$(value keyring_lookup | sed 's/ *$//')
	[ "$saved" = edel-keyring-test ] ||
		fail "the password an app saved before the backup does not open after the restore: $saved"
	echo "PASS: the Backup page said on ext4 that the machine keeps no history, its card in the card token's colour (settings-backup-ext4.png); edel install put the running image on a second disk that booted alone and mounted /data; the page then listed $points points with its places for day, time, file and folder, and Choose file's chooser opened in the point $point (settings-backup.png, settings-backup-chooser.png); Restore brought marker-history.txt back from $point under its own name, owned by ci (settings-backup-restored.png); and at Compact width, 366 px maximized, the page fit with the sidebar folded away (settings-backup-compact.png); and the Backup page offered the stick as /dev/sda, erased it with a passphrase typed twice behind ci's password, made its first backup in ${made} s, and showed it plugged in (settings-backup-disk-erase.png, settings-backup-disk.png); a file damaged on the disk was found by the check, told in one notification and named on the page (damaged-notice.png, settings-backup-damaged.png); then, with ci gone from that disk, the Welcome's account page offered the restore, and the stick's passphrase brought ci back with their id, password, administrator's right and file, and the password an app had saved, and restarted, in ${restore_s} s (welcome-account-restore.png, welcome-restore.png)"
}

[ "$#" -gt 0 ] || set -- background completion dmabuf floating titlebar tiling depth text cursor console pointer outputs compositor panel xwayland layers animations descriptors flash shortcuts workspaces windows launcher menu-shapes menu-files menu-folders search-bar quick switcher presets own-presets buttons styles scroll sandbox activation taskbar app-windows force-quit task-manager own-terminal own-files dock pins panels panel-edit dockhide snap fullscreen keyboard settings settings-panels settings-workspaces settings-appearance settings-wallpaper settings-theme settings-shortcuts settings-unknown factory-reset welcome theme display sound network firewall power updates portal keyring own-bars capture tray scheme terminal contrast scale taps respawn workspaces-dynamic app-workspaces web-app input-method default-apps app-permissions in-use location office-fonts release-pictures wakeups device-power screen-off saver memory profiles profile-office profile-creative profile-developer dev-box profile-gaming app-command flatpak suspend another-base
# Every case is a case_NAME function, so this list is the functions
# themselves and cannot miss one (the sandbox case was once left out).
cases=$(sed -n 's/^case_\([a-z_]*\)() {$/\1/p' "$0" | tr '_' '-' | sort | tr '\n' ' ')
for c in "$@"; do
	case "$c" in
	rollback) [ "$#" = 1 ] || { echo "rollback runs alone: it restarts the VM"; exit 1; } ;;
	another-base) [ "$c" = "$(eval echo \"\${$#}\")" ] || { echo "another-base runs last: it stops the VM"; exit 1; } ;;
	weak) [ "$c" = "$(eval echo \"\${$#}\")" ] || { echo "weak runs last: it boots the VM again"; exit 1; } ;;
	history) [ "$c" = "$(eval echo \"\${$#}\")" ] || { echo "history runs last in part A: it boots the disk it installed"; exit 1; } ;;
	live) [ "$#" = 1 ] || { echo "live runs alone: it boots the released image"; exit 1; } ;;
	fresh) [ "$#" = 1 ] || { echo "fresh runs alone: it boots the released image"; exit 1; } ;;
	*)
		case " $cases" in
		*" $c "*) ;;
		*)
			echo "unknown case $c; the cases are $cases"
			exit 1
			;;
		esac
		;;
	esac
done

# live (M3.6): the released desktop image as a USB stick, on a screen
# without 3D, which Mesa draws on with llvmpipe by itself; edel-boot-ok's
# "Started in" line comes once the session's compositor showed a frame.
if [ "$*" = live ]; then
	dir=out/desktop-live
	log=out/desktop-live.log
	QMP="$dir/qmp.sock"
	mkdir -p "$dir"
	rm -f "$QMP" "$dir"/*.png
	# A sparse copy rather than -snapshot, so a failure can show what the
	# stick wrote on its data partition (M5.28a).
	stick="$dir/stick.img"
	cp --sparse=always out/edel-x86_64.img "$stick"
	# A stick bigger than the image, as people's are: its first boot makes
	# slot B and grows the data partition (crates/edel/src/boot.rs).
	truncate -s +6G "$stick"
	flush_copy "$stick"
	# stick_logs: the session's, greetd's and the system's logs from the
	# stick's data partition (partition 4), which /home and /var live on.
	stick_logs() {
		stop_vm
		partition_out "$stick" 4 "$dir/data.img"
		# The VM was stopped with /data mounted, so the copy's journal is
		# not written back; debugfs cannot read it until e2fsck replays it.
		e2fsck -fy "$dir/data.img" >/dev/null 2>&1 || true
		. ci/names.sh
		people=$(debugfs -R "ls -p /home" "$dir/data.img" 2>&1 | awk -F/ '$6 != "." && $6 != ".." && $6 != "" { print "/home/" $6 }')
		for f in $(for p in $people; do echo "$p/$home_session_log"; done) /var/log/greetd.log "$system_log"; do
			echo "== $f on the stick"
			debugfs -R "cat $f" "$dir/data.img" 2>&1 | tail -n 80
		done
	}
	# A blank USB disk beside the stick, which Settings' installer page
	# installs on (M6.6a), so what it installs is somebody's own Edel OS
	# on a USB disk (M8.99); zeros written to it stay holes. 16 GB, so its
	# data partition, beside two 4 GiB slots, holds the default apps and
	# the desktop add-on, as a real disk does.
	. ci/names.sh
	target="$dir/target.img"
	rm -f "$target"
	truncate -s 16G "$target"
	# target_data: the installed disk's data partition (partition 4),
	# copied to $dir/target-data.img for debugfs; false while there is none.
	target_data() {
		partition_out "$target" 4 "$dir/target-data.img" || return 1
		e2fsck -fy "$dir/target-data.img" >/dev/null 2>&1 || true
	}
	# esp_id: the volume serial of the target's start-up partition, which
	# each install's mkfs.vfat makes new. The installer writes that
	# partition last (#500), so an install is done once the serial is new
	# and the firmware's file, BOOTX64.EFI, has its size in its folder
	# entry (bytes 28 to 31 of the 32 that begin with its 8.3 name).
	esp_id() {
		partition_out "$target" 1 "$dir/target-esp.img" 2>/dev/null || return 0
		od -An -tx1 -j67 -N4 "$dir/target-esp.img" | tr -d ' \n'
	}
	esp_done() {
		[ "$(esp_id)" != "$1" ] || return 1
		at=$(grep -abo 'BOOTX64 EFI' "$dir/target-esp.img" | head -n 1 | cut -d: -f1)
		[ -n "$at" ] || return 1
		[ "$(od -An -tu4 -j$((at + 28)) -N4 "$dir/target-esp.img" | tr -d ' ')" -gt 0 ]
	}
	# install_done OLD_ESP USER SHOT HOW: waits until the install that began
	# after the start-up partition's serial was OLD_ESP has written its
	# boot loader, then reads the data partition once, which must hold
	# USER's first password. The installer unmounts the data partition
	# before it writes the boot loader (installer.rs), so that look sees
	# the install whole; looking at the data partition every 10 s while
	# it was written took about 13 s a look. SHOT names the pictures,
	# HOW the install in a failure.
	install_done() {
		i=0
		until esp_done "$1"; do
			i=$((i + 1))
			if [ "$i" -ge 300 ]; then
				python3 ci/qmp.py screendump "$dir/$3-failed.png"
				stick_logs
				fail "Settings' installer page $4 wrote no boot loader within 900 s ($3-plan.png, $3-failed.png)"
			fi
			sleep 3
		done
		target_data && debugfs -R "cat ${first_passwords#/data}" "$dir/target-data.img" 2>/dev/null | grep -q "^$2:\\\$6\\\$" || {
			stick_logs
			fail "Settings' installer page $4 wrote its boot loader, but the data partition holds no first password for $2"
		}
	}
	# question_number NAME: reads the number off the question before an
	# install (M8.114), from the screen as a person does, into $number.
	question_number() {
		i=0
		until number=$(python3 ci/qmp.py screendump "$dir/$1.png" && python3 ci/qmp.py number "$dir/$1.png") && [ "$number" != none ]; do
			i=$((i + 1))
			if [ "$i" -gt 45 ]; then
				stick_logs
				fail "the question before the install did not show a number within 90 s ($1.png)"
			fi
			sleep 2
		done
	}
	# stick_file FILE: a file of the stick's data partition, such as a
	# session's log, read from a copy while the stick runs (the journal
	# replayed on the copy), as it is written there.
	# Not the whole partition, which took about 20 s a look (#614): its
	# file system's metadata, journal included (e2image), with the journal
	# replayed on that copy, names the log's size and blocks, and the
	# blocks are read from the stick itself, where ext4 writes a file's
	# data before the journal names it.
	stick_file() {
		looked=$(date +%s%N)
		start=$(sfdisk -d "$stick" 2>/dev/null | sed -n 's/^[^ ]*[^0-9]4 : start= *\([0-9]*\),.*/\1/p')
		rm -f "$dir/data-meta.img"
		e2image -r -o $((start * 512)) "$stick" "$dir/data-meta.img" 2>/dev/null
		copied=$(date +%s%N)
		e2fsck -fy -E journal_only "$dir/data-meta.img" >/dev/null 2>&1 || true
		checked=$(date +%s%N)
		file=$1
		bs=$(debugfs -R stats "$dir/data-meta.img" 2>/dev/null | sed -n 's/^Block size: *\([0-9]*\).*/\1/p')
		size=$(debugfs -R "stat $file" "$dir/data-meta.img" 2>/dev/null | sed -n 's/.*  Size: \([0-9]*\).*/\1/p' | head -n 1)
		# In a file, as the callers run it in pipes and $(...).
		echo "$(((copied - looked) / 1000000)) $(((checked - copied) / 1000000))" >>"$dir/session-looks"
		# No log yet (the session has not started), or the copy failed.
		[ -n "$bs" ] && [ -n "$size" ] || return 0
		# The log's extents (debugfs ex): the leaves map its blocks to the
		# disk's; a block in no extent, or in an unwritten one, reads as
		# zeros, as the file system would read it.
		debugfs -R "ex $file" "$dir/data-meta.img" 2>/dev/null | python3 -I -c '
import re, sys
disk, start, block, size = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4])
leaf = re.compile(r"^\s*(\d+)/\s*(\d+)\s+\d+/\s*\d+\s+(\d+)\s*-\s*(\d+)\s+(\d+)\s*-\s*\d+\s+\d+(.*)$")
out = bytearray(size)
with open(disk, "rb") as f:
    for line in sys.stdin:
        m = leaf.match(line)
        if not m or m[1] != m[2] or "Uninit" in m[6]:
            continue
        first, last, at = int(m[3]), int(m[4]), int(m[5])
        for n in range(first, last + 1):
            if n * block >= size:
                break
            f.seek(start + (at + n - first) * block)
            piece = f.read(min(block, size - n * block))
            out[n * block:n * block + len(piece)] = piece
sys.stdout.buffer.write(bytes(out))
' "$stick" $((start * 512)) "$bs" "$size"
	}
	# stick_session: the session's log of the person on the stick, live
	# until the disk of bea's own takes its place (M8.99).
	person=live
	stick_session() {
		stick_file "/home/$person/$home_session_log"
	}
	# lap NAME: how long the live walk took since the last lap, so the
	# lane's slow stretches show in CI's log.
	lap_at=$(date +%s)
	: >"$dir/session-looks"
	lap() {
		echo "  live: $1 took $(($(date +%s) - lap_at)) s; $(awk '{ n++; c += $1; k += $2 } END { printf "%d looks at the session log, %d ms copying and %d checking", n, c, k }' "$dir/session-looks")"
		lap_at=$(date +%s)
		: >"$dir/session-looks"
	}
	# until_said WHAT SECONDS LINE COMMAND...: waits until COMMAND's output
	# holds LINE.
	until_said() {
		what=$1 limit=$2 line=$3
		shift 3
		i=0
		until "$@" | grep -qa "$line"; do
			i=$((i + 2))
			if [ "$i" -gt "$limit" ]; then
				python3 ci/qmp.py screendump "$dir/until-failed.png"
				"$@" | tail -n 40
				fail "$what did not show within $limit s: no line \"$line\" (until-failed.png)"
			fi
			sleep 2
		done
	}
	# packs_on DATA: the hardware packs (M8.17d) beside the slot of an
	# installed disk's data partition, those the image carries.
	packs_on() {
		for version in $(debugfs -R "ls -p $addons_dir_on_data" "$1" 2>/dev/null | awk -F/ '$6 != "." && $6 != ".." && $6 != "" { print $6 }'); do
			debugfs -R "ls -p $addons_dir_on_data/$version" "$1" 2>/dev/null | awk -F/ '$7 > 0 { print $6 }'
		done | sed -n 's/\.ext4$//p' | while read -r pack; do
			! grep -q '^hardware = ' "features/$pack.toml" || echo "$pack"
		done
	}
	# settings_open NAME: types settings in the launcher and waits until
	# the compositor maps one more Settings window than before (M8.15a's
	# CI lane: no fixed 25 s wait), then gives the installer page 5 s to
	# list the disks and look for a settings file, which it does after
	# the window shows.
	settings_open() {
		before=$(stick_session | grep -ac 'edel-compositor: mapped window Settings')
		python3 ci/qmp.py key meta_l
		sleep 3
		python3 ci/qmp.py type settings
		sleep 1
		python3 ci/qmp.py key ret
		i=0
		until [ "$(stick_session | grep -ac 'edel-compositor: mapped window Settings')" -gt "$before" ]; do
			i=$((i + 2))
			if [ "$i" -gt 60 ]; then
				python3 ci/qmp.py screendump "$dir/$1-failed.png"
				fail "Settings did not open from the launcher within 60 s ($1-failed.png)"
			fi
			sleep 2
		done
		echo "  Settings mapped about $i s after Return in the launcher ($1)"
		sleep 5
	}
	# What the runner brings to the try walk: after the boot, its share
	# of processor time spent waiting on disks or taken by its own host,
	# with the boot's longest waits (stamped log).
	load_before=$(host_load)
	# Online: the stick carries the default apps of our own repository and
	# not Firefox (images/edel.toml's carry_apps, M8.108), which edel-apps
	# installs from Flathub once NetworkManager says the VM is online.
	vm_stamp=1 keep_vm=1 run_vm "$log" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-qmp unix:"$QMP",server=on,wait=off \
		-device qemu-xhci,id=xhci \
		-drive if=none,id=stick,format=raw,file="$stick" \
		-device usb-storage,bus=xhci.0,drive=stick,removable=on,bootindex=0 \
		-drive if=none,id=target,format=raw,file="$target",detect-zeroes=unmap \
		-device usb-storage,bus=xhci.0,drive=target,removable=on
	if [ "$found" = 0 ]; then
		cat "$log"
		stick_logs
		fail "the desktop image started from a USB stick did not confirm its slot"
	fi
	started=$(walk_boot_seconds "$log")
	echo "$load_before $(host_load)" | awk -v s="$started" '{ all = $4 - $1 + 1
		printf "  the boot took %s s from /init; the runner waited on disks %.0f percent of its processor time and gave %.0f percent to its host; its longest waits:\n", s, 100 * ($5 - $2) / all, 100 * ($6 - $3) / all }'
	boot_gaps "$log" 6
	grep -a 'edel boot live: ' "$log" | tr -d '\r'
	tr -d '\r' <"$log" 2>/dev/null | grep -qa 'edel boot live: started from a removable disk, sd[a-z]*, so live logs in by itself' ||
		fail "edel boot live did not take the USB stick for one"
	tr -d '\r' <"$log" 2>/dev/null | grep -qa "edel boot live: Install Edel OS is first in live's panel and in the launcher" ||
		fail "edel boot live did not put the install button in the stick's panel"
	python3 ci/qmp.py screendump "$dir/live.png"
	size=$(python3 ci/qmp.py size "$dir/live.png")
	w=${size% *} h=${size#* }
	panel=$(token panel)
	# The session starts after the slot is confirmed, and a runner busy
	# with the other lane draws late: up to a minute for the panel.
	i=0
	until shot live $((w / 2)) $((h - 10)) "$panel" >/dev/null; do
		i=$((i + 1))
		if [ "$i" -ge 6 ]; then
			tr -d '\r' <"$log" | tail -n 100
			stick_logs
			fail "$((w / 2)),$((h - 10)) on the ${w}x$h screen is not the panel's #$panel: nobody logged in by themselves"
		fi
	done
	lap "starting the stick"
	walk try "seconds=$started" || fail "starting the stick took longer than its budget (walk try, docs/REVIEW-experience.md)"
	# The first start (M6.12): live's session opens Settings' Welcome,
	# which on a stick asks Try or Install first, Install taking Return.
	# Return opens Settings on its installer page and closes the Welcome,
	# which leaves its stamp, so it opens once; Super+Q closes Settings.
	i=0
	until stick_session | grep -qa 'edel-settings: welcome page start'; do
		i=$((i + 5))
		if [ "$i" -gt 120 ]; then
			python3 ci/qmp.py screendump "$dir/welcome-failed.png"
			stick_session | grep -a 'welcome\|edel-settings' | tail -n 20
			fail "the stick's first start did not open the Welcome on Try or Install within 120 s (welcome-failed.png)"
		fi
		sleep 5
	done
	sleep 3
	python3 ci/qmp.py screendump "$dir/welcome-stick.png"
	walk_steps=0
	press key ret
	i=0
	until stick_session | grep -qa 'edel-settings: install page shown'; do
		i=$((i + 5))
		if [ "$i" -gt 60 ]; then
			python3 ci/qmp.py screendump "$dir/welcome-install-failed.png"
			stick_session | grep -a 'welcome\|edel-settings' | tail -n 20
			fail "Return on the Welcome's Install Edel OS did not open Settings' installer page within 60 s (welcome-stick.png, welcome-install-failed.png)"
		fi
		sleep 5
	done
	stick_session | grep -qa 'edel-settings: welcome install chosen' ||
		fail "Settings' installer page opened, but not from the Welcome's Install Edel OS"
	python3 ci/qmp.py screendump "$dir/welcome-install.png"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	# The whole screen drawn, not only what changed: the framebuffer
	# driver the stick may run on shows only the areas a frame names, and
	# leaves the rest black. Since M5.10c4b the stick shows the default
	# wallpaper there (Hills), not the background's one colour, so the
	# middle must be neither black nor the background.
	background=$(token background)
	middle=$(shot live $((w / 2)) $((h / 2)) '!000000') ||
		fail "$((w / 2)),$((h / 2)) is black: the screen was drawn only in part"
	[ "$middle" != "$background" ] ||
		fail "$((w / 2)),$((h / 2)) is the background's #$background: the default wallpaper did not show"
	# What boot-test checked on the laptop stick until the desktop took
	# its place (2026-10-06): linux-lts from USB, /data, the version, the
	# guard on the hardware watchdog, the report on the EFI system
	# partition (printed after the write), and ssh shipped off.
	for line in 'Welcome to Edel OS' 'edel update: slot A confirmed' 'edel-data: mounted /data' \
		"Edel OS ${EDEL_VERSION:-0.1}, channel " 'edel guard: using the hardware watchdog' \
		'edel report: wrote /EFI/edel/report.toml on the EFI system partition'; do
		i=0
		while ! tr -d '\r' <"$log" 2>/dev/null | grep -qaF "$line" && [ "$i" -lt 60 ]; do
			i=$((i + 1))
			sleep 1
		done
		tr -d '\r' <"$log" 2>/dev/null | grep -qaF "$line" || fail "the stick's serial log has no \"$line\""
	done
	! tr -d '\r' <"$log" 2>/dev/null | grep -qa 'Starting sshd' || fail "the desktop stick started sshd, but images/edel.toml ships ssh off"
	lap "the Welcome, the screen and the serial log"
	# The default apps on the first connection (2026-12-11): edel-apps
	# says which it waits for, Firefox alone as the stick carries the others
	# (M8.108), then installs it into the stick's data partition, within 20
	# minutes.
	tr -d '\r' <"$log" 2>/dev/null | grep -qa 'edel-apps: org.mozilla.firefox install once this machine is online' ||
		fail "edel-apps did not say that Firefox alone installs once the stick is online: $(tr -d '\r' <"$log" | grep -a 'edel-apps: ' | head -n 3)"
	i=0
	until tr -d '\r' <"$log" 2>/dev/null | grep -qa 'edel-apps: installed the default apps'; do
		i=$((i + 10))
		if [ "$i" -gt 1200 ]; then
			tr -d '\r' <"$log" | grep -a 'edel-apps\|edel update' | tail -n 20
			fail "edel-apps did not install the default apps within 1200 s of the stick's desktop"
		fi
		# Shift each minute, so the idle session does not lock.
		[ $((i % 60)) -ne 0 ] || python3 ci/qmp.py key shift
		sleep 10
	done
	apps_seconds=$i
	echo "  edel-apps installed the default apps in about $apps_seconds s after the desktop started"
	lap "the default apps"
	# The browser (M6.2): Super, "firefox" and Return start the default
	# apps' Firefox from the stick's own installation, and its window
	# must map within 180 s, which the session's log on the stick says;
	# Super+Q closes it.
	python3 ci/qmp.py key meta_l
	sleep 2
	python3 ci/qmp.py type firefox
	sleep 1
	python3 ci/qmp.py key ret
	i=0
	until stick_session | grep -qa 'edel-compositor: mapped window .*[Ff]irefox'; do
		i=$((i + 10))
		if [ "$i" -gt 180 ]; then
			python3 ci/qmp.py screendump "$dir/firefox-failed.png"
			stick_session | grep -a 'launched\|mapped window\|firefox\|flatpak' | tail -n 20
			fail "Firefox from the default apps did not map within 180 s on the stick (firefox-failed.png)"
		fi
		sleep 10
	done
	firefox_seconds=$i
	python3 ci/qmp.py screendump "$dir/firefox.png"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	# The store (M6.4): Super, "bazaar" and Return start Bazaar from the
	# default apps; its window must map within 120 s.
	python3 ci/qmp.py key meta_l
	sleep 2
	python3 ci/qmp.py type bazaar
	sleep 1
	python3 ci/qmp.py key ret
	i=0
	until stick_session | grep -qai 'edel-compositor: mapped window .*bazaar'; do
		i=$((i + 10))
		if [ "$i" -gt 120 ]; then
			python3 ci/qmp.py screendump "$dir/store-failed.png"
			stick_session | grep -ai 'launched\|mapped window\|bazaar\|flatpak' | tail -n 20
			fail "the store, Bazaar, did not map within 120 s on the stick (store-failed.png)"
		fi
		sleep 10
	done
	store_seconds=$i
	python3 ci/qmp.py screendump "$dir/store.png"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	lap "Firefox and the store"
	# A terminal tool and the stick's own settings (M8.108), as live types
	# them: `app install` brings jq from Alpine in live's home and it runs;
	# live may set the time zone, put back after, choose an add-on (its
	# download is the A/B test's, as this image trusts no test key), and is
	# refused ssh and making itself an administrator. What each said lies
	# in live's home, read below with the apps' files.
	python3 ci/qmp.py key meta_l
	sleep 2
	python3 ci/qmp.py type terminal
	sleep 1
	python3 ci/qmp.py key ret
	sleep 5
	# A line at a time, as a slow VM drops keys of a long one.
	while IFS= read -r line; do
		python3 ci/qmp.py type "$line"
		python3 ci/qmp.py key ret
		sleep 1
	done <<-'END'
		app install jq >tool-said 2>&1; jq --version >tool-ran
		doas edel settings set region.timezone=Asia/Tashkent >zone-said 2>&1
		doas edel settings apply >>zone-said 2>&1; date +%z >zone-now
		doas edel settings reset region.timezone; doas edel settings apply
		doas edel settings set services.ssh=true >ssh-said 2>&1 || echo refused >ssh-refused
		echo ci | doas edel settings first-boot --user eve --new-password-stdin >eve-said 2>&1 || echo refused >eve-refused
		doas edel settings set addons.installed+=printing >addon-said 2>&1 && edel settings get addons.installed | grep printing >addon-chosen
		doas edel settings set addons.installed-=printing >>addon-said 2>&1; edel settings get addons.installed | grep -c printing >addon-left
		sync; echo done >tools-done; sync
	END
	sleep 60
	python3 ci/qmp.py screendump "$dir/tool.png"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	# A web app (M6.4): an address typed in the launcher offers to make it
	# an app, first; Return makes it and starts it, Firefox with a profile
	# and an app id of its own, so it is a window of its own, which the
	# compositor names by that id.
	python3 ci/qmp.py key meta_l
	sleep 2
	python3 ci/qmp.py type example.org
	sleep 2
	python3 ci/qmp.py key ret
	i=0
	until stick_session | grep -qa 'edel-compositor: window .* belongs to app edel-web-example-org'; do
		i=$((i + 10))
		if [ "$i" -gt 180 ]; then
			python3 ci/qmp.py screendump "$dir/web-app-failed.png"
			stick_session | grep -a 'web app\|launched\|mapped window\|belongs to app' | tail -n 20
			fail "the web app made from the launcher did not map as its own window within 180 s (web-app-failed.png)"
		fi
		sleep 10
	done
	web_app_seconds=$i
	stick_session | grep -qa 'edel-shell-ui: web app example.org added' ||
		fail "the web app's window mapped, but the launcher did not say it made example.org an app"
	python3 ci/qmp.py screendump "$dir/web-app.png"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	# The default apps' installation (M6.2a): Flatpak's triggers build the
	# icon cache when the apps are installed, if gtk-update-icon-cache is there,
	# which GTK apps showing app icons read (shell-ui reads the files). Partition 4
	# is copied and checked as stick_logs does, so the running stick is
	# left alone.
	partition_out "$stick" 4 "$dir/apps-data.img"
	e2fsck -fy "$dir/apps-data.img" >/dev/null 2>&1 || true
	icon_cache=$(debugfs -R "stat /edel/apps/exports/share/icons/hicolor/icon-theme.cache" "$dir/apps-data.img" 2>&1)
	case $icon_cache in
	*"File not found"* | '') fail "the default apps' installation has no icon cache (Flatpak's trigger did not run)" ;;
	esac
	# The store, the editor and the files app come from our own repository
	# (M10.13), each with its own libraries; Firefox alone from Flathub.
	for id in $(sed -n 's/^flatpak_own = \[\(.*\)\]/\1/p' features/apps.toml | tr -d '",'); do
		case $(debugfs -R "ls -p /edel/apps/runtime/$id.Libs/x86_64" "$dir/apps-data.img" 2>&1) in
		*"File not found"* | '') fail "$id did not come from our own repository onto the stick: its libraries, $id.Libs, are not there" ;;
		esac
	done
	# The store (M6.4): the live person's Flatpak remotes hold Flathub, added
	# at login from the image's own file, which the store lists apps from.
	remotes=$(debugfs -R "cat /home/live/.local/share/flatpak/repo/config" "$dir/apps-data.img" 2>/dev/null)
	case $remotes in
	*'[remote "flathub"]'*) ;;
	*) fail "the live session did not add Flathub from the image's file, so the store lists nothing" ;;
	esac
	# The terminal tool and the settings live typed above (M8.108).
	said() { debugfs -R "cat /home/live/$1" "$dir/apps-data.img" 2>/dev/null; }
	[ "$(said tools-done)" = done ] || fail "live's commands in the terminal did not end within 60 s (tool.png)"
	case $(said tool-ran) in
	jq-*) ;;
	*) fail "app install jq did not give live a jq that runs: $(said tool-said)" ;;
	esac
	[ "$(said zone-now)" = +0500 ] || fail "live could not set the stick's time zone: $(said zone-said)"
	[ "$(said ssh-refused)" = refused ] || fail "live could turn ssh on, which stays with an administrator: $(said ssh-said)"
	[ "$(said eve-refused)" = refused ] || fail "live could make itself an administrator of the stick with first-boot: $(said eve-said)"
	[ -n "$(said addon-chosen)" ] || fail "live could not choose the printing add-on: $(said addon-said)"
	[ "$(said addon-left)" = 0 ] || fail "live could not take the printing add-on out again: $(said addon-said)"
	echo "  live installed and ran $(said tool-ran) in the terminal, set the time zone, chose an add-on and took it out, and was refused ssh and an administrator's account"
	rm -f "$dir/apps-data.img"
	lap "the web app and the default apps' files"
	# The question before an install (M8.114), asked for in a terminal with
	# --yes: a wrong number does not do, Escape is no, and the disk is as
	# it was. The devices a keyboard could be made with stay root's.
	# The blank disk is the one of 16 GiB, whatever the kernel names it.
	python3 ci/qmp.py key meta_l
	sleep 2
	python3 ci/qmp.py type terminal
	sleep 1
	python3 ci/qmp.py key ret
	sleep 5
	while IFS= read -r line; do
		python3 ci/qmp.py type "$line"
		python3 ci/qmp.py key ret
		sleep 1
	done <<-'END'
		ls -l /dev/uinput /dev/uhid >asked-devices 2>&1; test -w /dev/uinput || test -w /dev/uhid || echo closed >asked-closed
		echo 'format = 1' >asked.toml; echo '[users.eve]' >>asked.toml; echo 'admin = true' >>asked.toml
		disk=$(grep -lx 33554432 /sys/block/sd*/size | cut -d/ -f4)
		echo ci | doas edel install /dev/$disk --settings asked.toml --yes --new-password-stdin >asked-said 2>&1; echo $? >asked-ended; sync
	END
	question_number question-asked
	python3 ci/qmp.py type "$(printf '%04d' $(((1$number + 1) % 10000)))"
	python3 ci/qmp.py key ret
	sleep 2
	question_number question-wrong
	python3 ci/qmp.py key esc
	i=0
	until asked=$(stick_file /home/live/asked-ended) && [ -n "$asked" ]; do
		i=$((i + 1))
		if [ "$i" -gt 20 ]; then
			python3 ci/qmp.py screendump "$dir/question-failed.png"
			stick_logs
			fail "edel install did not end within 60 s of the no to its question (question-failed.png)"
		fi
		sleep 3
	done
	python3 ci/qmp.py screendump "$dir/question-no.png"
	[ "$asked" = 3 ] || fail "edel install ended with $asked, not 3, after a no to its question: $(stick_file /home/live/asked-said)"
	[ -z "$(sfdisk -d "$target" 2>/dev/null)" ] || fail "the disk was partitioned after a no to the question before the install"
	[ "$(stick_file /home/live/asked-closed)" = closed ] || fail "live may write a device that makes a keyboard: $(stick_file /home/live/asked-devices)"
	echo "  the question before an install took no wrong number, and a no left the disk as it was"
	python3 ci/qmp.py key meta_l-q
	sleep 3
	lap "the question before an install"
	# Settings' installer page (M6.6a), by keyboard alone as a person
	# could: the launcher opens Settings, which on a stick opens on the
	# page with the login name taking the keys; Return moves on, and on
	# the second password shows the plan and gives the keys to Erase and
	# install, whose question wants the number it shows. The blank disk is
	# the only one offered, as the stick never is.
	settings_open install-page
	python3 ci/qmp.py screendump "$dir/install-page.png"
	press type ali
	press key ret
	press type edel-install-test
	press key ret
	press type edel-install-test
	press key ret
	sleep 20
	python3 ci/qmp.py screendump "$dir/install-plan.png"
	first_esp=$(esp_id)
	press key ret
	question_number install-question
	press type "$number"
	press key ret
	install_began=$(date +%s)
	install_done "$first_esp" ali install "on the blank disk"
	lap "the first install"
	echo "  the first install took about $(($(date +%s) - install_began)) s from its confirmation to its boot loader, the default apps' copy included"
	walk install-page "steps=$walk_steps" || fail "installing from Settings' installer page took more steps than its budget (walk install-page, docs/REVIEW-experience.md)"
	sleep 5
	python3 ci/qmp.py screendump "$dir/install-done.png"
	installed=$(debugfs -R "cat ${data_dir#/data}/$settings_name" "$dir/target-data.img" 2>/dev/null)
	echo "$installed" | sed 's/^/  installed settings: /'
	echo "$installed" | grep -q '^\[users.ali\]' || fail "the installed settings file has no [users.ali]"
	echo "$installed" | grep -q '^admin = true' || fail "ali is not an administrator in the installed settings file"
	! echo "$installed" | grep -q 'classic' || fail "the installed settings file names Classic, which applies anyway"
	! echo "$installed" | grep -q 'edel-install-test' || fail "the password is in the installed settings file"
	# The desktop add-on the stick runs goes straight beside the new slot,
	# in its version's folder, not to be tried (M8.17c), written before
	# the boot loader, so the look install_done took holds it whole.
	carried=''
	size=''
	for version in $(debugfs -R "ls -p $addons_dir_on_data" "$dir/target-data.img" 2>/dev/null | awk -F/ '$6 != "." && $6 != ".." && $6 != "" { print $6 }'); do
		found=$(debugfs -R "ls -p $addons_dir_on_data/$version" "$dir/target-data.img" 2>/dev/null | awk -F/ '$6 == "desktop.ext4" { print $7 }')
		[ -n "$found" ] && carried=$version size=$found
	done
	if [ -z "$carried" ] || [ "${size:-0}" -eq 0 ]; then
		debugfs -R "ls -l $addons_dir_on_data" "$dir/target-data.img" 2>&1 | sed 's/^/  target addons: /'
		stick_logs
		fail "the installed disk has no desktop add-on beside its slot"
	fi
	lap "the installed disk's files and add-on"
	echo "PASS: the installed disk holds the desktop add-on in $addons_dir/$carried"
	# Use a settings file (M6.6b): a FAT stick holding a settings file
	# (ci/desktop/install-file.toml, which names the computer and bea) is
	# plugged in, and Settings, opened again, finds it and gives the keys
	# to Use it; Return uses it, so only bea's password is asked before
	# the plan, and the same disk is installed again from the file.
	python3 ci/qmp.py key meta_l-q
	sleep 3
	old_esp=$(esp_id)
	cp out/install-file.img "$dir/install-file.img"
	python3 ci/qmp.py plug filestick "$PWD/$dir/install-file.img"
	sleep 5
	settings_open install-file
	python3 ci/qmp.py screendump "$dir/install-file.png"
	python3 ci/qmp.py key ret
	sleep 2
	python3 ci/qmp.py type edel-file-test
	python3 ci/qmp.py key ret
	python3 ci/qmp.py type edel-file-test
	python3 ci/qmp.py key ret
	sleep 20
	python3 ci/qmp.py screendump "$dir/install-file-plan.png"
	python3 ci/qmp.py key ret
	question_number install-file-question
	python3 ci/qmp.py type "$number"
	python3 ci/qmp.py key ret
	install_done "$old_esp" bea install-file "from the settings file on the stick"
	sleep 5
	python3 ci/qmp.py screendump "$dir/install-file-done.png"
	stop_vm
	# The default apps the stick installed came along, so the machine
	# has them without downloading them again.
	case "$(debugfs -R "stat /edel/apps/exports/share/icons/hicolor/icon-theme.cache" "$dir/target-data.img" 2>&1)" in
	*"File not found"* | '') stick_logs; fail "the disk installed from the file has no default apps: the installer's copy of them failed" ;;
	esac
	installed=$(debugfs -R "cat ${data_dir#/data}/$settings_name" "$dir/target-data.img" 2>/dev/null)
	echo "$installed" | sed 's/^/  installed from the file: /'
	echo "$installed" | grep -q '^# desktop-test.sh live (M6.6b)' || fail "the installed settings file lost the file's own comment"
	echo "$installed" | grep -q 'hostname = "from-file"' || fail "the installed settings file has not the file's computer name"
	echo "$installed" | grep -q '^\[users.bea\]' || fail "the installed settings file has no [users.bea]"
	! echo "$installed" | grep -q 'users.ali' || fail "the installed settings file names ali, though the file named its person"
	! echo "$installed" | grep -q 'edel-file-test' || fail "the password is in the installed settings file"
	slots=$(sfdisk -d "$target" | grep -c 'start=')
	[ "$slots" = 4 ] || fail "the installed disk has $slots partitions, not 4"
	# The installed disk without its stick, plugged in as a removable USB disk, as a
	# machine installed onto a USB disk is (M6.17): the mark edel install
	# left makes it no stick, so its first boot applies the answers, the
	# greeter asks who logs in, live is never made, and ssh stays off.
	installed_log=out/desktop-installed.log
	# A second blank disk, fixed as a computer's own, waits beside it for
	# the install from it (M8.99).
	packs=$(packs_on "$dir/target-data.img")
	[ "$(echo "$packs" | wc -w)" -ge 4 ] || {
		debugfs -R "ls -l $addons_dir_on_data" "$dir/target-data.img" 2>&1 | sed 's/^/  target addons: /'
		fail "the USB disk was not given the firmware packs of other computers, only: ${packs:-none}"
	}
	rm -f "$stick" "$QMP"
	stick=$target person=bea
	target="$dir/onward.img"
	rm -f "$target"
	truncate -s 16G "$target"
	keep_vm=1 run_vm "$installed_log" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-qmp unix:"$QMP",server=on,wait=off \
		-drive if=none,id=installed,format=raw,file="$stick" \
		-device qemu-xhci,id=xhci \
		-device usb-storage,bus=xhci.0,drive=installed,removable=on,bootindex=0 \
		-drive if=none,id=target,format=raw,file="$target",detect-zeroes=unmap \
		-device virtio-blk-pci,drive=target
	[ "$found" = 1 ] || { cat "$installed_log"; fail "the disk the installer page wrote did not confirm its slot"; }
	i=0
	until tr -d '\r' <"$installed_log" 2>/dev/null | grep -qa 'edel boot live: ' || [ "$i" -ge 60 ]; do
		i=$((i + 1))
		sleep 1
	done
	tr -d '\r' <"$installed_log" | grep -a 'edel boot live: '
	tr -d '\r' <"$installed_log" 2>/dev/null | grep -qa 'edel boot live: sd[a-z] is a removable disk Edel OS was installed on, not a stick, and people have accounts, so the greeter asks who logs in' ||
		fail "the disk installed onto a removable USB disk did not leave the login to the greeter: it was taken for a stick, or nobody had an account"
	! tr -d '\r' <"$installed_log" 2>/dev/null | grep -qa 'Starting sshd' || fail "the installed disk started sshd"
	tr -d '\r' <"$installed_log" 2>/dev/null | grep -qa 'network.hostname: set to from-file' ||
		fail "the disk installed from the settings file did not take its computer name, from-file"
	# A first start sets passwords, and the password tool's own word for
	# that shows over the start screen's picture (M8.97).
	! tr -d '\r' <"$installed_log" 2>/dev/null | grep -a 'chpasswd: ' || fail "the installed disk's first start showed chpasswd's own line"
	# The page answered the time zone the file leaves open, the language's
	# own (en_US: America/New_York), and the first boot applies it.
	tr -d '\r' <"$installed_log" 2>/dev/null | grep -qa 'region.timezone: set to America/New_York' ||
		fail "the installed disk did not take the time zone the page answered, America/New_York"
	lap "the install from a settings file and its first start"
	# Edel OS on another computer from one's own USB disk (M8.99): bea logs
	# in on it, the System page's row opens the installer page, which the
	# sidebar does not list there, a wrong password changes nothing, and
	# bea's own installs a clean system for cleo on the computer's disk.
	# "Started in" came with the greeter's first frame; its own lines are
	# in no file here, so its backdrop on the screen says it shows.
	shot own-usb-greeter 640 790 "$(token lock_backdrop_deep)" >/dev/null ||
		fail "the disk of bea's own did not show the greeter (own-usb-greeter.png)"
	sleep 3
	python3 ci/qmp.py type edel-file-test
	python3 ci/qmp.py key ret
	until_said "bea's session" 90 'edel-compositor: ' stick_session
	sleep 10
	python3 ci/qmp.py screendump "$dir/own-usb-login.png"
	# From a terminal, as the launcher throws away what an app says, and
	# the lines below are Settings' own.
	python3 ci/qmp.py key meta_l-t
	until_said "a terminal" 60 'edel-compositor: window .* belongs to app .*Terminal' stick_session
	sleep 2
	python3 ci/qmp.py type "exec edel-settings --page system 2>>/home/$person/$home_session_log"
	python3 ci/qmp.py key ret
	until_said "the System page's row" 60 'edel-settings: system group places install ' stick_session
	sleep 2
	python3 ci/qmp.py screendump "$dir/own-usb-row.png"
	session=$(stick_session)
	set -- $(echo "$session" | sed -n 's/.*edel-compositor: mapped window Settings.* at \(-*[0-9]*\),\(-*[0-9]*\) .*/\1 \2/p' | tail -n 1) \
		$(echo "$session" | sed -n 's/.*system group places install \([0-9]*\)+\([0-9]*\)+\([0-9]*\)x\([0-9]*\).*/\1 \2 \3 \4/p' | tail -n 1)
	[ $# = 6 ] || fail "Settings' window or its Install... button has no place in the session's log: $*"
	python3 ci/qmp.py click $(($1 + $3 + $5 / 2)) $(($2 + $4 + $6 / 2))
	until_said "the installer page" 30 'edel-settings: install page shown, ' stick_session
	sleep 5
	python3 ci/qmp.py screendump "$dir/own-usb-install.png"
	for answer in cleo edel-onward-test edel-onward-test; do
		python3 ci/qmp.py type "$answer"
		python3 ci/qmp.py key ret
	done
	sleep 20
	python3 ci/qmp.py screendump "$dir/own-usb-plan.png"
	python3 ci/qmp.py key ret
	sleep 2
	python3 ci/qmp.py type not-the-password
	python3 ci/qmp.py key ret
	until_said "the refusal of a wrong password" 60 'edel-settings: install asked, exit 67' stick_session
	sleep 1
	python3 ci/qmp.py screendump "$dir/own-usb-refused.png"
	[ -z "$(sfdisk -d "$target" 2>/dev/null)" ] || fail "the other computer's disk was partitioned after a wrong password (own-usb-refused.png)"
	python3 ci/qmp.py type edel-file-test
	python3 ci/qmp.py key ret
	# The dialog steps aside, so the page shows how the install goes.
	until_said "the password sheet closing" 30 'edel-settings: sheet closed Erase and install' stick_session
	sleep 1
	python3 ci/qmp.py screendump "$dir/own-usb-installing.png"
	install_done '' cleo own-usb "from bea's own USB disk"
	until_said "the end of the install" 60 'edel-settings: install asked, exit 0' stick_session
	sleep 2
	python3 ci/qmp.py screendump "$dir/own-usb-done.png"
	stop_vm
	installed=$(debugfs -R "cat ${data_dir#/data}/$settings_name" "$dir/target-data.img" 2>/dev/null)
	echo "$installed" | sed 's/^/  installed from the USB disk: /'
	echo "$installed" | grep -q '^\[users.cleo\]' || fail "the computer installed from bea's USB disk has no [users.cleo]"
	! echo "$installed" | grep -q 'users.bea\|from-file' || fail "the computer installed from bea's USB disk took bea's account or computer name along"
	! echo "$installed" | grep -q 'edel-file-test\|edel-onward-test' || fail "a password is in the settings file installed from bea's USB disk"
	own=$(packs_on "$dir/target-data.img")
	[ -z "$own" ] || fail "a virtual machine's own disk was given firmware packs its hardware does not ask for: $own"
	onward_log=out/desktop-onward.log
	keep_vm=1 run_vm "$onward_log" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-drive if=none,id=onward,format=raw,file="$target" \
		-device virtio-blk-pci,drive=onward,bootindex=0
	[ "$found" = 1 ] || { cat "$onward_log"; fail "the computer installed from bea's USB disk did not confirm its slot"; }
	i=0
	until tr -d '\r' <"$onward_log" 2>/dev/null | grep -qa 'edel boot live: .*so the greeter asks who logs in' || [ "$i" -ge 60 ]; do
		i=$((i + 1))
		sleep 1
	done
	stop_vm
	tr -d '\r' <"$onward_log" | grep -qa 'edel boot live: .*so the greeter asks who logs in' ||
		fail "the computer installed from bea's USB disk did not leave the login to the greeter: $(tr -d '\r' <"$onward_log" | grep -a 'edel boot live: ')"
	! tr -d '\r' <"$onward_log" | grep -a 'chpasswd: ' || fail "the first start of the computer installed from bea's USB disk showed chpasswd's own line"
	! tr -d '\r' <"$onward_log" | grep -qa 'set to from-file' || fail "the computer installed from bea's USB disk took its name, from-file"
	rm -f "$stick" "$dir/data.img" "$dir/data-meta.img" "$target" "$dir/target-data.img" "$dir/install-file.img"
	lap "the install from bea's own USB disk and its first start"
	echo "PASS: bea's own Edel OS on a USB disk, carrying the firmware packs $(echo $packs), offered Install Edel on another computer on its System page (own-usb-row.png, own-usb-install.png), refused a wrong password with nothing changed, and installed a clean system with cleo's account on the computer's own disk, which started alone to its greeter"
	echo "PASS: the desktop image started from a USB stick logged live in by itself (its panel lies along the bottom of the ${w}x$h screen), installed the default apps, all but Firefox from our own repository, in about ${apps_seconds} s once online, started Firefox from them within ${firefox_seconds} s (firefox.png), opened the store, Bazaar, within ${store_seconds} s (store.png) with Flathub added for live, made example.org a web app from the launcher, which mapped as its own window, app edel-web-example-org, within ${web_app_seconds} s (web-app.png), mounted /data, guarded the boot with the hardware watchdog, wrote its report, left sshd off and had its default apps' installation with its icon cache built; Settings' installer page, used by keyboard alone, installed it on the blank disk with ali an administrator, ali's password hashed in first-passwords and no default written; then, a stick holding a settings file plugged in, the page found the file and asked only bea's password, installed again from it, and the installed disk started on its own as from-file in America/New_York with the greeter asking and sshd off (install-page.png, install-plan.png, install-done.png); the first start opened the Welcome, whose Install Edel OS opened the installer page (welcome-stick.png)"
	exit 0
fi

# fresh (M6.12): a computer nobody has an account on: the released image as
# the computer's own disk, not a stick, so live logs in by itself and
# the Welcome asks for the first person and the time zone too. Return
# accepts each page's suggestion and the account is typed; Start using
# Edel OS makes cleo with edel settings first-boot, as root through
# doas, and restarts, which ends this VM (-no-reboot). The disk's next
# start leaves the login to the greeter. It times the first-setup walk
# (M8.15a): the Welcome's presses, and the second boot's `Started in`.
# It runs apart from live, on another runner in CI (ci/vm-tests.sh).
if [ "$*" = fresh ]; then
	. ci/names.sh
	dir=out/desktop-live
	QMP="$dir/qmp.sock"
	mkdir -p "$dir"
	rm -f "$QMP"
	fresh="$dir/fresh.img"
	cp --sparse=always out/edel-x86_64.img "$fresh"
	# A computer's disk is bigger than the image: its first boot makes
	# slot B and grows the data partition (crates/edel/src/boot.rs).
	truncate -s +6G "$fresh"
	flush_copy "$fresh"
	fresh_log=out/desktop-fresh.log
	# fresh_data: the disk's data partition, copied to $dir/fresh-data.img
	# for debugfs, its journal replayed on the copy.
	fresh_data() {
		partition_out "$fresh" 4 "$dir/fresh-data.img"
		e2fsck -fy "$dir/fresh-data.img" >/dev/null 2>&1 || true
	}
	# fresh_wait WORDS SECONDS: waits for WORDS in live's session log there.
	fresh_wait() {
		i=0
		until fresh_data && debugfs -R "cat /home/live/$home_session_log" "$dir/fresh-data.img" 2>/dev/null | grep -qa "$1"; do
			i=$((i + 3))
			if [ "$i" -gt "$2" ]; then
				python3 ci/qmp.py screendump "$dir/welcome-fresh-failed.png"
				debugfs -R "cat /home/live/$home_session_log" "$dir/fresh-data.img" 2>/dev/null | grep -a 'welcome\|edel-settings' | tail -n 20
				fail "the Welcome on a computer nobody has an account on did not log \"$1\" within $2 s (welcome-fresh-failed.png)"
			fi
			sleep 3
		done
	}
	keep_vm=1 run_vm "$fresh_log" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-qmp unix:"$QMP",server=on,wait=off \
		-drive if=none,id=fresh,format=raw,file="$fresh" \
		-device virtio-blk-pci,drive=fresh,bootindex=0
	[ "$found" = 1 ] || { cat "$fresh_log"; fail "the released image as a computer's own disk did not confirm its slot"; }
	tr -d '\r' <"$fresh_log" 2>/dev/null | grep -qa 'edel boot live: nobody has an account yet, so live logs in by itself' ||
		fail "the released image on a computer's own disk with nobody on it did not log live in by itself"
	if tr -d '\r' <"$fresh_log" 2>/dev/null | grep -qa 'edel boot live: Install Edel OS is first'; then
		fail "the released image on a computer's own disk showed the stick's install button"
	fi
	fresh_wait 'edel-settings: welcome page language' 120
	sleep 3
	walk_steps=0
	press key ret
	fresh_wait 'edel-settings: welcome page keyboard' 30
	sleep 2
	press key ret
	fresh_wait 'edel-settings: welcome page account' 30
	sleep 2
	press type cleo
	press key ret
	press type edel-welcome-test
	press key ret
	press type edel-welcome-test
	python3 ci/qmp.py screendump "$dir/welcome-account.png"
	press key ret
	fresh_wait 'edel-settings: welcome page timezone' 30
	sleep 2
	python3 ci/qmp.py screendump "$dir/welcome-timezone.png"
	press key ret
	fresh_wait 'edel-settings: welcome page layout' 30
	sleep 2
	press key ret
	fresh_wait 'edel-settings: welcome page style' 30
	sleep 2
	press key ret
	fresh_wait 'edel-settings: welcome page done' 30
	sleep 2
	python3 ci/qmp.py screendump "$dir/welcome-fresh-done.png"
	press key ret
	# The restart ends QEMU; up to 180 s for the account and the restart.
	i=0
	while kill -0 "$qemu" 2>/dev/null; do
		i=$((i + 3))
		if [ "$i" -gt 180 ]; then
			python3 ci/qmp.py screendump "$dir/welcome-fresh-failed.png"
			fresh_data
			debugfs -R "cat /home/live/$home_session_log" "$dir/fresh-data.img" 2>/dev/null | grep -a 'welcome\|edel-settings' | tail -n 20
			fail "Start using Edel OS did not make the account and restart within 180 s (welcome-fresh-done.png, welcome-fresh-failed.png)"
		fi
		sleep 3
	done
	stop_vm
	fresh_data
	welcomed=$(debugfs -R "cat /home/live/$home_session_log" "$dir/fresh-data.img" 2>/dev/null)
	echo "$welcomed" | grep -qa 'edel-settings: welcome first person cleo, exit 0' ||
		fail "edel settings first-boot did not make cleo: $(echo "$welcomed" | grep -a 'welcome' | tail -n 5 | tr '\n' '|')"
	machine=$(debugfs -R "cat ${data_dir#/data}/$settings_name" "$dir/fresh-data.img" 2>/dev/null)
	echo "$machine" | sed 's/^/  the new machine: /'
	echo "$machine" | grep -q '^\[users.cleo\]' || fail "the machine's settings file has no [users.cleo]"
	echo "$machine" | grep -q '^admin = true' || fail "cleo is not an administrator in the machine's settings file"
	echo "$machine" | grep -q 'timezone = "America/New_York"' ||
		fail "the machine's settings file has not the time zone the Welcome suggested for US English, America/New_York"
	! echo "$machine" | grep -q 'edel-welcome-test' || fail "the password is in the machine's settings file"
	# Apply gives the hashed password with chpasswd and deletes the file.
	case $(debugfs -R "stat ${first_passwords#/data}" "$dir/fresh-data.img" 2>&1) in
	*"File not found"*) ;;
	*) fail "first-passwords is still on the data partition: apply did not give cleo the password" ;;
	esac
	# splash_watch LOG: while the disk starts, from edel-splash's line on
	# serial that it shows the start screen (M8.97) until greetd starts, a
	# screendump every tenth of a second, splash-N.png; splash_found then
	# looks through them for one that shows it.
	splash_watch() {
		tries=0
		until tr -d '\r' <"$1" 2>/dev/null | grep -qa 'Showing the start screen'; do
			tries=$((tries + 1))
			[ "$tries" -lt 1200 ] || return 0
			sleep 0.05
		done
		shots=0
		while [ "$shots" -lt 60 ]; do
			shots=$((shots + 1))
			python3 ci/qmp.py screendump "$dir/splash-$shots.png" 2>/dev/null || :
			tr -d '\r' <"$1" 2>/dev/null | grep -qa 'Starting greetd' && return 0
			sleep 0.1
		done
	}
	# splash_found: the first of splash_watch's screendumps with the
	# spinner's colour in the middle of the screen and the login screen's
	# backdrop settled on its deep colour at the bottom left, kept as
	# splash.png; the last one is kept as splash-failed.png when none has.
	splash_found() {
		spin=$(raw_token backdrop_text colour) deep=$(raw_token lock_backdrop_deep colour)
		last=''
		for n in $(seq 1 60); do
			shot="$dir/splash-$n.png"
			[ -f "$shot" ] || continue
			last=$shot
			size=$(python3 ci/qmp.py size "$shot")
			w=${size% *} h=${size#* }
			matches "$(python3 ci/qmp.py pixel "$shot" 4 $((h - 4)))" "$deep" || continue
			spinner=$(python3 ci/qmp.py where "$shot" $((w / 2 - 40)) $((h / 2 - 40)) 80 80 "$spin")
			if [ "$spinner" != none ]; then
				mv "$shot" "$dir/splash.png"
				rm -f "$dir"/splash-[0-9]*.png
				echo "  the start screen showed its spinner (at, count: $spinner) in screendump $n"
				return 0
			fi
		done
		[ -z "$last" ] || mv "$last" "$dir/splash-failed.png"
		rm -f "$dir"/splash-[0-9]*.png
		return 1
	}
	# The restart into the greeter, kept with the lane's logs (out/*.log).
	fresh_again=out/desktop-fresh-greeter.log
	keep_vm=1 run_vm "$fresh_again" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-drive if=none,id=fresh,format=raw,file="$fresh" \
		-device virtio-blk-pci,drive=fresh,bootindex=0
	[ "$found" = 1 ] || { cat "$fresh_again"; fail "the disk the Welcome set up did not start again"; }
	i=0
	until tr -d '\r' <"$fresh_again" 2>/dev/null | grep -qa 'edel boot live: ' || [ "$i" -ge 60 ]; do
		i=$((i + 1))
		sleep 1
	done
	stop_vm
	tr -d '\r' <"$fresh_again" 2>/dev/null | grep -qa 'edel boot live: vd[a-z] is not a removable disk and people have accounts, so the greeter asks who logs in' ||
		fail "after the Welcome made cleo, the disk did not leave the login to the greeter"
	# Once more from a disk as slow as an old computer's, the start people
	# wait for: the one above reaches the login about 0.4 s after the start
	# screen begins, often before its picture is drawn, and then rightly
	# shows none (edel-splash-end).
	slow=out/desktop-fresh-slow.log
	rm -f "$QMP" "$dir"/splash*.png "$slow"
	splash_watch "$slow" &
	watcher=$!
	vm_stamp=1 run_vm "$slow" 'Started in [0-9.]+ s' "${DESKTOP_TEST_TIMEOUT:-300}" -no-reboot \
		-m 2048 -smp 4 -vga std \
		-qmp unix:"$QMP",server=on,wait=off \
		-drive if=none,id=fresh,format=raw,file="$fresh",throttling.iops-total=400,throttling.bps-total=60000000 \
		-device virtio-blk-pci,drive=fresh,bootindex=0
	[ "$found" = 1 ] || { kill "$watcher" 2>/dev/null; cat "$slow"; fail "the disk did not start from a slow disk"; }
	wait "$watcher" || :
	splash_found || fail "a start from a slow disk showed no start screen with its spinner (splash-failed.png, the last screendump; M8.97)"
	rm -f "$fresh" "$dir/fresh-data.img"
	greeter=$(walk_boot_seconds "$fresh_again")
	walk first-setup "seconds=$greeter" "steps=$walk_steps" || fail "the first setup on a new computer is over its budget (walk first-setup, docs/REVIEW-experience.md)"
	echo "PASS: the image on a computer's own disk with nobody on it opened the Welcome, which made cleo an administrator in America/New_York and restarted into the greeter (welcome-account.png, welcome-fresh-done.png)"
	exit 0
fi

# The VM boots a sparse copy grown by 4 GiB, so the data partition, which
# grows to the end of the disk at boot, has room for Flathub's downloads
# (the flatpak case); the copy is removed when the script ends.
grown="$dir/edel-desktop-grown.img"
cp --sparse=always "${DESKTOP_TEST_IMAGE:-$dir/edel-desktop-x86_64.img}" "$grown"
truncate -s +4G "$grown"
flush_copy "$grown"
# history (M8.83) gives the main boot a second disk, the install target: 16
# GiB, sparse, written by edel install and not snapshotted, so the installed
# disk the case boots afterwards is the file the install wrote.
history_disk=
history_usb=
case " $* " in *' history '*)
	history_disk="$dir/history-target.img"; rm -f "$history_disk"; truncate -s 16G "$history_disk"
	# The backup disk (M8.84, part b): a 1 GiB USB stick the installed disk's
	# boot gets, which the Backup page erases and makes the backup disk.
	history_usb="$dir/history-backup.img"; rm -f "$history_usb"; truncate -s 1G "$history_usb"
	;;
esac
trap 'rm -f "$grown" $history_disk $history_usb' EXIT

# Any restart ends the VM, so a crash is never missed, except in rollback,
# whose VM restarts on purpose and fetches the update from this host, the
# guest's 10.0.2.2, on a port of its own (ab-test.sh has 8000).
restart=-no-reboot
if [ "$*" = rollback ]; then
	restart=''
	python3 -m http.server 8001 --bind 127.0.0.1 --directory "$dir/update" >out/desktop-http.log 2>&1 &
	server=$!
	trap 'kill "$server" 2>/dev/null || true; rm -f "$grown"' EXIT
fi

# The profile cases (M7.6b) take what a machine would download from this
# host, the guest's 10.0.2.2, on a port of its own (rollback has 8001):
# profile-gaming and game-session a stand-in for Steam and ai-agents its two apps' stand-ins from the test apps'
# repository;
# profile-developer our own container image (ci/build.sh's
# out/desktop-container); dev-box, and rollback for the box it keeps
# through the update, the default box image and its test apps
# (ci/dev-box-files.sh).
case " $* " in
*' profile-gaming '* | *' profile-developer '* | *' ai-agents '* | *' game-session '* | *' dev-box '* | ' rollback ')
	rm -rf "$dir/serve"
	mkdir -p "$dir/serve"
	ln -s "$PWD/out/apps-repo" "$dir/serve/apps"
	ln -s "$PWD/out/desktop-container/edel-container-x86_64.tar.gz" "$dir/serve/edel-container.tar.gz"
	case " $* " in *' dev-box '* | ' rollback ')
		sh ci/dev-box-files.sh || fail "ci/dev-box-files.sh could not make the dev box's image and test apps"
		ln -s "$PWD/out/dev-box" "$dir/serve/dev-box"
		;;
	esac
	python3 -m http.server 8002 --bind 127.0.0.1 --directory "$dir/serve" >out/desktop-serve.log 2>&1 &
	served=$!
	# rollback's update server keeps its own kill.
	trap 'kill "$served" "${server:-$served}" 2>/dev/null || true; rm -f "$grown"' EXIT
	;;
esac

# The firewall case reaches the listener (port 8080 in the guest) and ssh
# (port 22) from the host through two ports of the user network; no other
# case forwards a port into the guest. Each is explicit, so nothing set
# earlier in the script reaches this VM.
fw_net=
case " $* " in
*' firewall '*) fw_net=",hostfwd=tcp:127.0.0.1:2290-:8080,hostfwd=tcp:127.0.0.1:2292-:22" ;;
esac
# another-base (M8.13a) starts a second system on what the first wrote,
# so its run writes to the copy itself.
snapshot=-snapshot
case " $* " in *' another-base '*) snapshot='' ;; esac
# boot_desktop LOG CPUS [HOST_CPUS]: boots the desktop test image's disk
# copy with CPUS processors and 2 GiB, logging to LOG, QEMU held to
# HOST_CPUS (taskset's list) when given; the weak case boots it again
# (M8.86).
boot_desktop() {
	# The installed disk (M8.83) boots alone: desktop_disk, when a case sets it,
	# replaces the grown copy, and the install target is attached only when no
	# disk is set, as the main boot has it.
	history_drive=
	if [ -n "${history_disk:-}" ] && [ -z "${desktop_disk:-}" ]; then
		history_drive=1
	fi
	# The USB stick (M8.84, part b) is given only to the installed disk's boot.
	vm_cpus=${3:-} keep_vm=1 run_vm "$1" 'DESKTOP-TEST: (done|FAIL)' "${DESKTOP_TEST_TIMEOUT:-300}" $restart $snapshot \
		-m 2048 -smp "$2" -vga none -device virtio-vga,max_outputs=2 \
		-global ICH9-LPC.disable_s3=0 \
		-device virtio-keyboard-pci -device virtio-tablet-pci -device virtio-mouse-pci \
		-device qemu-xhci,id=xhci \
		-audiodev none,id=sound0 -device intel-hda -device hda-duplex,audiodev=sound0 \
		-smbios 'type=1,manufacturer=Edel,product=Speaker Test' \
		-qmp unix:"$QMP",server=on,wait=off \
		-serial unix:"$commands",server=on,wait=off \
		-drive if=none,id=disk0,format=raw,file="${desktop_disk:-$grown}" \
		-device virtio-blk-pci,drive=disk0,bootindex=0 \
		${history_drive:+-drive if=none,id=disk1,format=raw,file=$history_disk,snapshot=off,discard=unmap,detect-zeroes=unmap -device virtio-blk-pci,drive=disk1} \
		${desktop_disk:+${history_usb:+-drive if=none,id=bk,file=$history_usb,format=raw -device usb-storage,bus=xhci.0,drive=bk}}
}
vm_net=$fw_net boot_desktop "$log" 4
grep 'DESKTOP-TEST' "$log" | tr -d '\r' || true
if [ "$found" = 0 ] || grep -q 'DESKTOP-TEST: FAIL' "$log"; then
	cat "$log"
	fail "the desktop test service gave no results; see the serial log above"
fi
# getty prints the prompt once the default runlevel is done, which may be
# after the results.
i=0
while ! grep -q 'edel login:' "$log" && [ "$i" -lt 60 ]; do
	sleep 1
	i=$((i + 1))
done
# A case that runs over DESKTOP_CASE_LIMIT seconds (900; the longest,
# settings-tour, took 407 s on 2026-10-26) fails with its name, so a wait
# that never ends cannot hold a part for hours: a timer sends this shell
# USR1, whose trap fails the case once the command it is in returns (the
# waits sleep a second or less at a time).
case_limit=${DESKTOP_CASE_LIMIT:-900}
trap 'fail "the case $c ran over $case_limit s, so it stopped there; the lines above say what it waited for"' USR1
for c in "$@"; do
	(sleep "$case_limit" && kill -USR1 $$) >/dev/null 2>&1 &
	timer=$!
	# The pictures written from here on are this case's (M8.79).
	touch "$dir/case-start"
	panics=$(count 'panicked at')
	"case_$(echo "$c" | tr '-' '_')"
	kill "$timer" 2>/dev/null || true
	# No program of ours may panic in a case, even one the compositor
	# starts again: shell-ui ended after every unlock for weeks unseen, as
	# the panel came back by itself (the keyboard's repeat timer, cards.rs).
	if [ "$(count 'panicked at')" -gt "$panics" ]; then
		tr -d '\r' <"$log" | grep -a -A3 'panicked at' | tail -n 20
		fail "a program panicked during the case $c (the lines above say where); a panic is a bug even when the program is started again"
	fi
	# The cases that passed, for ci/basics-test.sh (M6.7); a failing case
	# has exited already.
	echo "$c" >>"$dir/passed"
	# Which case took each picture, "CASE NAME.png" a line, for the pull
	# request's pages (ci/pr-pictures.sh, M8.79); a picture taken again
	# later is listed again under the later case.
	find "$dir" -maxdepth 1 -name '*.png' -newer "$dir/case-start" | sort | sed "s|^$dir/|$c |" >>"$dir/pictures"
done
stop_vm

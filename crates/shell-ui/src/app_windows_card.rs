//! The shell's side of the app's own menu (M8.53): a right click on an
//! app's cell opens its menu over the cell, with the keyboard, and
//! `app_windows.rs` says what it shows: its windows when it has two or more
//! (a click on such an app opens the row of pictures instead, in
//! `window_row_card.rs`), then what its desktop file offers, New window,
//! Pin or Unpin, App settings and Close. It is opened, closed and drawn as
//! the layout button's styles menu is, and kept (its surface, buffers,
//! keyboard and screen reader) only while it is open. A row, or Return on
//! the lit row, brings that window forward or does the row's other action.

use edel::i18n::tr;
use smithay_client_toolkit::reexports::client::protocol::wl_surface;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity;

use edel::app_folders;
use edel::apps;
use edel::panel_edit;

use crate::app_windows::{self, Choice, Kept, MOST, View};
use crate::popup::{self, Popup};
use crate::widgets::apps::belongs;
use crate::{APP_WINDOWS, AppWindowsMenu, Shell, a11y};

impl Shell {
    /// A right click on app `id`'s cell, `centre` logical pixels along
    /// panel `i`: its own menu opens (M8.53), or closes if it is open for
    /// the same app.
    pub(crate) fn open_app_menu(&mut self, i: usize, centre: f32, id: &str) {
        self.open_app_menu_at(i, centre, 0, id);
    }

    /// As [`open_app_menu`], `lift` logical pixels further from the panel,
    /// where the app menu shows the app (M8.110).
    ///
    /// [`open_app_menu`]: Shell::open_app_menu
    pub(crate) fn open_app_menu_at(&mut self, i: usize, centre: f32, lift: i32, id: &str) {
        let same = self.app_windows.as_ref().is_some_and(|m| m.app == id);
        self.close_app_windows();
        self.close_in_use();
        if same {
            return;
        }
        self.close_launcher();
        self.close_styles();
        self.close_quick();
        self.close_centre();
        self.close_tray_grid();
        let tasks = self.toplevels.tasks();
        // The app's windows in the order the window list shows them, as
        // indices into `tasks`, so a row can be taken back to its window.
        let all: Vec<usize> = (0..tasks.len())
            .filter(|&k| belongs(&tasks[k].app_id, id))
            .collect();
        let mine: Vec<usize> = all.iter().copied().take(MOST).collect();
        let titles: Vec<String> = mine.iter().map(|&k| tasks[k].title.clone()).collect();
        let installed = apps::read_all(&apps::dirs());
        let found = installed.iter().find(|a| a.id == id).cloned();
        // A folder on the panel (M8.110f), or an app there or in one.
        let pin = self.pin_named(id).cloned().or_else(|| {
            app_folders::apps(&self.pins)
                .into_iter()
                .find(|p| apps::pinned(&installed, p).is_some_and(|a| a.id == id))
        });
        let (machine, person) = crate::settings_texts();
        let favourites = panel_edit::favourites_applying(machine.as_deref(), person.as_deref());
        // In a folder of them too (M8.110f).
        let favourite = app_folders::apps(&favourites)
            .into_iter()
            .find(|p| apps::pinned(&installed, p).is_some_and(|a| a.id == id));
        let actions = found.as_ref().map_or(0, |a| a.actions.len());
        let stuck = self.stuck.iter().any(|a| belongs(a, id));
        // The strong graphics chip (M8.39b), unless the app opens on it
        // by itself.
        let strong = edel::graphics::strong()
            .filter(|&s| {
                found
                    .as_ref()
                    .is_some_and(|a| !apps::on_strong_by_itself(a, Some(s)))
            })
            .map(|s| s.maker);
        let choices = app_windows::choices(
            stuck,
            all.len(),
            actions,
            Kept {
                pinned: pin.is_some(),
                favourite: favourite.is_some(),
                desktop: found.as_ref().and_then(|app| self.on_desktop(&app.id)),
            },
            found.is_some(),
            strong,
        );
        let names: Vec<String> = found
            .as_ref()
            .map(|a| a.actions.iter().map(|x| x.name.clone()).collect())
            .unwrap_or_default();
        let rows: Vec<String> = choices
            .iter()
            .map(|&c| app_windows::words(c, &titles, &names, all.len()))
            .collect();
        let shown = choices
            .iter()
            .filter(|c| matches!(c, Choice::Window(_)))
            .count();
        let focused = mine
            .iter()
            .position(|&k| tasks[k].focused && !tasks[k].minimized)
            .filter(|&f| f < shown);
        // The menu opens on its first row.
        let lit = 0;
        let split = (shown > 0).then_some(shown);
        let icons = choices.iter().map(|&c| app_windows::icon(c)).collect();
        let view = View {
            titles: rows,
            focused,
            lit,
            split,
            icons,
        };
        let size = app_windows::size(view.titles.len(), &self.tokens);
        let room = self.shadow_room();
        let Some(panel) = self.panels.get(i) else {
            return;
        };
        let (edge, scale) = (panel.edge, panel.scale);
        let ((width, height), start) = self.panel_on_screen(i);
        let left = popup::beside(size.0, width, start as f32 + centre);
        // As high as asked, the whole menu on the screen.
        let lift = lift.min(height - size.1 as i32 - 2 * crate::MARGIN).max(0);
        let Some(popup) = Popup::new(self, APP_WINDOWS, size, size, scale, room) else {
            return;
        };
        popup::hang_at(&popup.surface, edge, left, lift, room);
        popup
            .surface
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        popup.surface.commit();
        let keyboard = self.grab_keyboard("app windows menu", Shell::app_windows_key);
        self.app_windows = Some(AppWindowsMenu {
            popup,
            keyboard,
            view,
            reader: a11y::Reader::new(tr("App menu")),
            app: id.to_string(),
            tasks: mine,
            choices,
            found,
            pin,
            favourites,
            favourite,
        });
    }

    /// Closes the app windows menu and lets go of its keyboard and buffers.
    pub(crate) fn close_app_windows(&mut self) {
        self.close_window_row();
        let Some(menu) = self.app_windows.take() else {
            return;
        };
        if let Some(keyboard) = &menu.keyboard {
            self.let_go(keyboard);
        }
        eprintln!("edel-shell-ui: app windows hidden");
    }

    /// Draws the app windows menu if what it shows changed.
    pub(crate) fn draw_app_windows(&mut self) {
        let glass = self.glass();
        let Some(menu) = &mut self.app_windows else {
            return;
        };
        let view = menu.view.clone();
        let (items, focus) = app_windows::nodes(&view, &self.tokens);
        let (w, h) = app_windows::size(view.titles.len(), &self.tokens);
        menu.reader
            .update_focused((f64::from(w), f64::from(h)), items, focus);
        let Some(mut pixmap) = menu.popup.canvas(&view) else {
            return;
        };
        let scale = menu.popup.scale();
        app_windows::paint(
            &mut pixmap,
            &view,
            &self.tokens,
            Some(&mut self.text),
            scale,
        );
        menu.popup
            .set_blur(&self.compositor, glass, self.tokens.radius_menu as f32);
        if menu.popup.show(
            view.clone(),
            &pixmap,
            &self.tokens,
            "app windows menu",
            &self.qh,
        ) {
            let windows = menu
                .choices
                .iter()
                .filter(|c| matches!(c, Choice::Window(_)))
                .count();
            eprintln!("edel-shell-ui: app windows shown, {windows} windows");
            if menu.choices.iter().any(|c| !matches!(c, Choice::Window(_))) {
                eprintln!("edel-shell-ui: app menu rows {}", view.titles.join("|"));
            }
            eprintln!(
                "edel-shell-ui: app windows places {}",
                app_windows::places(&view, &self.tokens)
            );
        }
    }

    /// What row `row` does, then the menu closed. A window's row brings it
    /// forward. The windows are read again: when their number changed
    /// since the menu opened, its rows may name other windows, so it closes
    /// without bringing one forward, and the person can choose again.
    pub(crate) fn choose_app_window(&mut self, row: usize) {
        let Some(menu) = self.app_windows.take() else {
            return;
        };
        if let Some(keyboard) = &menu.keyboard {
            self.let_go(keyboard);
        }
        eprintln!("edel-shell-ui: app windows hidden");
        let Some(&choice) = menu.choices.get(row) else {
            return;
        };
        let tasks = self.toplevels.tasks();
        let all: Vec<usize> = (0..tasks.len())
            .filter(|&k| belongs(&tasks[k].app_id, &menu.app))
            .collect();
        let name = menu
            .found
            .as_ref()
            .map_or(menu.app.as_str(), |a| a.name.as_str());
        match choice {
            Choice::ForceQuit => {
                eprintln!("edel-shell-ui: app menu chose force quit {name}");
                let stuck: Vec<String> = self
                    .stuck
                    .iter()
                    .filter(|a| belongs(a, &menu.app))
                    .cloned()
                    .collect();
                for app_id in stuck {
                    self.link.force_quit(&app_id);
                }
            }
            Choice::Window(n) => {
                let same = all.len().min(MOST) == menu.tasks.len();
                let Some(&index) = all.get(n).filter(|_| same) else {
                    return;
                };
                eprintln!("edel-shell-ui: app window chosen, {}", tasks[index].title);
                let seat = self.seat.seats().next();
                self.toplevels.activate(index, seat.as_ref());
            }
            Choice::Action(n) => {
                let Some(app) = &menu.found else { return };
                let Some(action) = app.actions.get(n) else {
                    return;
                };
                eprintln!("edel-shell-ui: app menu chose {}", action.name);
                let argv = apps::command_of(app, &action.argv);
                self.launcher.start_app(&argv, &action.name, &app.id);
            }
            Choice::Start => {
                let Some(app) = &menu.found else { return };
                eprintln!("edel-shell-ui: app menu chose start {name}");
                self.launcher.run(app);
            }
            Choice::StartStrong(maker) => {
                let Some(app) = &menu.found else { return };
                eprintln!("edel-shell-ui: app menu chose start {name} on {maker} graphics");
                let argv = apps::command_on(app, &app.argv, true);
                self.launcher.spawn(&argv, &app.name);
            }
            Choice::Pin => {
                eprintln!("edel-shell-ui: app menu chose pin {name}");
                let list = panel_edit::pin_at(&self.pins, &menu.app, self.pins.len());
                eprintln!("edel-shell-ui: pinned {} at {}", menu.app, list.len() - 1);
                self.save_pins(list);
            }
            Choice::Unpin => {
                let Some(pin) = &menu.pin else { return };
                eprintln!("edel-shell-ui: app menu chose unpin {name}");
                self.unpin_app(pin);
            }
            Choice::Desktop(_) => {
                let Some(app) = &menu.found else { return };
                self.desktop_toggle(&app.id);
            }
            Choice::Favourite => {
                eprintln!("edel-shell-ui: app menu chose favourite {name}");
                let (list, end) = (&menu.favourites, menu.favourites.len());
                self.save_favourites(panel_edit::pin_at(list, &menu.app, end));
            }
            Choice::Unfavourite => {
                let Some(favourite) = &menu.favourite else {
                    return;
                };
                eprintln!("edel-shell-ui: app menu chose unfavourite {name}");
                self.save_favourites(app_folders::without(&menu.favourites, favourite));
            }
            Choice::Settings => {
                eprintln!("edel-shell-ui: app menu chose settings {name}");
                let argv = [
                    crate::SETTINGS.to_string(),
                    "--app".into(),
                    menu.app.clone(),
                ];
                self.launcher.spawn(&argv, "Settings");
            }
            Choice::Close => {
                eprintln!(
                    "edel-shell-ui: app menu chose close {name}, {} windows",
                    all.len()
                );
                for &k in &all {
                    self.toplevels.close(k);
                }
            }
        }
    }

    /// A key while the app windows menu is open: Escape closes, Return,
    /// Enter and space choose the lit row, Up and Down move it, and Tab and
    /// Shift+Tab move it a row as the styles' menu does.
    pub(crate) fn app_windows_key(&mut self, event: KeyEvent) {
        let Some(menu) = &mut self.app_windows else {
            return;
        };
        let last = menu.view.titles.len().saturating_sub(1);
        let by = popup::tab_step(self.shift || event.keysym == Keysym::ISO_Left_Tab);
        match event.keysym {
            Keysym::Escape => return self.close_app_windows(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                let row = menu.view.lit;
                return self.choose_app_window(row);
            }
            Keysym::Up => menu.view.lit = menu.view.lit.saturating_sub(1),
            Keysym::Down => menu.view.lit = (menu.view.lit + 1).min(last),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                menu.view.lit = (menu.view.lit as i32 + by).clamp(0, last as i32) as usize;
            }
            _ => {}
        }
        self.draw_app_windows();
    }

    /// The compositor found the app whose windows have `app_id` not
    /// responding, or answering again (M8.53b).
    pub(crate) fn not_responding(&mut self, app_id: String, stuck: bool) {
        eprintln!(
            "edel-shell-ui: {app_id} {}",
            if stuck {
                "not responding"
            } else {
                "answers again"
            }
        );
        self.stuck.retain(|a| *a != app_id);
        if stuck {
            self.stuck.push(app_id);
        }
    }

    pub(crate) fn is_app_windows(&self, surface: &wl_surface::WlSurface) -> bool {
        self.app_windows
            .as_ref()
            .is_some_and(|m| m.popup.is(surface))
    }
}

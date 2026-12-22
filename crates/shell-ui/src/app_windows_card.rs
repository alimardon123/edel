//! The shell's side of the app windows menu (M6.19): a click on an app
//! with two or more windows opens its menu over the app's cell, with the
//! keyboard, and `app_windows.rs` says what it shows. It is opened, closed
//! and drawn as the layout button's styles menu is, and kept (its surface,
//! buffers, keyboard and screen reader) only while it is open. A row, or
//! Return on the lit row, brings that window forward. A right click on an
//! app's cell opens the same card as the app's own menu (M8.53), whose
//! other rows start the app or one of its actions, pin or unpin it, open
//! its page in Settings or close its windows.

use edel::i18n::tr;
use edel::presets::Edge;
use smithay_client_toolkit::reexports::client::protocol::wl_surface;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity};

use edel::apps;
use edel::panel_edit;

use crate::app_windows::{self, Choice, MOST, View};
use crate::popup::{self, Popup};
use crate::widgets::apps::belongs;
use crate::{APP_WINDOWS, AppWindowsMenu, MARGIN, Shell, a11y, fillets, paint};

impl Shell {
    /// A click on app `id`, which has two or more windows, `centre` logical
    /// pixels along panel `i`: its menu opens over the app's cell, or
    /// closes if it is open for the same app. Another popup's menu closes
    /// first, as the styles' menu does.
    pub(crate) fn toggle_app_windows(&mut self, i: usize, centre: f32, id: &str) {
        self.open_app_card(i, centre, id, false);
    }

    /// A right click on app `id`'s cell, `centre` logical pixels along
    /// panel `i`: its own menu opens (M8.53), or closes if it is open for
    /// the same app.
    pub(crate) fn open_app_menu(&mut self, i: usize, centre: f32, id: &str) {
        self.open_app_card(i, centre, id, true);
    }

    /// Opens the card for app `id`: its windows alone, or with `own` the
    /// app's own menu too (`app_windows::choices`).
    fn open_app_card(&mut self, i: usize, centre: f32, id: &str, own: bool) {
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
        let (choices, found, pin) = if own {
            let installed = apps::read_all(&apps::dirs());
            let found = installed.iter().find(|a| a.id == id).cloned();
            let pin = self
                .pins
                .iter()
                .find(|p| apps::pinned(&installed, p).is_some_and(|a| a.id == id))
                .cloned();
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
                pin.is_some(),
                found.is_some(),
                strong,
            );
            (choices, found, pin)
        } else {
            ((0..mine.len()).map(Choice::Window).collect(), None, None)
        };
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
        // The row after the focused window is the lit one: the menu opens
        // on the window the person would go to next. The app's own menu
        // opens on its first row.
        let lit = match focused {
            Some(f) if !own => (f + 1) % shown.max(1),
            _ => 0,
        };
        let split = (own && shown > 0).then_some(shown);
        let icons = choices.iter().map(|&c| app_windows::icon(c)).collect();
        let view = View {
            titles: rows,
            focused,
            lit,
            split,
            icons,
        };
        let size = app_windows::size(view.titles.len(), &self.tokens);
        let room = paint::shadow_room(&self.tokens, !fillets());
        let Some(panel) = self.panels.get(i) else {
            return;
        };
        let (edge, scale, panel_width) = (panel.edge, panel.scale, panel.width);
        let Some(popup) = Popup::new(self, APP_WINDOWS, size, size, scale, room) else {
            return;
        };
        let side = match edge {
            Edge::Top => Anchor::TOP,
            Edge::Bottom => Anchor::BOTTOM,
        };
        // Centred over the app's cell, kept inside the panel's width.
        let most = (panel_width as i32 - size.0 as i32 - MARGIN).max(MARGIN);
        let left = (centre as i32 - size.0 as i32 / 2).clamp(MARGIN, most);
        let surface = &popup.surface;
        surface.set_anchor(side | Anchor::LEFT);
        let m = MARGIN - room as i32;
        surface.set_margin(m, m, m, left - room as i32);
        surface.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        surface.commit();
        let keyboard = self.seat.seats().next().and_then(|seat| {
            self.seat
                .get_keyboard_with_repeat(
                    &self.qh,
                    &seat,
                    None,
                    self.handle.clone(),
                    Box::new(|shell: &mut Shell, _, event| shell.app_windows_key(event)),
                )
                .inspect_err(|e| {
                    eprintln!("edel-shell-ui: no keyboard for the app windows menu: {e}")
                })
                .ok()
        });
        self.app_windows = Some(AppWindowsMenu {
            popup,
            keyboard,
            view,
            reader: a11y::Reader::new(if own {
                tr("App menu")
            } else {
                tr("Open windows")
            }),
            app: id.to_string(),
            tasks: mine,
            choices,
            found,
            pin,
        });
    }

    /// Closes the app windows menu and lets go of its keyboard and buffers.
    pub(crate) fn close_app_windows(&mut self) {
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

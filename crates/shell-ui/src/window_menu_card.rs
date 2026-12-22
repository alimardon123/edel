//! The shell's side of the window menu (M8.60): the compositor asks for it
//! at a point on the screen, a right click on a window's title bar, and
//! this card opens there, its top left corner at the point and kept on the
//! screen it is on. It is opened, drawn and closed as the app windows menu
//! is, with the keyboard on it: Up and Down (or Tab) move the lit row,
//! Return chooses it, Escape closes it, and a click outside it closes it
//! because the keyboard leaves it. A choice goes back to the compositor,
//! which does it to the window the menu opened for.

use edel::i18n::tr;
use smithay_client_toolkit::reexports::client::protocol::{wl_output::WlOutput, wl_surface};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity};

use crate::app_windows;
use crate::popup::{self, Popup};
use crate::window_menu;
use crate::{Shell, WINDOW_MENU, WindowMenu, a11y, paint};

/// The output a point lies on: the output, its logical origin and size, and
/// its scale.
struct Screen {
    output: WlOutput,
    origin: (i32, i32),
    size: (i32, i32),
    scale: u32,
}

impl Shell {
    /// The compositor asks for the window menu at `x`, `y` in the global
    /// logical space; `maximized` says whether the window is maximized
    /// (M8.60). It opens on the output the point lies on, else the
    /// compositor's choice.
    pub(crate) fn window_menu_shown(&mut self, x: i32, y: i32, maximized: bool) {
        self.close_popups();
        let screen = self.screen_at(x, y);
        let (view, size) = (
            window_menu::view(maximized, 0),
            app_windows::size(window_menu::ROWS.len(), &self.tokens),
        );
        let room = paint::shadow_room(&self.tokens, !crate::fillets()) as i32;
        let (scale, output, origin, screen_size) = match &screen {
            Some(s) => (s.scale, Some(&s.output), s.origin, s.size),
            None => (1, None, (0, 0), (i32::MAX, i32::MAX)),
        };
        // Its top left corner at the point, kept on the screen.
        let left = (x - origin.0).clamp(0, (screen_size.0 - size.0 as i32).max(0));
        let top = (y - origin.1).clamp(0, (screen_size.1 - size.1 as i32).max(0));
        let Some(popup) = Popup::on(self, WINDOW_MENU, size, size, scale, room as u32, output)
        else {
            return;
        };
        let surface = &popup.surface;
        surface.set_anchor(Anchor::TOP | Anchor::LEFT);
        surface.set_margin(top - room, 0, 0, left - room);
        surface.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        surface.commit();
        let keyboard = self.seat.seats().next().and_then(|seat| {
            self.seat
                .get_keyboard_with_repeat(
                    &self.qh,
                    &seat,
                    None,
                    self.handle.clone(),
                    Box::new(|shell: &mut Shell, _, event| shell.window_menu_key(event)),
                )
                .inspect_err(|e| eprintln!("edel-shell-ui: no keyboard for the window menu: {e}"))
                .ok()
        });
        self.window_menu = Some(WindowMenu {
            popup,
            keyboard,
            view,
            reader: a11y::Reader::new(tr("Window menu")),
        });
        eprintln!("edel-shell-ui: window menu shown at {x},{y}");
    }

    /// The output that holds the point `x`, `y`, if one does.
    fn screen_at(&self, x: i32, y: i32) -> Option<Screen> {
        self.outputs.outputs().find_map(|output| {
            let info = self.outputs.info(&output)?;
            let (ox, oy) = info.logical_position?;
            let (w, h) = info.logical_size?;
            let inside = x >= ox && x < ox + w && y >= oy && y < oy + h;
            inside.then(|| Screen {
                output,
                origin: (ox, oy),
                size: (w, h),
                scale: info.scale_factor.max(1) as u32,
            })
        })
    }

    /// Closes the window menu and lets go of its keyboard and buffers.
    pub(crate) fn close_window_menu(&mut self) {
        let Some(menu) = self.window_menu.take() else {
            return;
        };
        if let Some(keyboard) = &menu.keyboard {
            self.let_go(keyboard);
        }
        eprintln!("edel-shell-ui: window menu hidden");
    }

    /// Draws the window menu if what it shows changed.
    pub(crate) fn draw_window_menu(&mut self) {
        let glass = self.glass();
        let Some(menu) = &mut self.window_menu else {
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
        menu.popup
            .show(view.clone(), &pixmap, &self.tokens, "window menu", &self.qh);
    }

    /// Chooses row `row`: the compositor is told, and the menu closes.
    pub(crate) fn choose_window_menu(&mut self, row: usize) {
        self.close_window_menu();
        let Some(choice) = window_menu::choice_at(row) else {
            return;
        };
        eprintln!("edel-shell-ui: window menu chose {}", choice.name());
        self.link.window_menu_chose(choice.name());
    }

    /// A key while the window menu is open: Escape closes, Return, Enter and
    /// space choose the lit row, Up and Down move it, and Tab and Shift+Tab
    /// move it a row, as the other menus do.
    pub(crate) fn window_menu_key(&mut self, event: KeyEvent) {
        let Some(menu) = &mut self.window_menu else {
            return;
        };
        let last = menu.view.titles.len().saturating_sub(1);
        let by = popup::tab_step(self.shift || event.keysym == Keysym::ISO_Left_Tab);
        match event.keysym {
            Keysym::Escape => return self.close_window_menu(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                let row = menu.view.lit;
                return self.choose_window_menu(row);
            }
            Keysym::Up => menu.view.lit = menu.view.lit.saturating_sub(1),
            Keysym::Down => menu.view.lit = (menu.view.lit + 1).min(last),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                menu.view.lit = (menu.view.lit as i32 + by).clamp(0, last as i32) as usize;
            }
            _ => {}
        }
        self.draw_window_menu();
    }

    /// A pointer event on the window menu: a row under the pointer is lit,
    /// and a left press chooses it.
    pub(crate) fn window_menu_pointer(&mut self, event: &PointerEvent) {
        let room = self.window_menu.as_ref().map_or(0, |m| m.popup.room()) as f32;
        let (x, y) = (
            event.position.0 as f32 - room,
            event.position.1 as f32 - room,
        );
        let row =
            app_windows::row_at(y, window_menu::ROWS.len(), &self.tokens).filter(|_| x >= 0.0);
        match &event.kind {
            PointerEventKind::Motion { .. } => {
                if let (Some(row), Some(menu)) = (row, &mut self.window_menu) {
                    menu.view.lit = row;
                    self.draw_window_menu();
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(row) = row {
                    self.choose_window_menu(row);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn is_window_menu(&self, surface: &wl_surface::WlSurface) -> bool {
        self.window_menu
            .as_ref()
            .is_some_and(|m| m.popup.is(surface))
    }
}

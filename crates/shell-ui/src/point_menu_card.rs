//! The shell's side of the menus a point on the screen opens: the window
//! menu (M8.60), which the compositor asks for at a right click on a
//! window's title bar, and the desktop's menu (M8.107), asked for at a
//! right click on the empty desktop. Either card opens at that point, its
//! top left corner there and kept on the screen it is on (`place_at`). It
//! is opened, drawn and closed as the app windows menu is, with the keyboard
//! on it: Up and Down (or Tab) move the lit row, Return chooses it, Escape
//! closes it, and a click outside it closes it because the keyboard leaves
//! it. The window's choice goes back to the compositor, which does it to the
//! window the menu opened for; the desktop's opens a page of Settings or
//! asks the compositor for the terminal.

use edel::i18n::tr;
use smithay_client_toolkit::reexports::client::protocol::{wl_output::WlOutput, wl_surface};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity};

use crate::app_windows::{self, View};
use crate::popup::{self, Popup};
use crate::{
    POINT_MENU, PointMenu, PointMenuKind, SETTINGS, Shell, a11y, desktop_menu, window_menu,
};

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
        let view = window_menu::view(maximized, 0);
        self.open_point_menu(PointMenuKind::Window, view, x, y);
    }

    /// The compositor asks for the desktop's menu at `x`, `y` in the global
    /// logical space (M8.107), on the output the point lies on.
    pub(crate) fn desktop_menu_shown(&mut self, x: i32, y: i32) {
        self.open_point_menu(PointMenuKind::Desktop, desktop_menu::view(0), x, y);
    }

    /// Opens a point menu of `kind`, showing `view`, at `x`, `y`.
    fn open_point_menu(&mut self, kind: PointMenuKind, view: View, x: i32, y: i32) {
        self.close_popups();
        let screen = self.screen_at(x, y);
        let size = app_windows::size(view.titles.len(), &self.tokens);
        let room = self.shadow_room() as i32;
        let (scale, output, origin, screen_size) = match &screen {
            Some(s) => (s.scale, Some(&s.output), s.origin, s.size),
            None => (1, None, (0, 0), (i32::MAX, i32::MAX)),
        };
        let (left, top) = place_at((x - origin.0, y - origin.1), size, screen_size);
        let Some(popup) = Popup::on(self, POINT_MENU, size, size, scale, room as u32, output)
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
                    Box::new(|shell: &mut Shell, _, event| shell.point_menu_key(event)),
                )
                .inspect_err(|e| {
                    eprintln!("edel-shell-ui: no keyboard for the {}: {e}", kind.name())
                })
                .ok()
        });
        let reader = match kind {
            PointMenuKind::Window => tr("Window menu"),
            PointMenuKind::Desktop => tr("Desktop menu"),
        };
        self.point_menu = Some(PointMenu {
            kind,
            popup,
            keyboard,
            view,
            reader: a11y::Reader::new(reader),
            drawn: false,
        });
        eprintln!("edel-shell-ui: {} shown at {x},{y}", kind.name());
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

    /// Closes the point menu and lets go of its keyboard and buffers.
    pub(crate) fn close_point_menu(&mut self) {
        let Some(menu) = self.point_menu.take() else {
            return;
        };
        if let Some(keyboard) = &menu.keyboard {
            self.let_go(keyboard);
        }
        eprintln!("edel-shell-ui: {} hidden", menu.kind.name());
    }

    /// Draws the point menu if what it shows changed.
    pub(crate) fn draw_point_menu(&mut self) {
        let glass = self.glass();
        let Some(menu) = &mut self.point_menu else {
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
        if !menu.drawn && menu.kind == PointMenuKind::Desktop {
            eprintln!(
                "edel-shell-ui: desktop menu places {}",
                app_windows::places(&view, &self.tokens)
            );
        }
        menu.drawn = true;
        let (scale, name) = (menu.popup.scale(), menu.kind.name());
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
            .show(view.clone(), &pixmap, &self.tokens, name, &self.qh);
    }

    /// Chooses row `row`: the menu closes, and the choice is done. The
    /// window's goes to the compositor; the desktop's opens its page of
    /// Settings, or asks for the terminal.
    pub(crate) fn choose_point_menu(&mut self, row: usize) {
        let Some(kind) = self.point_menu.as_ref().map(|m| m.kind) else {
            return;
        };
        self.close_point_menu();
        match kind {
            PointMenuKind::Window => {
                let Some(choice) = window_menu::choice_at(row) else {
                    return;
                };
                eprintln!("edel-shell-ui: window menu chose {}", choice.name());
                self.link.window_menu_chose(choice.name());
            }
            PointMenuKind::Desktop => {
                let Some(choice) = desktop_menu::choice_at(row) else {
                    return;
                };
                eprintln!("edel-shell-ui: desktop menu chose {}", choice.name());
                match choice.page() {
                    Some(page) => {
                        let argv = [SETTINGS.to_string(), "--page".to_string(), page.to_string()];
                        self.launcher.spawn(&argv, "Settings");
                    }
                    None => self.link.open_terminal(),
                }
            }
        }
    }

    /// A key while the point menu is open: Escape closes, Return, Enter and
    /// space choose the lit row, Up and Down move it, and Tab and Shift+Tab
    /// move it a row, as the other menus do.
    pub(crate) fn point_menu_key(&mut self, event: KeyEvent) {
        let Some(menu) = &mut self.point_menu else {
            return;
        };
        let last = menu.view.titles.len().saturating_sub(1);
        let by = popup::tab_step(self.shift || event.keysym == Keysym::ISO_Left_Tab);
        match event.keysym {
            Keysym::Escape => return self.close_point_menu(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                let row = menu.view.lit;
                return self.choose_point_menu(row);
            }
            Keysym::Up => menu.view.lit = menu.view.lit.saturating_sub(1),
            Keysym::Down => menu.view.lit = (menu.view.lit + 1).min(last),
            Keysym::Tab | Keysym::ISO_Left_Tab => {
                menu.view.lit = (menu.view.lit as i32 + by).clamp(0, last as i32) as usize;
            }
            _ => {}
        }
        self.draw_point_menu();
    }

    /// A pointer event on the point menu: a row under the pointer is lit,
    /// and a left press chooses it.
    pub(crate) fn point_menu_pointer(&mut self, event: &PointerEvent) {
        let Some(menu) = &self.point_menu else {
            return;
        };
        let room = menu.popup.room() as f32;
        let count = menu.view.titles.len();
        let (x, y) = (
            event.position.0 as f32 - room,
            event.position.1 as f32 - room,
        );
        let row = app_windows::row_at(y, count, &self.tokens).filter(|_| x >= 0.0);
        match &event.kind {
            PointerEventKind::Motion { .. } => {
                if let (Some(row), Some(menu)) = (row, &mut self.point_menu) {
                    menu.view.lit = row;
                    self.draw_point_menu();
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => {
                if let Some(row) = row {
                    self.choose_point_menu(row);
                }
            }
            _ => {}
        }
    }

    pub(crate) fn is_point_menu(&self, surface: &wl_surface::WlSurface) -> bool {
        self.point_menu
            .as_ref()
            .is_some_and(|m| m.popup.is(surface))
    }
}

/// The card's top left corner on a screen `screen` big for a menu asked for
/// at `at`, both from the screen's corner: right and down of the point; where
/// it would pass the screen's end it opens the other way from the point; and
/// never off the screen.
fn place_at(at: (i32, i32), size: (u32, u32), screen: (i32, i32)) -> (i32, i32) {
    let size = (
        i32::try_from(size.0).unwrap_or(i32::MAX),
        i32::try_from(size.1).unwrap_or(i32::MAX),
    );
    (axis(at.0, size.0, screen.0), axis(at.1, size.1, screen.1))
}

/// `place_at` along one axis: `at` when the card fits from there, else the
/// card's end at `at` when that is on the screen, else the screen's end.
fn axis(at: i32, size: i32, screen: i32) -> i32 {
    if at >= 0 && at.saturating_add(size) <= screen {
        at
    } else if at.saturating_sub(size) >= 0 {
        at - size
    } else {
        screen.saturating_sub(size).max(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_opens_right_and_down_of_the_point_in_the_middle() {
        assert_eq!(place_at((100, 100), (200, 300), (1280, 800)), (100, 100));
    }

    #[test]
    fn near_the_bottom_right_corner_the_card_opens_up_and_left() {
        assert_eq!(place_at((1200, 780), (200, 300), (1280, 800)), (1000, 480));
        // Right of the point only where it fits, and the same on each axis.
        assert_eq!(place_at((1270, 10), (200, 300), (1280, 800)), (1070, 10));
        assert_eq!(place_at((10, 790), (200, 300), (1280, 800)), (10, 490));
    }

    #[test]
    fn a_screen_smaller_than_the_card_gives_the_corner() {
        assert_eq!(place_at((10, 10), (200, 300), (100, 100)), (0, 0));
        assert_eq!(place_at((90, 90), (200, 300), (100, 100)), (0, 0));
    }

    #[test]
    fn no_screen_known_keeps_the_point_and_never_overflows() {
        let unknown = (i32::MAX, i32::MAX);
        assert_eq!(place_at((5, 7), (200, 300), unknown), (5, 7));
        // A size past i32 is clamped, not wrapped, so the point still holds.
        assert_eq!(place_at((5, 7), (u32::MAX, u32::MAX), unknown), (5, 7));
    }
}

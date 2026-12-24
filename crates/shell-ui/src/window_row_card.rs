//! The shell's side of the row of window pictures (M8.107): a left click on
//! an app with two or more windows opens the row over the app's cell, with
//! the keyboard, and `window_row.rs` says what it shows. Its pictures are the
//! compositor's: the shell says where each window's picture goes on the card
//! (`window_picture`), and the compositor draws the window there itself. The
//! pointer on a picture lets the compositor show that window (`peek`). A
//! click or Return brings the window forward; the cross, a middle click or
//! Delete closes it, and the row is laid out again when the windows change.
//! Kept (its surface, buffers, keyboard and screen reader) only while open.

use smithay_client_toolkit::reexports::client::Proxy;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::WlKeyboard;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keysym};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, BTN_MIDDLE, PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::KeyboardInteractivity;

use edel::apps;
use edel::i18n::tr;

use crate::a11y;
use crate::popup::{self, Popup};
use crate::toplevels::Hand;
use crate::widgets::Task;
use crate::window_row::{self, Hit, Item, MOST, View};
use crate::{APP_WINDOWS, MARGIN, Shell};

/// The row while it is open: what it shows, the windows it shows (the same
/// order as its items), where it hangs and what was last sent to the
/// compositor for its pictures.
pub struct WindowRow {
    pub(crate) popup: Popup<View>,
    keyboard: Option<WlKeyboard>,
    view: View,
    /// The window that was focused when the row opened. The row takes the
    /// keyboard, so by then no window has it, yet this is where the person
    /// came from.
    from: Option<Hand>,
    /// The windows behind the items, in the same order.
    hands: Vec<Hand>,
    /// What screen readers read of it (M6.9).
    reader: a11y::Reader,
    /// The app whose windows these are, its icon's name, and the panel it
    /// hangs on with the place along it it was opened over.
    app: String,
    icon: Option<String>,
    panel: usize,
    centre: f32,
    /// The shadow's room round the card, logical pixels.
    room: u32,
    /// The item whose window the compositor is peeking at, if any.
    peeked: Option<usize>,
    /// The pictures sent, each window with its place on the surface, so
    /// only changes are sent again.
    told: Vec<(Hand, (i32, i32, i32, i32))>,
    /// What the log said last: the number of windows and the places.
    logged: Option<(usize, String)>,
}

/// The app's icon's name from its desktop file, if it has one.
fn icon_of(id: &str) -> Option<String> {
    apps::read_all(&apps::dirs())
        .into_iter()
        .find(|a| a.id == id)
        .and_then(|a| a.icon)
}

impl Shell {
    /// The room a row of `panel`'s width may take: the panel's width less
    /// the margins on both sides. None when the panel is gone.
    fn row_room(&self, panel: usize) -> Option<f32> {
        self.panels
            .get(panel)
            .map(|p| p.width as f32 - 2.0 * MARGIN as f32)
    }

    /// The row's windows and its view for the app's `hands`: the first
    /// `MOST`, each with its task. The lit item is `lit` when given, else the
    /// window after the focused one, as the window list opens on (M6.19).
    /// Pictures when the compositor can draw them and the items fit `room`.
    fn row_view(
        &self,
        hands: &[Hand],
        lit: Option<usize>,
        from: Option<&Hand>,
        icon: Option<String>,
        room: f32,
    ) -> (Vec<Hand>, View) {
        let pairs: Vec<(Hand, Task)> = hands
            .iter()
            .take(MOST)
            .filter_map(|h| Some((h.clone(), self.toplevels.task_of(h)?)))
            .collect();
        let count = pairs.len();
        let focused = pairs.iter().position(|(h, _)| Some(h) == from);
        let lit = lit
            .unwrap_or_else(|| focused.map_or(0, |f| (f + 1) % count.max(1)))
            .min(count.saturating_sub(1));
        let items = pairs
            .iter()
            .map(|(h, t)| Item {
                title: t.title.clone(),
                focused: Some(h) == from && !t.minimized,
                minimized: t.minimized,
            })
            .collect();
        let hands = pairs.into_iter().map(|(h, _)| h).collect();
        let pictures = self.link.can_picture() && window_row::fits(count, room);
        let view = View {
            items,
            icon,
            lit,
            on_close: false,
            pictures,
        };
        (hands, view)
    }

    /// A click on app `id`, which has two or more windows, `centre` logical
    /// pixels along panel `i`: its row opens over the app's cell, or closes
    /// if it is open for the same app. The app's own menu and the other
    /// popups close first, as the styles' menu does.
    pub(crate) fn toggle_window_row(&mut self, i: usize, centre: f32, id: &str) {
        let same = self.window_row.as_ref().is_some_and(|r| r.app == id);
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
        let Some(room) = self.row_room(i) else {
            return;
        };
        let hands = self.toplevels.hands(id);
        let icon = icon_of(id);
        let from = hands
            .iter()
            .find(|h| {
                self.toplevels
                    .task_of(h)
                    .is_some_and(|t| t.focused && !t.minimized)
            })
            .cloned();
        let (hands, view) = self.row_view(&hands, None, from.as_ref(), icon.clone(), room);
        if hands.is_empty() {
            return;
        }
        let size = window_row::size(&view, &self.tokens);
        let most = window_row::most(room, &self.tokens);
        let shadow = self.shadow_room();
        let Some(panel) = self.panels.get(i) else {
            return;
        };
        let (edge, scale, panel_width) = (panel.edge, panel.scale, panel.width as i32);
        let Some(popup) = Popup::new(self, APP_WINDOWS, size, most, scale, shadow) else {
            return;
        };
        popup::hang(&popup.surface, edge, size, panel_width, centre, shadow);
        popup
            .surface
            .set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        popup.surface.commit();
        let keyboard = self.grab_keyboard("app windows row", Shell::window_row_key);
        self.window_row = Some(WindowRow {
            popup,
            keyboard,
            view,
            from,
            hands,
            reader: a11y::Reader::new(tr("Open windows")),
            app: id.to_string(),
            icon,
            panel: i,
            centre,
            room: shadow,
            peeked: None,
            told: Vec::new(),
            logged: None,
        });
    }

    /// Closes the row, if it is open, and lets go of its keyboard and buffers.
    pub(crate) fn close_window_row(&mut self) {
        if self.window_row.is_none() {
            return;
        }
        self.end_peek();
        let Some(row) = self.window_row.take() else {
            return;
        };
        if let Some(keyboard) = &row.keyboard {
            self.let_go(keyboard);
        }
        eprintln!("edel-shell-ui: app windows hidden");
    }

    /// Draws the row if what it shows changed, then tells the compositor where
    /// the pictures go.
    pub(crate) fn draw_window_row(&mut self) {
        let glass = self.glass();
        let Some(row) = &mut self.window_row else {
            return;
        };
        let view = row.view.clone();
        let (items, focus) = window_row::nodes(&view, &self.tokens);
        let (w, h) = window_row::size(&view, &self.tokens);
        row.reader
            .update_focused((f64::from(w), f64::from(h)), items, focus);
        let Some(mut pixmap) = row.popup.canvas(&view) else {
            return;
        };
        let scale = row.popup.scale();
        let px = (window_row::ICON * scale).round() as u32;
        let picture = view
            .icon
            .as_deref()
            .and_then(|name| self.icons.get(name, px))
            .cloned();
        window_row::paint(
            &mut pixmap,
            &view,
            &self.tokens,
            picture.as_ref(),
            Some(&mut self.text),
            scale,
        );
        row.popup
            .set_blur(&self.compositor, glass, self.tokens.radius_menu as f32);
        row.popup
            .show(view.clone(), &pixmap, &self.tokens, "window row", &self.qh);
        let count = view.items.len();
        let places = window_row::log(&view, &self.tokens);
        let (shown, placed) = match &row.logged {
            Some((n, p)) => (*n != count, *p != places),
            None => (true, true),
        };
        if shown {
            eprintln!("edel-shell-ui: app windows shown, {count} windows");
        }
        if placed {
            eprintln!("edel-shell-ui: app windows places {places}");
        }
        row.logged = Some((count, places));
        self.send_pictures();
    }

    /// Tells the compositor where each window's picture goes on the card, and
    /// takes away the pictures of windows no longer shown (a zero size). Only
    /// what changed is sent.
    fn send_pictures(&mut self) {
        let Some(row) = &mut self.window_row else {
            return;
        };
        // The compositor's places are on the whole surface: the shadow's room
        // lies round the card.
        let room = row.popup.room() as f32;
        let want: Vec<(Hand, (i32, i32, i32, i32))> = if row.view.pictures {
            window_row::places(&row.view, &self.tokens)
                .into_iter()
                .zip(&row.hands)
                .filter_map(|(p, hand)| {
                    let r = p.picture?;
                    let at = (
                        (room + r.x) as i32,
                        (room + r.y) as i32,
                        r.w as i32,
                        r.h as i32,
                    );
                    Some((hand.clone(), at))
                })
                .collect()
        } else {
            Vec::new()
        };
        let surface: WlSurface = row.popup.surface.wl_surface().clone();
        for (hand, _) in row
            .told
            .iter()
            // A window that is gone took its picture with it.
            .filter(|(h, _)| h.is_alive() && !want.iter().any(|(w, _)| w == h))
        {
            self.link.window_picture(&surface, hand, (0, 0, 0, 0));
        }
        for (hand, at) in want.iter().filter(|w| !row.told.contains(w)) {
            self.link.window_picture(&surface, hand, *at);
        }
        row.told = want;
    }

    /// Shows the window under the lit item, when the row has pictures, for as
    /// long as the lit item stays (M8.107).
    fn peek_lit(&mut self) {
        let Some(row) = &mut self.window_row else {
            return;
        };
        let hand = if row.view.pictures {
            row.hands.get(row.view.lit).cloned()
        } else {
            None
        };
        match hand {
            Some(hand) => {
                self.link.peek(Some(&hand));
                row.peeked = Some(row.view.lit);
            }
            None if row.peeked.is_some() => {
                row.peeked = None;
                self.link.peek(None);
            }
            None => {}
        }
    }

    /// Ends a peek, if one is on.
    fn end_peek(&mut self) {
        let Some(row) = &mut self.window_row else {
            return;
        };
        if row.peeked.take().is_some() {
            self.link.peek(None);
        }
    }

    /// Moves the lit item to `lit`, drawing the row and peeking at it.
    fn move_lit(&mut self, lit: usize) {
        let Some(row) = &mut self.window_row else {
            return;
        };
        row.view.lit = lit;
        row.view.on_close = false;
        self.draw_window_row();
        self.peek_lit();
    }

    /// Brings window `i` of the row forward and closes the row (M8.107).
    fn choose_window_row(&mut self, i: usize) {
        let Some(row) = &self.window_row else {
            return;
        };
        let (Some(hand), Some(item)) = (row.hands.get(i).cloned(), row.view.items.get(i)) else {
            return;
        };
        eprintln!("edel-shell-ui: app window chosen, {}", item.title);
        let seat = self.seat.seats().next();
        self.toplevels.activate_hand(&hand, seat.as_ref());
        self.close_window_row();
    }

    /// Asks window `i` of the row to close. The row stays, and is laid out
    /// again when the compositor says the window is gone (M8.107).
    fn ask_close(&mut self, i: usize) {
        let Some(row) = &self.window_row else {
            return;
        };
        let (Some(hand), Some(item)) = (row.hands.get(i).cloned(), row.view.items.get(i)) else {
            return;
        };
        eprintln!("edel-shell-ui: app window asked to close, {}", item.title);
        self.toplevels.close_hand(&hand);
    }

    /// The compositor said the windows changed while the row is open: its
    /// windows are read again. With none left the row closes; otherwise its
    /// items, size and place are rebuilt, and it is drawn if they changed.
    pub(crate) fn window_row_refresh(&mut self) {
        let Some(row) = &self.window_row else {
            return;
        };
        let (app, panel, centre, lit, icon) = (
            row.app.clone(),
            row.panel,
            row.centre,
            row.view.lit,
            row.icon.clone(),
        );
        let hands = self.toplevels.hands(&app);
        let room = self.row_room(panel);
        let (Some(room), false) = (room, hands.is_empty()) else {
            return self.close_window_row();
        };
        let from = row.from.clone();
        let (hands, view) = self.row_view(&hands, Some(lit), from.as_ref(), icon, room);
        let Some(row) = &self.window_row else {
            return;
        };
        if hands == row.hands
            && view.items == row.view.items
            && view.pictures == row.view.pictures
            && view.lit == row.view.lit
        {
            return;
        }
        let Some(p) = self.panels.get(panel) else {
            return self.close_window_row();
        };
        let (edge, panel_width) = (p.edge, p.width as i32);
        self.end_peek();
        let size = window_row::size(&view, &self.tokens);
        let Some(row) = &mut self.window_row else {
            return;
        };
        row.hands = hands;
        row.view = view;
        row.popup.resize(size, &self.compositor);
        popup::hang(
            &row.popup.surface,
            edge,
            size,
            panel_width,
            centre,
            row.room,
        );
        row.popup.surface.commit();
        self.draw_window_row();
    }

    /// A pointer event on the row's surface.
    pub(crate) fn window_row_pointer(&mut self, event: &PointerEvent) {
        let Some(row) = &self.window_row else {
            return;
        };
        let room = row.popup.room() as f32;
        let (x, y) = (
            event.position.0 as f32 - room,
            event.position.1 as f32 - room,
        );
        let hit = window_row::hit(&row.view, &self.tokens, x, y);
        match &event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                self.window_row_hover(hit)
            }
            PointerEventKind::Leave { .. } => {
                self.end_peek();
                if let Some(row) = &mut self.window_row {
                    if row.view.on_close {
                        row.view.on_close = false;
                        self.draw_window_row();
                    }
                }
            }
            PointerEventKind::Press { button, .. } if *button == BTN_LEFT => match hit {
                Some(Hit::Item(i)) => self.choose_window_row(i),
                Some(Hit::Close(i)) => self.ask_close(i),
                None => {}
            },
            PointerEventKind::Press { button, .. } if *button == BTN_MIDDLE => {
                if let Some(Hit::Item(i) | Hit::Close(i)) = hit {
                    self.ask_close(i);
                }
            }
            _ => {}
        }
    }

    /// The pointer over `hit`: its item is lit, and its close cross is
    /// veiled while the pointer is on it. A new lit item is peeked at.
    fn window_row_hover(&mut self, hit: Option<Hit>) {
        let Some(row) = &mut self.window_row else {
            return;
        };
        let (lit, on_close) = match hit {
            Some(Hit::Item(i)) => (i, false),
            Some(Hit::Close(i)) => (i, true),
            None => (row.view.lit, false),
        };
        // The item lit since the row opened is peeked at too, once the
        // pointer comes to it.
        let peek = hit.is_some() && row.peeked != Some(lit);
        row.view.lit = lit;
        row.view.on_close = on_close;
        self.draw_window_row();
        if peek {
            self.peek_lit();
        }
    }

    /// A key while the row is open: Escape closes, Return, Enter and space
    /// choose the lit item, Delete closes its window, the arrows and Tab and
    /// Shift+Tab move the lit item.
    pub(crate) fn window_row_key(&mut self, event: KeyEvent) {
        let Some(row) = &self.window_row else {
            return;
        };
        let lit = row.view.lit;
        let last = row.view.items.len().saturating_sub(1);
        let by = popup::tab_step(self.shift || event.keysym == Keysym::ISO_Left_Tab);
        let next = match event.keysym {
            Keysym::Escape => return self.close_window_row(),
            Keysym::Return | Keysym::KP_Enter | Keysym::space => {
                return self.choose_window_row(lit);
            }
            Keysym::Delete | Keysym::KP_Delete => return self.ask_close(lit),
            Keysym::Left | Keysym::Up => lit.saturating_sub(1),
            Keysym::Right | Keysym::Down => (lit + 1).min(last),
            Keysym::Tab | Keysym::ISO_Left_Tab => (lit as i32 + by).clamp(0, last as i32) as usize,
            _ => return,
        };
        self.move_lit(next);
    }

    pub(crate) fn is_window_row(&self, surface: &WlSurface) -> bool {
        self.window_row
            .as_ref()
            .is_some_and(|r| r.popup.is(surface))
    }
}

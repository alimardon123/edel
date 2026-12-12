//! The panels' tooltips (M5.9h, the fifth round's `tray.jpg`; every
//! widget since M8.50): a small dark label over what the pointer rests on,
//! saying what a click there does and its shortcut, "Workspace 2, Super+2",
//! "Hidden icons (6)". It shows once the pointer has rested for
//! [`DELAY_MS`], and goes when the pointer moves to something else, leaves
//! the panel or presses. What it says comes from the click itself: the
//! widget's own `input` gives the [`Action`] a click there would run, and
//! [`words`] names that action, so a tooltip never disagrees with what the
//! click does and a new widget gets one by its actions. It is a surface of
//! its own above the panel with no keyboard and no clicks, so the pointer
//! goes on to what lies under it. Plain data and drawing, tested without a
//! display; the shell's side is `impl Shell` below.
//!
//! Logs: `tooltip shown, WORDS`, `tooltip hidden`.

use std::time::Duration;

use edel::i18n::{tr, trf};
use edel::presets::Edge;
use edel::tokens::Tokens;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::client::protocol::wl_surface;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, KeyboardInteractivity};
use tiny_skia::Pixmap;

use crate::paint::{Face, Text, fill};
use crate::popup::Popup;
use crate::quick;
use crate::widgets;
use crate::widgets::{Action, Input, Live};
use crate::{MARGIN, Shell, TOOLTIP};

/// How long the pointer rests before the tooltip shows, milliseconds.
pub const DELAY_MS: u64 = 600;

/// The label's height in logical pixels, its room at each side of the
/// words, and its distance from the panel's edge.
const HEIGHT: u32 = 24;
const PAD: f32 = 8.0;
const GAP: i32 = 6;

/// What the tooltip says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub text: String,
}

/// What a tooltip names: a click's action on panel `i`, or a part of
/// quick settings drawn as an icon alone.
#[derive(Clone, Debug, PartialEq)]
pub enum On {
    Panel(usize, Action),
    Quick(quick::Focus),
}

/// The open tooltip: its surface, what it shows, and what it names.
pub struct Tip {
    pub popup: Popup<View>,
    pub view: View,
    pub on: On,
}

/// What the tooltip says for `action`, a click on a panel widget: the
/// words of what it does, then its shortcut where it has one, as
/// `keys(NAME)` gives the action `NAME`'s keys. None for an action that
/// needs no words (the switcher's arrows, the styles' menu).
pub fn words(
    action: &Action,
    live: &Live,
    keys: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let (what, shortcut) = match action {
        Action::Show(i) => {
            let name = live.workspaces.get(*i).map_or("", |(n, _)| n.as_str());
            let what = if name.is_empty() || name == (i + 1).to_string() {
                trf("Workspace {number}", &[("number", &(i + 1).to_string())])
            } else {
                trf("Workspace {name}", &[("name", name)])
            };
            (what, Some(format!("go_to_workspace_{}", i + 1)))
        }
        Action::Overview => (
            tr("All workspaces").to_string(),
            Some("show_workspaces".into()),
        ),
        Action::Activate(i) | Action::Minimize(i) => (live.windows.get(*i)?.title.clone(), None),
        Action::TogglePolicy => {
            let what = if live.policy == "tiling" {
                tr("Tiling: switch to floating")
            } else {
                tr("Floating: switch to tiling")
            };
            (what.to_string(), Some("toggle_tiling".into()))
        }
        Action::NextKeyboardLayout => {
            let (layouts, now) = &live.keyboard;
            let name = layouts.get(*now).map_or("", String::as_str);
            (
                trf("Keyboard layout: {name}", &[("name", name)]),
                Some("next_keyboard_layout".into()),
            )
        }
        Action::Launcher => (tr("Apps").to_string(), Some("open_launcher".into())),
        Action::Quick => (tr("Quick settings").to_string(), None),
        Action::Centre => (tr("Calendar and notifications").to_string(), None),
        Action::Notifications => (tr("Notifications").to_string(), None),
        Action::App(id) => {
            let pin = live
                .pinned
                .iter()
                .chain(&live.installed)
                .find(|p| &p.id == id)?;
            (pin.name.clone(), None)
        }
        Action::Tray(id, _) => {
            let item = live.tray.iter().find(|t| &t.id == id)?;
            (item.label.clone(), None)
        }
        Action::TrayOpen => {
            let hidden = widgets::tray::split(live).1.len();
            (
                widgets::tray::hidden_label(hidden),
                Some("show_tray".into()),
            )
        }
        Action::InUse(_) => (
            tr("Apps using the camera, microphone or screen").to_string(),
            None,
        ),
        Action::View(_) | Action::Styles | Action::AppMenu(_) | Action::WindowMenu(_) => {
            return None;
        }
    };
    if what.is_empty() {
        return None;
    }
    Some(match shortcut.as_deref().and_then(keys) {
        Some(keys) => trf("{what}, {keys}", &[("what", &what), ("keys", &keys)]),
        None => what,
    })
}

/// The label's size in logical pixels: the words at
/// `size.panel_text_small`, regular (Inter's medium weight spaces words
/// far too widely), and [`PAD`] on each side, [`HEIGHT`]
/// high. Without text it is only the padding.
pub fn size(view: &View, tokens: &Tokens, text: Option<&mut Text>) -> (u32, u32) {
    let size = tokens.panel_text_small_size as f32;
    let words = match text {
        Some(text) => text.line_in(&view.text, size, Face::REGULAR).width,
        None => 0.0,
    };
    ((words + 2.0 * PAD).ceil() as u32, HEIGHT)
}

/// Draws the label into `pixmap` at `s` device pixels per logical pixel: a
/// rounded rectangle of the panel's text colour, the words centred in the
/// panel's colour, so it stands out from the panel as the mockup's dark
/// label does.
pub fn paint(pixmap: &mut Pixmap, view: &View, tokens: &Tokens, text: Option<&mut Text>, s: f32) {
    let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
    let radius = tokens.radius_small as f32 * s;
    fill(pixmap, 0.0, 0.0, w, h, radius, tokens.panel_text);
    if let Some(text) = text {
        let size = tokens.panel_text_small_size as f32 * s;
        let mut line = text.line_in(&view.text, size, Face::REGULAR);
        // A line is 1.25 times its size high, as the text is laid out.
        let x = (w - line.width) / 2.0;
        let y = (h - size * 1.25) / 2.0;
        text.draw(pixmap, &mut line, x, y, tokens.panel);
    }
}

impl Shell {
    /// The pointer on panel `i` at `x` logical pixels along it. A shown
    /// tooltip stays while the pointer is on what it names and goes when
    /// it moves to something else; otherwise the wait starts again, so a
    /// tooltip shows only where the pointer rests (M8.50).
    pub fn tooltip_hover(&mut self, i: usize, x: f32) {
        if self.tooltip.is_some() {
            let on = self
                .action_at(i, x, Input::Click)
                .map(|(a, ..)| On::Panel(i, a));
            if on.is_some() && on.as_ref() == self.tooltip.as_ref().map(|t| &t.on) {
                return;
            }
            self.hide_tooltip();
        }
        if let Some(token) = self.tooltip_timer.take() {
            self.handle.remove(token);
        }
        self.tooltip_timer = self
            .handle
            .insert_source(
                Timer::from_duration(Duration::from_millis(DELAY_MS)),
                move |_, _, shell: &mut Shell| {
                    shell.tooltip_timer = None;
                    shell.show_tooltip(i, x);
                    TimeoutAction::Drop
                },
            )
            .inspect_err(|e| eprintln!("edel-shell-ui: no timer for the tooltip: {e}"))
            .ok();
    }

    /// Shows the tooltip for what lies at `at` logical pixels along panel
    /// `i`: centred on the pointer and kept inside the screen, `GAP` px
    /// from the panel. Nothing is shown while what the panel opens (the
    /// launcher, quick settings, the notifications, the tray's grid or a
    /// menu) is open, or where a click does nothing.
    fn show_tooltip(&mut self, i: usize, at: f32) {
        let open = self.live.launcher || self.live.quick || self.live.centre || self.live.bell_open;
        if open || self.tray_grid.is_some() || self.panel_menu.is_some() || self.styles.is_some() {
            return;
        }
        let Some((action, ..)) = self.action_at(i, at, Input::Click) else {
            return;
        };
        let (machine, person) = crate::settings_texts();
        let keys = |name: &str| {
            edel::shortcuts::keys_in(name, [machine.as_deref(), person.as_deref()])
                .map(|k| k.to_string())
        };
        let Some(text) = words(&action, &self.live, &keys) else {
            return;
        };
        let Some(panel) = self.panels.get(i) else {
            return;
        };
        let (edge, scale) = (panel.edge, panel.scale);
        self.put_tooltip(text, edge, scale, at, GAP, On::Panel(i, action));
    }

    /// The pointer over quick settings' part `over`, or none: as
    /// [`Shell::tooltip_hover`] does for a panel, for the parts drawn as
    /// an icon alone (M8.50). Not on the sheet of a narrow screen, which
    /// is touched.
    pub fn quick_tooltip_hover(&mut self, over: Option<quick::Focus>) {
        let on = over.map(On::Quick);
        if self.tooltip.as_ref().map(|t| &t.on) == on.as_ref() && on.is_some() {
            return;
        }
        self.hide_tooltip();
        let Some(focus) = over else {
            return;
        };
        self.tooltip_timer = self
            .handle
            .insert_source(
                Timer::from_duration(Duration::from_millis(DELAY_MS)),
                move |_, _, shell: &mut Shell| {
                    shell.tooltip_timer = None;
                    shell.show_quick_tooltip(focus);
                    TimeoutAction::Drop
                },
            )
            .inspect_err(|e| eprintln!("edel-shell-ui: no timer for the tooltip: {e}"))
            .ok();
    }

    /// Shows the tooltip of quick settings' part `focus`, centred under
    /// it (over it when the card hangs from a bottom panel), when the part
    /// is drawn as an icon alone.
    fn show_quick_tooltip(&mut self, focus: quick::Focus) {
        let Some((view, layout)) = self.quick_view() else {
            return;
        };
        let Some(card) = &self.quick else {
            return;
        };
        if card.state.compact {
            return;
        }
        let Some((text, rect)) = quick::tip(&view, &layout, focus) else {
            return;
        };
        let Some(panel) = self
            .panels
            .iter()
            .find(|p| p.row.all().any(|w| w.name == "status"))
        else {
            return;
        };
        let (edge, scale) = (panel.edge, panel.scale);
        let (w, h) = (layout.size.0 as f32, layout.size.1 as f32);
        // The card's corner is MARGIN in from the screen's side and from
        // the room the panels leave (`open_quick`).
        let screen = self.screen_width() as f32;
        let at = screen - MARGIN as f32 - w + rect.x + rect.w / 2.0;
        let from_edge = match edge {
            Edge::Top => rect.y + rect.h,
            Edge::Bottom => h - rect.y,
        };
        let gap = MARGIN + from_edge.round() as i32 + GAP;
        self.put_tooltip(text, edge, scale, at, gap, On::Quick(focus));
    }

    /// Opens the tooltip saying `text`, centred on `at` logical pixels
    /// along the screen and kept inside it, `gap` px from the side of the
    /// screen `edge` names, in the room the panels leave.
    fn put_tooltip(&mut self, text: String, edge: Edge, scale: u32, at: f32, gap: i32, on: On) {
        let view = View { text };
        let (w, h) = size(&view, &self.tokens, Some(&mut self.text));
        let screen = match self.screen_width() {
            0 => self.panels.first().map_or(0, |p| p.width),
            width => width,
        } as i32;
        let most = (screen - w as i32 - MARGIN).max(MARGIN);
        let left = (at as i32 - w as i32 / 2).clamp(MARGIN, most);
        let Some(mut popup) = Popup::new(self, TOOLTIP, (w, h), (w, h), scale, 0) else {
            return;
        };
        popup.set_no_input(&self.compositor);
        let side = match edge {
            Edge::Top => Anchor::TOP,
            Edge::Bottom => Anchor::BOTTOM,
        };
        popup.surface.set_anchor(side | Anchor::LEFT);
        popup.surface.set_margin(gap, 0, gap, left);
        // A tooltip never takes the keyboard.
        popup
            .surface
            .set_keyboard_interactivity(KeyboardInteractivity::None);
        popup.surface.commit();
        self.tooltip = Some(Tip { popup, view, on });
        self.draw_tooltip();
    }

    /// Draws the tooltip if it is not drawn yet.
    pub fn draw_tooltip(&mut self) {
        let Some(tip) = &mut self.tooltip else {
            return;
        };
        let Some(mut pixmap) = tip.popup.canvas(&tip.view) else {
            return;
        };
        let scale = tip.popup.scale();
        paint(
            &mut pixmap,
            &tip.view,
            &self.tokens,
            Some(&mut self.text),
            scale,
        );
        tip.popup
            .set_blur(&self.compositor, false, self.tokens.radius_menu as f32);
        let first = tip
            .popup
            .show(tip.view.clone(), &pixmap, &self.tokens, "tooltip", &self.qh);
        if first {
            eprintln!("edel-shell-ui: tooltip shown, {}", tip.view.text);
        }
    }

    /// Ends the tooltip's wait and hides the tooltip if it shows. Nothing
    /// happens while neither is up.
    pub fn hide_tooltip(&mut self) {
        if let Some(token) = self.tooltip_timer.take() {
            self.handle.remove(token);
        }
        let Some(tip) = self.tooltip.take() else {
            return;
        };
        drop(tip);
        eprintln!("edel-shell-ui: tooltip hidden");
    }

    /// Whether `surface` is the tooltip's.
    pub fn is_tooltip(&self, surface: &wl_surface::WlSurface) -> bool {
        self.tooltip.as_ref().is_some_and(|t| t.popup.is(surface))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use edel::tokens::Tokens;
    use tiny_skia::Pixmap;

    fn view(text: &str) -> View {
        View {
            text: text.to_string(),
        }
    }

    fn fonts() -> Option<Text> {
        let mut text = Text::load(&Tokens::built_in().font);
        (text.line("A", 13.0).width > 0.0).then_some(text)
    }

    #[test]
    fn the_label_grows_with_its_words_and_is_24_high() {
        let tokens = Tokens::built_in();
        let Some(mut text) = fonts() else {
            return;
        };
        let short = size(&view("Hidden"), &tokens, Some(&mut text));
        let long = size(&view("Hidden icons (6)"), &tokens, Some(&mut text));
        assert_eq!(short.1, 24);
        assert_eq!(long.1, 24);
        assert!(long.0 > short.0, "{long:?} is not wider than {short:?}");
        let bare = size(&view("Hidden icons (6)"), &tokens, None);
        assert_eq!(bare, (16, 24), "without text only the padding");
    }

    #[test]
    fn the_words_are_drawn_on_the_text_colour_and_the_corner_is_clear() {
        let tokens = Tokens::built_in();
        let Some(mut text) = fonts() else {
            return;
        };
        let v = view("Hidden icons (6)");
        let (w, h) = size(&v, &tokens, Some(&mut text));
        let mut pixmap = Pixmap::new(w, h).expect("a pixmap");
        paint(&mut pixmap, &v, &tokens, Some(&mut text), 1.0);
        let at = |x: u32, y: u32| pixmap.pixel(x, y).expect("in the pixmap");
        assert_eq!(at(0, 0).alpha(), 0, "the corner is clear, rounded");
        let fill = at(2, h / 2);
        assert_eq!(fill.alpha(), 255, "the label is drawn");
        let want = tokens.panel_text;
        assert!(
            (f32::from(fill.red()) - want.r * 255.0).abs() < 3.0,
            "the label is the panel's text colour"
        );
        let middle = at(w / 2, h / 2);
        assert_ne!(middle.alpha(), 0, "the middle is drawn");
    }

    fn keys(name: &str) -> Option<String> {
        match name {
            "go_to_workspace_2" => Some("Super+2".into()),
            "toggle_tiling" => Some("Super+Y".into()),
            _ => None,
        }
    }

    #[test]
    fn a_tooltip_names_what_a_click_does_and_its_shortcut() {
        let live = Live {
            workspaces: vec![
                ("1".into(), true),
                ("2".into(), false),
                ("Web".into(), false),
            ],
            policy: "floating".into(),
            pinned: vec![crate::widgets::Pin {
                id: "org.mozilla.firefox.desktop".into(),
                name: "Firefox".into(),
                icon: String::new(),
            }],
            ..Live::default()
        };
        let say = |a: Action| words(&a, &live, &keys);
        assert_eq!(
            say(Action::Show(1)).as_deref(),
            Some("Workspace 2, Super+2")
        );
        assert_eq!(say(Action::Show(2)).as_deref(), Some("Workspace Web"));
        assert_eq!(
            say(Action::TogglePolicy).as_deref(),
            Some("Floating: switch to tiling, Super+Y")
        );
        assert_eq!(
            say(Action::App("org.mozilla.firefox.desktop".into())).as_deref(),
            Some("Firefox")
        );
        assert_eq!(say(Action::Quick).as_deref(), Some("Quick settings"));
        assert_eq!(
            say(Action::App("gone.desktop".into())),
            None,
            "an app not known"
        );
        assert_eq!(say(Action::Styles), None, "the styles' menu needs no words");
    }

    #[test]
    fn without_fonts_the_label_is_still_drawn_in_its_colour() {
        let tokens = Tokens::built_in();
        let v = view("Hidden icons (6)");
        let (w, h) = size(&v, &tokens, None);
        let mut pixmap = Pixmap::new(w * 2, h * 2).expect("a pixmap");
        paint(&mut pixmap, &v, &tokens, None, 2.0);
        // Device pixels: 4 px in from the left, across the middle.
        let pixel = pixmap.pixel(4, h).expect("in the pixmap");
        assert_eq!(pixel.alpha(), 255, "the fill is drawn at scale 2");
    }
}

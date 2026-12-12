//! Tooltips on the title bars' buttons (roadmap M8.50, part b): resting
//! the pointer on Close, Minimize or Maximize for [`AFTER`] shows what a
//! click does and its shortcut, "Close, Super+Q", read from the bindings
//! that act, so a changed shortcut changes the tooltip. It goes when the
//! pointer leaves the button or presses. Drawn as the overview's name
//! pill is, under the pointer, above the windows and the panels.
//!
//! Logs: `title bar tooltip WORDS`.

use std::time::Duration;

use smithay::backend::renderer::gles::GlesRenderer;
use smithay::desktop::Window;
use smithay::utils::{Logical, Point, Rectangle, Size};

use edel::i18n::{tr, trf};

use crate::glance::{Painted, painted, placed};
use crate::glance_look;
use crate::render::Drawn;
use crate::shortcuts::Act;
use crate::state::Edel;
use edel_compositor::frame::Button;

/// How long the pointer rests on a button before its tooltip shows, as
/// shell-ui's `DELAY_MS`.
const AFTER: Duration = Duration::from_millis(600);

/// The most a tooltip may be wide, and its distance below the pointer,
/// in logical pixels.
const MOST: i32 = 320;
const BELOW: f64 = 22.0;

/// The button the pointer rests on, where, and its tooltip once shown.
pub struct BarTip {
    window: Window,
    button: Button,
    at: Point<f64, Logical>,
    words: Option<String>,
    painted: Option<Painted>,
}

/// What `button` does, for a window that is `maximized` or not.
fn what(button: Button, maximized: bool) -> &'static str {
    match button {
        Button::Close => tr("Close"),
        Button::Minimize => tr("Minimize"),
        Button::Maximize if maximized => tr("Restore"),
        Button::Maximize => tr("Maximize"),
    }
}

/// The action whose shortcut a click on `button` matches.
fn act_of(button: Button) -> Act {
    match button {
        Button::Close => Act::Close,
        Button::Minimize => Act::Minimize,
        Button::Maximize => Act::Maximize,
    }
}

impl Edel {
    /// The pointer moved; `hover` is the button it is over now, if any.
    /// A new button starts the wait, anything else ends the tooltip.
    pub fn bar_tip_hover(&mut self, hover: Option<(Window, Button)>, at: Point<f64, Logical>) {
        let same = |t: &BarTip| {
            hover
                .as_ref()
                .is_some_and(|(w, b)| t.window == *w && t.button == *b)
        };
        if self.bar_tip.as_ref().is_some_and(same) {
            return;
        }
        if self.bar_tip.take().is_some_and(|t| t.words.is_some()) {
            self.dirty = true;
        }
        let Some((window, button)) = hover else {
            return;
        };
        self.bar_tip = Some(BarTip {
            window: window.clone(),
            button,
            at,
            words: None,
            painted: None,
        });
        let Some(handle) = &self.handle else {
            return;
        };
        let _ = handle.insert_source(
            smithay::reexports::calloop::timer::Timer::from_duration(AFTER),
            move |_, _, state: &mut Edel| {
                state.bar_tip_due(&window, button);
                smithay::reexports::calloop::timer::TimeoutAction::Drop
            },
        );
    }

    /// A press ends the tooltip.
    pub fn drop_bar_tip(&mut self) {
        if self.bar_tip.take().is_some_and(|t| t.words.is_some()) {
            self.dirty = true;
        }
    }

    /// The pointer has rested on `button` of `window`: if it still does,
    /// the tooltip shows.
    fn bar_tip_due(&mut self, window: &Window, button: Button) {
        let what = what(button, self.is_maximized(window));
        let keys = self
            .bindings
            .iter()
            .find(|b| b.act == act_of(button))
            .map(|b| b.keys.to_string());
        let words = match keys {
            Some(keys) => trf("{what}, {keys}", &[("what", what), ("keys", &keys)]),
            None => what.to_string(),
        };
        let Some(tip) = &mut self.bar_tip else {
            return;
        };
        if tip.window != *window || tip.button != button || tip.words.is_some() {
            return;
        }
        eprintln!("edel-compositor: title bar tooltip {words}");
        tip.words = Some(words);
        self.dirty = true;
    }

    /// The tooltip, when it shows on the screen at `area`: centred under
    /// the pointer and kept inside the screen, painted again only when
    /// its words or the scale change.
    pub fn bar_tip_elements(
        &mut self,
        renderer: &mut GlesRenderer,
        area: Rectangle<i32, Logical>,
        scale: f64,
    ) -> Vec<Drawn> {
        let Some(tip) = &mut self.bar_tip else {
            return Vec::new();
        };
        let Some(words) = &tip.words else {
            return Vec::new();
        };
        if !area.to_f64().contains(tip.at) {
            return Vec::new();
        }
        let shows = format!("{words} {scale} {:?}", self.tokens.backdrop_deep);
        if tip.painted.as_ref().is_none_or(|p| p.shows != shows) {
            let Some(text) = self.text.as_mut() else {
                return Vec::new();
            };
            tip.painted = glance_look::name(words, None, MOST, scale, &self.tokens, text)
                .map(|pixmap| painted(shows, &pixmap));
        }
        let Some(painted) = &tip.painted else {
            return Vec::new();
        };
        let size: Size<i32, Logical> = Size::<f64, Logical>::from((
            f64::from(painted.pixels.0) / scale,
            f64::from(painted.pixels.1) / scale,
        ))
        .to_i32_ceil();
        let x = (tip.at.x - f64::from(size.w) / 2.0).round() as i32;
        let x = x.clamp(
            area.loc.x,
            (area.loc.x + area.size.w - size.w).max(area.loc.x),
        );
        let y = (tip.at.y + BELOW).round() as i32;
        let y = y.min(area.loc.y + area.size.h - size.h);
        placed(
            renderer,
            painted,
            Rectangle::new((x, y).into(), size),
            area,
            scale,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_button_names_what_its_click_does_and_its_shortcut_s_action() {
        assert_eq!(what(Button::Close, false), "Close");
        assert_eq!(what(Button::Minimize, false), "Minimize");
        assert_eq!(what(Button::Maximize, false), "Maximize");
        assert_eq!(what(Button::Maximize, true), "Restore");
        assert_eq!(act_of(Button::Close), Act::Close);
        assert_eq!(act_of(Button::Minimize), Act::Minimize);
        assert_eq!(act_of(Button::Maximize), Act::Maximize);
    }
}

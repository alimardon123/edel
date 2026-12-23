//! A new look shows whole: when the scheme, the accent, the contrast or the
//! wallpaper changes, the screens keep their last picture until every part
//! has drawn itself in the new look, then that picture fades out over them.
//! Before it, the title bars, the bare background, shell-ui, the wallpaper
//! and each app changed one after another as each was done, five steps over
//! 120 ms on a fast machine and far longer on an old one (filmed on
//! 2026-12-23, asked by Alimardon that day).
//!
//! `Edel::look_first` holds the changed settings back until the backend has
//! taken each screen's picture (`take_pictures`), which it does before the
//! next frame. The settings then apply, and `old_look` draws the picture
//! over the live desktop, under the pointer, which keeps moving. The wait
//! ends when the wallpapers are read, shell-ui said it followed
//! (edel-shell-v1's `settings_followed`) and each window on screen drew most
//! of itself since ([`Wait::ready`]), as an app does in new colours, and
//! not for a pressed button. An app that does not follow is waited for only
//! a little, as long as this machine's speed suggests: shell-ui's own time
//! is the measure. Nothing runs otherwise.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use smithay::backend::allocator::Fourcc;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::element::Kind;
use smithay::backend::renderer::element::texture::TextureRenderElement;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::utils::{CommitCounter, with_renderer_surface_state};
use smithay::backend::renderer::{Bind as _, Offscreen as _, Renderer as _};
use smithay::desktop::{Space, Window};
use smithay::output::Output;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Buffer, Logical, Physical, Rectangle, Size, Transform};

use edel_compositor::animation::Anim;
use edel_compositor::settings::Settings;

use crate::render::{Drawn, Element, zoomed};
use crate::state::Edel;

/// The longest a change waits, whatever is missing: a picture that takes
/// longer to read, or a shell-ui that hangs, must not hold the screen.
const LONGEST: Duration = Duration::from_millis(1500);
/// How long the apps get after shell-ui followed: this many times what
/// shell-ui took, within these two.
const APPS_SHARE: u32 = 5;
const APPS_LEAST: Duration = Duration::from_millis(250);
const APPS_MOST: Duration = Duration::from_millis(800);
/// How long after the last part drew the screens show it: two frames, as
/// shell-ui's next surface, or the rest of an app, may wait for the frame
/// before.
const REST: Duration = Duration::from_millis(34);

/// How often the wait looks whether it is over: about a frame. Drawing the
/// same old picture again for it took the processor from the apps that were
/// drawing the new look (seen on 2026-12-23 on one shared processor).
const LOOK_AGAIN: Duration = Duration::from_millis(16);

/// What a change waits for, on the animations' clock. `W` names a window.
#[derive(Debug)]
struct Wait<W> {
    began: Duration,
    /// When the settings last changed: a change during the wait starts
    /// shell-ui's part again, while `began` stays, so no row of changes
    /// holds the screen past `LONGEST`.
    told: Duration,
    /// When shell-ui said it followed; at once with no shell-ui to ask.
    followed: Option<Duration>,
    /// When a part last drew: one of shell-ui's surfaces, or a window for
    /// the first time.
    drew: Duration,
    /// The windows on screen that have not drawn most of themselves since
    /// shell-ui followed, which is when the apps had been told, and how many
    /// windows there were.
    late: Vec<W>,
    windows: usize,
}

impl<W: PartialEq> Wait<W> {
    fn new(now: Duration, windows: Vec<W>) -> Wait<W> {
        Wait {
            began: now,
            told: now,
            followed: None,
            drew: now,
            windows: windows.len(),
            late: windows,
        }
    }

    /// The settings changed again before the last change was shown.
    fn again(&mut self, now: Duration, windows: Vec<W>) {
        *self = Wait {
            began: self.began,
            ..Wait::new(now, windows)
        };
    }

    /// `window` drew most of itself.
    fn window_drew(&mut self, window: &W, now: Duration) {
        if self.followed.is_none() {
            return;
        }
        if let Some(at) = self.late.iter().position(|w| w == window) {
            self.late.swap_remove(at);
            self.drew = now;
        }
    }

    /// How long the apps get from when shell-ui followed.
    fn apps(&self, followed: Duration) -> Duration {
        (followed.saturating_sub(self.told) * APPS_SHARE).clamp(APPS_LEAST, APPS_MOST)
    }

    /// Whether everything shows the new look at `now`, or was waited for
    /// long enough.
    fn ready(&self, now: Duration, wallpapers: bool) -> bool {
        if now >= self.began + LONGEST {
            return true;
        }
        let Some(followed) = self.followed else {
            return false;
        };
        let all = self.late.is_empty() && now >= self.drew + REST;
        wallpapers && (all || now >= followed + self.apps(followed))
    }
}

/// One screen's last picture in the old look.
struct Picture {
    id: Id,
    texture: GlesTexture,
    size: (i32, i32),
}

/// A change of look on its way to the screens.
struct Change {
    pictures: HashMap<String, Picture>,
    wait: Wait<WlSurface>,
    /// Each window's last commit, so its next one says what it drew.
    commits: HashMap<WlSurface, CommitCounter>,
    /// The pictures fade out, once everything is ready.
    fade: Option<Anim>,
}

/// The change under way, if any.
#[derive(Default)]
pub struct Relook {
    /// Settings held back until the screens' pictures are taken.
    held: Option<(Settings, Vec<String>)>,
    change: Option<Change>,
    /// The start of the clock the backend's frame callbacks tell.
    started: Option<Instant>,
}

impl Relook {
    /// Whether a change is under way.
    pub fn running(&self) -> bool {
        self.change.is_some()
    }

    /// Whether the screens show their old pictures alone, so no window's
    /// surface is in a frame though all of them should draw.
    pub fn holds(&self) -> bool {
        self.change.as_ref().is_some_and(|c| c.fade.is_none())
    }

    /// Whether the frame callbacks wait for `frames_under_look`, on the
    /// clock that began at `started`: a held picture gives frames without
    /// damage, which no screen paces, so a window drawing without end would
    /// take the processor from the ones waited for.
    pub fn paces(&mut self, started: Instant) -> bool {
        self.started = Some(started);
        self.holds()
    }

    /// Whether the backend is to take the screens' pictures now.
    pub fn wants_pictures(&self) -> bool {
        self.held.is_some()
    }
}

/// Whether the look the whole desktop shares differs between `old` and
/// `new`: what a person switches with one click. The colours, sizes and
/// shapes people set with sliders follow at once, step by step.
fn look_differs(old: &Settings, new: &Settings) -> bool {
    old.color_scheme != new.color_scheme
        || old.contrast != new.contrast
        || old.accent != new.accent
        || old.wallpaper != new.wallpaper
        || old.wallpaper_dark != new.wallpaper_dark
        || old.workspace_wallpapers != new.workspace_wallpapers
}

/// The surfaces of the windows on screen.
fn shown_windows(space: &Space<Window>) -> Vec<WlSurface> {
    space
        .elements()
        .filter_map(|w| w.toplevel().map(|t| t.wl_surface().clone()))
        .collect()
}

/// `surface`'s last commit, and how much of the desktop it drew since the
/// commit `since`, in logical pixels.
fn drawn_since(surface: &WlSurface, since: Option<CommitCounter>) -> Option<(CommitCounter, f64)> {
    let area = |w: i32, h: i32| f64::from(w) * f64::from(h);
    with_renderer_surface_state(surface, |state| {
        let size = state
            .buffer_size()?
            .to_buffer(state.buffer_scale(), state.buffer_transform());
        let shown = state.surface_size()?;
        let drawn: f64 = state
            .damage_since(since)
            .iter()
            .map(|rect| area(rect.size.w, rect.size.h))
            .sum();
        let part = drawn / area(size.w, size.h).max(1.0);
        Some((state.current_commit(), part * area(shown.w, shown.h)))
    })
    .flatten()
}

impl Edel {
    /// Whether something moves on the screens by itself, so another frame
    /// is wanted. A held picture does not: what is drawn under it asks for
    /// frames, and [`Edel::watch_look`] for the first one of the fade.
    pub fn moving(&self) -> bool {
        !self.relook.holds() && (self.animations.running() || self.relook.running())
    }

    /// Looks every [`LOOK_AGAIN`] whether the wait is over, and starts the
    /// fade; until then tells the windows and shell-ui to draw, which no
    /// frame of the held picture does ([`Relook::paces`]).
    fn watch_look(&mut self) {
        let armed = self.handle.as_ref().map(|handle| {
            let timer = Timer::from_duration(LOOK_AGAIN);
            handle.insert_source(timer, |_, _, state: &mut Edel| {
                if !state.relook.holds() {
                    return TimeoutAction::Drop;
                }
                if state.fade_look() {
                    state.dirty = true;
                    return TimeoutAction::Drop;
                }
                state.frames_under_look();
                TimeoutAction::ToDuration(LOOK_AGAIN)
            })
        });
        if !matches!(armed, Some(Ok(_))) {
            eprintln!("edel-compositor: no clock for the new look, so it shows part by part");
            self.drop_look();
        }
    }

    /// Starts the fade when everything shows the new look, and says whether
    /// it did.
    fn fade_look(&mut self) -> bool {
        let now = self.animations.now();
        let wallpapers = self.wallpapers_read();
        // A fade, so it follows the animations' speed and stops with them;
        // the screens then change in one frame.
        let length = self.animations.style.open;
        let Some(change) = &mut self.relook.change else {
            return false;
        };
        let wait = &change.wait;
        if !wait.ready(now, wallpapers) {
            return false;
        }
        eprintln!(
            "edel-compositor: new look shown whole after {} ms, {} windows, {} late, fading {} ms",
            now.saturating_sub(wait.began).as_millis(),
            wait.windows,
            wait.late.len(),
            length.as_millis()
        );
        // One frame in already: a first frame that still shows the old
        // picture whole would be drawn for nothing.
        change.fade = Some(Anim::new(now.saturating_sub(LOOK_AGAIN), length));
        true
    }

    /// Tells the windows and shell-ui under a held picture to draw.
    fn frames_under_look(&self) {
        let Some(started) = self.relook.started else {
            return;
        };
        let now = started.elapsed();
        for output in self.space.outputs() {
            for window in self.space.elements_for_output(output) {
                window.send_frame(output, now, Some(Duration::ZERO), |_, _| {
                    Some(output.clone())
                });
            }
            crate::layers::send_frames(output, now, None);
        }
    }

    /// Holds `new` back when it changes the look, so the backend takes the
    /// screens' pictures first; gives the settings back to apply at once
    /// when there is nothing to hold for: no screen drawn yet, the login
    /// screen, the screens off, locked, in the overview or a game, or a change still waiting,
    /// whose pictures are the ones to keep.
    pub fn look_first(
        &mut self,
        new: Settings,
        notes: Vec<String>,
    ) -> Option<(Settings, Vec<String>)> {
        if self.relook.held.is_some() {
            self.relook.held = Some((new, notes));
            return None;
        }
        if !look_differs(&self.settings, &new) {
            return Some((new, notes));
        }
        let now = self.animations.now();
        if let Some(change) = self.relook.change.as_mut().filter(|c| c.fade.is_none()) {
            change.wait.again(now, shown_windows(&self.space));
            if !self.links.any() {
                change.wait.followed = Some(now);
            }
            return Some((new, notes));
        }
        if self.animations.context.is_none()
            || self.greeter()
            || self.screens_off
            || self.is_locked()
            || self.overview.is_some()
            || self.playing()
        {
            return Some((new, notes));
        }
        self.relook.held = Some((new, notes));
        None
    }

    /// Takes `outputs`' pictures and applies the settings held back. The
    /// backend calls this before it draws, with no outputs when it cannot
    /// draw now.
    pub fn take_pictures(&mut self, renderer: &mut GlesRenderer, outputs: &[Output]) {
        let mut pictures = HashMap::new();
        for output in outputs {
            match self.picture_now(renderer, output) {
                Ok(picture) => {
                    pictures.insert(output.name(), picture);
                }
                Err(e) => eprintln!("edel-compositor: the new look shows part by part: {e}"),
            }
        }
        let Some((new, notes)) = self.relook.held.take() else {
            return;
        };
        self.relook.change = None;
        if !pictures.is_empty() {
            let windows = shown_windows(&self.space);
            let commits = windows
                .iter()
                .filter_map(|s| Some((s.clone(), drawn_since(s, None)?.0)))
                .collect();
            self.relook.change = Some(Change {
                pictures,
                wait: Wait::new(self.animations.now(), windows),
                commits,
                fade: None,
            });
            self.watch_look();
        }
        self.apply_settings(new, notes);
        if !self.links.any() {
            self.look_followed();
        }
        self.dirty = true;
    }

    /// What `output` shows now, without the pointer.
    fn picture_now(
        &mut self,
        renderer: &mut GlesRenderer,
        output: &Output,
    ) -> Result<Picture, String> {
        let mode = output.current_mode().ok_or("the screen has no mode")?;
        let turned = output.current_transform().transform_size(mode.size);
        let size = (turned.w, turned.h);
        let scale = output.current_scale().fractional_scale();
        let background = self.tokens.background.rgba();
        let (elements, over) = self.elements_and_over(renderer, output);
        let mut texture: GlesTexture = renderer
            .create_buffer(Fourcc::Argb8888, Size::<i32, Buffer>::from(size))
            .map_err(|e| format!("no texture for the screen's picture: {e}"))?;
        let mut target = renderer
            .bind(&mut texture)
            .map_err(|e| format!("binding the screen's picture: {e}"))?;
        OutputDamageTracker::new(Size::<i32, Physical>::from(size), scale, Transform::Normal)
            .render_output(renderer, &mut target, 0, &elements[over..], background)
            .map_err(|e| format!("drawing the screen's picture: {e}"))?;
        drop(target);
        Ok(Picture {
            id: Id::new(),
            texture,
            size,
        })
    }

    /// shell-ui followed the settings and told the apps.
    pub fn look_followed(&mut self) {
        let now = self.animations.now();
        if let Some(change) = &mut self.relook.change {
            change.wait.followed.get_or_insert(now);
            change.wait.drew = now;
        }
    }

    /// One of shell-ui's surfaces drew.
    pub fn look_drawn_shell(&mut self) {
        if let Some(change) = &mut self.relook.change {
            change.wait.drew = self.animations.now();
        }
    }

    /// `surface` drew: `window`'s own, whose surface is `root`, or one it
    /// lays over it, as browsers draw their pages.
    pub fn look_drawn(&mut self, surface: &WlSurface, window: &Window, root: &WlSurface) {
        let now = self.animations.now();
        let Some(change) = &mut self.relook.change else {
            return;
        };
        let since = change.commits.get(surface).copied();
        let Some((commit, drawn)) = drawn_since(surface, since) else {
            return;
        };
        change.commits.insert(surface.clone(), commit);
        let size = window.geometry().size.to_f64();
        if drawn * 2.0 >= size.w * size.h {
            change.wait.window_drew(root, now);
        }
    }

    /// Forgets a change under way, so the live desktop shows: the lock, the
    /// overview and a game are never under an old picture.
    pub fn drop_look(&mut self) {
        self.relook.change = None;
    }

    /// Lays `output`'s picture in the old look over `elements` from `over`
    /// on: alone while the new look is waited for, then fading out over it.
    pub fn old_look(
        &mut self,
        renderer: &GlesRenderer,
        output: &Output,
        elements: &mut Vec<Drawn>,
        over: usize,
    ) {
        let now = self.animations.now();
        let Some(change) = &self.relook.change else {
            return;
        };
        let alpha = match &change.fade {
            None => 1.0,
            Some(fade) if fade.done(now) => {
                self.relook.change = None;
                // Every screen shows itself again, not this one alone.
                self.dirty = true;
                return;
            }
            Some(fade) => 1.0 - fade.eased(now, self.animations.style.feel.windows) as f32,
        };
        // A screen plugged in, resized or turned meanwhile has no picture of
        // its own size, and shows itself.
        let size = output
            .current_mode()
            .map(|mode| output.current_transform().transform_size(mode.size))
            .map(|size| (size.w, size.h));
        let Some(picture) = change
            .pictures
            .get(&output.name())
            .filter(|p| Some(p.size) == size)
        else {
            return;
        };
        let (w, h) = picture.size;
        let scale = output.current_scale().fractional_scale();
        let whole = change.fade.is_none();
        let element = TextureRenderElement::from_static_texture(
            picture.id.clone(),
            renderer.context_id(),
            (0.0, 0.0),
            picture.texture.clone(),
            1,
            Transform::Normal,
            Some(alpha.clamp(0.0, 1.0)),
            Some(Rectangle::<f64, Logical>::from_size(
                (f64::from(w), f64::from(h)).into(),
            )),
            Some((w, h).into()),
            whole.then(|| vec![Rectangle::<i32, Buffer>::from_size((w, h).into())]),
            Kind::Unspecified,
        );
        if whole {
            elements.truncate(over);
        }
        // Pixel for pixel at a fractional scale too, where a logical size
        // rounds to another number of pixels.
        let element = zoomed(Element::Picture(element), (0, 0).into(), 1.0 / scale);
        elements.insert(over, element);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_change_waits_for_the_wallpaper_the_shell_and_every_window() {
        let mut wait = Wait::new(ms(1000), vec!["a", "b"]);
        wait.window_drew(&"a", ms(1010));
        assert_eq!(wait.late.len(), 2, "a had not been told yet");
        assert!(!wait.ready(ms(1100), true), "shell-ui has not followed");
        wait.followed = Some(ms(1040));
        wait.window_drew(&"a", ms(1080));
        assert!(!wait.ready(ms(1200), true), "b has not drawn");
        wait.window_drew(&"b", ms(1100));
        assert!(!wait.ready(ms(1120), true), "two frames of rest");
        assert!(!wait.ready(ms(1200), false), "the wallpaper is not read");
        assert!(wait.ready(ms(1134), true));
        wait.window_drew(&"a", ms(1133));
        assert!(wait.ready(ms(1134), true), "a film playing holds nothing");
        wait.drew = ms(1280);
        assert!(wait.ready(ms(1290), true), "nor does a surface that moves");
    }

    #[test]
    fn an_app_that_does_not_follow_is_waited_for_as_long_as_the_machine_is_slow() {
        let mut wait = Wait::new(ms(0), vec!["still"]);
        wait.followed = Some(ms(20));
        assert!(!wait.ready(ms(200), true));
        assert!(wait.ready(ms(20 + 250), true), "a fast machine: the least");
        wait.followed = Some(ms(120));
        assert!(!wait.ready(ms(700), true));
        assert!(wait.ready(ms(120 + 600), true), "five times shell-ui's 120");
    }

    #[test]
    fn nothing_holds_the_screens_past_the_longest_wait() {
        let mut wait = Wait::new(ms(0), vec!["a"]);
        assert!(!wait.ready(ms(1499), false));
        wait.again(ms(1400), vec!["a"]);
        assert!(wait.ready(ms(1500), false), "changes in a row add no time");
    }

    #[test]
    fn a_slider_is_followed_at_once_and_a_switch_shows_whole() {
        let old = Settings::default();
        let mut slid = old.clone();
        slid.animation_speed = Some(150);
        slid.cursor_size = Some(48);
        assert!(!look_differs(&old, &slid));
        let mut dark = old.clone();
        dark.color_scheme = edel::tokens::Scheme::Dark;
        assert!(look_differs(&old, &dark));
        let mut hills = old.clone();
        hills.wallpaper = Some("hills".into());
        assert!(look_differs(&old, &hills));
    }
}

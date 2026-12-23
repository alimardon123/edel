//! Window animations on screen (roadmap M5.11b): a window fades in when it
//! opens, growing a little on Balanced and Full; a closed window's last
//! picture fades out, shrinking a little; a window the layout moves slides
//! to its new place; a workspace switch (M5.2f) is one spring per screen
//! (M5.14) that the shown windows' pictures and the other workspace's windows
//! share, so the pictures slide off the screen as the others slide in, and
//! three fingers on a touchpad can hold it. `edel_compositor::animation` holds the rules (how
//! long and how far, by tier and `appearance.animations`); this keeps what is
//! animating, starts it from the window events and gives `render.rs` each
//! window's look. While anything animates the backends draw a frame every
//! screen refresh; when it ends they stop, so an idle desktop still draws
//! nothing.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use smithay::backend::renderer::element::Id;
use smithay::backend::renderer::element::memory::MemoryRenderBuffer;
use smithay::backend::renderer::element::solid::SolidColorBuffer;
use smithay::backend::renderer::gles::{GlesRenderer, GlesTexture};
use smithay::backend::renderer::utils::{CommitCounter, RendererSurfaceStateUserData};
use smithay::backend::renderer::{ContextId, Renderer};
use smithay::desktop::Window;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::utils::{Logical, Point, Rectangle, Size, Transform};
use smithay::wayland::compositor::{TraversalAction, with_surface_tree_downward};

use edel_compositor::animation::{
    Anim, Curve, Motion, Slide, Style, Switch, closing, opening, style,
};
use edel_compositor::effects::Tier;
use edel_compositor::frame::Border;

use crate::decoration::data;
use crate::state::Edel;

/// What is animating, on the clock frames are drawn by.
pub struct Animations {
    clock: Instant,
    pub style: Style,
    opening: HashMap<Window, Anim>,
    /// Windows opening out of their app's panel cell (M8.52b): how far
    /// from it they start and how small.
    rising: HashMap<Window, (Point<f64, Logical>, f64)>,
    slides: HashMap<Window, Slide>,
    /// Each screen's workspace switch, by screen name, or `None` for one
    /// switch across every screen when workspaces are not per screen (M5.14).
    pub switches: HashMap<Option<String>, Switch>,
    /// Three fingers hold the workspaces, so a switch is made even where
    /// slides take no time (M5.14).
    pub swiping: bool,
    pub closing: Vec<Closing>,
    /// The snap outline's fade (M8.52b): in while a window is held over a
    /// zone, out once it is let go or moved away.
    outline: Option<Outline>,
    /// Windows maximized, put back or snapped, morphing from their old
    /// frame to the new (M8.52d).
    morphs: HashMap<Window, Morph>,
    /// The renderer whose textures a closed window's picture is made of.
    pub context: Option<ContextId<GlesTexture>>,
    /// The overlay surfaces that popped up, each with when it did (M5.12b4),
    /// kept until the surface hides or is destroyed.
    popups: HashMap<WlSurface, Anim>,
    /// The popups' namespaces already logged (M5.12b4): each is said once
    /// a session, as its line, written while shell-ui writes its own to the
    /// same log, could otherwise cut into shell-ui's lines CI reads.
    popups_said: std::collections::HashSet<String>,
    /// The popups' last pictures, and those fading out, and the namespaces
    /// whose fade out was logged (M8.52e, `fade_out.rs`).
    pub shown: HashMap<WlSurface, crate::fade_out::Shown>,
    pub fading: Vec<crate::fade_out::Fading>,
    pub closed_said: std::collections::HashSet<String>,
    /// When the last frame was drawn (`prune`'s `now`): a popup whose end
    /// came after it still wants one more frame, drawn whole.
    drawn: Duration,
    /// The tier, motion, speed and curve last logged.
    logged: Option<(Tier, Motion, u32, Curve)>,
}

/// The snap outline fading in (`showing`) or out, gliding from one place
/// to the next as it does (M8.103).
struct Outline {
    fade: Anim,
    showing: bool,
    /// Its strength when the fade began, so one turned on its way does not
    /// jump.
    was: f32,
    glide: Anim,
    from: Rectangle<i32, Logical>,
    to: Rectangle<i32, Logical>,
}

impl Outline {
    fn alpha_at(&self, now: Duration, curve: Curve) -> f32 {
        let t = self.fade.eased(now, curve).clamp(0.0, 1.0) as f32;
        let end = if self.showing { 1.0 } else { 0.0 };
        self.was + (end - self.was) * t
    }

    fn done(&self, now: Duration) -> bool {
        self.fade.done(now) && self.glide.done(now)
    }
}

/// How long a morph waits for the window to draw itself at its new size;
/// a window later than this jumps to the size it has.
const MORPH_WAIT: Duration = Duration::from_millis(500);

/// How long after a window took in the size it was asked for and still drew
/// its old one it counts as keeping its size.
const KEEPS_AFTER: Duration = Duration::from_millis(30);

/// A window morphing from its old frame to its new over `Style::settle`
/// (M8.52d), as GNOME and KWin do. It starts at once (M8.103): until the
/// window has drawn itself at its new size, what it shows is stretched to
/// the frame between, and held there if the window is slower than
/// that. Then its new picture is stretched the same way, under the old
/// one fading out.
pub struct Morph {
    anim: Anim,
    /// When it was asked for.
    asked: Duration,
    /// Its frame before and after, title bar included.
    from: Rectangle<i32, Logical>,
    to: Rectangle<i32, Logical>,
    /// Its old picture, the frame it was drawn in and the window's own
    /// size then.
    old: Closing,
    pictured: Rectangle<i32, Logical>,
    own: Size<i32, Logical>,
    /// When the window was first seen to have taken in the new size.
    answered: Option<Duration>,
    /// The old picture's fade, since the window drew at a new size.
    fade: Option<Anim>,
    /// The frames drawn while it morphs, for the log.
    frames: u32,
}

/// A morph at one moment, to draw.
pub struct Morphing {
    /// The frame between the old and the new one.
    pub between: Rectangle<f64, Logical>,
    /// The frame the old picture was drawn in, and its strength; none until
    /// the window has drawn itself at its new size.
    pub old: Option<(Rectangle<i32, Logical>, f32)>,
}

impl Morph {
    /// Whether, at `now`, the window has taken in the new size and still
    /// draws its old one, so it slides rather than stretches.
    fn slides_instead(&self, now: Duration) -> bool {
        self.fade.is_none() && self.answered.is_some_and(|at| now >= at + KEEPS_AFTER)
    }

    fn done(&self, now: Duration) -> bool {
        match &self.fade {
            Some(fade) => self.anim.done(now) && fade.done(now),
            None => now >= self.asked + MORPH_WAIT,
        }
    }

    /// The window as it is at `now`: its frame `outer` and its own size,
    /// with `fade`, how long the old picture takes to go.
    fn at(
        &mut self,
        now: Duration,
        outer: Rectangle<i32, Logical>,
        own: Size<i32, Logical>,
        fade: Duration,
        curve: Curve,
    ) -> Morphing {
        if self.fade.is_none() && own != self.own {
            self.fade = Some(Anim::new(now, fade));
        }
        self.frames += 1;
        let t = self.anim.eased(now, curve);
        // It lands on the frame the window took, which a window of whole
        // letters makes a little smaller than the one it was given.
        let to = if self.fade.is_some() { outer } else { self.to };
        Morphing {
            between: between(self.from, to, t),
            old: self.fade.map(|fade| {
                (
                    self.pictured,
                    1.0 - fade.eased(now, curve).clamp(0.0, 1.0) as f32,
                )
            }),
        }
    }
}

/// The frame between `from` and `to` at `t`, 0 to 1.
pub fn between(
    from: Rectangle<i32, Logical>,
    to: Rectangle<i32, Logical>,
    t: f64,
) -> Rectangle<f64, Logical> {
    let lerp = |a: i32, b: i32| f64::from(a) + (f64::from(b) - f64::from(a)) * t;
    Rectangle::new(
        (lerp(from.loc.x, to.loc.x), lerp(from.loc.y, to.loc.y)).into(),
        (lerp(from.size.w, to.size.w), lerp(from.size.h, to.size.h)).into(),
    )
}

/// A closed window's last picture, fading out, or a window's picture
/// sliding away with the workspace it is on.
pub struct Closing {
    /// It times the fade of a closed window; a leaving picture uses its
    /// spring instead.
    pub anim: Anim,
    /// How many windows were above it: it fades out at that depth.
    pub above: usize,
    /// Its frame, title bar included; it shrinks to the frame's centre.
    pub frame: Rectangle<i32, Logical>,
    /// Its surfaces, as they were last drawn, each with an id of its own
    /// for the fade.
    pub parts: Vec<(Id, Part)>,
    /// Its title bar's last pixels.
    pub bar: Option<Bar>,
    /// Its border, left, right and bottom; two when the bottom is a
    /// gradient, drawn as `strip` (M5.12b2b).
    pub borders: Vec<(SolidColorBuffer, Rectangle<i32, Logical>)>,
    /// The bottom strip of a gradient border, its last pixels and place.
    pub strip: Option<Bar>,
    /// Its picture of a window whose workspace is being left, moving with
    /// that screen's switch; none when it closed.
    pub leave: Option<Leaving>,
    /// The window's corner radius in logical pixels when it was snapshot;
    /// 0 is square (M5.14).
    pub radius: u32,
    /// Where its surfaces were clipped, the window's place, when it was
    /// drawn rounded; none when square (M5.14).
    pub clip_frame: Option<Rectangle<i32, Logical>>,
    /// The border's colours, when its frame has a border drawn (M5.14).
    pub border: Option<Border>,
    /// The border's width in logical pixels.
    pub edge: i32,
    /// A minimized window's picture goes into its app's panel cell
    /// (M8.52b): how far its centre moves and how small it gets.
    pub towards: Option<(Point<f64, Logical>, f64)>,
}

/// A window's picture of a workspace being left (M5.14): it is drawn at
/// `base` from its workspace's place, and moves with the switch of its
/// screen, which is the same spring as the incoming windows', so both move
/// as one. The picture goes when its switch ends or the window comes back.
pub struct Leaving {
    /// Where the picture is drawn from the incoming workspace's place: a
    /// screen's width away, plus where it was sliding.
    pub base: Point<f64, Logical>,
    /// The switch it moves with: its screen's, or `None` for all screens.
    pub screen: Option<String>,
    /// The window it is a picture of, so the picture goes when the window
    /// itself comes back.
    pub window: Window,
}

impl Closing {
    /// Whether it has ended by `now`. A leaving picture is pruned by its
    /// switch's end instead (`Animations::prune`), so it never ends here.
    pub fn done(&self, now: Duration) -> bool {
        match &self.leave {
            Some(_) => false,
            None => self.anim.done(now),
        }
    }
}

/// A closed window's title bar: its last pixels, their size and the bar's
/// place.
pub struct Bar {
    pub buffer: MemoryRenderBuffer,
    pub pixels: (i32, i32),
    pub place: Rectangle<i32, Logical>,
}

/// One surface of a window as last drawn: the texture it showed, kept
/// alive for a fade, and where it was, from the window's origin until it
/// closes and from the layout's after.
#[derive(Clone)]
pub struct Part {
    pub texture: GlesTexture,
    pub at: Point<i32, Logical>,
    pub src: Rectangle<f64, Logical>,
    pub size: Size<i32, Logical>,
    pub scale: i32,
    pub transform: Transform,
    /// The surface's commit it shows, so a live picture in the overview
    /// is drawn anew when the window draws (M5.2j-b4).
    pub commit: CommitCounter,
}

/// How a window is drawn this frame: its alpha, its size as a share of its
/// own, and how far from its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub alpha: f32,
    pub zoom: f64,
    pub offset: Point<f64, Logical>,
}

impl Animations {
    pub fn new(style: Style) -> Animations {
        Animations {
            clock: Instant::now(),
            style,
            opening: HashMap::new(),
            rising: HashMap::new(),
            slides: HashMap::new(),
            switches: HashMap::new(),
            swiping: false,
            closing: Vec::new(),
            outline: None,
            morphs: HashMap::new(),
            context: None,
            popups: HashMap::new(),
            popups_said: std::collections::HashSet::new(),
            shown: HashMap::new(),
            fading: Vec::new(),
            closed_said: std::collections::HashSet::new(),
            drawn: Duration::ZERO,
            logged: None,
        }
    }

    /// The time on the animations' clock.
    pub fn now(&self) -> Duration {
        self.clock.elapsed()
    }

    /// Forgets what ended by `now`; called before each frame is drawn.
    pub fn prune(&mut self, now: Duration) {
        self.opening.retain(|_, anim| !anim.done(now));
        self.rising.retain(|w, _| self.opening.contains_key(w));
        self.slides.retain(|_, slide| !slide.done(now));
        self.switches.retain(|_, switch| !switch.done(now));
        // A leaving picture lives as long as its switch does.
        let switches = &self.switches;
        self.closing.retain(|c| match &c.leave {
            Some(leave) => switches.contains_key(&leave.screen),
            None => !c.done(now),
        });
        if self
            .outline
            .as_ref()
            .is_some_and(|o| !o.showing && o.fade.done(now))
        {
            self.outline = None;
        }
        self.fading.retain(|f| !f.done(now));
        self.morphs.retain(|window, morph| {
            let done = morph.done(now);
            if done {
                eprintln!(
                    "edel-compositor: window {} morphed in {} frames to {}x{}",
                    crate::decoration::title(window),
                    morph.frames,
                    morph.to.size.w,
                    morph.to.size.h
                );
            }
            !done
        });
        self.drawn = now;
    }

    /// Whether anything still animates, so another frame is wanted. A
    /// popup counts until a frame was drawn after its end, so its last
    /// frame on screen is the whole one, not one a step short of it (a
    /// greeter left a shade transparent until the next damage). A held
    /// switch counts for nothing: a still hand on a touchpad draws no
    /// frames (M5.14).
    pub fn running(&self) -> bool {
        let held = |screen: &Option<String>| self.switches.get(screen).is_some_and(Switch::held);
        let closing = self.closing.iter().any(|c| match &c.leave {
            Some(leave) => !held(&leave.screen),
            None => true,
        });
        let switching = !self.switches.values().all(Switch::held);
        let outline = self.outline.as_ref().is_some_and(|o| !o.done(self.drawn));
        !(self.opening.is_empty()
            && !outline
            && self.morphs.is_empty()
            && self.fading.is_empty()
            && self.slides.is_empty()
            && !closing
            && !switching
            && popups_drawn_whole(self.popups.values(), self.drawn))
    }

    /// `window` was shown for the first time.
    pub fn opened(&mut self, window: &Window) {
        if !self.style.open.is_zero() {
            let anim = Anim::new(self.now(), self.style.open);
            self.opening.insert(window.clone(), anim);
        }
    }

    /// The layout moved `window` from `from` to `to`. A window still
    /// opening does not slide: it grows in where it ends up.
    pub fn moved(&mut self, window: &Window, from: Point<i32, Logical>, to: Point<i32, Logical>) {
        if self.opening.contains_key(window) || self.morphs.contains_key(window) {
            return;
        }
        let now = self.now();
        match Slide::start(
            self.slides.get(window),
            from,
            to,
            now,
            self.style.slide,
            self.style.feel.windows,
        ) {
            Some(slide) => self.slides.insert(window.clone(), slide),
            None => self.slides.remove(window),
        };
    }

    /// The snap outline shows at `to`: it fades in as a window opens,
    /// growing out of `window`, the frame of the one dragged; one already
    /// shown glides over from where it is.
    pub fn outline_in(&mut self, window: Rectangle<i32, Logical>, to: Rectangle<i32, Logical>) {
        let now = self.now();
        let (from, was) = self.outline_at(now).map_or((window, 0.0), |(at, alpha)| {
            let at = Rectangle::new(at.loc.to_i32_round(), at.size.to_i32_round());
            (at, alpha)
        });
        self.outline = Some(Outline {
            fade: Anim::new(now, self.style.open),
            showing: true,
            was,
            glide: Anim::new(now, self.style.settle),
            from,
            to,
        });
    }

    /// The snap outline goes: it fades out as a window closes.
    pub fn outline_out(&mut self) {
        let now = self.now();
        let curve = self.style.feel.popups;
        let length = self.style.close;
        if let Some(outline) = &mut self.outline {
            outline.was = outline.alpha_at(now, curve);
            outline.showing = false;
            outline.fade = Anim::new(now, length);
        }
    }

    /// Where the snap outline is at `now` and how strong: none once it has
    /// faded out.
    pub fn outline_at(&self, now: Duration) -> Option<(Rectangle<f64, Logical>, f32)> {
        let outline = self.outline.as_ref()?;
        let t = outline.glide.eased(now, self.style.feel.windows);
        Some((
            between(outline.from, outline.to, t),
            outline.alpha_at(now, self.style.feel.popups),
        ))
    }

    /// `window` follows a person's pointer from now on, not a slide.
    pub fn stop_slide(&mut self, window: &Window) {
        self.slides.remove(window);
        self.morphs.remove(window);
    }

    /// `window` left the screen.
    pub fn forget(&mut self, window: &Window) {
        self.opening.remove(window);
        self.rising.remove(window);
        self.slides.remove(window);
        self.morphs.remove(window);
    }

    /// The picture just kept for a minimized window goes into `cell`
    /// (M8.52b) over the slide's time; false when slides take no time.
    pub fn send_into_cell(&mut self, cell: Rectangle<i32, Logical>) -> bool {
        let length = self.style.slide;
        let now = self.now();
        let Some(closed) = self.closing.last_mut().filter(|c| c.leave.is_none()) else {
            return false;
        };
        if length.is_zero() {
            return false;
        }
        closed.towards = Some(crate::to_panel::towards(closed.frame, cell));
        closed.anim = Anim::new(now, length);
        true
    }

    /// `window`, opening, grows out of its app's panel cell (M8.52b): it
    /// starts `from.0` from its place at `from.1` of its size. False when
    /// it does not open with time to grow.
    pub fn out_of_cell(&mut self, window: &Window, from: (Point<f64, Logical>, f64)) -> bool {
        if !self.opening.contains_key(window) {
            return false;
        }
        self.rising.insert(window.clone(), from);
        true
    }

    /// `window`'s old picture while it morphs.
    pub fn morph_picture(&self, window: &Window) -> Option<&Closing> {
        self.morphs.get(window).map(|m| &m.old)
    }

    /// `window`'s morph at `now`, if it morphs, with its frames counted:
    /// `outer` is its frame now and `own` its own size.
    pub fn morph_at(
        &mut self,
        window: &Window,
        now: Duration,
        outer: Rectangle<i32, Logical>,
        own: Size<i32, Logical>,
    ) -> Option<Morphing> {
        let (fade, curve) = (self.style.close, self.style.feel.windows);
        let morph = self.morphs.get_mut(window)?;
        Some(morph.at(now, outer, own, fade, curve))
    }

    /// Whether `window` waits to draw itself at a morph's new size.
    pub fn awaited(&self, window: &Window) -> bool {
        self.morphs.get(window).is_some_and(|m| m.fade.is_none())
    }

    /// `window`, of `own` size, has `answered` the size a morph asked for:
    /// one that still draws its old size, as one of a fixed size does,
    /// slides on to `frame` instead (M8.52d): stretched, it would show a
    /// size it never takes, and on a software renderer the stretch costs
    /// frames. True when it does.
    pub fn keeps_its_size(
        &mut self,
        window: &Window,
        now: Duration,
        frame: Rectangle<i32, Logical>,
        own: Size<i32, Logical>,
        answered: bool,
    ) -> bool {
        let curve = self.style.feel.windows;
        let Some(morph) = self.morphs.get_mut(window) else {
            return false;
        };
        if own != morph.own || !answered {
            return false;
        }
        morph.answered.get_or_insert(now);
        if !morph.slides_instead(now) {
            return false;
        }
        let at = between(morph.from, morph.to, morph.anim.eased(now, curve));
        self.morphs.remove(window);
        self.slides_kept(window, at.loc.to_i32_round(), frame);
        true
    }

    /// `window`, which keeps its size, slides from `from` to `frame`.
    fn slides_kept(
        &mut self,
        window: &Window,
        from: Point<i32, Logical>,
        frame: Rectangle<i32, Logical>,
    ) {
        eprintln!(
            "edel-compositor: window {} keeps its size {}x{}, so it slides",
            crate::decoration::title(window),
            frame.size.w,
            frame.size.h
        );
        self.moved(window, from, frame.loc);
    }

    /// How `window` is drawn at `now`, on the workspace switch of `screen`
    /// (M5.14) as well as its own slide.
    pub fn look(&self, window: &Window, now: Duration, screen: &Option<String>) -> Look {
        let (alpha, zoom, rise) =
            self.opening
                .get(window)
                .map_or((1.0, 1.0, Point::default()), |anim| {
                    let eased = anim.eased(now, self.style.feel.windows);
                    let (alpha, zoom) = opening(&self.style, eased);
                    match self.rising.get(window) {
                        Some(&(by, small)) => (
                            alpha,
                            small + (1.0 - small) * eased,
                            by.upscale(1.0 - eased),
                        ),
                        None => (alpha, zoom, Point::default()),
                    }
                });
        let slide = self
            .slides
            .get(window)
            .map_or_else(Point::default, |slide| slide.offset_at(now));
        let switch = self
            .switches
            .get(screen)
            .map_or_else(Point::default, |switch| switch.offset_at(now));
        Look {
            alpha,
            zoom,
            offset: slide + switch + rise,
        }
    }

    /// A switch of `by` begins on `screen` at `now` (M5.14): the switch there
    /// before, if any, is carried on, and the pictures already leaving there
    /// move `by` further along, so nothing on the screen jumps. False when
    /// the switch takes no time (and there is no swipe): then the switch on
    /// that screen and its pictures are dropped, and the windows jump.
    pub fn begin_switch(&mut self, screen: &Option<String>, by: Point<f64, Logical>) -> bool {
        let now = self.now();
        let length = self.style.slide;
        if length.is_zero() && !self.swiping {
            self.switches.remove(screen);
            self.closing
                .retain(|c| c.leave.as_ref().is_none_or(|l| &l.screen != screen));
            return false;
        }
        for closed in &mut self.closing {
            if let Some(leave) = closed.leave.as_mut().filter(|l| &l.screen == screen) {
                leave.base += by;
            }
        }
        let next = Switch::start(
            self.switches.get(screen),
            by,
            now,
            length,
            self.style.feel.workspaces,
        );
        self.switches.insert(screen.clone(), next);
        true
    }

    /// `window` is shown again: its leaving pictures go, as a window shown
    /// again is drawn itself, not its picture.
    pub fn came_back(&mut self, window: &Window) {
        self.closing
            .retain(|c| c.leave.as_ref().is_none_or(|l| &l.window != window));
    }

    /// Whether `surface` is an overlay surface that popped up.
    pub fn popped(&self, surface: &WlSurface) -> bool {
        self.popups.contains_key(surface)
    }

    /// How an overlay surface that popped up is drawn at `now`: its alpha
    /// and its size as a share of its own; none when it did not pop up.
    pub fn popup_look(&self, surface: &WlSurface, now: Duration) -> Option<(f32, f64)> {
        self.popups
            .get(surface)
            .map(|anim| opening(&self.style, anim.eased(now, self.style.feel.popups)))
    }

    /// How a closed or leaving window is drawn at `now`.
    pub fn closing_look(&self, closed: &Closing, now: Duration) -> Look {
        if let Some(leaving) = &closed.leave {
            let switch = self
                .switches
                .get(&leaving.screen)
                .map_or_else(Point::default, |switch| switch.offset_at(now));
            let at = leaving.base + switch;
            return Look {
                alpha: 1.0,
                zoom: 1.0,
                offset: at,
            };
        }
        let progress = closed.anim.eased(now, self.style.feel.windows);
        if let Some((by, small)) = closed.towards {
            return Look {
                alpha: ((1.0 - progress) as f32).clamp(0.0, 1.0),
                zoom: 1.0 - (1.0 - small) * progress,
                offset: by.upscale(progress),
            };
        }
        let (alpha, zoom) = closing(&self.style, progress);
        Look {
            alpha,
            zoom,
            offset: Point::default(),
        }
    }
}

impl Edel {
    /// Remembers the renderer whose textures closed windows' pictures are
    /// made of; called once it exists.
    pub fn start_animations(&mut self, renderer: &GlesRenderer) {
        self.animations.context = Some(renderer.context_id());
        self.restyle();
    }

    /// The tier or `appearance.animations` may have changed: the style follows,
    /// and the log says so whenever either changes, even when the style
    /// stays (Lite already only fades, so reduced motion changes nothing
    /// there).
    pub fn restyle(&mut self) {
        let tier = self.tier();
        let motion = self.settings.motion;
        let speed = self
            .settings
            .animation_speed
            .unwrap_or(edel::settings::ANIMATION_SPEED_DEFAULT);
        let curve = self.settings.animation_curve;
        let new = style(tier, motion, speed, curve);
        // Said once the renderer, and so the tier, is known, then on change.
        let known = self.animations.context.is_some();
        // A new tier may square or round the corners (M5.14): the windows
        // that did not move are drawn whole again.
        if known && self.animations.logged.is_some_and(|(was, ..)| was != tier) {
            self.repaint = true;
            self.dirty = true;
        }
        if known && self.animations.logged != Some((tier, motion, speed, curve)) {
            self.animations.logged = Some((tier, motion, speed, curve));
            eprintln!(
                "edel-compositor: animations at tier {tier}, motion {}: open {} ms, close {} ms, slide {} ms, speed {speed} %, curve {} (windows {}, workspaces {}, popups {})",
                motion.name(),
                new.open.as_millis(),
                new.close.as_millis(),
                new.slide.as_millis(),
                curve.name(),
                new.feel.windows.name(),
                new.feel.workspaces.name(),
                new.feel.popups.name()
            );
        }
        self.animations.style = new;
        self.tell_blur();
    }

    /// An overlay surface, such as a popup, shows a picture for the first
    /// time: it pops up, fading in and growing over the style's open length
    /// (M5.12b4). Said once per popup; with no open length nothing happens.
    pub fn popup_mapped(&mut self, surface: &WlSurface, namespace: &str) {
        let open = self.animations.style.open;
        if open.is_zero() || self.animations.popups.contains_key(surface) {
            return;
        }
        let now = self.animations.now();
        self.animations.shows_again(surface);
        self.animations
            .popups
            .insert(surface.clone(), Anim::new(now, open));
        if self.animations.popups_said.insert(namespace.to_string()) {
            eprintln!(
                "edel-compositor: popup {namespace} opens over {} ms",
                open.as_millis()
            );
        }
        self.dirty = true;
    }

    /// An overlay surface hid or was destroyed: its next showing pops up
    /// again.
    pub fn popup_gone(&mut self, surface: &WlSurface) {
        self.animations.popups.remove(surface);
        self.fade_out(surface);
    }

    /// Keeps the textures `window`'s surfaces showed in the frame just
    /// drawn, for its close animation: a client that exits takes its
    /// surfaces with it, often before it says its window is gone.
    pub fn remember_picture(&self, window: &Window) {
        let Some(context) = &self.animations.context else {
            return;
        };
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        data(window).borrow_mut().picture = surface_parts(context, toplevel.wl_surface());
    }

    /// `window` closed: its last picture fades out where it was, if it
    /// was ever drawn.
    pub fn snapshot_closing(&mut self, window: &Window) {
        self.snapshot(window, None);
    }

    /// `window`'s workspace is being left on `screen`'s switch (M5.14), which
    /// began `by` away: its picture is drawn from where it is, moving with
    /// that switch. The window keeps its picture, for when its workspace is
    /// shown again. The caller snapshots only when `begin_switch` said the
    /// switch takes time, so slides taking none does not skip it here.
    pub fn snapshot_leaving(
        &mut self,
        window: &Window,
        by: Point<f64, Logical>,
        screen: Option<String>,
    ) {
        self.snapshot(window, Some((by, screen)));
    }

    /// Keeps `window`'s picture for a close, or for a workspace being left
    /// (`leave`: where its switch began, and the switch's screen). A closed
    /// window's picture is skipped when its close takes no time; a leaving
    /// one is not (see `snapshot_leaving`).
    fn snapshot(&mut self, window: &Window, leave: Option<(Point<f64, Logical>, Option<String>)>) {
        if leave.is_none() && self.animations.style.close.is_zero() {
            return;
        }
        let keep = leave.is_some();
        if let Some(closing) = self.picture_of(window, leave, keep) {
            self.animations.closing.push(closing);
            self.dirty = true;
        }
    }

    /// `window` is maximized, put back or snapped to `to`, its new frame
    /// (M8.52d): it morphs there from its frame now over `Style::settle`;
    /// one whose size stays only slides. Nothing when slides take no time
    /// or the frame stays.
    pub fn morph(&mut self, window: &Window, to: Rectangle<i32, Logical>) {
        let length = self.animations.style.settle;
        let now = self.animations.now();
        // A morph on its way turns from where it has got to.
        let curve = self.animations.style.feel.windows;
        let mut turned = None;
        if let Some(morph) = self.animations.morphs.get_mut(window) {
            if morph.to == to {
                return;
            }
            let at = between(morph.from, morph.to, morph.anim.eased(now, curve));
            let at = Rectangle::new(at.loc.to_i32_round(), at.size.to_i32_round());
            if morph.fade.is_none() {
                // It still shows the picture it had.
                morph.from = at;
                morph.to = to;
                morph.asked = now;
                morph.anim = Anim::new(now, length);
                morph.answered = None;
                self.dirty = true;
                return;
            }
            turned = Some(at);
            self.animations.morphs.remove(window);
        }
        let Some(place) = self.space.element_geometry(window) else {
            return;
        };
        let pictured = self.insets(window).frame(place);
        let from = turned.unwrap_or(pictured);
        if length.is_zero() || from == to || self.desks.hidden_on(window).is_some() {
            return;
        }
        // Only moving, it slides: nothing to stretch or fade.
        if from.size == to.size {
            self.animations.moved(window, from.loc, to.loc);
            return;
        }
        // One that kept this size when last asked for another only slides
        // too; one that has taken a size since is asked again.
        let kept = data(window).borrow().kept_size;
        if kept == Some(place.size) {
            let kept = Rectangle::new(to.loc, pictured.size);
            self.animations.slides_kept(window, from.loc, kept);
            return;
        }
        data(window).borrow_mut().kept_size = None;
        let Some(mut old) = self.picture_of(window, None, true) else {
            return;
        };
        // Its title bar and border strip are buffers the window draws on,
        // so they would show the new bar; the window's own bar, stretched,
        // shows under the fading picture instead.
        old.bar = None;
        old.strip = None;
        eprintln!(
            "edel-compositor: window {} morphs from {}x{} to {}x{} over {} ms",
            crate::decoration::title(window),
            from.size.w,
            from.size.h,
            to.size.w,
            to.size.h,
            length.as_millis()
        );
        self.animations.slides.remove(window);
        self.animations.morphs.insert(
            window.clone(),
            Morph {
                anim: Anim::new(now, length),
                asked: now,
                from,
                to,
                old,
                pictured,
                own: place.size,
                answered: None,
                fade: None,
                frames: 0,
            },
        );
        self.dirty = true;
    }

    /// `window`'s last picture, for a close, a workspace being left
    /// (`leave`) or a morph; `keep` leaves the window its picture.
    fn picture_of(
        &mut self,
        window: &Window,
        leave: Option<(Point<f64, Logical>, Option<String>)>,
        keep: bool,
    ) -> Option<Closing> {
        let style = self.animations.style;
        let place = self.space.element_geometry(window)?;
        let origin = place.loc - window.geometry().loc;
        let insets = self.insets(window);
        let frame = insets.frame(place);
        let radius = self.corner_radius(window);
        let focused = self.focused_window().as_ref() == Some(window);
        let border = (insets.top > 0 && (insets.side > 0 || insets.bottom > 0))
            .then(|| Border::of(&self.tokens, focused));
        let mut frame_data = data(window).borrow_mut();
        let picture = if keep {
            frame_data.picture.clone()
        } else {
            std::mem::take(&mut frame_data.picture)
        };
        let parts: Vec<_> = picture
            .into_iter()
            .map(|part| {
                let at = origin + part.at;
                (Id::new(), Part { at, ..part })
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        let bar = (insets.top > 0)
            .then(|| frame_data.last_bar())
            .flatten()
            .map(|(buffer, pixels)| Bar {
                buffer,
                pixels,
                place: Rectangle::new(frame.loc, (frame.size.w, insets.top).into()),
            });
        let strip = frame_data
            .last_strip()
            .filter(|(_, _, border)| border.start != border.end)
            .map(|(buffer, pixels, _)| Bar {
                buffer,
                pixels,
                place: crate::render::border_places(frame, insets)[2],
            });
        let sides = if strip.is_some() { 2 } else { 3 };
        let borders = if insets.top > 0 && (insets.side > 0 || insets.bottom > 0) {
            frame_data
                .borders
                .iter()
                .cloned()
                .zip(crate::render::border_places(frame, insets))
                .take(sides)
                .collect()
        } else {
            Vec::new()
        };
        drop(frame_data);
        let above = self
            .space
            .elements()
            .rev()
            .position(|w| w == window)
            .unwrap_or(0);
        let now = self.animations.now();
        // A picture still sliding is drawn where the slide has it, so it does
        // not jump; the slide is still here, as `hide` comes after.
        let leave = leave.map(|(by, screen)| {
            let slide = self
                .animations
                .slides
                .get(window)
                .map_or_else(Point::default, |slide| slide.offset_at(now));
            Leaving {
                base: by + slide,
                screen,
                window: window.clone(),
            }
        });
        let length = if leave.is_some() {
            Duration::ZERO
        } else {
            style.close
        };
        Some(Closing {
            anim: Anim::new(now, length),
            above,
            frame,
            parts,
            bar,
            borders,
            strip,
            leave,
            radius,
            clip_frame: (radius > 0).then_some(place),
            border,
            edge: insets.side,
            towards: None,
        })
    }
}

/// The textures `surface`'s tree showed in the frame just drawn, each with
/// where it was from the surface's origin: a window's for its close and
/// morph, a popup's for its fade out (M8.52e).
pub fn surface_parts(context: &ContextId<GlesTexture>, surface: &WlSurface) -> Vec<Part> {
    let mut picture = Vec::new();
    with_surface_tree_downward(
        surface,
        Point::default(),
        |_, states, at| {
            let view = states
                .data_map
                .get::<RendererSurfaceStateUserData>()
                .and_then(|data| data.lock().ok().and_then(|d| d.view()));
            match view {
                Some(view) => TraversalAction::DoChildren(*at + view.offset),
                None => TraversalAction::SkipChildren,
            }
        },
        |_, states, at| {
            let Some(data) = states.data_map.get::<RendererSurfaceStateUserData>() else {
                return;
            };
            let Ok(data) = data.lock() else {
                return;
            };
            let (Some(view), Some(texture)) = (data.view(), data.texture(context.clone())) else {
                return;
            };
            picture.push(Part {
                texture: texture.clone(),
                at: *at + view.offset,
                src: view.src,
                size: view.dst,
                scale: data.buffer_scale(),
                transform: data.buffer_transform(),
                commit: data.current_commit(),
            });
        },
        |_, _, _| true,
    );
    picture
}

/// Whether every popup's end came by `drawn`, the time of the last frame
/// drawn, so each shows whole and no further frame is wanted for them.
fn popups_drawn_whole<'a>(popups: impl IntoIterator<Item = &'a Anim>, drawn: Duration) -> bool {
    popups.into_iter().all(|anim| anim.done(drawn))
}

#[cfg(test)]
mod popup_tests {
    use super::*;

    #[test]
    fn a_morph_goes_from_the_old_frame_to_the_new_and_lands_there() {
        let from = Rectangle::new((100, 100).into(), (400, 300).into());
        let to = Rectangle::new((0, 32).into(), (1280, 768).into());
        assert_eq!(between(from, to, 0.0), from.to_f64());
        assert_eq!(between(from, to, 1.0), to.to_f64());
        let half = between(from, to, 0.5);
        assert_eq!(half.loc, (50.0, 66.0).into());
        assert_eq!(half.size, (840.0, 534.0).into());
    }

    /// A morph of 100 ms from a 250x250 window to the left half.
    fn morph() -> Morph {
        let from = Rectangle::new((515, 255).into(), (250, 250).into());
        Morph {
            anim: Anim::new(Duration::ZERO, ms(100)),
            asked: Duration::ZERO,
            from,
            to: Rectangle::new((0, 0).into(), (640, 760).into()),
            old: Closing {
                anim: Anim::new(Duration::ZERO, Duration::ZERO),
                above: 0,
                frame: from,
                parts: Vec::new(),
                bar: None,
                borders: Vec::new(),
                strip: None,
                leave: None,
                radius: 0,
                clip_frame: None,
                border: None,
                edge: 0,
                towards: None,
            },
            pictured: from,
            own: from.size,
            answered: None,
            fade: None,
            frames: 0,
        }
    }

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_morph_starts_at_once_and_holds_for_a_slow_window() {
        let mut m = morph();
        let (from, to, own) = (m.from, m.to, m.own);
        let mut at = |now, outer, own| m.at(ms(now), outer, own, ms(75), Curve::Smooth);
        let first = at(16, from, own);
        assert!(first.between.size.w > 250.0, "it moves on the first frame");
        assert!(first.old.is_none(), "it still shows its old picture itself");
        // Slower than the slide: held at the new frame.
        assert_eq!(at(200, from, own).between, to.to_f64());
        // It draws at its new size, a little smaller than it was given.
        let took = Rectangle::new((0, 0).into(), (636, 750).into());
        let drew = at(210, took, took.size);
        assert_eq!(drew.between, took.to_f64());
        assert_eq!(drew.old.unwrap(), (from, 1.0));
        assert_eq!(at(285, took, took.size).old.unwrap().1, 0.0);
        assert!(!m.done(ms(284)));
        assert!(m.done(ms(285)));
    }

    #[test]
    fn a_window_that_never_draws_its_new_size_is_not_waited_for_for_ever() {
        let m = morph();
        assert!(!m.done(ms(499)));
        assert!(m.done(ms(500)));
    }

    #[test]
    fn a_window_that_took_in_the_size_and_kept_its_own_slides() {
        let mut m = morph();
        assert!(!m.slides_instead(ms(400)), "it may still take the new size");
        m.answered = Some(ms(20));
        assert!(!m.slides_instead(ms(49)), "its next frame may have it");
        assert!(m.slides_instead(ms(50)), "it kept its size");
        m.fade = Some(Anim::new(ms(30), ms(75)));
        assert!(!m.slides_instead(ms(50)), "it took a new size: it morphs");
    }

    #[test]
    fn a_popup_wants_one_frame_drawn_after_its_end() {
        let anim = Anim::new(Duration::from_millis(0), Duration::from_millis(200));
        // The last frame was drawn at 190 ms: the popup was not yet whole.
        assert!(!popups_drawn_whole([&anim], Duration::from_millis(190)));
        // A frame drawn at 210 ms shows it whole; nothing more is wanted.
        assert!(popups_drawn_whole([&anim], Duration::from_millis(210)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snap_outline_grows_out_of_the_window_glides_and_is_then_gone() {
        let lite = style(Tier::Lite, Motion::Full, 100, Curve::Smooth);
        let window = Rectangle::new((300, 200).into(), (400, 300).into());
        let left = Rectangle::new((0, 0).into(), (640, 760).into());
        let corner = Rectangle::new((0, 0).into(), (640, 380).into());
        let mut animations = Animations::new(lite);
        assert_eq!(animations.outline_at(Duration::ZERO), None);
        animations.outline_in(window, left);
        let start = animations.outline.as_ref().unwrap().fade.start;
        let whole = start + lite.settle;
        assert_eq!(animations.outline_at(start), Some((window.to_f64(), 0.0)));
        assert_eq!(animations.outline_at(whole), Some((left.to_f64(), 1.0)));
        animations.prune(whole);
        assert!(!animations.running(), "a whole outline asks for no frames");
        // The next place: from where it is, without fading in again.
        let shown = animations.outline.as_mut().unwrap();
        shown.fade.length = Duration::ZERO;
        shown.glide.length = Duration::ZERO;
        animations.outline_in(window, corner);
        let turned = animations.outline.as_ref().unwrap().glide.start;
        assert_eq!(animations.outline_at(turned), Some((left.to_f64(), 1.0)));
        // Off: shown and gone at once.
        let mut off = Animations::new(style(Tier::Lite, Motion::Off, 100, Curve::Smooth));
        off.outline_in(window, left);
        assert_eq!(off.outline_at(off.now()), Some((left.to_f64(), 1.0)));
        off.outline_out();
        off.prune(off.now());
        assert_eq!(off.outline_at(off.now()), None);
    }

    #[test]
    fn an_outline_let_go_fades_out_from_where_it_was() {
        let lite = style(Tier::Lite, Motion::Full, 100, Curve::Smooth);
        let place = Rectangle::new((0, 0).into(), (640, 760).into());
        let mut animations = Animations::new(lite);
        animations.outline_in(place, place);
        let shown = animations.outline.as_mut().unwrap();
        shown.was = 1.0;
        animations.outline_out();
        let gone = animations.outline.as_ref().unwrap().fade.start;
        assert_eq!(animations.outline_at(gone).unwrap().1, 1.0);
        animations.prune(gone);
        assert!(animations.running(), "a fading outline asks for frames");
        animations.prune(gone + lite.close);
        assert_eq!(animations.outline_at(gone + lite.close), None);
    }
}

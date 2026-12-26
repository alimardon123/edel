//! What the launcher and the window switcher share (M5.3b, M5.3c): a
//! surface of their own above everything, made when shown and let go when
//! hidden, so shell-ui's idle memory stays the panel's; and a card in the
//! menus' colour and corners holding rows of text, the chosen one lit,
//! and on the Full and Balanced tiers its shadow round it (M5.5e). Sizes
//! come from the tokens, so a change there reaches both. Drawing is plain
//! and tested without a display.

use smithay_client_toolkit::compositor::{CompositorState, FrameCallbackData, Region};
use smithay_client_toolkit::reexports::client::QueueHandle;
use smithay_client_toolkit::reexports::client::protocol::{wl_output::WlOutput, wl_shm, wl_surface};
use smithay_client_toolkit::reexports::protocols::ext::background_effect::v1::client::ext_background_effect_surface_v1::ExtBackgroundEffectSurfaceV1;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{Anchor, Layer, LayerSurface};
use smithay_client_toolkit::shm::slot::SlotPool;
use tiny_skia::{Pixmap, PixmapPaint, Stroke, Transform};

use edel::presets::Edge;
use edel::tokens::{Colour, Tokens};

use crate::backdrop;
use crate::paint::{self, Text, fill, lit, mix, outline, paint_of};
use crate::{MARGIN, Shell};

/// The room round a card's rows, and text's from a row's left, in logical
/// pixels.
pub const PAD: f32 = 8.0;
pub const INSET: f32 = 12.0;

/// How far Tab (`shift` false) or Shift+Tab (true) moves a menu's choice:
/// one row on, or one back (M6.9).
pub fn tab_step(shift: bool) -> i32 {
    if shift { -1 } else { 1 }
}

/// Hangs a card `size` logical pixels on panel `edge`, centred over `centre`
/// along it and kept inside the panel's `panel_width` (M6.19, M8.107): the
/// surface is anchored to the edge and the left, its margins the menus', with
/// `room` round the card for its shadow. Not committed: the caller sets its
/// keyboard and commits.
pub fn hang(
    surface: &LayerSurface,
    edge: Edge,
    size: (u32, u32),
    panel_width: i32,
    centre: f32,
    room: u32,
) {
    let left = beside(size.0, panel_width, centre);
    hang_at(surface, edge, left, 0, room);
}

/// The left edge of a card `width` logical pixels wide centred over `centre`
/// and kept [`MARGIN`] inside `along`, the panel's width or the screen's.
pub fn beside(width: u32, along: i32, centre: f32) -> i32 {
    let most = (along - width as i32 - MARGIN).max(MARGIN);
    (centre as i32 - width as i32 / 2).clamp(MARGIN, most)
}

/// As [`hang`], the card's left edge at `left` and `lift` further from the
/// panel than the menus are.
pub fn hang_at(surface: &LayerSurface, edge: Edge, left: i32, lift: i32, room: u32) {
    let side = match edge {
        Edge::Top => Anchor::TOP,
        Edge::Bottom => Anchor::BOTTOM,
    };
    surface.set_anchor(side | Anchor::LEFT);
    let m = MARGIN - room as i32;
    surface.set_margin(m + lift, m, m + lift, left - room as i32);
}

/// A drawn shadow and what it was drawn for: the card's size and scale in
/// device pixels, whether its cards are glass, and the cards.
type Shadow = ((u32, u32, u32, bool), Vec<Card>, Pixmap);

/// What `set_blur` last sent: whether the cards are glass, the card's size,
/// its cards, the scale and the corners' radius.
type Blur = (bool, (u32, u32), Vec<Card>, u32, f32);

/// A popup's surface, its own buffers and what it last drew, `V`.
pub struct Popup<V> {
    pub surface: LayerSurface,
    pool: SlotPool,
    /// The background effect that asks the compositor to blur behind the
    /// cards, when the compositor offers it (M8.21 21d).
    effect: Option<ExtBackgroundEffectSurfaceV1>,
    /// Whether the cards are glass in the next drawing, as `set_blur` says:
    /// see-through, their fill at the panels' opacity.
    glass: bool,
    /// What `set_blur` last sent, so a region is sent only when it changed.
    blur: Option<Blur>,
    /// Its card's size in logical pixels, and its screen's scale.
    size: (u32, u32),
    scale: u32,
    /// The room for the shadow on every side of the card, logical pixels:
    /// none on Lite (M5.5e). The surface is the card and this round it.
    room: u32,
    /// The cards it holds, logical pixels from its top left corner; none
    /// means one card, the whole of it, in the menus' corners.
    cards: Vec<Card>,
    /// The shadow, drawn once for a card size, scale and cards.
    shadow: Option<Shadow>,
    /// Configured, so it may draw.
    ready: bool,
    /// Drawn and not yet shown by the compositor: the next drawing waits
    /// for its frame, as the panel's does.
    waiting: bool,
    drawn: Option<(V, u32)>,
    /// Takes no clicks at all (the tray's tooltip, M5.9h): its input
    /// region is empty, so the pointer goes on to what lies under it.
    passive: bool,
    /// Asked for the height the compositor gives it (M5.9l, a sheet along
    /// a side), so its surface has no height of its own until [`fill`].
    ///
    /// [`fill`]: Popup::fill
    stretched: bool,
}

impl<V: Clone + PartialEq> Popup<V> {
    /// A surface named `name` for a card `size` big with `room` round it
    /// for its shadow, with buffers for cards up to `most` at `scale`; the
    /// caller places it and commits.
    pub fn new(
        shell: &Shell,
        name: &'static str,
        size: (u32, u32),
        most: (u32, u32),
        scale: u32,
        room: u32,
    ) -> Option<Popup<V>> {
        Self::on(shell, name, size, most, scale, room, None)
    }

    /// As [`new`], on `output` when one is given (the window menu's screen,
    /// M8.60), else on the compositor's choice.
    ///
    /// [`new`]: Popup::new
    pub fn on(
        shell: &Shell,
        name: &'static str,
        size: (u32, u32),
        most: (u32, u32),
        scale: u32,
        room: u32,
        output: Option<&WlOutput>,
    ) -> Option<Popup<V>> {
        let (mw, mh) = (most.0 + 2 * room, most.1 + 2 * room);
        let bytes = (mw * mh * 4 * scale * scale) as usize;
        let pool = SlotPool::new(bytes, &shell.shm)
            .inspect_err(|e| eprintln!("edel-shell-ui: no memory for the {name}: {e}"))
            .ok()?;
        let surface = shell.compositor.create_surface(&shell.qh);
        let effect = shell
            .backdrops
            .as_ref()
            .map(|manager| manager.get_background_effect(&surface, &shell.qh, ()));
        let surface = shell.layers.create_layer_surface(
            &shell.qh,
            surface,
            Layer::Overlay,
            Some(name),
            output,
        );
        let popup = Popup {
            surface,
            pool,
            effect,
            glass: false,
            blur: None,
            size,
            scale,
            room,
            cards: Vec::new(),
            shadow: None,
            ready: false,
            waiting: false,
            drawn: None,
            passive: false,
            stretched: false,
        };
        popup.set_size(&shell.compositor);
        Some(popup)
    }

    /// The surface's size, the card's and the room round it, and where it
    /// takes clicks: on the cards alone.
    fn set_size(&self, compositor: &CompositorState) {
        let (w, h) = self.size;
        let room = self.room;
        // Zero asks the compositor for the height the anchors leave (M5.9l).
        let height = if self.stretched { 0 } else { h + 2 * room };
        self.surface.set_size(w + 2 * room, height);
        if let Ok(region) = Region::new(compositor) {
            // A passive surface adds nothing: its region stays empty.
            if !self.passive && self.cards.is_empty() {
                region.add(room as i32, room as i32, w as i32, h as i32);
            }
            for c in self.cards.iter().filter(|_| !self.passive) {
                let (x, y, w, h) = c.rect.device(1.0);
                region.add(
                    room as i32 + x as i32,
                    room as i32 + y as i32,
                    w as i32,
                    h as i32,
                );
            }
            self.surface
                .wl_surface()
                .set_input_region(Some(region.wl_region()));
        }
    }

    /// Asks the compositor for the card's height: the surface is as tall
    /// as the anchors leave it (a sheet between the top and bottom edges,
    /// clear of the panels' exclusive zones). Takes effect on commit.
    pub fn stretch(&mut self, compositor: &CompositorState) {
        self.stretched = true;
        self.set_size(compositor);
        self.surface.commit();
    }

    /// Takes the card's height from the compositor, `size` logical pixels,
    /// and asks for exactly that: the card then draws as any other.
    pub fn fill(&mut self, size: (u32, u32), compositor: &CompositorState) {
        self.stretched = false;
        self.size = size;
        self.ready = false;
        self.set_size(compositor);
        self.surface.commit();
    }

    /// A new card size, drawn once the compositor agrees.
    pub fn resize(&mut self, size: (u32, u32), compositor: &CompositorState) {
        if size != self.size {
            self.size = size;
            self.ready = false;
            self.set_size(compositor);
            self.surface.commit();
        }
    }

    /// The cards it holds apart on its surface (the notification centre's
    /// notifications and calendar), each with its own shadow and taking
    /// clicks, the room between them neither; none for one card, the whole
    /// surface. Takes effect with the next drawing.
    pub fn set_cards(&mut self, cards: Vec<Card>, compositor: &CompositorState) {
        if cards != self.cards {
            self.cards = cards;
            self.set_size(compositor);
        }
    }

    /// Makes the surface take no clicks at all, as the tray's tooltip does
    /// (M5.9h): the pointer goes on to what lies under it.
    pub fn set_no_input(&mut self, compositor: &CompositorState) {
        self.passive = true;
        self.set_size(compositor);
    }

    /// Asks the compositor to blur behind the cards when `glass` (M8.21
    /// 21d): the blur region is each card's rounded shape, or the whole card
    /// with `radius` corners when it holds none, inset to whole pixels. The
    /// next `show` draws the cards as glass. A passive popup takes none, and
    /// nothing is sent when the compositor offers no effect, or when the
    /// region is what it was. The region takes effect with that `show`'s
    /// commit.
    pub fn set_blur(&mut self, compositor: &CompositorState, glass: bool, radius: f32) {
        let glass = glass && !self.passive && self.effect.is_some();
        self.glass = glass;
        let Some(effect) = &self.effect else {
            return;
        };
        let key = (glass, self.size, self.cards.clone(), self.scale, radius);
        if self.blur.as_ref() == Some(&key) {
            return;
        }
        let region = if glass {
            Region::new(compositor).ok()
        } else {
            None
        };
        if let Some(region) = &region {
            let room = self.room as i32;
            if self.cards.is_empty() {
                for (x, y, w, h) in backdrop::rows(self.size.0 as i32, self.size.1 as i32, radius) {
                    region.add(room + x, room + y, w, h);
                }
            } else {
                for c in &self.cards {
                    let (x, y) = (c.rect.x.ceil(), c.rect.y.ceil());
                    let (w, h) = (
                        c.rect.right().floor() - x,
                        (c.rect.y + c.rect.h).floor() - y,
                    );
                    if w <= 0.0 || h <= 0.0 {
                        continue;
                    }
                    for (rx, ry, rw, rh) in backdrop::rows(w as i32, h as i32, c.radius) {
                        region.add(room + x as i32 + rx, room + y as i32 + ry, rw, rh);
                    }
                }
            }
        }
        effect.set_blur_region(region.as_ref().map(|r| r.wl_region()));
        self.blur = Some(key);
    }

    /// The cards as `(x, y, w, h, radius)` in device pixels from the
    /// drawing's top left corner, at scale `s`: each card, or the whole
    /// drawing of `w` by `h` with the menus' corners when there are none.
    fn shapes(&self, w: u32, h: u32, tokens: &Tokens) -> Vec<(f32, f32, f32, f32, f32)> {
        let s = self.scale as f32;
        if self.cards.is_empty() {
            return vec![(0.0, 0.0, w as f32, h as f32, tokens.radius_menu as f32 * s)];
        }
        self.cards
            .iter()
            .map(|c| {
                let (x, y, w, h) = c.rect.device(s);
                (x, y, w, h, c.radius * s)
            })
            .collect()
    }

    /// The card's size now, logical pixels: what [`Popup::resize`] last
    /// asked for.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The room round the card, logical pixels: where the card starts.
    pub fn room(&self) -> u32 {
        self.room
    }

    pub fn configured(&mut self) {
        self.ready = true;
    }

    /// The compositor showed the last drawing.
    pub fn framed(&mut self) {
        self.waiting = false;
    }

    pub fn set_scale(&mut self, factor: i32) {
        self.scale = factor.clamp(1, 4) as u32;
    }

    pub fn scale(&self) -> f32 {
        self.scale as f32
    }

    pub fn is(&self, surface: &wl_surface::WlSurface) -> bool {
        self.surface.wl_surface() == surface
    }

    /// A clear pixmap to draw `view` into, unless it may not draw yet or
    /// already shows it.
    pub fn canvas(&self, view: &V) -> Option<Pixmap> {
        if !self.ready
            || self.waiting
            || self
                .drawn
                .as_ref()
                .is_some_and(|(v, s)| v == view && *s == self.scale)
        {
            return None;
        }
        Pixmap::new(self.size.0 * self.scale, self.size.1 * self.scale)
    }

    /// The card in `pixmap` with its shadow round it, when it has room
    /// for one; the shadow is drawn once per card size and scale.
    fn framed_card(&mut self, pixmap: &Pixmap, tokens: &Tokens) -> Option<Pixmap> {
        if self.room == 0 {
            return None;
        }
        let s = self.scale;
        let glass = self.glass;
        let key = (pixmap.width(), pixmap.height(), s, glass);
        if self
            .shadow
            .as_ref()
            .is_none_or(|(k, c, _)| *k != key || *c != self.cards)
        {
            let room = self.room * s;
            let mut shadow = if self.cards.is_empty() {
                let r = tokens.radius_menu as f32 * s as f32;
                paint::shadow(key.0, key.1, room, r, tokens, s as f32)?
            } else {
                // Each card's own shadow, laid where the card lies.
                let mut all = Pixmap::new(key.0 + 2 * room, key.1 + 2 * room)?;
                for c in &self.cards {
                    let (x, y, w, h) = c.rect.device(s as f32);
                    let one = paint::shadow(
                        w as u32,
                        h as u32,
                        room,
                        c.radius * s as f32,
                        tokens,
                        s as f32,
                    )?;
                    let paint = PixmapPaint::default();
                    all.draw_pixmap(
                        x as i32,
                        y as i32,
                        one.as_ref(),
                        &paint,
                        Transform::identity(),
                        None,
                    );
                }
                all
            };
            if glass {
                // A glass card is see-through: its shadow must not show
                // through it (M8.21 21d).
                let at = room as f32;
                let cut: Vec<_> = self
                    .shapes(key.0, key.1, tokens)
                    .into_iter()
                    .map(|(x, y, w, h, r)| (x + at, y + at, w, h, r))
                    .collect();
                backdrop::cut(&mut shadow, &cut);
            }
            self.shadow = Some((key, self.cards.clone(), shadow));
        }
        let (_, _, shadow) = self.shadow.as_ref()?;
        let mut out = shadow.clone();
        let at = (self.room * s) as i32;
        let paint = PixmapPaint::default();
        out.draw_pixmap(at, at, pixmap.as_ref(), &paint, Transform::identity(), None);
        Some(out)
    }

    /// Shows `pixmap`, the card drawing `view`, with its shadow round it;
    /// whether it is the first time.
    pub fn show(
        &mut self,
        view: V,
        pixmap: &Pixmap,
        tokens: &Tokens,
        name: &str,
        qh: &QueueHandle<Shell>,
    ) -> bool {
        // The ground first: the cards' colour, at their opacity where they are
        // glass, so the shadow and the frame see the same picture (M8.21 21d).
        let glassed = (self.glass || tokens.card != tokens.panel).then(|| {
            let mut copy = pixmap.clone();
            let shapes = self.shapes(copy.width(), copy.height(), tokens);
            let opacity = match self.glass {
                true => tokens.card_opacity as f32 / 100.0,
                false => 1.0,
            };
            backdrop::glass(&mut copy, tokens.panel, tokens.card, opacity, &shapes);
            copy
        });
        let pixmap = glassed.as_ref().unwrap_or(pixmap);
        let framed = self.framed_card(pixmap, tokens);
        let pixmap = framed.as_ref().unwrap_or(pixmap);
        let (w, h) = (pixmap.width() as i32, pixmap.height() as i32);
        let (buffer, canvas) = match self
            .pool
            .create_buffer(w, h, w * 4, wl_shm::Format::Argb8888)
        {
            Ok(made) => made,
            Err(e) => {
                eprintln!("edel-shell-ui: drawing the {name} failed: {e}");
                return false;
            }
        };
        paint::to_argb(pixmap, canvas);
        let surface = self.surface.wl_surface();
        surface.set_buffer_scale(self.scale as i32);
        surface.damage_buffer(0, 0, w, h);
        if let Err(e) = buffer.attach_to(surface) {
            eprintln!("edel-shell-ui: drawing the {name} failed: {e}");
            return false;
        }
        surface.frame(qh, FrameCallbackData(surface.clone()));
        self.surface.commit();
        self.waiting = true;
        let first = self.drawn.is_none();
        self.drawn = Some((view, self.scale));
        first
    }
}

/// What every pop-up surface does alike for the events `cards.rs` hands
/// on, whatever it shows.
pub trait Shown {
    fn configured(&mut self);
    fn framed(&mut self);
    fn set_scale(&mut self, factor: i32);
}

impl<V: Clone + PartialEq> Shown for Popup<V> {
    fn configured(&mut self) {
        Popup::configured(self);
    }
    fn framed(&mut self) {
        Popup::framed(self);
    }
    fn set_scale(&mut self, factor: i32) {
        Popup::set_scale(self, factor);
    }
}

impl<V> Drop for Popup<V> {
    /// Lets the compositor's background effect go with the popup: wayland-client
    /// sends no destroy when a proxy is dropped (M8.21 21d).
    fn drop(&mut self) {
        if let Some(effect) = self.effect.take() {
            effect.destroy();
        }
    }
}

/// A rectangle, logical pixels from a card's top left corner: what quick
/// settings, the banner and the notification centre lay their parts out in.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn middle(&self) -> f32 {
        self.y + self.h / 2.0
    }

    /// At scale `s`, on whole pixels.
    pub fn device(&self, s: f32) -> (f32, f32, f32, f32) {
        let (x, y) = ((self.x * s).round(), (self.y * s).round());
        let (r, b) = (
            ((self.x + self.w) * s).round(),
            ((self.y + self.h) * s).round(),
        );
        (x, y, r - x, b - y)
    }
}

/// The panel's text dimmed towards the card: secondary text and the
/// quieter kind, as the mockups' `text-2` and `text-3`.
pub fn dim(tokens: &Tokens) -> Colour {
    mix(tokens.panel_text, tokens.panel, 0.29)
}

/// The text's colour at `alpha` over the card: what the mockups' `fill`
/// and `fill-2` are.
pub fn veil(tokens: &Tokens, alpha: f32) -> Colour {
    Colour {
        a: alpha,
        ..tokens.panel_text
    }
}

/// A surface raised on a card, as the mockups draw quick settings'
/// toggles and the notification centre's notifications: the window's
/// colour, white, when it is lighter than the card's, else the text's at
/// a tenth over the card, a lighter grey on the dark scheme.
pub fn raised(tokens: &Tokens) -> Colour {
    let light = |c: Colour| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if light(tokens.window) > light(tokens.card) {
        tokens.window
    } else {
        veil(tokens, 0.10)
    }
}

/// The slider's knob: the lighter of the window's and the text's colour,
/// white on the light scheme and near white on the dark.
pub fn knob(tokens: &Tokens) -> Colour {
    let light = |c: Colour| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if light(tokens.window) > light(tokens.panel_text) {
        tokens.window
    } else {
        tokens.panel_text
    }
}

/// An icon of the shell's own centred in `r`, `px` logical pixels across.
pub fn icon_in(pixmap: &mut Pixmap, name: &str, px: f32, r: Rect, s: f32, c: Colour) {
    let side = (px * s).round();
    let (x, y, w, h) = r.device(s);
    paint::icon(
        pixmap,
        name,
        side,
        x + ((w - side) / 2.0).round(),
        y + ((h - side) / 2.0).round(),
        c,
    );
}

/// `text` broken into at most `lines` lines that `measure` finds no wider
/// than `room`, at spaces; a word wider than a line is broken where it
/// fills one. The last line holds everything left, to be cut short with an
/// ellipsis when drawn (`Text::fit`), so a long text never grows the card
/// past its lines. No text, no lines.
pub fn wrap(
    text: &str,
    lines: usize,
    room: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<String> {
    let mut words: std::collections::VecDeque<String> =
        text.split_whitespace().map(String::from).collect();
    let mut out = Vec::new();
    while out.len() + 1 < lines {
        let Some(mut line) = words.pop_front() else {
            break;
        };
        if measure(&line) > room {
            // The most characters that fit, by halving, and at least one.
            let ends: Vec<usize> = line.char_indices().map(|(i, _)| i).skip(1).collect();
            let (mut fits, mut over) = (0usize, ends.len() + 1);
            while fits + 1 < over {
                let mid = (fits + over) / 2;
                if measure(&line[..ends[mid - 1]]) <= room {
                    fits = mid;
                } else {
                    over = mid;
                }
            }
            let at = if fits == 0 {
                ends.first().copied()
            } else {
                ends.get(fits - 1).copied()
            };
            if let Some(at) = at {
                let rest = line.split_off(at);
                words.push_front(rest);
            }
            out.push(line);
            continue;
        }
        while let Some(next) = words.front() {
            let joined = format!("{line} {next}");
            if measure(&joined) > room {
                break;
            }
            line = joined;
            words.pop_front();
        }
        out.push(line);
    }
    if lines > 0 && !words.is_empty() {
        out.push(words.into_iter().collect::<Vec<_>>().join(" "));
    }
    out
}

/// A card a popup holds, logical pixels from its top left corner, with its
/// corners' radius: where it is drawn, casts its shadow and takes clicks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Card {
    pub rect: Rect,
    pub radius: f32,
}

/// Clears `pixmap` and draws `cards` in the panel's colour at scale `s`,
/// each edged with the glass's hairline (M8.21 part 21n), the room between
/// them left clear.
pub fn cards(pixmap: &mut Pixmap, tokens: &Tokens, s: f32, cards: &[Card]) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    for c in cards {
        let (x, y, w, h) = c.rect.device(s);
        fill(pixmap, x, y, w, h, c.radius * s, tokens.panel);
        paint::rim(pixmap, (x, y, w, h), c.radius * s, s, tokens);
    }
}

/// Clears `pixmap` and draws the card, the whole of it, at scale `s`, edged
/// with the glass's hairline (M8.21 part 21n).
pub fn card(pixmap: &mut Pixmap, tokens: &Tokens, s: f32) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let (w, h) = (pixmap.width() as f32, pixmap.height() as f32);
    fill(
        pixmap,
        0.0,
        0.0,
        w,
        h,
        tokens.radius_menu as f32 * s,
        tokens.panel,
    );
    paint::rim(
        pixmap,
        (0.0, 0.0, w, h),
        tokens.radius_menu as f32 * s,
        s,
        tokens,
    );
}

/// Where text `size` pixels high sits to be in the middle of a row from
/// `top`, `height` high, in logical pixels, at scale `s`.
pub fn middle(top: f32, height: f32, size: f32, s: f32) -> f32 {
    (top + height / 2.0) * s - size * 0.625
}

/// Draws `labels` as rows from `top` logical pixels down, the card's width
/// less its padding, `chosen` lit, in `ink`, at scale `s`; without `text`,
/// only the light.
pub fn rows<'a>(
    pixmap: &mut Pixmap,
    tokens: &Tokens,
    text: Option<&mut Text>,
    labels: impl Iterator<Item = &'a str>,
    top: f32,
    chosen: Option<usize>,
    s: f32,
) {
    let w = pixmap.width() as f32 / s;
    let row = tokens.row as f32;
    if let Some(i) = chosen {
        let y = top + i as f32 * row;
        let r = tokens.radius_control as f32 * s;
        fill(
            pixmap,
            PAD * s,
            y * s,
            (w - 2.0 * PAD) * s,
            row * s,
            r,
            lit(tokens),
        );
    }
    let Some(text) = text else {
        return;
    };
    let size = tokens.panel_text_size as f32 * s;
    let room = (w - 2.0 * (PAD + INSET)) * s;
    for (i, label) in labels.enumerate() {
        let mut line = text.fit(label, size, room);
        let y = middle(top + i as f32 * row, row, size, s);
        text.draw(pixmap, &mut line, (PAD + INSET) * s, y, tokens.panel_text);
    }
}

/// A radio button `d` logical pixels across with its top left corner at
/// `x`, `y` logical pixels, at scale `s`: a ring, and when `on` the ring
/// and a dot half its width in the accent, so exactly one row of a menu
/// shows it is the choice. Off, the ring is the panel's text dimmed
/// towards the card, the colour of a picture's tiles. The ring is as thick
/// as a picture's frame lines, 1.5 px, because the tokens have no line
/// width.
pub fn radio(pixmap: &mut Pixmap, tokens: &Tokens, x: f32, y: f32, d: f32, on: bool, s: f32) {
    let ring = (1.5 * s).max(1.0);
    let (cx, cy) = ((x + d / 2.0) * s, (y + d / 2.0) * s);
    // The stroke lies half inside and half outside its path.
    let r = d / 2.0 * s - ring / 2.0;
    let ink = if on {
        tokens.accent
    } else {
        mix(tokens.panel_text, tokens.panel, 0.45)
    };
    let Some(circle) = tiny_skia::PathBuilder::from_circle(cx, cy, r) else {
        return;
    };
    let stroke = Stroke {
        width: ring,
        ..Stroke::default()
    };
    pixmap.stroke_path(
        &circle,
        &paint_of(ink),
        &stroke,
        Transform::identity(),
        None,
    );
    if on {
        let dot = tiny_skia::PathBuilder::from_circle(cx, cy, d / 4.0 * s);
        if let Some(dot) = dot {
            pixmap.fill_path(
                &dot,
                &paint_of(ink),
                tiny_skia::FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
}

/// The keyboard's ring round a part: 2 px in the accent, 3 px outside the
/// part `r`, whose corners have radius `radius` (logical pixels).
pub fn focus_ring(pixmap: &mut Pixmap, r: Rect, radius: f32, s: f32, tokens: &Tokens) {
    let grown = Rect::new(r.x - 3.0, r.y - 3.0, r.w + 6.0, r.h + 6.0);
    let (x, y, w, h) = grown.device(s);
    outline(
        pixmap,
        (x, y, w, h),
        (radius + 3.0) * s,
        2.0 * s,
        tokens.accent,
    );
}

/// A segmented control's inset: its segments sit this far in from its edges,
/// logical pixels.
const INNER: f32 = 2.0;

/// A segmented control `count` segments of `segment` logical pixels across and
/// `height` high, its right edge at `right`, centred up and down in `row`:
/// the control's place and each segment's (`segmented` draws them). Shared by
/// the panel's menu and the lock screen's part cards (ADR-010).
pub fn segments_at(
    row: Rect,
    right: f32,
    count: usize,
    segment: f32,
    height: f32,
) -> (Rect, Vec<Rect>) {
    let width = count as f32 * segment + 2.0 * INNER;
    let x = right - width;
    let y = row.y + (row.h - height) / 2.0;
    let segments = (0..count)
        .map(|j| {
            Rect::new(
                x + INNER + j as f32 * segment,
                y + INNER,
                segment,
                height - 2.0 * INNER,
            )
        })
        .collect();
    (Rect::new(x, y, width, height), segments)
}

/// A segmented control (M5.31c, moved here in M5.10c6c2): a raised rounded
/// rect, its chosen segment `chosen` filled with the accent, and each
/// segment's word centred in it, the chosen one in the accent's text colour.
/// Without `text`, only the light.
pub fn segmented(
    pixmap: &mut Pixmap,
    text: Option<&mut Text>,
    (control, segments): (Rect, &[Rect]),
    words: &[&str],
    chosen: Option<usize>,
    tokens: &Tokens,
    s: f32,
) {
    segmented_with(
        pixmap,
        text,
        (control, segments),
        words,
        chosen,
        (raised(tokens), tokens.panel_text),
        tokens,
        s,
    );
}

/// `segmented` in the colours given (M5.10c6c3): the control's raised
/// surface and the words' ink for the segments not chosen. The lock screen's
/// part cards draw theirs on the glass this way; the chosen segment is the
/// accent with its own text either way.
#[allow(clippy::too_many_arguments)]
pub fn segmented_with(
    pixmap: &mut Pixmap,
    text: Option<&mut Text>,
    (control, segments): (Rect, &[Rect]),
    words: &[&str],
    chosen: Option<usize>,
    (raised_fill, ink): (Colour, Colour),
    tokens: &Tokens,
    s: f32,
) {
    let (x, y, w, h) = control.device(s);
    fill(
        pixmap,
        x,
        y,
        w,
        h,
        tokens.radius_control as f32 * s,
        raised_fill,
    );
    if let Some(seg) = chosen.and_then(|j| segments.get(j)) {
        let (x, y, w, h) = seg.device(s);
        fill(
            pixmap,
            x,
            y,
            w,
            h,
            tokens.radius_small as f32 * s,
            tokens.accent,
        );
    }
    let Some(text) = text else {
        return;
    };
    let size = tokens.panel_text_small_size as f32 * s;
    for (j, (word, seg)) in words.iter().zip(segments).enumerate() {
        let words_ink = if Some(j) == chosen {
            tokens.accent_text
        } else {
            ink
        };
        let mut line = text.fit(word, size, seg.w * s);
        let x = seg.x * s + ((seg.w * s - line.width) / 2.0).round();
        let y = middle(seg.y, seg.h, size, s);
        text.draw(pixmap, &mut line, x, y, words_ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = pixmap.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    /// Six pixels a character.
    fn six(s: &str) -> f32 {
        s.chars().count() as f32 * 6.0
    }

    #[test]
    fn a_card_edge_reads_in_both_schemes_and_leaves_the_fill_alone() {
        for scheme in [edel::tokens::Scheme::Light, edel::tokens::Scheme::Dark] {
            let tokens = Tokens::built_in_scheme(scheme);
            let mut pixmap = Pixmap::new(200, 120).unwrap();
            card(&mut pixmap, &tokens, 1.0);
            let panel = tokens.panel.bytes();
            // Halfway down the left side: the edge's hairline, then the
            // glass's, then the panel's own fill.
            let edge = pixel(&pixmap, 0, 60);
            let distance = (0..3)
                .map(|k| (edge[k] as i32 - panel[k] as i32).abs())
                .max()
                .unwrap();
            assert!(
                distance >= 8,
                "{scheme:?}: the edge {edge:?} against {panel:?}"
            );
            assert_eq!(pixel(&pixmap, 4, 60)[..3], panel[..3], "{scheme:?}");
        }
    }

    #[test]
    fn text_wraps_at_spaces_and_the_last_line_keeps_the_rest() {
        // Room for 10 characters.
        let room = 60.0;
        assert_eq!(wrap("", 2, room, six), Vec::<String>::new());
        assert_eq!(wrap("hello", 2, room, six), ["hello"]);
        assert_eq!(
            wrap("hello brave new world", 3, room, six),
            ["hello", "brave new", "world"]
        );
        // Two lines: the second holds the rest, to be cut when drawn.
        assert_eq!(
            wrap("one two three four five six seven", 2, room, six),
            ["one two", "three four five six seven"]
        );
        assert_eq!(wrap("a  b\n c", 1, room, six), ["a b c"]);
        assert!(wrap("anything", 0, room, six).is_empty());
    }

    #[test]
    fn a_word_wider_than_a_line_is_broken_where_it_fills_one() {
        let room = 30.0;
        // Five characters a line.
        assert_eq!(wrap("abcdefghijkl", 3, room, six), ["abcde", "fghij", "kl"]);
        assert_eq!(
            wrap("ab abcdefghij", 3, room, six),
            ["ab", "abcde", "fghij"]
        );
        // Never an empty line, even when one character is too wide.
        assert_eq!(wrap("abc", 3, 2.0, six), ["a", "b", "c"]);
        // Multi-byte characters are cut at a character.
        assert_eq!(
            wrap("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}", 3, room, six),
            ["\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}", "\u{e9}"]
        );
    }

    #[test]
    fn the_card_is_round_and_the_chosen_row_is_lit_at_any_scale() {
        let tokens = Tokens::built_in();
        let row = tokens.row;
        for s in [1, 2] {
            let mut pixmap = Pixmap::new(200 * s, (2 * row + 16) * s).unwrap();
            card(&mut pixmap, &tokens, s as f32);
            rows(
                &mut pixmap,
                &tokens,
                None,
                ["a", "b"].into_iter(),
                PAD,
                Some(1),
                s as f32,
            );
            assert_eq!(pixel(&pixmap, 0, 0)[3], 0, "a round corner");
            let back = tokens.panel.bytes();
            let at = |i: u32| {
                pixel(
                    &pixmap,
                    (PAD as u32 + 4) * s,
                    (PAD as u32 + i * row + row / 2) * s,
                )
            };
            assert_eq!(at(0), back);
            assert_ne!(at(1), back);
        }
    }
}

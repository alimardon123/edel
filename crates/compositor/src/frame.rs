//! Server-side window frames (roadmap M4.4): a title bar above each window
//! that asks for one through xdg-decoration or lets the compositor choose,
//! and a thin border round the rest. Apps that draw their own bars, as
//! libadwaita apps do, get none, so nothing is drawn twice. The bar holds
//! the title and the buttons, minimize, maximize and close, at the right
//! or, as on a Mac, at the left (M5.4b): close outermost either way, and
//! minimize before maximize reading left to right.
//!
//! Geometry, hit tests and the bar's pixels are plain data and functions
//! here, tested without a display; the compositor turns the pixels into
//! one texture per window and redraws it only when what it shows changes.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge;
use smithay::utils::{Logical, Point, Rectangle, Size};

use crate::tokens::{Colour, Tokens};

pub use edel::presets::Side;

/// How far outside its frame a window's edge can still be grabbed.
pub const GRIP: i32 = 8;

/// How far inside its title bar's outer edges a window is still grabbed to
/// resize it: the pointer lies on what looks like the window's corner
/// there, and beside it the line of the border is all there is to hit.
pub const INNER: i32 = 3;

/// How far from a corner a grab on an edge resizes from the corner.
pub const CORNER: i32 = 16;

/// What a frame adds round a window, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Insets {
    /// The title bar and the border's top, B rows above the bar's own
    /// rows (M5.12b2b): the bar's height, plus B - 1.
    pub top: i32,
    /// The border, left and right.
    pub side: i32,
    pub bottom: i32,
    /// The title bar's own height: its buttons, title and hairline sit in
    /// its bottom rows, so the buttons' size is this, not `top`.
    pub bar: i32,
}

impl Insets {
    /// A server-side frame: the bar on top, the border on the other sides,
    /// B logical pixels wide (`appearance.border_width`, M5.12b2b). With
    /// B 1 the bar is the title bar's height, as before.
    pub fn server_side(tokens: &Tokens) -> Insets {
        let border = tokens.border as i32;
        let bar = tokens.title_bar_height as i32;
        Insets {
            top: if border >= 1 { bar + border - 1 } else { bar },
            side: border,
            bottom: border,
            bar,
        }
    }

    /// The same frame maximized: the bar alone, as a line along the
    /// screen's own edges outlines nothing (Alimardon, 2026-12-23).
    pub fn maximized(self) -> Insets {
        Insets {
            top: self.bar,
            side: 0,
            bottom: 0,
            bar: self.bar,
        }
    }

    /// The frame round a window at `window`.
    pub fn frame(self, window: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new(
            window.loc - Point::from((self.side, self.top)),
            self.frame_size(window.size),
        )
    }

    /// The window inside the frame at `frame`.
    pub fn window(self, frame: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        Rectangle::new(
            frame.loc + Point::from((self.side, self.top)),
            Size::from((
                (frame.size.w - 2 * self.side).max(1),
                (frame.size.h - self.top - self.bottom).max(1),
            )),
        )
    }

    pub fn frame_size(self, window: Size<i32, Logical>) -> Size<i32, Logical> {
        Size::from((window.w + 2 * self.side, window.h + self.top + self.bottom))
    }
}

/// A button on the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Close,
    Maximize,
    /// Since M5.2h, when the panel's window list brings a minimized
    /// window back.
    Minimize,
}

/// Which buttons the bars show (M5.18a): each, unless the settings file
/// hides it with `layout.close_button`, `minimize_button` or
/// `maximize_button`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    pub close: bool,
    pub minimize: bool,
    pub maximize: bool,
}

impl Default for Shown {
    fn default() -> Shown {
        Shown {
            close: true,
            minimize: true,
            maximize: true,
        }
    }
}

impl Shown {
    pub fn has(self, button: Button) -> bool {
        match button {
            Button::Close => self.close,
            Button::Minimize => self.minimize,
            Button::Maximize => self.maximize,
        }
    }

    /// The shown ones' names, for the log: `close, maximize`, or `none`.
    pub fn names(self) -> String {
        let names: Vec<&str> = [
            (self.close, "close"),
            (self.minimize, "minimize"),
            (self.maximize, "maximize"),
        ]
        .into_iter()
        .filter_map(|(on, name)| on.then_some(name))
        .collect();
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(", ")
        }
    }
}

/// The shown buttons on `side`, from the bar's end inwards: close
/// outermost, then, reading left to right, minimize before maximize, as
/// on the desktops people know; a hidden one leaves no gap.
pub fn buttons(side: Side, shown: Shown) -> impl Iterator<Item = Button> {
    let order = match side {
        Side::Right => [Button::Close, Button::Maximize, Button::Minimize],
        Side::Left => [Button::Close, Button::Minimize, Button::Maximize],
    };
    order.into_iter().filter(move |b| shown.has(*b))
}

/// A part of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    /// The bar outside the buttons: dragging it moves the window.
    Title,
    Button(Button),
    /// An edge or corner: dragging it resizes the window.
    Edge(ResizeEdge),
}

/// The part of a frame of `size` at `point`, measured from the frame's top
/// left, its `shown` buttons on `buttons_side`; none inside the window or
/// beyond the grips. A window that cannot be resized (a maximized one) has no grips,
/// and its border counts as its bar.
pub fn hit(
    size: Size<i32, Logical>,
    insets: Insets,
    point: Point<f64, Logical>,
    resizable: bool,
    buttons_side: Side,
    shown: Shown,
) -> Option<Hit> {
    let (w, h) = (f64::from(size.w), f64::from(size.h));
    let (x, y) = (point.x, point.y);
    let grip = if resizable { f64::from(GRIP) } else { 0.0 };
    if x < -grip || y < -grip || x >= w + grip || y >= h + grip {
        return None;
    }
    let side = f64::from(insets.side);
    let top = f64::from(insets.top);
    let bottom = f64::from(insets.bottom);
    let bar = f64::from(insets.bar.max(1));
    let inner = if resizable { f64::from(INNER) } else { 0.0 };
    if x >= inner && x < w - inner && y >= inner && y < top {
        // Close is 0, the square at the bar's end on that side; then
        // inwards.
        let from_end = match buttons_side {
            Side::Right => ((w - x) / bar).ceil() as usize - 1,
            Side::Left => (x / bar).floor() as usize,
        };
        return Some(
            buttons(buttons_side, shown)
                .nth(from_end)
                .map_or(Hit::Title, Hit::Button),
        );
    }
    if x >= side && x < w - side && y >= top && y < h - bottom {
        return None;
    }
    if !resizable {
        return Some(Hit::Title);
    }
    let corner = f64::from(CORNER);
    // Beside the bar the inner grip counts too, not beside the window's own
    // surface, which hears the pointer itself.
    let beside = if y < top { side.max(inner) } else { side };
    let (in_left, in_right) = (x < beside, x >= w - beside);
    let (in_top, in_bottom) = (y < inner, y >= h - bottom);
    let across = in_top || in_bottom;
    let along = in_left || in_right;
    let left = in_left || (across && x < corner);
    let right = !left && (in_right || (across && x >= w - corner));
    let up = in_top || (along && y < corner);
    let down = !up && (in_bottom || (along && y >= h - corner));
    Some(Hit::Edge(match (up, down, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        _ => ResizeEdge::Right,
    }))
}

/// A window's border colours (M5.12b2b): `start` at the left and the top,
/// `end` at the right; the same colour twice is a plain border.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub start: Colour,
    pub end: Colour,
}

impl Border {
    /// The border of a window, focused or not: `window_border` without the
    /// keyboard; the focused one's two colours with it. A see-through
    /// colour is laid over the title bar's here, once, so the line is the
    /// same all round: drawn see-through it took the bar's colour beside
    /// the bar and the wallpaper's beside the window, and the two edges
    /// did not match (Alimardon, 2026-12-23). One not seen at all stays so.
    pub fn of(tokens: &Tokens, focused: bool) -> Border {
        let (start, end, bar) = if focused {
            (
                tokens.window_border_focused,
                tokens.window_border_focused_end,
                tokens.title_bar_focused,
            )
        } else {
            (tokens.window_border, tokens.window_border, tokens.title_bar)
        };
        let solid = |line: Colour| {
            if line.a <= 0.0 {
                return line;
            }
            Colour {
                a: 1.0,
                ..bar.towards(line, line.a)
            }
        };
        Border {
            start: solid(start),
            end: solid(end),
        }
    }

    /// The colour at column `x` of a border `width` columns wide: the mix
    /// of the two colours by the column's place across it.
    pub fn at(self, x: usize, width: usize) -> Colour {
        if self.start == self.end || width <= 1 {
            return self.start;
        }
        let t = (x as f32 / (width - 1) as f32).clamp(0.0, 1.0);
        // The one colour mixing (`Colour::towards`), its alpha moving too.
        Colour {
            a: self.start.a + (self.end.a - self.start.a) * t,
            ..self.start.towards(self.end, t)
        }
    }

    /// The border as ARGB8888 rows `width` by `height` pixels, the colour
    /// of each column across it, for a bottom strip that is a gradient
    /// (M5.12b2b), in memory order like the bar's pixels.
    pub fn strip(self, width: usize, height: usize) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(width * height * 4);
        for _ in 0..height {
            for x in 0..width {
                let [r, g, b, a] = self.at(x, width).bytes();
                pixels.extend_from_slice(&[b, g, r, a]);
            }
        }
        pixels
    }
}

/// Everything a bar shows; when it changes, the bar is drawn again.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// In pixels on the screen: the logical size times the scale, so the
    /// bar is sharp at any scale (M4.6).
    pub width: i32,
    pub height: i32,
    /// The screen's scale, in 120ths, as `wp_fractional_scale_v1` gives it.
    pub scale_120: u32,
    pub title: String,
    pub focused: bool,
    pub maximized: bool,
    pub hovered: Option<Button>,
    /// Whether the font had loaded.
    pub text: bool,
    /// Which title font is loaded and at what size (M5.12b5): the state
    /// counts each new one, so a bar drawn with another draws again.
    pub text_key: u32,
    /// The side the buttons sit on (M5.4b).
    pub side: Side,
    /// Which buttons it shows (M5.18a).
    pub shown: Shown,
    /// The app's icon, by its name in the icon themes, shown left of the
    /// title (M5.6a); none for an app without one.
    pub icon: Option<String>,
    /// Light or dark (M5.5c): a new scheme draws the bar again.
    pub scheme: crate::tokens::Scheme,
    /// The window's border (M5.12b2b): its edge along the bar's top and
    /// sides, drawn in the colours it names.
    pub border: Border,
    /// The radius of the bar's top corners in its own pixels (M5.14): what
    /// lies outside them is transparent, and the border follows the curve;
    /// 0 is square.
    pub radius: u32,
}

/// Draws the bar `look` describes into `pixels`, `look.width` by
/// `look.height` ARGB8888 in memory order (blue, green, red, alpha).
pub fn paint(
    pixels: &mut [u8],
    look: &Look,
    tokens: &Tokens,
    text: Option<&mut Text>,
    icon: Option<&edel::app_icons::Picture>,
) {
    let (w, h) = (look.width.max(0) as usize, look.height.max(0) as usize);
    if pixels.len() < w * h * 4 || w == 0 || h == 0 {
        return;
    }
    let scale = look.scale_120.max(120) as f32 / 120.0;
    let mut canvas = Canvas { pixels, width: w };
    // The title bar fills the bottom rows of the frame's bar; the rows above
    // are the border's top (M5.12b2b), and at a border of 1 there are none.
    let band = ((tokens.title_bar_height as f32 * scale).round() as usize).clamp(1, h);
    let top = h - band;
    let bar = if look.focused {
        tokens.title_bar_focused
    } else {
        tokens.title_bar
    };
    // Under the border's rows too: mixing the border in keeps a pixel's
    // alpha, and colour on a clear one adds up to white at each redraw.
    canvas.fill(0, 0, w, h, bar);
    let ink = if look.focused {
        tokens.title_text
    } else {
        tokens.title_text_unfocused
    };
    let size = band;
    let set: Vec<Button> = buttons(look.side, look.shown).collect();
    for (i, button) in set.iter().enumerate() {
        if (i + 1) * size > w {
            break;
        }
        let x = match look.side {
            Side::Right => w - (i + 1) * size,
            Side::Left => i * size,
        };
        let mut icon = ink;
        if look.hovered == Some(*button) {
            let hover = match button {
                Button::Close => tokens.title_close_hover,
                Button::Maximize | Button::Minimize => tokens.title_button_hover,
            };
            canvas.fill(x, top, size, band, hover);
            icon = tokens.title_text;
        }
        canvas.icon(*button, look.maximized, x, top, size, icon);
    }
    // A hairline under the bar, and the window's border along its top and
    // sides, B pixels wide, as the mockups draw them; a maximized window or
    // a border of 0 has none.
    let line = tokens.line;
    for col in 0..w {
        canvas.blend(col as i64, h as i64 - 1, line, line.a);
    }
    let edge = if look.maximized {
        0
    } else {
        ((tokens.border as f32 * scale).round() as usize)
            .min(w / 2)
            .min(h)
    };
    if edge > 0 {
        for col in 0..w {
            let colour = look.border.at(col, w);
            let opaque = Colour { a: 1.0, ..colour };
            for row in 0..edge {
                canvas.blend(col as i64, row as i64, opaque, colour.a);
            }
        }
        for row in edge..h {
            for col in 0..edge {
                let left = look.border.at(0, w);
                canvas.blend(col as i64, row as i64, Colour { a: 1.0, ..left }, left.a);
                let right = look.border.at(w - 1, w);
                let x = (w - 1 - col) as i64;
                canvas.blend(x, row as i64, Colour { a: 1.0, ..right }, right.a);
            }
        }
    }
    // The title is drawn in a block so that each early exit still reaches
    // the corners below.
    'title: {
        let Some(text) = text else {
            break 'title;
        };
        // The title is centred on the bar, moved aside if it would reach
        // the buttons, and cut short with an ellipsis if it is still too
        // long.
        let pad = (size / 2) as f32;
        let used = (set.len() * size) as f32;
        let (left, right) = match look.side {
            Side::Right => (pad, w as f32 - used - pad),
            Side::Left => (used + pad, w as f32 - pad),
        };
        let room = right - left;
        if room <= 0.0 || look.title.is_empty() {
            break 'title;
        }
        text.set_size(tokens.title_text_size as f32 * scale);
        // The app's icon, when it has one, sits left of the title, and the
        // two are centred together (M5.6a).
        let icon = icon.filter(|p| p.height() as f32 <= band as f32);
        let (icon_w, gap) = match icon {
            Some(p) => (p.width() as f32, (7.0 * scale).round()),
            None => (0.0, 0.0),
        };
        let title = text.fit(&look.title, (room - icon_w - gap).max(0.0));
        let width = text.width(&title) + icon_w + gap;
        let x = ((w as f32 - width) / 2.0).min(right - width).max(left);
        if let Some(picture) = icon {
            let at = top as f32 + (band as f32 - picture.height() as f32) / 2.0;
            canvas.picture(picture, x.round() as i64, at.round() as i64);
        }
        let baseline = (top as f32 + (band as f32 + text.ascent + text.descent) / 2.0).round();
        text.draw(&mut canvas, &title, x + icon_w + gap, baseline, ink, right);
    }
    round_top(&mut canvas, look, edge);
}

/// Rounds the bar's top corners to `look.radius` pixels (M5.14). Each
/// corner's square lies outside a circle of that radius, and what lies
/// outside the circle is made transparent. With a border of `edge` pixels
/// the border follows the curve: its colour is blended in along the
/// circle's inner band, the one the border loop would draw there.
fn round_top(canvas: &mut Canvas, look: &Look, edge: usize) {
    if look.radius == 0 {
        return;
    }
    let (w, h) = (canvas.width, canvas.pixels.len() / 4 / canvas.width);
    let r = (look.radius as f32).min(w as f32 / 2.0).min(h as f32);
    let side = r.ceil() as usize;
    let e = edge as f32;
    let corners = [(true, r), (false, w as f32 - r)];
    for (left, cx) in corners {
        let xs = if left { 0..side } else { w - side..w };
        for y in 0..side {
            for x in xs.clone() {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let across = if left { px < cx } else { px > cx };
                if !(across && py < r) {
                    continue;
                }
                let d = ((px - cx).powi(2) + (py - r).powi(2)).sqrt();
                if edge > 0 && d > r - e - 0.5 {
                    let colour = look.border.at(x, w);
                    let cover = (d - (r - e) + 0.5).clamp(0.0, 1.0);
                    canvas.blend(
                        x as i64,
                        y as i64,
                        Colour { a: 1.0, ..colour },
                        cover * colour.a,
                    );
                }
                canvas.fade(x, y, (r - d + 0.5).clamp(0.0, 1.0));
            }
        }
    }
}

struct Canvas<'a> {
    pixels: &'a mut [u8],
    width: usize,
}

impl Canvas<'_> {
    fn fill(&mut self, x: usize, y: usize, w: usize, h: usize, colour: Colour) {
        let [r, g, b, a] = colour.bytes();
        let height = self.pixels.len() / 4 / self.width;
        for row in y..(y + h).min(height) {
            for col in x..(x + w).min(self.width) {
                let i = (row * self.width + col) * 4;
                self.pixels[i..i + 4].copy_from_slice(&[b, g, r, a]);
            }
        }
    }

    /// Multiplies the four bytes of one premultiplied pixel by `factor`, 0
    /// to 1, so it fades towards transparent at 0.
    fn fade(&mut self, x: usize, y: usize, factor: f32) {
        let i = (y * self.width + x) * 4;
        for byte in &mut self.pixels[i..i + 4] {
            *byte = (f32::from(*byte) * factor).round() as u8;
        }
    }

    /// Mixes `colour` into one pixel by `coverage`, 0 to 1.
    fn blend(&mut self, x: i64, y: i64, colour: Colour, coverage: f32) {
        let height = (self.pixels.len() / 4 / self.width) as i64;
        if x < 0 || y < 0 || x >= self.width as i64 || y >= height || coverage <= 0.0 {
            return;
        }
        let coverage = coverage.min(1.0);
        let i = (y as usize * self.width + x as usize) * 4;
        let [r, g, b, _] = colour.bytes();
        for (k, c) in [b, g, r].into_iter().enumerate() {
            let under = f32::from(self.pixels[i + k]);
            self.pixels[i + k] = (f32::from(c) * coverage + under * (1.0 - coverage)).round() as u8;
        }
    }

    /// A picture, premultiplied RGBA as tiny-skia keeps it, with its top
    /// left at `x`, `y`, over what is there.
    fn picture(&mut self, picture: &edel::app_icons::Picture, x: i64, y: i64) {
        let width = picture.width() as usize;
        for (i, p) in picture.data().chunks_exact(4).enumerate() {
            let alpha = f32::from(p[3]) / 255.0;
            if alpha <= 0.0 {
                continue;
            }
            let straight = |c: u8| (f32::from(c) / alpha).min(255.0) / 255.0;
            let colour = Colour {
                r: straight(p[0]),
                g: straight(p[1]),
                b: straight(p[2]),
                a: 1.0,
            };
            self.blend(
                x + (i % width) as i64,
                y + (i / width) as i64,
                colour,
                alpha,
            );
        }
    }

    /// A button's icon from `design/icons/` (M5.5d), half the square at
    /// `x` wide and in its middle: close, maximize, restore for a
    /// maximized window, minimize.
    fn icon(
        &mut self,
        button: Button,
        maximized: bool,
        x: usize,
        top: usize,
        size: usize,
        colour: Colour,
    ) {
        let name = match button {
            Button::Close => "close",
            Button::Maximize if maximized => "restore",
            Button::Maximize => "maximize",
            Button::Minimize => "minimize",
        };
        let px = (size / 2).max(1);
        let Some(mask) = edel::icons::mask(name, px as u32) else {
            return;
        };
        let (x0, y0) = ((x + (size - px) / 2) as i64, (top + (size - px) / 2) as i64);
        for (i, pixel) in mask.data().chunks_exact(4).enumerate() {
            let (dx, dy) = ((i % px) as i64, (i / px) as i64);
            self.blend(x0 + dx, y0 + dy, colour, f32::from(pixel[3]) / 255.0);
        }
    }
}

/// The title's text at one size (M8.21, T4): `edel::text`, the engine
/// shell-ui draws with, so every script and emoji shapes and falls back
/// to a font that has it, as the panel's words do.
pub struct Text {
    engine: edel::text::Text,
    px: f32,
    /// Above the baseline, in pixels.
    ascent: f32,
    /// Below it, negative.
    descent: f32,
}

/// Where fonts live: `fonts` in each of `$XDG_DATA_DIRS`, else in
/// `/usr/local/share` and `/usr/share`, as fontconfig looks.
pub fn font_dirs() -> Vec<PathBuf> {
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.split(':')
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .map(|d| d.join("fonts"))
        .collect()
}

/// The file of `family` among the fonts under `dirs`: its variable font,
/// else its regular one, else one named just so, by the file's name with
/// case, spaces and dashes aside ("InterVariable.ttf", "NotoSans-
/// Regular.ttf", "DejaVuSans.ttf"); none if it is not there.
pub fn font_file(family: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let squash = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_lowercase())
            .collect()
    };
    let family = squash(family);
    if family.is_empty() {
        return None;
    }
    let wanted = [
        format!("{family}variable"),
        format!("{family}regular"),
        family,
    ];
    let mut best: Option<(usize, PathBuf)> = None;
    let mut stack: Vec<(PathBuf, u32)> = dirs.iter().map(|d| (d.clone(), 0)).collect();
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            // Not into linked folders, and not deep: no loop, little time.
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if depth < 4 {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            let font = path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ttf") || e.eq_ignore_ascii_case("otf"));
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Some(rank) = wanted.iter().position(|w| *w == squash(stem)) else {
                continue;
            };
            if font
                && best
                    .as_ref()
                    .is_none_or(|(r, p)| rank < *r || (rank == *r && path < *p))
            {
                best = Some((rank, path));
            }
        }
    }
    best.map(|(_, path)| path)
}

impl Text {
    /// The tokens' interface font `family`, falling back as fontconfig
    /// finds, else the release's own fonts, at `px` pixels per em; an
    /// error when no font loads at all.
    pub fn load(family: &str, px: f32) -> Result<Text> {
        let engine = edel::text::Text::load(family);
        if !engine.has_fonts() {
            return Err(anyhow!(
                "no font for titles: fontconfig found none, nor {}",
                edel::places::FALLBACK_FONTS.join(" or ")
            ));
        }
        let mut text = Text {
            engine,
            px: 0.0,
            ascent: 0.0,
            descent: 0.0,
        };
        text.set_size(px);
        Ok(text)
    }

    /// Draws from now on at `px` pixels per em.
    pub fn set_size(&mut self, px: f32) {
        if px == self.px || px <= 0.0 {
            return;
        }
        self.px = px;
        (self.ascent, self.descent) = self.engine.extent(px, edel::text::Face::REGULAR);
    }

    /// The width `text` takes, in pixels.
    pub fn width(&mut self, text: &str) -> f32 {
        self.engine.line(text, self.px).width
    }

    /// `text`, or as much of it as fits in `room` pixels with an ellipsis.
    pub fn fit(&mut self, text: &str, room: f32) -> String {
        self.engine
            .fit(text.trim(), self.px, room)
            .text()
            .to_string()
    }

    /// Above the baseline, in pixels, at the size set.
    pub fn ascent(&self) -> f32 {
        self.ascent
    }

    /// Below the baseline (negative), in pixels, at the size set.
    pub fn descent(&self) -> f32 {
        self.descent
    }

    /// Hands each pixel of `text` drawn from `x` on `baseline` to `cover`.
    fn paint(&mut self, text: &str, x: f32, baseline: f32, cover: impl FnMut(i32, i32, f32)) {
        let mut line = self.engine.line(text, self.px);
        let top = baseline - edel::text::Text::baseline(&line);
        self.engine.paint(&mut line, x, top, cover);
    }

    /// Draws `text` from `x` on `baseline` over `pixmap` (premultiplied
    /// RGBA, as tiny-skia keeps it), for the overview's labels (M5.2j-b).
    pub fn draw_on(
        &mut self,
        pixmap: &mut tiny_skia::Pixmap,
        text: &str,
        x: f32,
        baseline: f32,
        colour: Colour,
    ) {
        let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
        let [r, g, b, _] = colour.bytes();
        let data = pixmap.data_mut();
        self.paint(text, x, baseline, |px, py, coverage| {
            if px < 0 || py < 0 || px >= width || py >= height {
                return;
            }
            let a = coverage * colour.a;
            if a <= 0.0 {
                return;
            }
            let i = ((py * width + px) * 4) as usize;
            for (k, c) in [r, g, b].into_iter().enumerate() {
                let under = f32::from(data[i + k]);
                data[i + k] = (f32::from(c) * a + under * (1.0 - a)).round() as u8;
            }
            let under = f32::from(data[i + 3]);
            data[i + 3] = (255.0 * a + under * (1.0 - a)).round() as u8;
        });
    }

    /// Draws `text` from `x` on `baseline`, nothing right of `limit`.
    fn draw(
        &mut self,
        canvas: &mut Canvas,
        text: &str,
        x: f32,
        baseline: f32,
        colour: Colour,
        limit: f32,
    ) {
        self.paint(text, x, baseline, |px, py, coverage| {
            if (px as f32) < limit {
                canvas.blend(i64::from(px), i64::from(py), colour, coverage);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_family_finds_its_variable_or_regular_file() {
        let root = std::env::temp_dir().join(format!("edel-fonts-{}", std::process::id()));
        let inter = root.join("fonts/inter");
        let noto = root.join("fonts/noto");
        std::fs::create_dir_all(&inter).unwrap();
        std::fs::create_dir_all(&noto).unwrap();
        for file in [
            "Inter-Italic.ttf",
            "InterVariable.ttf",
            "Inter-Regular.otf",
            "notes.txt",
        ] {
            std::fs::write(inter.join(file), "").unwrap();
        }
        std::fs::write(noto.join("NotoSans-Regular.ttf"), "").unwrap();
        let dirs = [root.join("fonts")];
        let found =
            |family: &str| font_file(family, &dirs).map(|p| p.file_name().unwrap().to_owned());
        assert_eq!(found("Inter"), Some("InterVariable.ttf".into()));
        assert_eq!(found("Noto Sans"), Some("NotoSans-Regular.ttf".into()));
        assert_eq!(found("Fira Sans"), None);
        assert_eq!(found(" "), None);
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn tokens() -> Tokens {
        Tokens::built_in()
    }

    fn insets() -> Insets {
        Insets::server_side(&tokens())
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> Rectangle<i32, Logical> {
        Rectangle::new((x, y).into(), (w, h).into())
    }

    #[test]
    fn a_frame_is_the_bar_above_and_the_border_round_the_rest() {
        let i = insets();
        assert_eq!((i.top, i.side, i.bottom), (29, 2, 2));
        let window = rect(522, 345, 300, 200);
        let frame = i.frame(window);
        assert_eq!(frame, rect(520, 316, 304, 231));
        assert_eq!(i.window(frame), window);
        // Maximized, the bar alone: no line along the screen's edges.
        let whole = rect(0, 0, 1280, 760);
        assert_eq!(i.maximized().window(whole), rect(0, 28, 1280, 732));
        assert_eq!(Insets::default().frame(window), window);
    }

    #[test]
    fn a_see_through_border_is_one_solid_colour_all_round() {
        let mut t = tokens();
        t.title_bar = Colour::parse("#ffffff").unwrap();
        t.window_border = Colour::parse("#00000080").unwrap();
        let border = Border::of(&t, false);
        assert_eq!(border.start.a, 1.0);
        assert_eq!(border.start.hex(), "#7f7f7f");
        // A person's border that is not to be seen stays unseen.
        t.window_border = Colour::parse("#00000000").unwrap();
        assert_eq!(Border::of(&t, false).start.a, 0.0);
    }

    #[test]
    fn the_bar_has_the_title_then_minimize_maximize_and_close_at_the_right() {
        let size = Size::from((302, 229));
        let at = |x: f64, y: f64| {
            hit(
                size,
                insets(),
                (x, y).into(),
                true,
                Side::Right,
                Shown::default(),
            )
        };
        assert_eq!(at(10.0, 10.0), Some(Hit::Title));
        assert_eq!(at(298.0, 3.0), Some(Hit::Button(Button::Close)));
        assert_eq!(at(274.0, 27.0), Some(Hit::Button(Button::Close)));
        assert_eq!(at(273.9, 14.0), Some(Hit::Button(Button::Maximize)));
        assert_eq!(at(246.0, 14.0), Some(Hit::Button(Button::Maximize)));
        assert_eq!(at(245.9, 14.0), Some(Hit::Button(Button::Minimize)));
        assert_eq!(at(218.0, 14.0), Some(Hit::Button(Button::Minimize)));
        assert_eq!(at(217.9, 14.0), Some(Hit::Title));
        assert_eq!(at(150.0, 100.0), None, "the window's own");
    }

    #[test]
    fn a_hidden_button_leaves_no_gap_and_its_room_to_the_title() {
        let size = Size::from((302, 229));
        let no_minimize = Shown {
            minimize: false,
            ..Shown::default()
        };
        let at = |x: f64, shown| hit(size, insets(), (x, 14.0).into(), true, Side::Right, shown);
        assert_eq!(at(280.0, no_minimize), Some(Hit::Button(Button::Close)));
        assert_eq!(at(250.0, no_minimize), Some(Hit::Button(Button::Maximize)));
        assert_eq!(at(230.0, no_minimize), Some(Hit::Title));
        // Only close: it keeps the outer end.
        let only_close = Shown {
            close: true,
            minimize: false,
            maximize: false,
        };
        assert_eq!(at(280.0, only_close), Some(Hit::Button(Button::Close)));
        assert_eq!(at(260.0, only_close), Some(Hit::Title));
        let on_left = hit(
            size,
            insets(),
            (5.0, 14.0).into(),
            true,
            Side::Left,
            only_close,
        );
        assert_eq!(on_left, Some(Hit::Button(Button::Close)));
        let none = Shown {
            close: false,
            minimize: false,
            maximize: false,
        };
        assert_eq!(at(290.0, none), Some(Hit::Title));
        assert_eq!(none.names(), "none");
        assert_eq!(no_minimize.names(), "close, maximize");
    }

    #[test]
    fn a_hidden_button_is_not_drawn() {
        let t = tokens();
        let mut pixels = vec![0; 302 * 28 * 4];
        let mut bar = look(302, true);
        bar.shown.minimize = false;
        paint(&mut pixels, &bar, &t, None, None);
        let focused = t.title_bar_focused.bytes();
        // Where minimize's dash was, the bar.
        assert_eq!(
            pixel(&pixels, 302, 232, 14),
            [focused[0], focused[1], focused[2]]
        );
        // Maximize's square stays where it was, next to close.
        let ink = t.title_text.bytes();
        assert_eq!(pixel(&pixels, 302, 255, 14), [ink[0], ink[1], ink[2]]);
    }

    #[test]
    fn on_the_left_close_comes_first_then_minimize_and_maximize() {
        let size = Size::from((302, 229));
        let at = |x: f64, y: f64| {
            hit(
                size,
                insets(),
                (x, y).into(),
                true,
                Side::Left,
                Shown::default(),
            )
        };
        assert_eq!(at(3.0, 3.0), Some(Hit::Button(Button::Close)));
        assert_eq!(at(27.9, 27.0), Some(Hit::Button(Button::Close)));
        assert_eq!(at(28.0, 14.0), Some(Hit::Button(Button::Minimize)));
        assert_eq!(at(56.0, 14.0), Some(Hit::Button(Button::Maximize)));
        assert_eq!(at(84.0, 14.0), Some(Hit::Title));
        assert_eq!(at(298.0, 3.0), Some(Hit::Title));
    }

    #[test]
    fn edges_and_corners_resize_and_a_maximized_window_has_none() {
        let size = Size::from((302, 229));
        let at = |x: f64, y: f64| {
            hit(
                size,
                insets(),
                (x, y).into(),
                true,
                Side::Right,
                Shown::default(),
            )
        };
        assert_eq!(at(-3.0, 100.0), Some(Hit::Edge(ResizeEdge::Left)));
        assert_eq!(at(0.5, 100.0), Some(Hit::Edge(ResizeEdge::Left)));
        assert_eq!(at(304.0, 100.0), Some(Hit::Edge(ResizeEdge::Right)));
        assert_eq!(at(100.0, 230.0), Some(Hit::Edge(ResizeEdge::Bottom)));
        assert_eq!(at(100.0, -2.0), Some(Hit::Edge(ResizeEdge::Top)));
        assert_eq!(at(-2.0, -2.0), Some(Hit::Edge(ResizeEdge::TopLeft)));
        assert_eq!(at(10.0, -2.0), Some(Hit::Edge(ResizeEdge::TopLeft)));
        assert_eq!(at(-2.0, 220.0), Some(Hit::Edge(ResizeEdge::BottomLeft)));
        assert_eq!(at(295.0, 233.0), Some(Hit::Edge(ResizeEdge::BottomRight)));
        assert_eq!(at(305.0, 5.0), Some(Hit::Edge(ResizeEdge::TopRight)));
        assert_eq!(at(-7.0, 100.0), Some(Hit::Edge(ResizeEdge::Left)));
        assert_eq!(at(-9.0, 100.0), None, "beyond the grip");
        // Just inside the bar's outer edges, the corners first of all.
        assert_eq!(at(1.0, 1.0), Some(Hit::Edge(ResizeEdge::TopLeft)));
        assert_eq!(at(300.0, 2.0), Some(Hit::Edge(ResizeEdge::TopRight)));
        assert_eq!(at(100.0, 1.0), Some(Hit::Edge(ResizeEdge::Top)));
        assert_eq!(at(2.0, 20.0), Some(Hit::Edge(ResizeEdge::Left)));
        assert_eq!(at(100.0, 4.0), Some(Hit::Title));
        assert_eq!(at(295.0, 5.0), Some(Hit::Button(Button::Close)));
        let fixed = |x: f64, y: f64| {
            hit(
                size,
                insets(),
                (x, y).into(),
                false,
                Side::Right,
                Shown::default(),
            )
        };
        assert_eq!(fixed(-3.0, 100.0), None);
        assert_eq!(fixed(0.0, 100.0), Some(Hit::Title));
        assert_eq!(fixed(301.0, 5.0), Some(Hit::Button(Button::Close)));
    }

    fn look(width: i32, focused: bool) -> Look {
        Look {
            width,
            height: 28,
            scale_120: 120,
            title: "foot".into(),
            focused,
            maximized: false,
            hovered: None,
            text: false,
            text_key: 0,
            side: Side::Right,
            shown: Shown::default(),
            icon: None,
            scheme: crate::tokens::Scheme::Dark,
            border: Border::of(&tokens(), focused),
            radius: 0,
        }
    }

    fn pixel(pixels: &[u8], width: i32, x: i32, y: i32) -> [u8; 3] {
        let i = ((y * width + x) * 4) as usize;
        [pixels[i + 2], pixels[i + 1], pixels[i]]
    }

    #[test]
    fn the_bar_is_the_token_colour_with_its_buttons_drawn() {
        let t = tokens();
        let mut pixels = vec![0; 302 * 28 * 4];
        paint(&mut pixels, &look(302, true), &t, None, None);
        let focused = t.title_bar_focused.bytes();
        assert_eq!(
            pixel(&pixels, 302, 5, 5),
            [focused[0], focused[1], focused[2]]
        );
        assert_eq!(pixels[3], 0xff, "opaque");
        // The cross passes through the close button's centre, the square's
        // outline is crisp at its left edge.
        let ink = t.title_text.bytes();
        assert_ne!(
            pixel(&pixels, 302, 288, 14),
            [focused[0], focused[1], focused[2]]
        );
        assert_eq!(pixel(&pixels, 302, 255, 14), [ink[0], ink[1], ink[2]]);
        // Minimize's dash runs across its square's middle, nowhere else.
        let bar = [focused[0], focused[1], focused[2]];
        assert_ne!(pixel(&pixels, 302, 232, 14), bar);
        assert_eq!(pixel(&pixels, 302, 232, 8), bar);
        let mut unfocused = vec![0; 302 * 28 * 4];
        paint(&mut unfocused, &look(302, false), &t, None, None);
        let bar = t.title_bar.bytes();
        assert_eq!(pixel(&unfocused, 302, 5, 5), [bar[0], bar[1], bar[2]]);
        let mut hovered = look(302, false);
        hovered.hovered = Some(Button::Close);
        paint(&mut unfocused, &hovered, &t, None, None);
        let red = t.title_close_hover.bytes();
        assert_eq!(pixel(&unfocused, 302, 276, 2), [red[0], red[1], red[2]]);
    }

    #[test]
    fn on_the_left_the_buttons_are_drawn_from_the_left_end() {
        let t = tokens();
        let mut pixels = vec![0; 302 * 28 * 4];
        let mut left = look(302, false);
        left.side = Side::Left;
        left.hovered = Some(Button::Close);
        paint(&mut pixels, &left, &t, None, None);
        let red = t.title_close_hover.bytes();
        assert_eq!(pixel(&pixels, 302, 2, 2), [red[0], red[1], red[2]]);
        let bar = t.title_bar.bytes();
        assert_eq!(pixel(&pixels, 302, 276, 2), [bar[0], bar[1], bar[2]]);
        // Minimize's dash crosses the second square's middle.
        assert_ne!(pixel(&pixels, 302, 42, 14), [bar[0], bar[1], bar[2]]);
    }

    /// The system's fonts, or the image's; without any the test says so
    /// and passes, and CI's desktop test checks the title.
    fn some_text() -> Option<Text> {
        let found = Text::load("Inter", 13.0).ok();
        if found.is_none() {
            eprintln!("no font here; the title text is left to CI's desktop test");
        }
        found
    }

    #[test]
    fn a_title_in_another_script_is_drawn_as_letters() {
        let Some(mut text) = some_text() else {
            return;
        };
        let mut pixmap = tiny_skia::Pixmap::new(200, 24).unwrap();
        let ink = Colour {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        text.draw_on(
            &mut pixmap,
            "\u{65e5}\u{672c}\u{8a9e} \u{0645}\u{0631}\u{062d}\u{0628}\u{0627}",
            2.0,
            18.0,
            ink,
        );
        let inked = pixmap.data().chunks_exact(4).filter(|p| p[3] > 0).count();
        assert!(inked > 20, "{inked} pixels inked");
        let rss = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        eprintln!(
            "{}",
            rss.lines().find(|l| l.starts_with("VmRSS")).unwrap_or("")
        );
    }

    #[test]
    fn titles_are_drawn_and_cut_short_to_fit() {
        let Some(mut text) = some_text() else {
            return;
        };
        let short = text.fit("foot", 200.0);
        assert_eq!(short, "foot");
        let long = text.fit("a title far too long for the little room it gets", 100.0);
        assert!(long.ends_with('\u{2026}') && long.len() > 3, "{long}");
        assert!(text.width(&long) <= 100.0);
        let t = tokens();
        let mut plain = vec![0; 302 * 28 * 4];
        paint(&mut plain, &look(302, true), &t, None, None);
        let mut titled = vec![0; 302 * 28 * 4];
        let mut with_text = look(302, true);
        with_text.text = true;
        paint(&mut titled, &with_text, &t, Some(&mut text), None);
        let changed: Vec<usize> = (0..302 * 28)
            .filter(|i| plain[i * 4..i * 4 + 4] != titled[i * 4..i * 4 + 4])
            .map(|i| i % 302)
            .collect();
        assert!(changed.len() > 20, "the title is drawn");
        let (left, right) = (changed.iter().min().unwrap(), changed.iter().max().unwrap());
        assert!(*left > 120 && *right < 182, "centred: {left} to {right}");
        // With the app's icon (M5.6a), the icon comes first, left of the
        // title, and the two stay centred together.
        let mut red = edel::app_icons::Picture::new(16, 16).unwrap();
        for p in red.data_mut().chunks_exact_mut(4) {
            p.copy_from_slice(&[255, 0, 0, 255]);
        }
        let mut iconed = vec![0; 302 * 28 * 4];
        with_text.icon = Some("red".into());
        paint(&mut iconed, &with_text, &t, Some(&mut text), Some(&red));
        let reds: Vec<usize> = (0..302 * 28)
            .filter(|i| iconed[i * 4..i * 4 + 4] == [0, 0, 255, 255])
            .map(|i| i % 302)
            .collect();
        assert_eq!(reds.len(), 16 * 16, "the whole icon is drawn");
        let icon_right = *reds.iter().max().unwrap();
        let title_left = (0..302 * 28)
            .filter(|i| {
                plain[i * 4..i * 4 + 4] != iconed[i * 4..i * 4 + 4]
                    && iconed[i * 4..i * 4 + 4] != [0, 0, 255, 255]
            })
            .map(|i| i % 302)
            .min()
            .unwrap();
        assert!(
            icon_right + 5 < title_left,
            "the icon comes before the title"
        );
        assert!(
            *reds.iter().min().unwrap() < *left,
            "the pair is centred together"
        );
    }

    #[test]
    fn at_scale_two_the_bar_has_twice_the_pixels_and_thicker_lines() {
        let t = tokens();
        let mut look = look(604, true);
        look.height = 56;
        look.scale_120 = 240;
        let mut pixels = vec![0; 604 * 56 * 4];
        paint(&mut pixels, &look, &t, None, None);
        let bar = t.title_bar_focused.bytes();
        assert_eq!(pixel(&pixels, 604, 10, 50), [bar[0], bar[1], bar[2]]);
        // Close is the rightmost 56 px; its cross crosses at the middle,
        // and the square's outline is two pixels thick.
        let ink = t.title_text.bytes();
        let ink = [ink[0], ink[1], ink[2]];
        assert_eq!(pixel(&pixels, 604, 576, 28), ink);
        let left = 604 - 2 * 56 + 28 - 10;
        assert_eq!(pixel(&pixels, 604, left, 28), ink);
        assert_eq!(pixel(&pixels, 604, left + 1, 28), ink);
        assert_eq!(pixel(&pixels, 604, left + 2, 28), [bar[0], bar[1], bar[2]]);
    }

    #[test]
    fn a_bar_too_narrow_for_its_buttons_is_still_drawn() {
        let mut pixels = vec![0; 30 * 28 * 4];
        paint(&mut pixels, &look(30, true), &tokens(), None, None);
        paint(&mut [], &look(30, true), &tokens(), None, None);
    }

    #[test]
    fn a_border_of_three_adds_its_width_above_the_bar_and_the_bar_keeps_its_height() {
        let mut t = tokens();
        t.border = 3;
        let i = Insets::server_side(&t);
        assert_eq!((i.top, i.side, i.bottom, i.bar), (30, 3, 3, 28));
        let window = rect(100, 100, 300, 200);
        assert_eq!(i.window(i.frame(window)), window);
        // Buttons are the bar's height, so a click on the close button's
        // square is found from the bar's right end, not from the frame's.
        let shown = Shown::default();
        let close = hit(
            (306, 233).into(),
            i,
            (290.0, 14.0).into(),
            true,
            Side::Right,
            shown,
        );
        assert_eq!(close, Some(Hit::Button(Button::Close)));
    }

    #[test]
    fn a_border_of_three_is_drawn_round_the_bar_in_its_colours() {
        let mut t = tokens();
        t.border = 3;
        let red = Colour {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let blue = Colour {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        let mut l = look(302, true);
        l.height = 30;
        l.border = Border {
            start: red,
            end: blue,
        };
        let mut pixels = vec![0; 302 * 30 * 4];
        paint(&mut pixels, &l, &t, None, None);
        // The top rows and the sides run from one colour to the other.
        assert_eq!(pixel(&pixels, 302, 0, 0), [255, 0, 0]);
        assert_eq!(pixel(&pixels, 302, 301, 0), [0, 0, 255]);
        assert_eq!(pixel(&pixels, 302, 1, 20), [255, 0, 0]);
        assert_eq!(pixel(&pixels, 302, 300, 20), [0, 0, 255]);
        // The title bar fills the rows below the border's three.
        let bar = t.title_bar_focused.bytes();
        assert_eq!(pixel(&pixels, 302, 150, 15), [bar[0], bar[1], bar[2]]);
        assert_eq!(pixel(&pixels, 302, 150, 3), [bar[0], bar[1], bar[2]]);
    }

    #[test]
    fn a_gradient_border_mixes_its_two_colours_across_its_width() {
        let red = Colour {
            r: 1.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let blue = Colour {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0,
        };
        let border = Border {
            start: red,
            end: blue,
        };
        assert_eq!(border.at(0, 100), red);
        assert_eq!(border.at(99, 100), blue);
        let middle = border.at(50, 101);
        assert!((middle.r - 0.5).abs() < 1e-6 && (middle.b - 0.5).abs() < 1e-6);
        // A plain border is one colour everywhere.
        let plain = Border {
            start: red,
            end: red,
        };
        assert_eq!(plain.at(50, 101), red);
        // The strip is one row of ARGB pixels per row, colour by column.
        let strip = border.strip(4, 2);
        assert_eq!(strip.len(), 4 * 2 * 4);
        assert_eq!(&strip[0..4], &[0, 0, 255, 255]);
        assert_eq!(&strip[12..16], &[255, 0, 0, 255]);
    }

    fn alpha(pixels: &[u8], width: i32, x: i32, y: i32) -> u8 {
        pixels[((y * width + x) * 4 + 3) as usize]
    }

    #[test]
    fn a_bar_at_radius_ten_has_rounded_top_corners_and_the_rest_unchanged() {
        let t = tokens();
        let (w, h) = (200, 28);
        let mut square = vec![0; (w * h * 4) as usize];
        paint(&mut square, &look(w, true), &t, None, None);
        assert!(
            square.chunks_exact(4).all(|p| p[3] == 0xff),
            "square is opaque"
        );
        let mut round_look = look(w, true);
        round_look.radius = 10;
        let mut round = vec![0; (w * h * 4) as usize];
        paint(&mut round, &round_look, &t, None, None);
        assert_eq!(alpha(&round, w, 0, 0), 0, "the top left corner is cut away");
        assert_eq!(
            alpha(&round, w, w - 1, 0),
            0,
            "the top right corner is cut away"
        );
        assert_eq!(pixel(&round, w, 100, 0), pixel(&square, w, 100, 0));
        assert_eq!(pixel(&round, w, 100, 20), pixel(&square, w, 100, 20));
        assert_eq!(pixel(&round, w, 3, 20), pixel(&square, w, 3, 20));
        assert_ne!(alpha(&round, w, 3, 3), 0, "the border follows the curve");
    }

    /// Colour on a clear pixel adds up to a white notch as the bar is drawn
    /// again (seen in the focused window's corners, 2026-12-24).
    #[test]
    fn a_border_above_the_bar_has_no_colour_without_its_alpha() {
        let mut t = tokens();
        t.border = 2;
        let (w, h) = (200, t.title_bar_height as i32 + 1);
        for radius in [0, 12] {
            let mut bar = look(w, true);
            (bar.height, bar.radius) = (h, radius);
            let mut pixels = vec![0; (w * h * 4) as usize];
            paint(&mut pixels, &bar, &t, None, None);
            assert!(
                pixels
                    .chunks_exact(4)
                    .all(|p| p[..3].iter().all(|c| *c <= p[3]))
            );
        }
    }

    #[test]
    fn a_bar_at_radius_zero_is_square() {
        let t = tokens();
        let mut pixels = vec![0; 200 * 28 * 4];
        let mut square = look(200, true);
        square.radius = 0;
        paint(&mut pixels, &square, &t, None, None);
        assert!(pixels.chunks_exact(4).all(|p| p[3] == 0xff));
    }
}

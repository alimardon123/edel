//! The menus a point on the screen opens (M8.51): the window menu, the
//! desktop's and the file menu, with submenus. A row names what it does by
//! its `id`, which the owner acts on, and a row with rows of its own opens
//! them beside it. `View` is what a menu shows: its rows, the lit one, the
//! open submenu and the light in it.
//!
//! Plain data, tested without a display: where each card lies, what a point
//! hits, how the keys and the pointer move the light, what a screen reader
//! reads and what CI reads. `paint` draws the cards with the tokens, as
//! `popup` draws the other menus. The card, its surface and its keyboard are
//! in `point_menu_card.rs`.

use std::borrow::Cow;

use accesskit::{Rect as AkRect, Role};
use smithay_client_toolkit::seat::keyboard::Keysym;
use tiny_skia::Pixmap;

use edel::tokens::{Colour, Tokens, contrast};

use crate::a11y::Item;
use crate::paint::{self, Text, fill};
use crate::popup::{self, Card, INSET, PAD, Rect};

/// The main card's width in logical pixels, as the other menus have it.
pub const WIDTH: f32 = 280.0;
/// The narrowest a submenu's card is. The widest is [`WIDTH`].
const SUB_LEAST: f32 = 180.0;
/// How far a submenu's card lies over the edge of the card it opens from.
const OVERLAP: f32 = 4.0;
/// A group's hairline: 4 px of room above it, the line and 4 px below.
const GROUP: f32 = 9.0;
const RULE_AT: f32 = 4.0;
/// The icon column's icons and the room after them, as `app_windows` has them.
const ICON: f32 = 16.0;
const ICON_GAP: f32 = 10.0;
/// A submenu's chevron, and the room that keeps the words from the keys and
/// the chevron.
const CHEVRON: f32 = 12.0;
const KEYS_GAP: f32 = 16.0;
/// How long a submenu stays open after the pointer leaves it for another
/// row, so the pointer can still reach it on the way. The owner runs the
/// timer.
pub const CLOSE_DELAY_MS: u64 = 200;

/// One row: what it shows and what choosing it does. A row with `sub` opens
/// them beside it; a disabled row is drawn dim and can never be lit or
/// chosen.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// What the owner acts on when the row is chosen.
    pub id: Cow<'static, str>,
    pub words: String,
    /// The icon from `design/icons/`, if the row has one.
    pub icon: Option<&'static str>,
    /// The shortcut, drawn dim at the row's right end.
    pub keys: Option<String>,
    /// Some(true): a check in the icon's column. Some(false): the column left
    /// empty. The row reads as a checkbox either way.
    pub mark: Option<bool>,
    pub enabled: bool,
    /// The rows of a submenu, opened beside this row.
    pub sub: Vec<Row>,
    /// A hairline above the row. It has no effect on the first row.
    pub starts_group: bool,
    /// Drawn in red, so a row that takes something away is not chosen by
    /// mistake.
    pub careful: bool,
    /// Only read, never chosen: drawn in the text's own ink.
    pub fact: bool,
}

impl Row {
    pub fn new(id: impl Into<Cow<'static, str>>, words: impl Into<String>) -> Row {
        Row {
            id: id.into(),
            words: words.into(),
            icon: None,
            keys: None,
            mark: None,
            enabled: true,
            sub: Vec::new(),
            starts_group: false,
            careful: false,
            fact: false,
        }
    }

    /// A row that only says something: `words`, and `value` at its end.
    pub fn fact(words: impl Into<String>, value: impl Into<String>) -> Row {
        Row {
            enabled: false,
            fact: true,
            ..Row::new("", words).keys(value)
        }
    }

    pub fn icon(mut self, name: &'static str) -> Row {
        self.icon = Some(name);
        self
    }

    pub fn keys(mut self, keys: impl Into<String>) -> Row {
        self.keys = Some(keys.into());
        self
    }

    pub fn mark(mut self, on: bool) -> Row {
        self.mark = Some(on);
        self
    }

    pub fn enabled(mut self, on: bool) -> Row {
        self.enabled = on;
        self
    }

    pub fn sub(mut self, rows: Vec<Row>) -> Row {
        self.sub = rows;
        self
    }

    pub fn careful(mut self) -> Row {
        self.careful = true;
        self
    }

    pub fn group(mut self) -> Row {
        self.starts_group = true;
        self
    }
}

/// What a menu shows. `lit` is the row the keys or the pointer are on, `open`
/// the row whose submenu is open and `sub_lit` the row of that submenu the
/// keys are on (none while the keys are on the main rows). `sub_left` opens
/// the submenus at the left of the main card. `need` holds the width each
/// row's submenu needs, as [`measure`] finds it; `below` is the room from the
/// main card's top to the bottom of the screen, which a submenu moves up to
/// stay on.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub rows: Vec<Row>,
    pub lit: Option<usize>,
    pub open: Option<usize>,
    pub sub_lit: Option<usize>,
    pub sub_left: bool,
    pub need: Vec<f32>,
    pub below: f32,
}

impl View {
    /// The menu with `rows`, the first enabled row lit, nothing open and the
    /// submenus to the right. Unmeasured until [`measure`] runs.
    pub fn new(rows: Vec<Row>) -> View {
        View {
            lit: first_enabled(&rows),
            rows,
            open: None,
            sub_lit: None,
            sub_left: false,
            need: Vec::new(),
            below: f32::INFINITY,
        }
    }
}

/// The place of a hit: a row of the main card, or a row of the open submenu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Row(usize),
    Sub(usize),
}

/// What a key asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Nothing,
    Redraw,
    /// The owner acts on the row with this id.
    Choose(Cow<'static, str>),
    Close,
}

/// Finds the width each row's submenu needs, from the words as `text` shapes
/// them, so that [`size`] and [`bounds`] can place the submenus. Call it
/// before the card is made.
pub fn measure(view: &mut View, tokens: &Tokens, text: &mut Text) {
    let size = tokens.panel_text_size as f32;
    let mut need = Vec::with_capacity(view.rows.len());
    for row in &view.rows {
        let column = column(&row.sub);
        let mut widest = 0.0f32;
        for r in &row.sub {
            let words = text.line(&r.words, size).width;
            let keys = match &r.keys {
                Some(keys) => text.line(keys, size).width + KEYS_GAP,
                None => 0.0,
            };
            let chevron = if r.sub.is_empty() {
                0.0
            } else {
                CHEVRON + KEYS_GAP
            };
            widest = widest.max(2.0 * (PAD + INSET) + column + words + keys + chevron);
        }
        need.push(widest);
    }
    view.need = need;
}

/// The main card's size: [`WIDTH`] wide and as tall as its rows.
pub fn size(view: &View, tokens: &Tokens) -> (u32, u32) {
    let h = card_height(&view.rows, tokens.row as f32);
    (WIDTH as u32, h.ceil() as u32)
}

/// The open submenu's size, if one is open.
pub fn sub_size(view: &View, tokens: &Tokens) -> Option<(u32, u32)> {
    let rect = sub_rect(view, tokens)?;
    Some((rect.w as u32, rect.h.ceil() as u32))
}

/// How far the submenus reach past the main card's right edge, the widest
/// one less its overlap; none when no row has a submenu.
pub fn reach(view: &View) -> f32 {
    let widest = view
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.sub.is_empty())
        .map(|(i, _)| sub_width(need_of(view, i)))
        .fold(0.0, f32::max);
    if widest > 0.0 { widest - OVERLAP } else { 0.0 }
}

/// The popup's size, and where the main card lies in it. It is as wide as
/// the main card and the widest submenu from the start, so opening a
/// submenu never moves or resizes the surface; the room a card does not
/// cover takes no clicks.
pub fn bounds(view: &View, tokens: &Tokens) -> ((u32, u32), (f32, f32)) {
    let row = tokens.row as f32;
    let tops = tops(&view.rows, row);
    let mut h = card_height(&view.rows, row);
    for (i, r) in view.rows.iter().enumerate() {
        if !r.sub.is_empty() {
            h = h.max(tops[i] - PAD + card_height(&r.sub, row));
        }
    }
    let w = WIDTH + reach(view);
    ((w.ceil() as u32, h.ceil() as u32), (offset(view), 0.0))
}

/// The cards in the popup's coordinates: the main card, and the open
/// submenu's beside it.
pub fn cards(view: &View, tokens: &Tokens) -> Vec<Card> {
    let radius = tokens.radius_menu as f32;
    let mut out = vec![Card {
        rect: main_rect(view, tokens),
        radius,
    }];
    if let Some(rect) = sub_rect(view, tokens) {
        out.push(Card { rect, radius });
    }
    out
}

/// The row under the point `x`, `y` in the popup's coordinates, if any: the
/// open submenu's first, then the main card's. A hairline hits nothing.
pub fn hit(view: &View, tokens: &Tokens, x: f32, y: f32) -> Option<Hit> {
    let row = tokens.row as f32;
    if let (Some(open), Some(rect)) = (view.open, sub_rect(view, tokens)) {
        if rect.contains(x, y) {
            let sub = &view.rows.get(open)?.sub;
            return row_at(sub, row, y - rect.y).map(Hit::Sub);
        }
    }
    let main = main_rect(view, tokens);
    if main.contains(x, y) {
        return row_at(&view.rows, row, y - main.y).map(Hit::Row);
    }
    None
}

/// The id of the enabled row a hit is, if choosing it does something: a row
/// without a submenu, or a row of the open submenu.
pub fn choice_at(view: &View, hit: Hit) -> Option<Cow<'static, str>> {
    match hit {
        Hit::Row(i) => view
            .rows
            .get(i)
            .filter(|r| r.enabled && r.sub.is_empty())
            .map(|r| r.id.clone()),
        Hit::Sub(j) => {
            let open = view.open?;
            view.rows
                .get(open)?
                .sub
                .get(j)
                .filter(|r| r.enabled)
                .map(|r| r.id.clone())
        }
    }
}

/// The pointer on `hit`: its row is lit, and a row with a submenu opens it.
/// Another row closes the open submenu at once; the owner delays that close
/// (see [`CLOSE_DELAY_MS`]). Returns whether anything changed.
pub fn hover(view: &mut View, hit: Hit) -> bool {
    let before = view.clone();
    match hit {
        Hit::Row(i) => {
            let Some(row) = view.rows.get(i).filter(|r| r.enabled) else {
                return false;
            };
            let opens = !row.sub.is_empty();
            let same = view.open == Some(i);
            view.lit = Some(i);
            view.open = opens.then_some(i);
            if !(opens && same) {
                view.sub_lit = None;
            }
        }
        Hit::Sub(j) => {
            let Some(open) = view.open else {
                return false;
            };
            if view.rows[open].sub.get(j).is_some_and(|r| r.enabled) {
                view.sub_lit = Some(j);
            }
        }
    }
    *view != before
}

/// A key on the menu. Up, Down, Tab, Shift+Tab, Home and End move the light
/// and wrap round; Right, or Return, Enter and space on a row with a
/// submenu, open it and light its first enabled row. Left, or Escape in a
/// submenu, close only it; Escape on the main rows closes the menu. Return,
/// Enter and space choose the lit row. A letter lights the next enabled row
/// whose words start with it, ignoring case.
pub fn key(view: &mut View, sym: Keysym, shift: bool) -> Outcome {
    let in_sub = view.open.is_some() && view.sub_lit.is_some();
    let cur = if in_sub { view.sub_lit } else { view.lit };
    let moved = match sym {
        Keysym::Escape | Keysym::Left => {
            if view.open.is_some() {
                close_sub(view);
                return Outcome::Redraw;
            }
            return if sym == Keysym::Escape {
                Outcome::Close
            } else {
                Outcome::Nothing
            };
        }
        Keysym::Right => {
            if in_sub {
                return Outcome::Nothing;
            }
            match view.lit.filter(|&i| enters(view, i)) {
                Some(i) => {
                    open_sub(view, i);
                    return Outcome::Redraw;
                }
                None => return Outcome::Nothing,
            }
        }
        Keysym::Return | Keysym::KP_Enter | Keysym::space => {
            if !in_sub {
                if let Some(i) = view.lit.filter(|&i| enters(view, i)) {
                    open_sub(view, i);
                    return Outcome::Redraw;
                }
            }
            return match id_of(level(view, in_sub), cur) {
                Some(id) => Outcome::Choose(id),
                None => Outcome::Nothing,
            };
        }
        Keysym::Home => match first_enabled(level(view, in_sub)) {
            Some(i) => i,
            None => return Outcome::Nothing,
        },
        Keysym::End => match level(view, in_sub).iter().rposition(|r| r.enabled) {
            Some(i) => i,
            None => return Outcome::Nothing,
        },
        Keysym::Up | Keysym::Down | Keysym::Tab | Keysym::ISO_Left_Tab => {
            let by = match sym {
                Keysym::Up => -1,
                Keysym::Down => 1,
                _ => popup::tab_step(shift || sym == Keysym::ISO_Left_Tab),
            };
            match step(level(view, in_sub), cur, by) {
                Some(i) => i,
                None => return Outcome::Nothing,
            }
        }
        _ => match sym.key_char().filter(|c| c.is_alphabetic()) {
            Some(c) => match letter_at(level(view, in_sub), cur, c) {
                Some(i) => i,
                None => return Outcome::Nothing,
            },
            None => return Outcome::Nothing,
        },
    };
    if in_sub {
        view.sub_lit = Some(moved);
    } else {
        if view.open.is_some() && view.open != Some(moved) {
            close_sub(view);
        }
        view.lit = Some(moved);
    }
    Outcome::Redraw
}

/// What a screen reader reads of the menu: a list item a row, with the open
/// submenu's rows as the items under its row, and the focus on the open row
/// while the keys are in its submenu (a reader takes the focus only on the
/// top level).
pub fn nodes(view: &View, tokens: &Tokens) -> (Vec<Item>, Option<usize>) {
    let row = tokens.row as f64;
    let main = main_rect(view, tokens);
    let tops = tops(&view.rows, tokens.row as f32);
    let items = view
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let top = f64::from(main.y + tops[i]);
            let children = match (view.open == Some(i), sub_rect(view, tokens)) {
                (true, Some(rect)) => sub_items(&r.sub, tokens, rect),
                _ => Vec::new(),
            };
            Item {
                role: Role::ListItem,
                label: r.words.clone(),
                bounds: AkRect::new(
                    f64::from(main.x + PAD),
                    top,
                    f64::from(main.x + WIDTH - PAD),
                    top + row,
                ),
                children,
                toggled: r.mark,
                value: None,
                value_text: None,
                disabled: !r.enabled && !r.fact,
            }
        })
        .collect();
    let focus = if view.sub_lit.is_some() {
        view.open
    } else {
        view.lit
    };
    (items, focus)
}

/// The items of an open submenu, placed in its card.
fn sub_items(rows: &[Row], tokens: &Tokens, rect: Rect) -> Vec<Item> {
    let row = tokens.row as f32;
    let tops = tops(rows, row);
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            let top = f64::from(rect.y + tops[i]);
            Item {
                role: Role::ListItem,
                label: r.words.clone(),
                bounds: AkRect::new(
                    f64::from(rect.x + PAD),
                    top,
                    f64::from(rect.x + rect.w - PAD),
                    top + f64::from(row),
                ),
                children: Vec::new(),
                toggled: r.mark,
                value: None,
                value_text: None,
                disabled: !r.enabled && !r.fact,
            }
        })
        .collect()
}

/// The log line CI reads: the main card's size, then each row's place in
/// logical pixels from the main card's top left corner, as `row0 X+Y+WxH`.
/// With a submenu open, `sub WxH at X+Y` and its rows follow, from the same
/// corner: the submenu's place may be negative at the left.
pub fn places(view: &View, tokens: &Tokens) -> String {
    let row = tokens.row as f32;
    let (w, h) = size(view, tokens);
    let mut parts = vec![format!("card {w}x{h}")];
    let width = WIDTH - 2.0 * PAD;
    parts.extend(row_places(&view.rows, row, (0.0, 0.0), width, "row"));
    let main = main_rect(view, tokens);
    if let (Some(open), Some(rect), Some((sw, sh))) =
        (view.open, sub_rect(view, tokens), sub_size(view, tokens))
    {
        let at = (rect.x - main.x, rect.y);
        parts.push(format!("sub {sw}x{sh} at {}+{}", at.0 as i32, at.1 as i32));
        let sub = &view.rows[open].sub;
        parts.extend(row_places(sub, row, at, rect.w - 2.0 * PAD, "sub"));
    }
    parts.join(", ")
}

/// Draws the cards with their rows, the lit rows' light, the icons, the
/// marks, the keys and the chevrons, at `scale`. Without `text` the words and
/// keys are left out.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    text: Option<&mut Text>,
    scale: f32,
) {
    popup::cards(pixmap, tokens, scale, &cards(view, tokens));
    let mut text = text;
    let main = main_rect(view, tokens);
    draw_rows(
        pixmap,
        tokens,
        scale,
        main,
        &view.rows,
        view.lit,
        text.as_deref_mut(),
    );
    if let (Some(open), Some(rect)) = (view.open, sub_rect(view, tokens)) {
        let rows = &view.rows[open].sub;
        draw_rows(pixmap, tokens, scale, rect, rows, view.sub_lit, text);
    }
}

/// A submenu's width for the words it needs: at least [`SUB_LEAST`], at
/// most [`WIDTH`], in whole pixels.
fn sub_width(need: f32) -> f32 {
    need.ceil().clamp(SUB_LEAST, WIDTH)
}

fn need_of(view: &View, i: usize) -> f32 {
    view.need.get(i).copied().unwrap_or(0.0)
}

/// How far the main card sits in from the popup's left edge: the reach, when
/// the submenus open at the left.
fn offset(view: &View) -> f32 {
    if view.sub_left { reach(view) } else { 0.0 }
}

fn main_rect(view: &View, tokens: &Tokens) -> Rect {
    let h = card_height(&view.rows, tokens.row as f32);
    Rect::new(offset(view), 0.0, WIDTH, h)
}

/// The open submenu's card in the popup's coordinates: beside its row, its
/// first row level with it and overlapping the main card by [`OVERLAP`];
/// moved up when it would pass the bottom of the room.
fn sub_rect(view: &View, tokens: &Tokens) -> Option<Rect> {
    let open = view.open?;
    let row = tokens.row as f32;
    let sub = &view.rows.get(open)?.sub;
    if sub.is_empty() {
        return None;
    }
    let w = sub_width(need_of(view, open));
    let h = card_height(sub, row);
    let x = if view.sub_left {
        offset(view) - (w - OVERLAP)
    } else {
        offset(view) + WIDTH - OVERLAP
    };
    let level = tops(&view.rows, row)[open] - PAD;
    let y = level.min(view.below - h).max(0.0);
    Some(Rect::new(x, y, w, h))
}

/// The card's height: the room round its rows, its rows, and a hairline's
/// band for each group after the first row.
fn card_height(rows: &[Row], row: f32) -> f32 {
    let groups = rows
        .iter()
        .enumerate()
        .filter(|(i, r)| *i > 0 && r.starts_group)
        .count() as f32;
    2.0 * PAD + rows.len() as f32 * row + groups * GROUP
}

/// Each row's top from the card's top: the room round the card, then each
/// row, with a group's band above the rows that start one.
fn tops(rows: &[Row], row: f32) -> Vec<f32> {
    let mut y = PAD;
    rows.iter()
        .enumerate()
        .map(|(i, r)| {
            if i > 0 && r.starts_group {
                y += GROUP;
            }
            let top = y;
            y += row;
            top
        })
        .collect()
}

/// The row whose band holds `y`, a card's own coordinate.
fn row_at(rows: &[Row], row: f32, y: f32) -> Option<usize> {
    tops(rows, row).iter().position(|&t| y >= t && y < t + row)
}

/// Whether a card's rows have an icon column: when one row has an icon or a
/// mark, every row's words start after the column, so they line up.
fn column(rows: &[Row]) -> f32 {
    if rows.iter().any(|r| r.icon.is_some() || r.mark.is_some()) {
        ICON + ICON_GAP
    } else {
        0.0
    }
}

/// The rows of `rows` to `places`: one line each, `prefix` then the index.
fn row_places(rows: &[Row], row: f32, at: (f32, f32), width: f32, prefix: &str) -> Vec<String> {
    tops(rows, row)
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                "{prefix}{i} {}+{}+{}x{}",
                (at.0 + PAD) as i32,
                (at.1 + t) as i32,
                width as i32,
                row as i32
            )
        })
        .collect()
}

/// The rows of one card drawn in it, the card at `card` in the popup's
/// coordinates.
fn draw_rows(
    pixmap: &mut Pixmap,
    tokens: &Tokens,
    s: f32,
    card: Rect,
    rows: &[Row],
    lit: Option<usize>,
    mut text: Option<&mut Text>,
) {
    let row = tokens.row as f32;
    // Shaped at the size it is drawn at, so it is sharp on every scale.
    let size = tokens.panel_text_size as f32 * s;
    let col = column(rows);
    let tops = tops(rows, row);
    let left = PAD + INSET + col;
    let right = card.w - PAD - INSET;
    for (i, (r, t)) in rows.iter().zip(&tops).enumerate() {
        let top = card.y + t;
        if i > 0 && r.starts_group {
            let y = ((card.y + t - GROUP + RULE_AT) * s).round();
            fill(
                pixmap,
                (card.x + PAD + INSET) * s,
                y,
                (card.w - 2.0 * (PAD + INSET)) * s,
                s.max(1.0),
                0.0,
                tokens.line,
            );
        }
        if lit == Some(i) && r.enabled {
            fill(
                pixmap,
                (card.x + PAD) * s,
                top * s,
                (card.w - 2.0 * PAD) * s,
                row * s,
                tokens.radius_control as f32 * s,
                paint::lit(tokens),
            );
        }
        let ink = match (r.enabled, r.careful) {
            (false, _) if !r.fact => popup::dim(tokens),
            (true, true) => careful_ink(tokens),
            _ => tokens.panel_text,
        };
        let icon = match (r.icon, r.mark) {
            (Some(name), _) => Some(name),
            (None, Some(true)) => Some("check"),
            _ => None,
        };
        if let (true, Some(name)) = (col > 0.0, icon) {
            let y = top + (row - ICON) / 2.0;
            paint::icon(
                pixmap,
                name,
                ICON * s,
                (card.x + PAD + INSET) * s,
                y * s,
                ink,
            );
        }
        let mut edge = right;
        if !r.sub.is_empty() {
            edge -= CHEVRON;
            let y = top + (row - CHEVRON) / 2.0;
            paint::icon(
                pixmap,
                "chevron-right",
                CHEVRON * s,
                (card.x + edge) * s,
                y * s,
                popup::dim(tokens),
            );
            edge -= KEYS_GAP;
        }
        let Some(t_text) = text.as_deref_mut() else {
            continue;
        };
        if let Some(keys) = &r.keys {
            let mut line = t_text.line(keys, size);
            let x = edge - line.width / s;
            let y = popup::middle(top, row, size, s);
            t_text.draw(pixmap, &mut line, (card.x + x) * s, y, popup::dim(tokens));
            edge = x - KEYS_GAP;
        }
        let mut line = t_text.fit(&r.words, size, (edge - left).max(0.0) * s);
        let y = popup::middle(top, row, size, s);
        t_text.draw(pixmap, &mut line, (card.x + left) * s, y, ink);
    }
}

/// The ink of a careful row: the release's red, as long as it reads on the
/// card, else the card's own text colour.
fn careful_ink(tokens: &Tokens) -> Colour {
    let red = tokens.terminal.red;
    if contrast(red, tokens.panel) >= 3.0 {
        red
    } else {
        tokens.panel_text
    }
}

fn enters(view: &View, i: usize) -> bool {
    view.rows
        .get(i)
        .is_some_and(|r| r.enabled && !r.sub.is_empty())
}

fn open_sub(view: &mut View, i: usize) {
    view.open = Some(i);
    view.sub_lit = first_enabled(&view.rows[i].sub);
}

fn close_sub(view: &mut View) {
    view.open = None;
    view.sub_lit = None;
}

/// The rows the keys move through: the open submenu's when the keys are in
/// it, else the main rows.
fn level(view: &View, in_sub: bool) -> &[Row] {
    match (in_sub, view.open) {
        (true, Some(open)) => view.rows.get(open).map_or(&view.rows[..], |r| &r.sub[..]),
        _ => &view.rows,
    }
}

fn id_of(rows: &[Row], at: Option<usize>) -> Option<Cow<'static, str>> {
    at.and_then(|i| rows.get(i))
        .filter(|r| r.enabled)
        .map(|r| r.id.clone())
}

fn first_enabled(rows: &[Row]) -> Option<usize> {
    rows.iter().position(|r| r.enabled)
}

/// The next enabled row `by` rows on from `from`, wrapping round.
fn step(rows: &[Row], from: Option<usize>, by: i32) -> Option<usize> {
    let n = rows.len() as i32;
    if n == 0 {
        return None;
    }
    let mut at = match from {
        Some(i) => i as i32,
        None if by > 0 => -1,
        None => n,
    };
    for _ in 0..n {
        at = (at + by.signum()).rem_euclid(n);
        if rows[at as usize].enabled {
            return Some(at as usize);
        }
    }
    None
}

/// The next enabled row after `from` whose words start with `c`, ignoring
/// case; the search wraps and may come back to `from`.
fn letter_at(rows: &[Row], from: Option<usize>, c: char) -> Option<usize> {
    let n = rows.len();
    if n == 0 {
        return None;
    }
    let want: String = c.to_lowercase().collect();
    let start = from.map_or(0, |i| i + 1);
    (0..n)
        .map(|k| (start + k) % n)
        .find(|&i| rows[i].enabled && rows[i].words.to_lowercase().starts_with(&want))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Tokens {
        Tokens::built_in()
    }

    /// Four rows: Alpha (an icon), Beta (a submenu of three, the middle one
    /// disabled), Gamma (disabled, a group), Delta (a group, a shortcut).
    fn sample() -> View {
        View::new(vec![
            Row::new("a", "Alpha").icon("plus"),
            Row::new("b", "Beta").sub(vec![
                Row::new("b1", "Bee one"),
                Row::new("b2", "Bee two").enabled(false),
                Row::new("b3", "Bee three"),
            ]),
            Row::new("c", "Gamma").group().enabled(false),
            Row::new("d", "Delta").group().keys("Ctrl+D"),
        ])
    }

    fn key_of(view: &mut View, sym: Keysym) -> Outcome {
        key(view, sym, false)
    }

    #[test]
    fn the_card_is_the_main_width_and_as_tall_as_its_rows_and_groups() {
        let t = tokens();
        let row = t.row;
        assert_eq!(size(&sample(), &t), (280, 2 * 8 + 4 * row + 2 * 9));
        assert_eq!(size(&View::new(vec![]), &t), (280, 16));
    }

    #[test]
    fn a_group_adds_nine_pixels_above_its_row_and_the_first_row_none() {
        let t = tokens();
        let row = t.row as f32;
        assert_eq!(tops(&sample().rows, row), [8.0, 44.0, 89.0, 134.0]);
        assert_eq!(tops(&[Row::new("x", "x").group()], row), [8.0]);
    }

    #[test]
    fn a_hairline_hits_nothing_and_each_row_its_own_band() {
        let t = tokens();
        let v = sample();
        assert_eq!(hit(&v, &t, 100.0, 9.0), Some(Hit::Row(0)));
        assert_eq!(hit(&v, &t, 100.0, 44.0), Some(Hit::Row(1)));
        assert_eq!(hit(&v, &t, 100.0, 84.0), None, "the hairline above Gamma");
        assert_eq!(hit(&v, &t, 100.0, 89.0), Some(Hit::Row(2)));
        assert_eq!(hit(&v, &t, 100.0, 4.0), None, "the room above the rows");
        assert_eq!(hit(&v, &t, 300.0, 9.0), None, "right of the card");
    }

    #[test]
    fn the_light_skips_a_disabled_row() {
        let mut v = sample();
        v.lit = Some(1);
        key_of(&mut v, Keysym::Down);
        assert_eq!(v.lit, Some(3), "Gamma is disabled, so Delta is next");
        key_of(&mut v, Keysym::Up);
        assert_eq!(v.lit, Some(1));
    }

    #[test]
    fn the_light_wraps_round_at_both_ends() {
        let mut v = sample();
        assert_eq!(v.lit, Some(0));
        key_of(&mut v, Keysym::Up);
        assert_eq!(v.lit, Some(3));
        key_of(&mut v, Keysym::Down);
        assert_eq!(v.lit, Some(0));
    }

    #[test]
    fn home_end_tab_and_shift_tab_move_the_light() {
        let mut v = sample();
        key_of(&mut v, Keysym::End);
        assert_eq!(v.lit, Some(3));
        key_of(&mut v, Keysym::Home);
        assert_eq!(v.lit, Some(0));
        key(&mut v, Keysym::Tab, false);
        assert_eq!(v.lit, Some(1));
        key(&mut v, Keysym::Tab, true);
        assert_eq!(v.lit, Some(0));
        key(&mut v, Keysym::ISO_Left_Tab, false);
        assert_eq!(v.lit, Some(3), "ISO Left Tab is Shift+Tab");
    }

    #[test]
    fn right_opens_a_submenu_and_lights_its_first_enabled_row() {
        let mut v = sample();
        v.lit = Some(1);
        assert_eq!(key_of(&mut v, Keysym::Right), Outcome::Redraw);
        assert_eq!((v.open, v.sub_lit), (Some(1), Some(0)));
    }

    #[test]
    fn return_on_a_row_with_a_submenu_opens_it_and_on_a_plain_row_chooses_it() {
        let mut v = sample();
        assert_eq!(key_of(&mut v, Keysym::Return), Outcome::Choose("a".into()));
        v.lit = Some(1);
        assert_eq!(key_of(&mut v, Keysym::space), Outcome::Redraw);
        assert_eq!(v.open, Some(1));
    }

    #[test]
    fn escape_and_left_close_only_the_submenu_and_escape_again_closes_the_menu() {
        let mut v = sample();
        v.lit = Some(1);
        key_of(&mut v, Keysym::Right);
        assert_eq!(key_of(&mut v, Keysym::Escape), Outcome::Redraw);
        assert_eq!((v.open, v.sub_lit), (None, None));
        assert_eq!(key_of(&mut v, Keysym::Escape), Outcome::Close);
        key_of(&mut v, Keysym::Right);
        assert_eq!(key_of(&mut v, Keysym::Left), Outcome::Redraw);
        assert_eq!(v.open, None);
        assert_eq!(key_of(&mut v, Keysym::Left), Outcome::Nothing);
    }

    #[test]
    fn the_keys_in_a_submenu_choose_its_rows_and_wrap_within_it() {
        let mut v = sample();
        v.lit = Some(1);
        key_of(&mut v, Keysym::Right);
        assert_eq!(key_of(&mut v, Keysym::Down), Outcome::Redraw);
        assert_eq!(v.sub_lit, Some(2), "the disabled middle row is skipped");
        assert_eq!(key_of(&mut v, Keysym::Down), Outcome::Redraw);
        assert_eq!(v.sub_lit, Some(0), "wraps within the submenu");
        key_of(&mut v, Keysym::Up);
        assert_eq!(key_of(&mut v, Keysym::Return), Outcome::Choose("b3".into()));
    }

    #[test]
    fn a_letter_lights_the_next_row_that_starts_with_it_ignoring_case() {
        let mut v = sample();
        assert_eq!(key_of(&mut v, Keysym::d), Outcome::Redraw);
        assert_eq!(v.lit, Some(3));
        key_of(&mut v, Keysym::B);
        assert_eq!(v.lit, Some(1));
        assert_eq!(key_of(&mut v, Keysym::z), Outcome::Nothing);
        assert_eq!(v.lit, Some(1));
    }

    #[test]
    fn a_disabled_row_is_never_lit_or_chosen() {
        let mut v = sample();
        assert!(!hover(&mut v, Hit::Row(2)), "Gamma cannot be hovered");
        assert_eq!(v.lit, Some(0));
        assert_eq!(choice_at(&v, Hit::Row(2)), None);
        assert_eq!(choice_at(&v, Hit::Row(0)), Some("a".into()));
        assert_eq!(
            choice_at(&v, Hit::Row(1)),
            None,
            "a row with a submenu opens"
        );
    }

    #[test]
    fn hover_opens_a_submenu_and_another_row_closes_it() {
        let mut v = sample();
        assert!(hover(&mut v, Hit::Row(1)));
        assert_eq!(v.open, Some(1));
        assert!(hover(&mut v, Hit::Sub(2)));
        assert_eq!(v.sub_lit, Some(2));
        assert!(hover(&mut v, Hit::Row(0)));
        assert_eq!((v.open, v.sub_lit), (None, None));
    }

    #[test]
    fn the_submenu_lies_on_the_right_or_at_the_left_overlapping_by_four() {
        let t = tokens();
        let mut v = sample();
        v.open = Some(1);
        let right = sub_rect(&v, &t).unwrap();
        assert_eq!(
            (right.x, right.y),
            (276.0, 36.0),
            "level with Beta, overlapping by 4"
        );
        assert_eq!(right.w, 180.0);
        assert_eq!(offset(&v), 0.0);

        v.sub_left = true;
        let left = sub_rect(&v, &t).unwrap();
        let main = main_rect(&v, &t);
        assert_eq!(
            main.x, 176.0,
            "the main card sits at the popup's right part"
        );
        assert_eq!(left.x + left.w, main.x + OVERLAP);
    }

    #[test]
    fn a_submenu_moves_up_at_the_bottom_of_the_room() {
        let t = tokens();
        let mut v = sample();
        v.open = Some(1);
        v.below = 150.0;
        assert_eq!(
            sub_rect(&v, &t).unwrap().y,
            26.0,
            "moved up by the room under it"
        );
        v.below = 40.0;
        assert_eq!(
            sub_rect(&v, &t).unwrap().y,
            0.0,
            "never above the main card"
        );
    }

    #[test]
    fn the_popup_is_as_wide_as_the_widest_submenu_from_the_start() {
        let t = tokens();
        let mut v = sample();
        let ((w, _), (x, _)) = bounds(&v, &t);
        assert_eq!((w, x), (280 + 176, 0.0), "180 wide submenus overlap by 4");
        v.need = vec![0.0, 900.0, 0.0, 0.0];
        assert_eq!(bounds(&v, &t).0.0, 280 + 276, "the most is 280 wide");
        v.sub_left = true;
        assert_eq!(
            bounds(&v, &t).0.0,
            280 + 276,
            "opening at the left changes nothing"
        );
        assert_eq!(bounds(&v, &t).1.0, 276.0);
    }

    #[test]
    fn the_popup_is_as_tall_as_its_tallest_submenu_from_the_start() {
        let t = tokens();
        let v = sample();
        let ((_, h), _) = bounds(&v, &t);
        assert_eq!(h, size(&v, &t).1, "Beta's submenu is shorter than the card");
        let mut tall = sample();
        tall.rows[3] = Row::new("d", "Delta")
            .sub((0..10).map(|i| Row::new("x", format!("Row {i}"))).collect());
        let ((_, h), _) = bounds(&tall, &t);
        // Delta's row sits at 125 without a group; its submenu is 376 tall from 117.
        assert_eq!(h, 117 + 376, "the popup holds the tall submenu's bottom");
    }

    #[test]
    fn the_cards_are_the_main_one_and_the_open_submenu() {
        let t = tokens();
        let mut v = sample();
        assert_eq!(cards(&v, &t).len(), 1);
        v.open = Some(1);
        let made = cards(&v, &t);
        assert_eq!(made.len(), 2);
        assert_eq!(made[1].rect.w, 180.0);
        assert_eq!(made[0].radius, t.radius_menu as f32);
    }

    #[test]
    fn places_names_the_main_card_and_an_open_submenu_from_its_corner() {
        let t = tokens();
        let mut v = sample();
        let text = places(&v, &t);
        assert!(
            text.starts_with("card 280x178, row0 8+8+264x36, row1 8+44+264x36"),
            "{text}"
        );
        assert!(text.contains("row3 8+134+264x36"), "{text}");
        assert!(!text.contains("sub "), "{text}");
        v.open = Some(1);
        let text = places(&v, &t);
        assert!(
            text.contains(", sub 180x124 at 276+36, sub0 284+44+164x36"),
            "{text}"
        );
        assert!(text.ends_with("sub2 284+116+164x36"), "{text}");
        v.sub_left = true;
        assert!(
            places(&v, &t).contains("sub 180x124 at -176+36"),
            "{}",
            places(&v, &t)
        );
    }

    #[test]
    fn nodes_list_each_row_and_put_a_submenu_under_its_row() {
        let t = tokens();
        let mut v = sample();
        let (items, focus) = nodes(&v, &t);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Alpha", "Beta", "Gamma", "Delta"]);
        assert!(items[2].disabled && !items[0].disabled);
        assert_eq!(focus, Some(0));
        v.open = Some(1);
        v.lit = Some(1);
        key_of(&mut v, Keysym::Right);
        let (items, focus) = nodes(&v, &t);
        assert_eq!(items[1].children.len(), 3);
        assert!(items[1].children[1].disabled);
        assert_eq!(focus, Some(1), "the keys are in the submenu, on its row");
    }

    #[test]
    fn a_mark_reads_as_a_checkbox() {
        let t = tokens();
        let v = View::new(vec![
            Row::new("on", "On").mark(true),
            Row::new("off", "Off").mark(false),
            Row::new("plain", "Plain"),
        ]);
        let (items, _) = nodes(&v, &t);
        assert_eq!(items[0].toggled, Some(true));
        assert_eq!(items[1].toggled, Some(false));
        assert_eq!(items[2].toggled, None);
    }

    #[test]
    fn a_submenu_width_is_the_words_least_and_most_in_whole_pixels() {
        assert_eq!(sub_width(10.0), 180.0);
        assert_eq!(sub_width(200.3), 201.0);
        assert_eq!(sub_width(900.0), 280.0);
        assert_eq!(sub_width(0.0), 180.0, "unmeasured is the least");
    }

    #[test]
    fn paint_draws_the_open_submenu_beside_its_row() {
        let t = tokens();
        let mut v = sample();
        v.open = Some(1);
        let ((w, h), _) = bounds(&v, &t);
        let mut pixmap = Pixmap::new(w, h).unwrap();
        paint(&mut pixmap, &v, &t, None, 1.0);
        let panel = t.panel.bytes();
        let at = |x: u32, y: u32| {
            let c = pixmap.pixel(x, y).unwrap().demultiply();
            [c.red(), c.green(), c.blue()]
        };
        // Inside the submenu, past the main card's edge, and clear of its rim.
        assert_eq!(at(400, 60), [panel[0], panel[1], panel[2]]);
        assert_eq!(pixmap.pixel(400, 60).unwrap().alpha(), 255);
    }

    #[test]
    fn the_sizes_of_words_keep_a_submenu_within_its_rows() {
        let t = tokens();
        let mut v = sample();
        v.need = vec![0.0, 200.0, 0.0, 0.0];
        assert_eq!(sub_size(&v, &t), None, "no submenu is open");
        v.open = Some(1);
        assert_eq!(sub_size(&v, &t), Some((200, 124)));
    }

    #[test]
    fn the_light_moves_without_a_submenu_to_open_by_it() {
        let mut v = sample();
        v.lit = Some(1);
        assert_eq!(key_of(&mut v, Keysym::Down), Outcome::Redraw);
        assert_eq!(v.open, None, "moving the light opens nothing");
    }

    #[test]
    fn the_picture_is_drawn_when_asked_light_and_dark_at_2x() {
        let Some(dir) = std::env::var_os("EDEL_MENU_PNG") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, scheme) in [
            ("light", edel::tokens::Scheme::Light),
            ("dark", edel::tokens::Scheme::Dark),
        ] {
            let t = Tokens::built_in_scheme(scheme);
            let mut text = crate::paint::text(&t.font);
            let mut v = crate::desktop_menu::view(&crate::desktop_menu::tests::now());
            measure(&mut v, &t, &mut text);
            v.open = Some(2);
            v.lit = Some(2);
            v.sub_lit = Some(0);
            let ((w, h), _) = bounds(&v, &t);
            let mut pixmap = Pixmap::new(w * 2, h * 2).unwrap();
            paint(&mut pixmap, &v, &t, Some(&mut text), 2.0);
            pixmap
                .save_png(dir.join(format!("desktop-menu-{name}.png")))
                .unwrap();
        }
    }
}

//! The row of window pictures (M8.107): a left click on an app with two or
//! more windows opens a card with one item per window side by side. Each
//! item has the app's icon, the window's title, a close cross and, where the
//! compositor can draw pictures and the items fit the panel's width, a slot
//! for the window's live picture, which the compositor draws itself. Where
//! they do not fit, or the compositor cannot draw pictures, the same items
//! are a list: one row each.
//!
//! Plain data and drawing, as `app_windows.rs` is: the card comes from
//! `popup`, the sizes from the tokens, and what a screen reader reads is
//! `nodes`. `window_row_card.rs` holds the surface and the input. Tested
//! without a display.

use accesskit::{Rect as AxRect, Role};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use edel::tokens::{Colour, Tokens};

use crate::a11y;
use crate::paint::{Text, fill, lit};
use crate::popup::{self, INSET, PAD, Rect};

/// The slot a window's picture fills, in logical pixels.
pub const PICTURE: (f32, f32) = (208.0, 130.0);
/// How strongly a slot shows round a picture of another shape: enough for a
/// white window to stand out on a white card.
const SLOT: f32 = 0.10;
/// The app icon's side, and the room after it before the title.
pub const ICON: f32 = 16.0;
const ICON_GAP: f32 = 8.0;
/// The room inside an item, all round and between its parts.
const INNER: f32 = 8.0;
/// The header's height: the icon, the title and the close cross.
const HEAD: f32 = 24.0;
/// Between two items side by side, and between the title and the cross.
const SPACE: f32 = 4.0;
/// The close cross's square, and the cross itself.
const CLOSE: f32 = 24.0;
const CROSS: f32 = 12.0;
/// The item in pictures mode: the picture's width with the room round it,
/// and the header, the picture and the room round them.
const ITEM_W: f32 = PICTURE.0 + 2.0 * INNER;
const ITEM_H: f32 = HEAD + PICTURE.1 + 3.0 * INNER;
/// The list's width, and the room the close cross keeps from its edge.
const LIST_WIDTH: f32 = 320.0;
const LIST_INSET: f32 = 4.0;
/// The most windows it shows.
pub const MOST: usize = 16;
/// The focused window's mark in the list, a dot this wide.
const DOT: f32 = 6.0;

/// One window of the row: its title, whether it is focused (and not
/// minimized) and whether it is minimized, which dims its title.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub title: String,
    pub focused: bool,
    pub minimized: bool,
}

/// What the row shows: its items, the app's icon's name if it has one, the
/// item the pointer or the arrows are on, whether the pointer is on that
/// item's close cross, and whether the items are pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub items: Vec<Item>,
    pub icon: Option<String>,
    pub lit: usize,
    pub on_close: bool,
    pub pictures: bool,
}

/// Where one item's parts lie, in logical pixels from the card's top left
/// corner, the card's room included. `picture` is none in the list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Places {
    pub item: Rect,
    pub icon: Rect,
    pub title: Rect,
    pub close: Rect,
    pub picture: Option<Rect>,
}

/// What a pointer on the row is on: an item, or its close cross.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Item(usize),
    Close(usize),
}

/// Whether `count` pictures fit side by side in `room` logical pixels.
pub fn fits(count: usize, room: f32) -> bool {
    picture_width(count as f32) <= room
}

/// The card's width with `n` pictures side by side.
fn picture_width(n: f32) -> f32 {
    2.0 * PAD + n * ITEM_W + (n - 1.0).max(0.0) * SPACE
}

/// The card's height with the list's `rows` rows.
fn list_height(rows: usize, tokens: &Tokens) -> f32 {
    2.0 * PAD + rows.clamp(1, MOST) as f32 * tokens.row as f32
}

/// The biggest card the row can grow to: as many pictures as fit `room`,
/// or the longest list, whichever is larger. The popup's buffers hold it.
pub fn most(room: f32, tokens: &Tokens) -> (u32, u32) {
    let mut n = 1;
    while n < MOST && fits(n + 1, room) {
        n += 1;
    }
    let w = picture_width(n as f32).max(LIST_WIDTH);
    let h = (2.0 * PAD + ITEM_H).max(list_height(MOST, tokens));
    (w as u32, h as u32)
}

/// Its size in logical pixels: the pictures side by side, or the list.
pub fn size(view: &View, tokens: &Tokens) -> (u32, u32) {
    if view.pictures {
        let n = view.items.len().clamp(1, MOST) as f32;
        (picture_width(n) as u32, (2.0 * PAD + ITEM_H) as u32)
    } else {
        (
            LIST_WIDTH as u32,
            list_height(view.items.len(), tokens) as u32,
        )
    }
}

/// Where each item's parts lie (see [`Places`]), in its mode.
pub fn places(view: &View, tokens: &Tokens) -> Vec<Places> {
    let n = view.items.len().min(MOST);
    if view.pictures {
        (0..n)
            .map(|i| {
                let x0 = PAD + i as f32 * (ITEM_W + SPACE);
                let (x, y) = (x0 + INNER, PAD + INNER);
                // The header's room: the title between the icon and the cross.
                let title_w = PICTURE.0 - ICON - ICON_GAP - CLOSE - SPACE;
                Places {
                    item: Rect::new(x0, PAD, ITEM_W, ITEM_H),
                    icon: Rect::new(x, y + (HEAD - ICON) / 2.0, ICON, ICON),
                    title: Rect::new(x + ICON + ICON_GAP, y, title_w, HEAD),
                    close: Rect::new(x + PICTURE.0 - CLOSE, y, CLOSE, CLOSE),
                    picture: Some(Rect::new(x, y + HEAD + INNER, PICTURE.0, PICTURE.1)),
                }
            })
            .collect()
    } else {
        let row = tokens.row as f32;
        let width = LIST_WIDTH - 2.0 * PAD;
        (0..n)
            .map(|i| {
                let top = PAD + i as f32 * row;
                let close = Rect::new(
                    PAD + width - LIST_INSET - CLOSE,
                    top + (row - CLOSE) / 2.0,
                    CLOSE,
                    CLOSE,
                );
                let left = PAD + INSET + ICON + ICON_GAP;
                Places {
                    item: Rect::new(PAD, top, width, row),
                    icon: Rect::new(PAD + INSET, top + (row - ICON) / 2.0, ICON, ICON),
                    title: Rect::new(left, top, close.x - SPACE - left, row),
                    close,
                    picture: None,
                }
            })
            .collect()
    }
}

/// What the pointer at `x`, `y` logical pixels from the card's top left
/// corner is on: an item's close cross before the item itself.
pub fn hit(view: &View, tokens: &Tokens, x: f32, y: f32) -> Option<Hit> {
    places(view, tokens).iter().enumerate().find_map(|(i, p)| {
        if p.close.contains(x, y) {
            Some(Hit::Close(i))
        } else if p.item.contains(x, y) {
            Some(Hit::Item(i))
        } else {
            None
        }
    })
}

/// What a screen reader reads of the row (M6.9): a list item a window, named
/// by its title; the focus is the lit item.
pub fn nodes(view: &View, tokens: &Tokens) -> (Vec<a11y::Item>, Option<usize>) {
    let items = places(view, tokens)
        .iter()
        .zip(&view.items)
        .map(|(p, item)| a11y::Item {
            role: Role::ListItem,
            label: item.title.clone(),
            bounds: AxRect::new(
                p.item.x as f64,
                p.item.y as f64,
                p.item.right() as f64,
                (p.item.y + p.item.h) as f64,
            ),
            children: vec![],
            toggled: None,
            value: None,
            value_text: None,
            disabled: false,
        })
        .collect();
    (items, Some(view.lit))
}

/// Fills `r` at scale `s` with `colour`, its corners `radius` logical pixels.
fn fill_at(pixmap: &mut Pixmap, r: Rect, radius: f32, colour: Colour, s: f32) {
    let (x, y, w, h) = r.device(s);
    fill(pixmap, x, y, w, h, radius * s, colour);
}

/// Draws `view` at `scale` into `pixmap`, its size times `scale`: the card,
/// the lit item's light, each window's picture slot (with the focused one's
/// ring) and, in the list, the focused window's dot; then the app's icon
/// (`picture`, the icon's size times `scale`), each title and each close
/// cross, with its veil under the pointer.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    picture: Option<&Pixmap>,
    mut text: Option<&mut Text>,
    scale: f32,
) {
    let s = scale;
    popup::card(pixmap, tokens, s);
    let parts = places(view, tokens);
    let radius = tokens.radius_small as f32;
    for (i, (p, item)) in parts.iter().zip(&view.items).enumerate() {
        if i == view.lit {
            fill_at(pixmap, p.item, tokens.radius_control as f32, lit(tokens), s);
        }
        match p.picture {
            Some(slot) => {
                fill_at(pixmap, slot, radius, popup::veil(tokens, SLOT), s);
                if item.focused {
                    popup::focus_ring(pixmap, slot, radius, s, tokens);
                }
            }
            None if item.focused => {
                // The list's mark, left of the icon's column.
                let x = PAD + (INSET - DOT) / 2.0;
                let y = p.item.y + (p.item.h - DOT) / 2.0;
                fill(
                    pixmap,
                    x * s,
                    y * s,
                    DOT * s,
                    DOT * s,
                    DOT * s / 2.0,
                    tokens.accent,
                );
            }
            None => {}
        }
        if let (Some(picture), true) = (picture, view.icon.is_some()) {
            let (x, y, _, _) = p.icon.device(s);
            pixmap.draw_pixmap(
                x as i32,
                y as i32,
                picture.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
        let ink = if item.minimized {
            popup::dim(tokens)
        } else {
            tokens.panel_text
        };
        if let Some(text) = text.as_deref_mut() {
            let size = tokens.panel_text_size as f32 * s;
            let mut line = text.fit(&item.title, size, p.title.w * s);
            let y = popup::middle(p.title.y, p.title.h, size, s);
            text.draw(pixmap, &mut line, p.title.x * s, y, ink);
        }
        let on = i == view.lit && view.on_close;
        if on {
            fill_at(pixmap, p.close, radius, popup::veil(tokens, 0.12), s);
        }
        let cross = if i == view.lit {
            tokens.panel_text
        } else {
            popup::dim(tokens)
        };
        popup::icon_in(pixmap, "close", CROSS, p.close, s, cross);
    }
}

/// The log line CI reads: the card's size, then each item's row and close
/// cross as `rowN X+Y+WxH` and `closeN X+Y+WxH` in logical pixels from the
/// card's top left corner.
pub fn log(view: &View, tokens: &Tokens) -> String {
    let (w, h) = size(view, tokens);
    let mut parts = vec![format!("card {w}x{h}")];
    for (i, p) in places(view, tokens).iter().enumerate() {
        parts.push(format!("row{i} {}", at(p.item)));
        parts.push(format!("close{i} {}", at(p.close)));
    }
    parts.join(", ")
}

/// `X+Y+WxH` of a rectangle, whole logical pixels.
fn at(r: Rect) -> String {
    format!(
        "{}+{}+{}x{}",
        r.x as i32, r.y as i32, r.w as i32, r.h as i32
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize, pictures: bool) -> View {
        View {
            items: (0..n)
                .map(|i| Item {
                    title: format!("Window {i}"),
                    focused: i == 0,
                    minimized: false,
                })
                .collect(),
            icon: None,
            lit: 0,
            on_close: false,
            pictures,
        }
    }

    /// Whether two rectangles share any area.
    fn overlap(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.y + b.h && b.y < a.y + a.h
    }

    /// Whether `r` lies inside a card `w` by `h`.
    fn inside(r: Rect, w: f32, h: f32) -> bool {
        r.x >= 0.0 && r.y >= 0.0 && r.right() <= w && r.y + r.h <= h
    }

    #[test]
    fn five_pictures_fit_at_1366_wide_and_six_do_not() {
        let room = 1366.0 - 2.0 * crate::MARGIN as f32;
        assert!(fits(5, room));
        assert!(!fits(6, room));
    }

    #[test]
    fn places_never_overlap_and_stay_in_the_card_in_both_modes() {
        let tokens = Tokens::built_in();
        for (n, pictures) in [(5, true), (1, true), (3, false), (MOST, false)] {
            let v = view(n, pictures);
            let (w, h) = size(&v, &tokens);
            let (w, h) = (w as f32, h as f32);
            let parts = places(&v, &tokens);
            assert_eq!(parts.len(), n);
            for (i, p) in parts.iter().enumerate() {
                for r in [
                    Some(p.item),
                    Some(p.icon),
                    Some(p.title),
                    Some(p.close),
                    p.picture,
                ]
                .into_iter()
                .flatten()
                {
                    assert!(inside(r, w, h), "{pictures} {i}: {r:?} in {w}x{h}");
                }
                for q in &parts[i + 1..] {
                    assert!(!overlap(p.item, q.item), "items {i} overlap");
                }
                assert!(!overlap(p.title, p.close), "title and cross of {i}");
                assert!(!overlap(p.icon, p.title), "icon and title of {i}");
                if let Some(slot) = p.picture {
                    assert!(!overlap(slot, p.close), "picture and cross of {i}");
                    assert!(!overlap(slot, p.title), "picture and title of {i}");
                }
            }
        }
    }

    #[test]
    fn the_close_cross_is_found_before_its_item() {
        let tokens = Tokens::built_in();
        let v = view(3, true);
        let p = places(&v, &tokens)[1];
        let (cx, cy) = (p.close.x + 1.0, p.close.y + 1.0);
        assert_eq!(hit(&v, &tokens, cx, cy), Some(Hit::Close(1)));
        let (ix, iy) = (p.item.x + 2.0, p.item.y + 2.0);
        assert_eq!(hit(&v, &tokens, ix, iy), Some(Hit::Item(1)));
        assert_eq!(hit(&v, &tokens, 0.0, 0.0), None, "the card's room");
    }

    #[test]
    fn the_list_has_no_pictures_and_the_pictures_have_slots() {
        let tokens = Tokens::built_in();
        assert!(
            places(&view(3, false), &tokens)
                .iter()
                .all(|p| p.picture.is_none())
        );
        assert!(places(&view(3, true), &tokens).iter().all(|p| {
            p.picture
                .is_some_and(|r| r.w == PICTURE.0 && r.h == PICTURE.1)
        }));
    }

    #[test]
    fn a_screen_reader_gets_one_item_per_window() {
        let tokens = Tokens::built_in();
        let (items, focus) = nodes(&view(4, true), &tokens);
        assert_eq!(items.len(), 4);
        assert!(items.iter().all(|i| i.role == Role::ListItem));
        assert_eq!(items[2].label, "Window 2");
        assert_eq!(focus, Some(0));
    }

    #[test]
    fn the_log_names_every_row_and_its_cross() {
        let tokens = Tokens::built_in();
        let text = log(&view(2, false), &tokens);
        assert!(text.starts_with("card 320x"), "{text}");
        assert!(text.contains("row0 ") && text.contains("close1 "), "{text}");
        assert!(!text.contains("row2"), "{text}");
    }

    #[test]
    fn the_row_paints_without_a_display() {
        let tokens = Tokens::built_in();
        let mut v = view(2, true);
        v.on_close = true;
        let (w, h) = size(&v, &tokens);
        let mut pixmap = Pixmap::new(w, h).unwrap();
        paint(&mut pixmap, &v, &tokens, None, None, 1.0);
        let picture = Pixmap::new(16, 16).unwrap();
        paint(&mut pixmap, &v, &tokens, Some(&picture), None, 2.0);
    }
}

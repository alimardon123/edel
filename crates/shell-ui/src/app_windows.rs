//! The app windows menu (M6.19): when an app on the panel has two or more
//! windows, a click lists them by title, and a row brings that window
//! forward. A right click on an app's cell opens the same card as the
//! app's own menu (M8.53): its windows when it has two or more, then what
//! its desktop file offers (New private window and the like), New window
//! (Open when none is open), with two graphics chips Open on the strong
//! one (M8.39b), Pin to panel or Unpin from panel, App
//! settings and Close; [`choices`] says which, in that order.
//!
//! Plain data and drawing, as the styles' menu is: the card and its rows
//! come from `popup`, the sizes from the tokens, and what a screen reader
//! reads is `nodes`. `app_windows_card.rs` holds the surface and the
//! keyboard. Tested without a display.

use accesskit::{Rect, Role};
use tiny_skia::Pixmap;

use edel::i18n::{tr, trf};
use edel::tokens::Tokens;

use crate::a11y::Item;
use crate::paint::{Text, fill};
use crate::popup::{self, INSET};

/// Its width in logical pixels.
pub const WIDTH: u32 = 280;
/// The most windows it lists: more windows than this are left out of the
/// menu.
pub const MOST: usize = 10;
/// The most rows it shows: [`MOST`] windows and the app's own rows, its
/// actions ([`edel::apps::MOST_ACTIONS`]) and the seven of its own (Open on
/// the strong chip only comes with no window, so it adds none).
pub const MOST_ROWS: usize = MOST + edel::apps::MOST_ACTIONS + 7;
/// The room round the rows, the same as the menus' (`popup::PAD`), so the
/// rows the menu draws and the places it names agree.
const PAD: f32 = popup::PAD;
/// The mark of the focused window: a dot this wide, in the room the row's
/// text leaves on its left.
const DOT: f32 = 6.0;

/// What the menu shows: the windows' titles in order, the row of the
/// focused window if one is focused and not minimized, and the row the
/// pointer or the arrows are on.
/// In the app's own menu `titles` holds every row's words, and `split` is
/// the first row after the windows, which a hairline sets apart.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub titles: Vec<String>,
    pub focused: Option<usize>,
    pub lit: usize,
    pub split: Option<usize>,
    /// Each row's icon from `design/icons/`, if it has one: when any row
    /// has, every row's words start after the icons' column, so they line
    /// up.
    pub icons: Vec<Option<&'static str>>,
}

/// The icons' side in logical pixels, and the room after one.
const ICON: f32 = 16.0;
const ICON_GAP: f32 = 10.0;

/// What a row of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Ends the app, which does not respond (M8.53b).
    ForceQuit,
    /// Brings the app's window at this place among its windows forward.
    Window(usize),
    /// Starts the app's action at this place among its actions.
    Action(usize),
    /// Starts the app: New window, or Open when none of its windows is open.
    Start,
    /// Starts the app on the machine's strong graphics chip, by its maker.
    StartStrong(&'static str),
    /// Pins the app to the panel's apps.
    Pin,
    /// Takes the app off the panel's apps.
    Unpin,
    /// Adds the app to the app menu's favourites, or takes it out (M8.110).
    Favourite,
    Unfavourite,
    /// Puts the app on the desktop, or takes it off when it is there
    /// (M8.51).
    Desktop(bool),
    /// Opens the app's page in Settings.
    Settings,
    /// Asks each of the app's windows to close.
    Close,
}

/// Where the app is kept to hand, so its menu offers the other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    /// On the panel.
    pub pinned: bool,
    /// Among the app menu's favourites (M8.110).
    pub favourite: bool,
    /// On the desktop (M8.51); none where that shows no files.
    pub desktop: Option<bool>,
}

/// What the app's own menu (M8.53) shows, top to bottom: Force quit first
/// when the app is `stuck`, not responding (M8.53b); then, for an app with
/// `windows` windows open and `actions` actions of its own: its windows
/// when two or more are open, at most [`MOST`]; its actions; New window,
/// or Open with none open, when it is `installed`; then, with none open and
/// a `strong` graphics chip it would not open on by itself, Open on that
/// chip (with one open, most apps only show another window of the same
/// program, on the chip it already draws with); Pin to panel or Remove
/// from panel, by whether it is pinned; when it is `installed`, Add to
/// favourites or Remove from favourites, by whether it is a favourite of
/// the app menu's (M8.110), Add to desktop or Remove from desktop, by
/// whether it is there, where that shows files (M8.51), and App
/// settings, as Settings has a page for each installed app; and Close
/// when a window of it is open.
pub fn choices(
    stuck: bool,
    windows: usize,
    actions: usize,
    kept: Kept,
    installed: bool,
    strong: Option<&'static str>,
) -> Vec<Choice> {
    let mut rows: Vec<Choice> = Vec::new();
    if stuck {
        rows.push(Choice::ForceQuit);
    }
    if windows >= 2 {
        rows.extend((0..windows.min(MOST)).map(Choice::Window));
    }
    if installed {
        rows.extend((0..actions.min(edel::apps::MOST_ACTIONS)).map(Choice::Action));
        rows.push(Choice::Start);
        rows.extend(strong.filter(|_| windows == 0).map(Choice::StartStrong));
    }
    rows.push(if kept.pinned {
        Choice::Unpin
    } else {
        Choice::Pin
    });
    if installed {
        rows.push(if kept.favourite {
            Choice::Unfavourite
        } else {
            Choice::Favourite
        });
        rows.extend(kept.desktop.map(Choice::Desktop));
        rows.push(Choice::Settings);
    }
    if windows > 0 {
        rows.push(Choice::Close);
    }
    rows
}

/// The words of row `choice`, with the app's window `titles`, its
/// `actions`' names and how many `windows` it has open.
pub fn words(choice: Choice, titles: &[String], actions: &[String], windows: usize) -> String {
    let at = |list: &[String], i: usize| list.get(i).cloned().unwrap_or_default();
    match choice {
        Choice::ForceQuit => tr("Force quit").into(),
        Choice::Window(i) => at(titles, i),
        Choice::Action(i) => at(actions, i),
        Choice::Start if windows == 0 => tr("Open").into(),
        Choice::Start => tr("New window").into(),
        Choice::StartStrong(maker) => trf("Open on {maker} graphics", &[("maker", maker)]),
        Choice::Pin => tr("Pin to panel").into(),
        Choice::Unpin => tr("Unpin from panel").into(),
        Choice::Favourite => tr("Add to favourites").into(),
        Choice::Unfavourite => tr("Remove from favourites").into(),
        Choice::Desktop(false) => tr("Add to desktop").into(),
        Choice::Desktop(true) => tr("Remove from desktop").into(),
        Choice::Settings => tr("App settings").into(),
        Choice::Close if windows > 1 => tr("Close all windows").into(),
        Choice::Close => tr("Close").into(),
    }
}

/// The icon of row `choice` (M8.53): the pin, struck through to unpin,
/// a window with a plus to start the app, a controller
/// for the strong graphics chip, the cog and the cross; a
/// window's row and an action's have none.
pub fn icon(choice: Choice) -> Option<&'static str> {
    match choice {
        Choice::Window(_) | Choice::Action(_) => None,
        Choice::ForceQuit => Some("status-problem"),
        Choice::Start => Some("window-new"),
        Choice::StartStrong(_) => Some("game"),
        Choice::Pin => Some("pin"),
        Choice::Unpin => Some("unpin"),
        Choice::Favourite | Choice::Unfavourite => Some("star"),
        Choice::Desktop(_) => Some("page-displays"),
        Choice::Settings => Some("gear"),
        Choice::Close => Some("close"),
    }
}

/// Its size in logical pixels: a row for each row shown, at least one.
pub fn size(count: usize, tokens: &Tokens) -> (u32, u32) {
    let rows = count.clamp(1, MOST_ROWS) as f32;
    (WIDTH, (PAD + rows * tokens.row as f32 + PAD) as u32)
}

/// The row at `y` logical pixels from the card's top, if any of the `count`
/// windows shown is there.
pub fn row_at(y: f32, count: usize, tokens: &Tokens) -> Option<usize> {
    if y < PAD {
        return None;
    }
    let row = ((y - PAD) / tokens.row as f32) as usize;
    (row < count.min(MOST_ROWS)).then_some(row)
}

/// What a screen reader reads of the menu (M6.9): one list item a window,
/// named by its title; the focus is the lit row.
pub fn nodes(view: &View, tokens: &Tokens) -> (Vec<Item>, Option<usize>) {
    let (left, row) = (PAD as f64, tokens.row as f64);
    let items = view
        .titles
        .iter()
        .take(MOST_ROWS)
        .enumerate()
        .map(|(i, title)| {
            let top = PAD as f64 + i as f64 * row;
            Item {
                role: Role::ListItem,
                label: title.clone(),
                bounds: Rect::new(left, top, WIDTH as f64 - left, top + row),
                children: vec![],
                toggled: None,
                value: None,
                value_text: None,
                disabled: false,
            }
        })
        .collect();
    (items, Some(view.lit))
}

/// Draws `view` at `scale` into `pixmap`, its size times `scale`: the card,
/// the titles as rows (cut where they are too long, as `popup::rows` does),
/// the lit row's light, and the focused window's dot.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    text: Option<&mut Text>,
    scale: f32,
) {
    let s = scale;
    popup::card(pixmap, tokens, s);
    if let Some(split) = view.split.filter(|&r| r > 0 && r < MOST_ROWS) {
        // A hairline between the windows and the app's own rows.
        let y = (PAD + split as f32 * tokens.row as f32) * s;
        let x = (PAD + INSET) * s;
        let w = (WIDTH as f32 - 2.0 * (PAD + INSET)) * s;
        fill(pixmap, x, y.round(), w, s.max(1.0), 0.0, tokens.line);
    }
    let labels = view.titles.iter().take(MOST_ROWS).map(|t| t.as_str());
    if view.icons.iter().any(Option::is_some) {
        rows_with_icons(pixmap, view, tokens, text, s);
    } else {
        popup::rows(pixmap, tokens, text, labels, PAD, Some(view.lit), s);
    }
    if let Some(focused) = view.focused.filter(|&f| f < MOST) {
        let row = tokens.row as f32;
        let x = PAD + (INSET - DOT) / 2.0;
        let y = PAD + focused as f32 * row + (row - DOT) / 2.0;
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
}

/// The rows as `popup::rows` draws them, with each row's icon in a column
/// before its words.
fn rows_with_icons(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    text: Option<&mut Text>,
    s: f32,
) {
    popup::rows(
        pixmap,
        tokens,
        None,
        std::iter::empty(),
        PAD,
        Some(view.lit),
        s,
    );
    let row = tokens.row as f32;
    let x = PAD + INSET;
    for (i, name) in view.icons.iter().take(MOST_ROWS).enumerate() {
        if let Some(name) = name {
            let y = PAD + i as f32 * row + (row - ICON) / 2.0;
            crate::paint::icon(pixmap, name, ICON * s, x * s, y * s, tokens.panel_text);
        }
    }
    let Some(text) = text else {
        return;
    };
    let size = tokens.panel_text_size as f32 * s;
    let left = x + ICON + ICON_GAP;
    let room = (WIDTH as f32 - PAD - INSET - left) * s;
    for (i, label) in view.titles.iter().take(MOST_ROWS).enumerate() {
        let mut line = text.fit(label, size, room);
        let y = popup::middle(PAD + i as f32 * row, row, size, s);
        text.draw(pixmap, &mut line, left * s, y, tokens.panel_text);
    }
}

/// The log line CI reads: the card's size, then each row's place in
/// logical pixels from the card's top left corner, as `row0 X+Y+WxH`.
pub fn places(view: &View, tokens: &Tokens) -> String {
    let (w, h) = size(view.titles.len(), tokens);
    let row = tokens.row;
    let pad = PAD as u32;
    let width = WIDTH - 2 * pad;
    let rows = (0..view.titles.len().min(MOST_ROWS)).map(|i| {
        let top = pad + i as u32 * row;
        format!("row{i} {pad}+{top}+{width}x{row}")
    });
    let mut parts = vec![format!("card {w}x{h}")];
    parts.extend(rows);
    parts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(titles: &[&str], focused: Option<usize>, lit: usize) -> View {
        View {
            titles: titles.iter().map(|t| t.to_string()).collect(),
            focused,
            lit,
            split: None,
            icons: vec![],
        }
    }

    #[test]
    fn the_app_s_own_rows_have_icons_the_others_none() {
        assert_eq!(icon(Choice::Pin), Some("pin"));
        assert_eq!(icon(Choice::Unpin), Some("unpin"));
        assert_eq!(icon(Choice::Window(0)), None);
        for c in [
            Choice::Start,
            Choice::Pin,
            Choice::Unpin,
            Choice::Settings,
            Choice::Close,
        ] {
            let name = icon(c).unwrap();
            assert!(
                edel::icons::mask(name, 16).is_some(),
                "{name} is a built-in icon"
            );
        }
    }

    #[test]
    fn an_icon_is_drawn_before_its_row_s_words() {
        let tokens = Tokens::built_in();
        let (w, h) = size(2, &tokens);
        let mut pixmap = Pixmap::new(w, h).unwrap();
        let mut v = view(&["Pin to panel", "Close"], None, 0);
        v.icons = vec![Some("pin"), Some("close")];
        paint(&mut pixmap, &v, &tokens, None, 1.0);
        let row = tokens.row as f32;
        let column = |top: f32| {
            (0..ICON as u32).any(|dx| {
                (0..ICON as u32).any(|dy| {
                    let x = (PAD + INSET) as u32 + dx;
                    let y = (PAD + top + (row - ICON) / 2.0) as u32 + dy;
                    let c = pixmap.pixel(x, y).unwrap().demultiply();
                    let t = tokens.panel_text.bytes();
                    [c.red(), c.green(), c.blue()] == [t[0], t[1], t[2]]
                })
            })
        };
        assert!(column(0.0) && column(row), "each row's icon is drawn");
    }

    fn kept(pinned: bool, favourite: bool, desktop: Option<bool>) -> Kept {
        Kept {
            pinned,
            favourite,
            desktop,
        }
    }

    #[test]
    fn the_app_s_menu_lists_its_windows_then_its_own_rows() {
        use Choice::*;
        assert_eq!(
            choices(false, 2, 1, kept(true, true, None), true, Some("NVIDIA")),
            [
                Window(0),
                Window(1),
                Action(0),
                Start,
                Unpin,
                Unfavourite,
                Settings,
                Close
            ]
        );
        assert_eq!(
            choices(false, 1, 0, kept(false, false, None), true, None),
            [Start, Pin, Favourite, Settings, Close],
            "one window is not listed: a click brings it forward"
        );
        assert_eq!(
            choices(false, 0, 2, kept(true, false, None), true, None),
            [Action(0), Action(1), Start, Unpin, Favourite, Settings]
        );
        assert_eq!(
            choices(false, 0, 0, kept(false, true, None), true, Some("NVIDIA")),
            [Start, StartStrong("NVIDIA"), Pin, Unfavourite, Settings],
            "with no window open, the strong chip is offered too"
        );
        assert_eq!(
            choices(false, 3, 2, kept(false, false, None), false, None),
            [Window(0), Window(1), Window(2), Pin, Close],
            "an app without a desktop file can be pinned and closed only"
        );
        assert_eq!(
            choices(false, 1, 0, kept(true, true, Some(false)), true, None),
            [Start, Unpin, Unfavourite, Desktop(false), Settings, Close]
        );
        let most = choices(
            true,
            MOST + 3,
            edel::apps::MOST_ACTIONS + 2,
            kept(true, true, Some(true)),
            true,
            None,
        );
        assert_eq!(most.len(), MOST_ROWS, "the most rows hold the most of each");
        assert_eq!(
            choices(true, 1, 0, kept(true, true, None), true, None),
            [ForceQuit, Start, Unpin, Unfavourite, Settings, Close],
            "an app that does not respond leads with Force quit"
        );
    }

    #[test]
    fn the_rows_say_what_they_do() {
        let titles = vec!["one".to_string(), "two".to_string()];
        let actions = vec!["New private window".to_string()];
        let say = |c, n| words(c, &titles, &actions, n);
        assert_eq!(say(Choice::Window(1), 2), "two");
        assert_eq!(say(Choice::Action(0), 2), "New private window");
        assert_eq!(say(Choice::Start, 0), "Open");
        assert_eq!(
            say(Choice::StartStrong("NVIDIA"), 0),
            "Open on NVIDIA graphics"
        );
        assert_eq!(say(Choice::Start, 1), "New window");
        assert_eq!(say(Choice::Pin, 0), "Pin to panel");
        assert_eq!(say(Choice::Unpin, 0), "Unpin from panel");
        assert_eq!(say(Choice::Settings, 0), "App settings");
        assert_eq!(say(Choice::Close, 1), "Close");
        assert_eq!(say(Choice::Close, 2), "Close all windows");
        assert_eq!(say(Choice::ForceQuit, 1), "Force quit");
    }

    #[test]
    fn the_size_grows_with_the_rows_and_stops_at_most() {
        let tokens = Tokens::built_in();
        let row = tokens.row as f32;
        assert_eq!(size(0, &tokens), size(1, &tokens), "one row at least");
        let (w, h2) = size(2, &tokens);
        assert_eq!(w, WIDTH);
        assert_eq!(h2, (2.0 * PAD + 2.0 * row) as u32);
        assert!(size(3, &tokens).1 > h2);
        assert_eq!(size(MOST_ROWS, &tokens), size(MOST_ROWS + 5, &tokens));
    }

    #[test]
    fn a_row_is_found_under_the_pointer() {
        let tokens = Tokens::built_in();
        let row = tokens.row as f32;
        assert_eq!(row_at(PAD - 1.0, 3, &tokens), None);
        assert_eq!(row_at(PAD + 1.0, 3, &tokens), Some(0));
        assert_eq!(row_at(PAD + row + 1.0, 3, &tokens), Some(1));
        assert_eq!(row_at(PAD + 2.0 * row + 1.0, 3, &tokens), Some(2));
        assert_eq!(row_at(PAD + 3.0 * row + 1.0, 3, &tokens), None);
        assert_eq!(row_at(PAD + 1.0, 0, &tokens), None, "no window, no row");
        assert_eq!(
            row_at(PAD + MOST_ROWS as f32 * row + 1.0, MOST_ROWS + 4, &tokens),
            None,
            "past the most shown"
        );
    }

    #[test]
    fn places_names_every_row() {
        let tokens = Tokens::built_in();
        let row = tokens.row;
        let text = places(&view(&["Files", "Mail", "Notes"], Some(0), 1), &tokens);
        let (w, h) = size(3, &tokens);
        assert!(text.starts_with(&format!("card {w}x{h}, ")), "{text}");
        let pad = PAD as u32;
        let width = WIDTH - 2 * pad;
        for i in 0..3u32 {
            let top = pad + i * row;
            assert!(
                text.contains(&format!("row{i} {pad}+{top}+{width}x{row}")),
                "{text}"
            );
        }
        assert!(!text.contains("row3"), "{text}");
    }

    #[test]
    fn nodes_has_one_item_per_title_with_the_lit_one_focused() {
        let tokens = Tokens::built_in();
        let (items, focus) = nodes(&view(&["Files", "Mail"], Some(0), 1), &tokens);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Files", "Mail"]);
        assert!(items.iter().all(|i| i.role == Role::ListItem));
        assert!(items.iter().all(|i| i.toggled.is_none()));
        assert_eq!(focus, Some(1), "the lit row holds the focus");
    }

    #[test]
    fn the_focused_window_has_its_mark_in_the_accent() {
        let tokens = Tokens::built_in();
        let (w, h) = size(2, &tokens);
        let mut pixmap = Pixmap::new(w, h).unwrap();
        paint(
            &mut pixmap,
            &view(&["Files", "Mail"], Some(0), 1),
            &tokens,
            None,
            1.0,
        );
        let at = |x: f32, y: f32| {
            let c = pixmap.pixel(x as u32, y as u32).unwrap().demultiply();
            [c.red(), c.green(), c.blue()]
        };
        let accent = {
            let b = tokens.accent.bytes();
            [b[0], b[1], b[2]]
        };
        let row = tokens.row as f32;
        let dot = PAD + (INSET - DOT) / 2.0 + DOT / 2.0;
        assert_eq!(at(dot, PAD + row / 2.0), accent, "row 0 is marked");
        assert_ne!(at(dot, PAD + row + row / 2.0), accent, "row 1 is not");
    }
}

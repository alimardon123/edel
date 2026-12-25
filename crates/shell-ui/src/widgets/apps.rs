//! The apps widget (M5.4c): the preset's pinned apps, then every other
//! app with a window open, one icon each in a square cell, as a taskbar
//! or a dock shows them. A running app has a dot under its icon; the
//! focused one's cell is lit and marked by a short accent line. In a dock
//! (M5.4d) the cells and icons are bigger and only dots mark them: the
//! panel's colour faded for a running app, the accent for the focused
//! one. An app without an icon shows its initial on a tile. A click brings the app's
//! window forward, back if minimized, or minimizes it when it is the
//! focused one, or starts the app when no window of it is open. An app
//! in a folder (M8.110f) has a cell of its own while it is open; a
//! click on the folder opens its card (`launcher_card.rs`). An app
//! started and not yet showing a window (M8.52c) has a cell that softly
//! pulses, its lit square fading in and out, until the window shows.

use accesskit::Role;
use edel::i18n::trf;
use tiny_skia::{FilterQuality, PixmapPaint, Rect, Transform};

use edel::tokens::Colour;

use super::{Action, Canvas, Input, Live, Pin, Widget};
use crate::launcher_look::{FOLDER_CORNER, Picture, Pictures, picture};
use crate::paint::{fill, mix, paint_of};

pub const WIDGET: Widget = Widget {
    name: edel::widgets::APPS.name,
    title: edel::widgets::APPS.title,
    needs: None,
    shows,
    width,
    draw,
    input: |_, shown, what| input(shown, what),
    parts: super::no_parts,
    role: Role::Group,
    label,
};

/// A cell's side and the room at each end of the row, in logical pixels.
const CELL: f32 = 40.0;
const EDGE: f32 = 4.0;
/// The lit square behind the focused app and the icon inside it.
const LIT: f32 = 36.0;
/// The marks along a cell's foot, as the window list's: the focused
/// app's line and a running app's dot, 2 px high.
const LINE: f32 = 14.0;
const DOT: f32 = 4.0;
/// The steps of a starting app's pulse, one cycle.
pub const PULSE: u8 = 8;
/// The lit square's alpha at the pulse's faintest and strongest.
const PULSE_FAINT: f32 = 0.04;
const PULSE_STRONG: f32 = 0.16;

/// In a dock: the cell is the dock's height less this, its dot round, 4 px
/// across. The icons' sizes are the tokens' (`app_icon`, `dock_icon`, scaled
/// by `appearance.icon_size`, M5.12b5 part A).
const DOCK_INSET: f32 = 8.0;

/// A cell's side and its icon's in logical pixels, in a bar or a dock. An
/// icon that would not fit its cell (a large `appearance.icon_size` in a
/// dock) is capped at the cell's side.
fn sizes(canvas: &Canvas) -> (f32, f32) {
    if canvas.dock {
        let cell = canvas.height / canvas.scale - DOCK_INSET;
        (cell, (canvas.tokens.dock_icon as f32).min(cell))
    } else {
        (CELL, (canvas.tokens.app_icon as f32).min(CELL))
    }
}

/// One cell: the app's state, its id, icon and name.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell<'a> {
    /// `*` focused, `+` running, ` ` pinned and not running, a digit
    /// starting, the digit its pulse's step (M8.52c).
    pub state: char,
    pub id: &'a str,
    pub icon: &'a str,
    pub name: &'a str,
}

pub use edel::apps::belongs;

/// What it shows: a line per cell, `state\tid\ticon\tname`.
fn shows(live: &Live) -> String {
    let state = |id: &str| {
        let mine = live.windows.iter().filter(|t| belongs(&t.app_id, id));
        let mut state = ' ';
        for task in mine {
            if task.focused && !task.minimized {
                return '*';
            }
            state = '+';
        }
        if state == ' ' && live.starting.iter().any(|s| belongs(s, id)) {
            return char::from(b'0' + live.pulse % PULSE);
        }
        state
    };
    let mut cells: Vec<Pin> = live.pinned.clone();
    // An app starting with no pin: its cell shows at once, pulsing.
    for id in &live.starting {
        if cells.iter().any(|p| belongs(id, &p.id)) {
            continue;
        }
        if let Some(pin) = live.installed.iter().find(|p| belongs(id, &p.id)) {
            cells.push(pin.clone());
        }
    }
    for task in &live.windows {
        if task.app_id.is_empty() || cells.iter().any(|p| belongs(&task.app_id, &p.id)) {
            continue;
        }
        // An app with a window but no pin: its installed name and icon,
        // or its app id for both.
        let pin = live
            .installed
            .iter()
            .find(|p| belongs(&task.app_id, &p.id))
            .cloned()
            .unwrap_or_else(|| Pin {
                id: task.app_id.clone(),
                name: task.app_id.clone(),
                icon: task.app_id.clone(),
            });
        cells.push(pin);
    }
    let clean = |s: &str| s.replace(['\t', '\n'], " ");
    let lines: Vec<String> = cells
        .iter()
        .map(|p| {
            format!(
                "{}\t{}\t{}\t{}",
                state(&p.id),
                clean(&p.id),
                clean(&p.icon),
                clean(&p.name)
            )
        })
        .collect();
    lines.join("\n")
}

/// `shows`' text read back.
pub fn read(shown: &str) -> Vec<Cell<'_>> {
    shown
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, '\t');
            let state = parts.next()?.chars().next().unwrap_or(' ');
            Some(Cell {
                state,
                id: parts.next()?,
                icon: parts.next()?,
                name: parts.next()?,
            })
        })
        .collect()
}

/// "Apps: Files (running), Mail (focused), Music".
fn label(shown: &str) -> String {
    let names: Vec<String> = read(shown)
        .iter()
        .map(|c| match c.state {
            '*' => trf("{name} (focused)", &[("name", c.name)]),
            '+' => trf("{name} (running)", &[("name", c.name)]),
            d if d.is_ascii_digit() => trf("{name} (starting)", &[("name", c.name)]),
            _ => c.name.to_string(),
        })
        .collect();
    trf("Apps: {names}", &[("names", &names.join(", "))])
}

/// A folder's icon (M8.110f): those of the first apps in it, as one text.
const WITHIN: char = '\u{1f}';

/// The rim round a folder's tile on a panel, logical pixels.
const RIM: f32 = 1.5;

/// The icon of a folder of apps with `icons`.
pub fn folder_icon(icons: &[String]) -> String {
    icons.iter().map(|icon| format!("{WITHIN}{icon}")).collect()
}

/// The icons [`folder_icon`] made `icon` of; None for an app's own.
fn icons_within(icon: &str) -> Option<Vec<String>> {
    let icons = icon.strip_prefix(WITHIN)?;
    Some(icons.split(WITHIN).map(str::to_string).collect())
}

/// The widget's width in logical pixels for `count` cells `cell` wide.
pub fn logical_width(count: usize, cell: f32) -> f32 {
    if count == 0 {
        0.0
    } else {
        2.0 * EDGE + count as f32 * cell
    }
}

/// A cell's width in a widget `width` logical pixels wide: the cells share
/// the widget's width less its room at each end, in a bar or a dock alike.
pub fn cell_side(shown: &str, width: f32) -> f32 {
    match read(shown).len() {
        0 => 0.0,
        count => (width - 2.0 * EDGE) / count as f32,
    }
}

/// The index of the cell under `x` logical pixels from the widget's left,
/// when cells are `cell` wide; none in the room at either end or past the
/// last cell (M5.31d).
pub fn cell_at(shown: &str, x: f32, cell: f32) -> Option<usize> {
    if x < EDGE || cell <= 0.0 {
        return None;
    }
    let i = ((x - EDGE) / cell).floor() as usize;
    (i < read(shown).len()).then_some(i)
}

/// Each cell's app id, left edge and width in logical pixels from the
/// widget's left, in a widget `width` wide (M8.52b): where a minimized
/// window goes and comes back from.
pub fn cell_places(shown: &str, width: f32) -> Vec<(&str, f32, f32)> {
    let cell = cell_side(shown, width);
    read(shown)
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id, EDGE + i as f32 * cell, cell))
        .collect()
}

/// The x of boundary `boundary` in a widget whose cells are `cell` wide,
/// logical pixels from the widget's left: the place between two cells, the
/// first one at the room's end (M5.31d).
pub fn boundary_x(cell: f32, boundary: usize) -> f32 {
    EDGE + boundary as f32 * cell
}

/// The boundary a dragged app lands at among the `pinned` cells, when the
/// pointer is at `x` logical pixels from the widget's left and cells are
/// `cell` wide (M5.31d): before the cell under the pointer in its left
/// half, after it in its right half, and never past the last pinned cell.
/// A boundary is a place between cells, so `0` is before the first.
pub fn landing(x: f32, cell: f32, pinned: usize) -> usize {
    if cell <= 0.0 {
        return 0;
    }
    let at = (x - EDGE) / cell;
    let cell_under = at.floor();
    let boundary = if at - cell_under >= 0.5 {
        cell_under + 1.0
    } else {
        cell_under
    };
    (boundary.max(0.0) as usize).min(pinned)
}

fn width(canvas: &mut Canvas, shown: &str) -> f32 {
    let (cell, _) = sizes(canvas);
    logical_width(read(shown).len(), cell) * canvas.scale
}

fn draw(canvas: &mut Canvas, shown: &str, x: f32) {
    let s = canvas.scale;
    let tokens = canvas.tokens;
    let dock = canvas.dock;
    let (cell_w, icon) = sizes(canvas);
    let lit = Colour {
        a: 0.08,
        ..tokens.panel_text
    };
    let px = (icon * s).round();
    let side = cell_w * s;
    for (i, cell) in read(shown).iter().enumerate() {
        let cx = (x + EDGE * s + i as f32 * side).round();
        let cy = ((canvas.height - side) / 2.0).round();
        if let Some(step) = cell.state.to_digit(10) {
            // A starting app's pulse: the lit square, faint to strong and
            // back over one cycle.
            let t = 1.0 - (step as f32 - f32::from(PULSE) / 2.0).abs() / (f32::from(PULSE) / 2.0);
            let inset = ((cell_w - LIT.min(cell_w)) / 2.0 * s).round();
            let lit_side = (LIT.min(cell_w) * s).round();
            let glow = Colour {
                a: PULSE_FAINT + (PULSE_STRONG - PULSE_FAINT) * t,
                ..tokens.panel_text
            };
            let r = tokens.radius_control as f32 * s;
            fill(
                canvas.pixmap,
                cx + inset,
                cy + inset,
                lit_side,
                lit_side,
                r,
                glow,
            );
        }
        if cell.state == '*' && !dock {
            let inset = ((CELL - LIT) / 2.0 * s).round();
            let r = tokens.radius_control as f32 * s;
            let lit_side = (LIT * s).round();
            fill(
                canvas.pixmap,
                cx + inset,
                cy + inset,
                lit_side,
                lit_side,
                r,
                lit,
            );
        }
        let ix = cx + ((side - px) / 2.0).round();
        // The icon sits a little high, leaving room for its mark.
        let iy = cy + ((side - px) / 2.0).round() - (if dock { 3.0 } else { 2.0 } * s).round();
        if let Some(within) = icons_within(cell.icon) {
            let icons = canvas.icons.as_deref_mut();
            let mut icons = icons.map(|apps| Pictures { apps, files: None });
            // A rim round the tile, which is as light as a light panel.
            let (rim, wide) = (RIM * s, px + 2.0 * RIM * s);
            let shade = mix(tokens.panel, tokens.panel_text, 0.12);
            let corner = px * FOLDER_CORNER + rim;
            fill(canvas.pixmap, ix - rim, iy - rim, wide, wide, corner, shade);
            let (what, at) = (Picture::Folder(within), (ix / s, iy / s));
            picture(canvas.pixmap, &what, at, px / s, tokens, icons.as_mut(), s);
            continue;
        }
        let drawn = canvas
            .icons
            .as_deref_mut()
            .and_then(|icons| icons.get(cell.icon, px as u32))
            .map(|icon| {
                let paint = PixmapPaint {
                    quality: FilterQuality::Nearest,
                    ..PixmapPaint::default()
                };
                canvas.pixmap.draw_pixmap(
                    ix as i32,
                    iy as i32,
                    icon.as_ref(),
                    &paint,
                    Transform::identity(),
                    None,
                );
            })
            .is_some();
        if !drawn {
            // A tile in the accent with the app's initial.
            let tile = mix(tokens.panel, tokens.accent, 0.7);
            fill(canvas.pixmap, ix, iy, px, px, (px * 0.25).round(), tile);
            if let Some(text) = canvas.text.as_deref_mut() {
                let initial: String = cell.name.chars().take(1).collect::<String>().to_uppercase();
                let size = (px * 0.6).round();
                let mut line = text.line(&initial, size);
                let lx = ix + (px - line.width) / 2.0;
                let ly = iy + (px - size * 1.25) / 2.0;
                text.draw(canvas.pixmap, &mut line, lx, ly, tokens.panel);
            }
        }
        let faded = super::dim(tokens, 0.45);
        if dock {
            // A round dot under the icon: the accent for the focused app.
            let colour = match cell.state {
                '*' => Some(tokens.accent),
                '+' => Some(faded),
                _ => None,
            };
            if let Some(colour) = colour {
                let d = (DOT * s).round();
                let dx = (cx + (side - d) / 2.0).round();
                let dy = (iy + px + 2.0 * s).round();
                fill(canvas.pixmap, dx, dy, d, d, d / 2.0, colour);
            }
            continue;
        }
        let foot = match cell.state {
            '*' => Some((LINE, tokens.accent)),
            '+' => Some((DOT, faded)),
            _ => None,
        };
        if let Some((w, colour)) = foot {
            let (fw, fh) = ((w * s).round(), (2.0 * s).round());
            let fx = (cx + (side - fw) / 2.0).round();
            let fy = cy + side - 2.0 * fh;
            if let Some(rect) = Rect::from_xywh(fx, fy, fw, fh) {
                canvas
                    .pixmap
                    .fill_rect(rect, &paint_of(colour), Transform::identity(), None);
            }
        }
    }
}

/// A click on a cell opens, raises or minimizes its app; a right click
/// opens the app's own menu (M8.53).
fn input(shown: &str, input: Input) -> Option<Action> {
    let (at, width, menu) = match input {
        Input::Click(at, width) => (at, width, false),
        Input::Menu(at, width) => (at, width, true),
        _ => return None,
    };
    let cells = read(shown);
    let i = cell_at(shown, at, cell_side(shown, width))?;
    let id = cells.get(i)?.id.to_string();
    Some(if menu {
        Action::AppMenu(id)
    } else {
        Action::App(id)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::Task;

    fn pin(id: &str, name: &str) -> Pin {
        Pin {
            id: id.into(),
            name: name.into(),
            icon: id.into(),
        }
    }

    fn task(app_id: &str, focused: bool, minimized: bool) -> Task {
        Task {
            title: app_id.into(),
            app_id: app_id.into(),
            focused,
            minimized,
        }
    }

    #[test]
    fn a_window_belongs_to_its_app_by_id_or_by_the_ids_last_part() {
        assert!(belongs("foot", "foot"));
        assert!(belongs("Foot", "foot"));
        assert!(belongs("firefox", "org.mozilla.firefox"));
        assert!(belongs("org.gnome.Nautilus", "org.gnome.Nautilus"));
        assert!(!belongs("foot", "footclient-like"));
        assert!(!belongs("", "foot"));
    }

    #[test]
    fn a_folder_keeps_its_apps_icons_and_an_open_app_in_it_has_its_own_cell() {
        let mut folder = pin("Work: foot, krita", "Work");
        folder.icon = folder_icon(&["foot".into(), "k".into()]);
        assert_eq!(icons_within(&folder.icon).unwrap(), ["foot", "k"]);
        assert_eq!(icons_within("foot"), None);
        let live = Live {
            pinned: vec![folder],
            windows: vec![task("krita", true, false)],
            ..Live::default()
        };
        let shown = shows(&live);
        let cells: Vec<_> = read(&shown).iter().map(|c| (c.state, c.id)).collect();
        assert_eq!(cells, [(' ', "Work: foot, krita"), ('*', "krita")]);
    }

    #[test]
    fn pinned_apps_come_first_then_running_ones_each_once_with_their_state() {
        let live = Live {
            pinned: vec![pin("org.gnome.Nautilus", "Files"), pin("foot", "Foot")],
            installed: vec![pin("org.mozilla.firefox", "Firefox")],
            windows: vec![
                task("foot", false, false),
                task("firefox", true, false),
                task("firefox", false, false),
                task("xclock", false, true),
            ],
            ..Live::default()
        };
        let shown = shows(&live);
        let cells = read(&shown);
        let got: Vec<(char, &str, &str)> = cells.iter().map(|c| (c.state, c.id, c.name)).collect();
        assert_eq!(
            got,
            [
                (' ', "org.gnome.Nautilus", "Files"),
                ('+', "foot", "Foot"),
                ('*', "org.mozilla.firefox", "Firefox"),
                ('+', "xclock", "xclock"),
            ]
        );
        assert_eq!(
            label(&shown),
            "Apps: Files, Foot (running), Firefox (focused), xclock (running)"
        );
    }

    #[test]
    fn a_starting_app_pulses_in_its_cell_until_its_window_shows() {
        let mut live = Live {
            pinned: vec![pin("org.gnome.Nautilus", "Files")],
            installed: vec![pin("org.mozilla.firefox", "Firefox")],
            starting: vec!["org.gnome.Nautilus".into(), "org.mozilla.firefox".into()],
            pulse: 3,
            ..Live::default()
        };
        let shown = shows(&live);
        let got: Vec<(char, &str)> = read(&shown).iter().map(|c| (c.state, c.id)).collect();
        assert_eq!(
            got,
            [('3', "org.gnome.Nautilus"), ('3', "org.mozilla.firefox")]
        );
        assert_eq!(label(&shown), "Apps: Files (starting), Firefox (starting)");
        // The window shows: the cell is a running app's, pulse or not.
        live.windows = vec![task("firefox", false, false)];
        let shown = shows(&live);
        assert_eq!(read(&shown)[1].state, '+');
    }

    #[test]
    fn a_click_picks_the_cell_under_it() {
        let shown = "+\tfoot\tfoot\tFoot\n \tmail\tmail\tMail";
        assert_eq!(input(shown, Input::Click(2.0, 88.0)), None);
        assert_eq!(
            input(shown, Input::Click(EDGE + 1.0, 88.0)),
            Some(Action::App("foot".into()))
        );
        assert_eq!(
            input(shown, Input::Click(EDGE + CELL + 1.0, 88.0)),
            Some(Action::App("mail".into()))
        );
        assert_eq!(
            input(shown, Input::Click(EDGE + 2.0 * CELL + 1.0, 88.0)),
            None
        );
        assert_eq!(input(shown, Input::Scroll(1)), None);
    }

    #[test]
    fn a_right_click_opens_the_app_s_own_menu() {
        let shown = "+\tfoot\tfoot\tFoot\n \tmail\tmail\tMail";
        assert_eq!(
            input(shown, Input::Menu(EDGE + CELL + 1.0, 88.0)),
            Some(Action::AppMenu("mail".into()))
        );
        assert_eq!(input(shown, Input::Menu(2.0, 88.0)), None, "off a cell");
    }

    #[test]
    fn a_cell_is_found_by_where_the_pointer_is() {
        let shown = "+\tfoot\tfoot\tFoot\n \tmail\tmail\tMail";
        let cell = cell_side(shown, logical_width(2, CELL));
        assert_eq!(cell, CELL);
        assert_eq!(cell_at(shown, 2.0, cell), None, "the room at the start");
        assert_eq!(cell_at(shown, EDGE, cell), Some(0));
        assert_eq!(cell_at(shown, EDGE + CELL, cell), Some(1));
        assert_eq!(
            cell_at(shown, EDGE + 2.0 * CELL, cell),
            None,
            "past the last"
        );
        assert_eq!(cell_at(shown, EDGE, 0.0), None, "no cells, no cell");
    }

    #[test]
    fn a_dock_shares_its_width_between_its_cells() {
        // Two cells of 52 px in a dock: the widget is 2 x 4 + 2 x 52 wide.
        let shown = "*\tfoot\tfoot\tFoot\n \tmail\tmail\tMail";
        assert_eq!(cell_side(shown, 2.0 * EDGE + 2.0 * 52.0), 52.0);
        assert_eq!(cell_side("", 100.0), 0.0);
    }

    #[test]
    fn a_boundary_is_the_room_or_the_gap_between_cells() {
        assert_eq!(boundary_x(CELL, 0), EDGE);
        assert_eq!(boundary_x(CELL, 2), EDGE + 2.0 * CELL);
    }

    #[test]
    fn a_dragged_app_lands_before_or_after_the_cell_under_it() {
        // Left half of cell 0 is before it, right half after it.
        assert_eq!(landing(EDGE + 5.0, CELL, 2), 0);
        assert_eq!(landing(EDGE + 25.0, CELL, 2), 1);
        // Cell 1: its left half is the boundary 1, its right half 2.
        assert_eq!(landing(EDGE + CELL + 5.0, CELL, 2), 1);
        assert_eq!(landing(EDGE + CELL + 25.0, CELL, 2), 2);
        // Never past the pinned cells, nor before the first.
        assert_eq!(landing(EDGE + 3.0 * CELL, CELL, 2), 2);
        assert_eq!(landing(-40.0, CELL, 2), 0);
        assert_eq!(landing(10.0, 0.0, 2), 0, "no cell width, no place");
    }

    #[test]
    fn no_apps_take_no_room() {
        assert_eq!(logical_width(0, CELL), 0.0);
        assert_eq!(logical_width(3, CELL), 2.0 * EDGE + 3.0 * CELL);
        assert!(read("").is_empty());
    }
}

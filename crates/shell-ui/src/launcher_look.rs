//! The app menu's look (M8.110): what it shows, where each part lies and
//! how it is drawn, plain data and drawing tested without a display. The
//! Classic shape: the search line across the top; the pages at the side
//! (favourites, every app, then the groups that have one); the apps as
//! tiles of an icon over its name; and at the foot the person, Lock,
//! Settings and Power, in the control centre's language (`quick.rs`): its
//! corners, its raised pills edged with a hairline, the accent for what is
//! on and its round buttons. While something is typed the pages give way to
//! the results, the best one large.
//!
//! The search bar in the middle of the screen (M8.110c) is the same menu in
//! another [`Form`]: the search line alone, larger, and the results under it
//! while something is typed.
//!
//! [`layout`] is the one function that places everything; drawing, clicks,
//! the arrows and the screen reader all read it. The apps scroll in a part
//! of their own between the search line and the foot. Every colour, corner
//! and size of letters comes from the tokens; the consts below are only the
//! room between parts. What it knows and does is `launcher.rs`, its surface
//! `launcher_card.rs`.

use accesskit::Role;
use edel::app_icons::Icons;
use edel::apps::Group;
use edel::i18n::{tr, trf};
use edel::presets::MenuShape;
use edel::tokens::{Colour, Tokens};
use tiny_skia::{Pixmap, PixmapPaint, Transform};

use crate::a11y::Item;
use crate::desktop_files_draw;
use crate::name_field::NameField;
use crate::paint::{self, Face, Text, fill, fill_vertical, lit, mix, outline};
use crate::popup::{self, Card, Rect, dim, focus_ring, icon_in, raised, veil};
use crate::quick;

/// The Classic menu's size, logical pixels, until a person resizes it, and
/// its width when the machine has too few apps for the pages at the side.
pub const SIZE: (u32, u32) = (664, 612);
const SIZE_ROOMY: (u32, u32) = (852, 728);
pub const FEW_WIDTH: u32 = 488;
/// The least it can be resized to: three tiles beside the pages, and two
/// rows of them.
const LEAST: (u32, u32) = (360, 340);
/// From the card's edge to what it holds.
const SIDE: f32 = 22.0;
const LARGE_SIDE: f32 = 34.0;
/// The search bar: how wide it is and the tallest it grows (the best result
/// and five rows; more scroll), its line's height, and the room round what
/// it finds and what it says when it finds nothing.
const BAR_WIDTH: u32 = 640;
const BAR_MOST: f32 = 428.0;
const BAR_LINE: f32 = 64.0;
const BAR_SIDE: f32 = 14.0;
const BAR_NONE: f32 = 56.0;
/// The search line's height, and from it to the apps.
const SEARCH: f32 = 44.0;
const UNDER_SEARCH: f32 = 14.0;
/// The foot with its hairline, and what it holds.
const FOOT: f32 = 66.0;
const BUTTON: f32 = 36.0;
const BUTTON_GAP: f32 = 10.0;
const BUTTON_TOP: f32 = 9.0;
/// A page at the side: the column's width, a pill's height, the step from
/// one to the next, and the room its hairline takes.
const PAGE_WIDTH: f32 = 148.0;
const PAGE: f32 = 33.0;
const PAGE_STEP: f32 = 34.0;
const PAGE_RULE: f32 = 17.0;
/// From the pages to the apps, less than it looks: a tile has room round
/// its icon.
const PAGE_GAP: f32 = 12.0;
/// A heading over a section, and the room over it from the second on.
const HEAD: f32 = 22.0;
const HEAD_GAP: f32 = 10.0;
const HEAD_INSET: f32 = 10.0;
/// The least a tile is wide: as many as fit share the width.
const TILE_LEAST: f32 = 106.0;
/// From how wide a room on, logical pixels, the menu opens larger, with
/// larger tiles.
pub const ROOMY: u32 = 1500;
/// The least width for two recent files side by side.
const PAIR: f32 = 420.0;
/// The dot before a new app's name, and the room after it.
const NEW: f32 = 6.0;
const NEW_ROOM: f32 = 5.0;
/// The Centred menu's size until a person resizes it.
const CENTRED: (u32, u32) = (740, 632);
const CENTRED_ROOMY: (u32, u32) = (820, 740);
/// The Large menu: the room it leaves round it, as a part of the room it
/// has, unless the screen is narrower than [`NARROW`]; the largest it is,
/// and how wide its search line and what it finds are.
const LARGE_ROOM: (f32, f32) = (0.1, 0.045);
const NARROW: u32 = 700;
const LARGE_MOST: (u32, u32) = (1420, 860);
const LARGE_SEARCH: f32 = 520.0;
const LARGE_SEARCH_ROOMY: f32 = 620.0;
const LARGE_FOUND: f32 = 640.0;
/// A page as a chip, in the shapes that have them along the top: its height,
/// the room between two, from its ends to its words, and under them all.
const CHIP: f32 = 32.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_INSET: f32 = 14.0;
/// How much narrower a chip gets where that puts them all on one line.
const CHIP_LESS: f32 = 6.0;
const UNDER_CHIPS: f32 = 12.0;
/// How far the soft shadow of a tile's icon reaches, and how far it falls.
const ICON_SHADE: f32 = 6.0;
const ICON_FALL: f32 = 2.0;
/// Between a tile's icon and its name.
const NAME_GAP: f32 = 8.0;
/// The mark under an app that is open.
const MARK: (f32, f32) = (12.0, 3.0);
/// The best result, a sum's answer, and the rows under them.
const BEST: f32 = 74.0;
const SUM: f32 = 90.0;
const RESULT: f32 = 46.0;
const RESULT_ICON: f32 = 30.0;
/// A switch at the right end of a result.
const SWITCH: (f32, f32) = (40.0, 24.0);
/// An open folder's card (M8.110f): from its edge to its apps, its name's
/// height and width with the room under it, how many apps lie side by side before it
/// needs to be wider, and how near the menu's own edge it comes, up and
/// down and, as a part of the menu's width, at the sides.
const FOLDER_PAD: f32 = 14.0;
const FOLDER_NAME: f32 = 28.0;
const FOLDER_NAME_WIDE: f32 = 220.0;
const FOLDER_GAP: f32 = 2.0;
const FOLDER_ACROSS: usize = 3;
const FOLDER_EDGE: f32 = 10.0;
const FOLDER_SIDE: f32 = 0.07;
/// How wide the words are that go on from the newest files to them all.
const LATELY: f32 = 130.0;
const LATELY_ARROW: f32 = 15.0;
/// A folder's picture: its corners, its little icons and the room between
/// them, as parts of its side.
pub const FOLDER_CORNER: f32 = 0.26;
const FOLDER_ICON: f32 = 0.32;
const FOLDER_ICON_GAP: f32 = 0.08;
/// How far the apps fade out where more lie past the edge.
const FADE: f32 = 14.0;
/// The bar at the right that shows how far the apps are scrolled.
const SCROLL_BAR: f32 = 4.0;
/// How far from an edge a press takes hold of it, and from a corner.
const GRIP: f32 = 6.0;
const CORNER: f32 = 24.0;

/// The shape the menu is open in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Form {
    /// At the panel's menu button, with its pages, its tiles and its foot.
    #[default]
    Classic,
    /// In the middle of its panel, the pages along the top (M8.110e).
    Centred,
    /// In the middle of the screen with room round it, the pages along the
    /// top and the windows behind it faded (M8.110e).
    Large,
    /// The search bar in the middle of the screen (M8.110c).
    Bar,
    /// One folder alone, over its place on the panel (M8.110f).
    Folder,
}

impl From<MenuShape> for Form {
    fn from(shape: MenuShape) -> Form {
        match shape {
            MenuShape::Classic => Form::Classic,
            MenuShape::Centred => Form::Centred,
            MenuShape::Large => Form::Large,
        }
    }
}

impl Form {
    /// Whether its pages lie along the top, not at the side.
    pub fn chips(self) -> bool {
        matches!(self, Form::Centred | Form::Large)
    }

    /// The name the log says.
    pub fn name(self) -> &'static str {
        match self {
            Form::Bar => "search bar",
            Form::Folder => "app folder",
            _ => "launcher",
        }
    }

    /// How large it opens in `room` before a person resizes it.
    pub fn size(self, room: (u32, u32)) -> (u32, u32) {
        let roomy = room.0 >= ROOMY;
        match self {
            Form::Centred if roomy => CENTRED_ROOMY,
            Form::Centred => CENTRED,
            Form::Classic if roomy => SIZE_ROOMY,
            Form::Large if room.0 >= NARROW => {
                let less = |side: u32, part: f32| (side as f32 * (1.0 - 2.0 * part)) as u32;
                (
                    less(room.0, LARGE_ROOM.0).min(LARGE_MOST.0),
                    less(room.1, LARGE_ROOM.1).min(LARGE_MOST.1),
                )
            }
            Form::Large => room,
            _ => SIZE,
        }
    }

    /// From its edge to what it holds.
    fn side(self) -> f32 {
        if self == Form::Large {
            LARGE_SIDE
        } else {
            SIDE
        }
    }
}

/// How large the apps' tiles are, logical pixels: each shape's own part of
/// the tokens' tile, larger in a roomy place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Grid {
    /// A tile's height, and its icon's side.
    pub tile: f32,
    pub icon: f32,
    /// The least a tile is wide.
    least: f32,
}

impl Grid {
    pub fn of(form: Form, roomy: bool, tokens: &Tokens) -> Grid {
        let (tile, icon, least) = match (form, roomy) {
            (Form::Centred, false) => (1.13, 1.13, TILE_LEAST),
            (Form::Centred, true) => (1.2, 1.17, 122.0),
            (Form::Large, false) => (1.07, 1.09, 118.0),
            (Form::Large, true) => (1.28, 1.3, 130.0),
            (Form::Classic, true) => (1.13, 1.09, TILE_LEAST),
            (Form::Folder, _) => (0.96, 1.0, 101.0),
            _ => (1.0, 1.0, TILE_LEAST),
        };
        Grid {
            tile: (tokens.app_tile as f32 * tile).round(),
            icon: (tokens.app_tile_icon as f32 * icon).round(),
            least,
        }
    }
}

/// One page of the menu, as the side lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The favourites, with the newest files under them, else every app.
    Favourites,
    All,
    /// The files changed last (M8.110d).
    Recent,
    Group(Group),
}

impl Page {
    pub fn title(self) -> &'static str {
        match self {
            Page::Favourites => tr("Favourites"),
            Page::All => tr("All apps"),
            Page::Recent => tr("Recent"),
            Page::Group(group) => group.title(),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Page::Favourites => "star",
            Page::All => "menu",
            Page::Recent => "clock",
            Page::Group(group) => group.icon(),
        }
    }

    /// The name the log says.
    pub fn name(self) -> &'static str {
        match self {
            Page::Favourites => "favourites",
            Page::All => "all",
            Page::Recent => "recent",
            Page::Group(group) => group.name(),
        }
    }
}

/// A part of the menu that the pointer or the keyboard can be on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The search line, where the keyboard starts: nothing is chosen.
    Search,
    /// The page at this place at the side.
    Page(usize),
    /// The app or result at this place, counted through every section.
    Entry(usize),
    /// The open folder's name, and the app at this place in it (M8.110f).
    FolderName,
    Inside(usize),
    /// The words that go on from the newest files to them all.
    Lately,
    Person,
    Lock,
    Settings,
    Power,
}

/// How a section shows its entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Tiles,
    /// The best result, large.
    Best,
    /// A sum's answer, large, under what was asked.
    Sum,
    Rows,
    /// Rows side by side, two where there is room.
    Pairs,
}

/// Where the pictures of apps and of kinds of files come from.
pub struct Pictures<'a> {
    pub apps: &'a mut Icons,
    /// None until the files are read, which are not shown before.
    pub files: Option<&'a mut Icons>,
}

/// An entry's picture: an app's icon by name, or one of the shell's own,
/// which for a setting is its page's.
#[derive(Debug, Clone, PartialEq)]
pub enum Picture {
    App(String),
    /// That of an app to get, by its file; empty where none is here yet.
    ToGet(String),
    /// A file's, the icon theme's for its kind.
    File(&'static str),
    Shell(&'static str),
    Setting(&'static str),
    /// One of the control centre's switches, and whether it is on.
    Switch(&'static str, bool),
    /// A folder's, small icons of the first apps in it, by name (M8.110f).
    Folder(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    /// What it is, under a result's name.
    pub about: String,
    pub picture: Picture,
    /// A window of it is open.
    pub open: bool,
    /// It was installed lately and not opened yet.
    pub new: bool,
}

impl Entry {
    /// What a screen reader says of it: a setting with where it is.
    fn read(&self) -> String {
        match self.picture {
            Picture::Setting(_) | Picture::File(_) | Picture::ToGet(_) => {
                format!("{}, {}", self.name, self.about)
            }
            Picture::Folder(_) => trf("{name}, folder", &[("name", &self.name)]),
            _ if self.new => trf("{app}, new", &[("app", &self.name)]),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: Option<&'static str>,
    pub shape: Shape,
    pub entries: Vec<Entry>,
}

/// Where a dragged app would land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Landing {
    /// Before the favourite at this place, one past the last for the end.
    Before(usize),
    /// On this favourite: the two make a folder, or the app joins the one
    /// there (M8.110f).
    Onto(usize),
    /// Before the app at this place in the open folder.
    Inside(usize),
}

/// An app or a folder being dragged: its picture, the part it was lifted
/// off while that shows, where the pointer is (from the card's corner), and
/// where it would land; None where it would not.
#[derive(Debug, Clone, PartialEq)]
pub struct Drag {
    pub picture: Picture,
    pub from: Option<Part>,
    pub at: (f32, f32),
    pub to: Option<Landing>,
    /// The pointer carries the picture across the screen, so the menu does
    /// not draw it.
    pub carried: bool,
}

/// The open folder (M8.110f): the entry it opens over, its name, the line
/// the name is typed in while it is, its apps, and how far they are
/// scrolled.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenFolder {
    pub entry: usize,
    pub name: String,
    pub field: Option<NameField>,
    pub apps: Vec<Entry>,
    pub scroll: f32,
}

/// What the menu shows.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub form: Form,
    /// The keys that open the search bar, shown in it until something is
    /// typed; empty for none.
    pub keys: String,
    /// The card's size, logical pixels.
    pub size: (u32, u32),
    /// Whether its room is wide enough for the larger tiles.
    pub roomy: bool,
    pub query: String,
    /// The pages at the side, none when the machine has too few apps for
    /// them, the menu is too narrow or something is typed.
    pub pages: Vec<Page>,
    /// How wide each is as a chip, where they are chips.
    pub page_widths: Vec<f32>,
    pub page: Page,
    pub sections: Vec<Section>,
    pub focus: Part,
    pub hover: Option<Part>,
    /// How far the apps are scrolled, logical pixels.
    pub scroll: f32,
    /// The person's name, and its width as drawn in the foot.
    pub person: (String, f32),
    /// Whether the machine has the Settings app.
    pub settings: bool,
    pub drag: Option<Drag>,
    pub folder: Option<OpenFolder>,
    /// Whether cards cast no shadow, as on the Lite tier.
    pub flat: bool,
}

impl View {
    /// The entry at `n`, counted through every section.
    pub fn entry(&self, n: usize) -> Option<&Entry> {
        self.sections.iter().flat_map(|s| &s.entries).nth(n)
    }

    /// Whether `part` was lifted off its place by the drag.
    fn lifted(&self, part: Part) -> bool {
        self.drag.as_ref().is_some_and(|d| d.from == Some(part))
    }

    pub fn entries(&self) -> usize {
        self.sections.iter().map(|s| s.entries.len()).sum()
    }
}

/// Where everything lies, logical pixels from the card's corner; the heads
/// and entries from the top of what scrolls.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub search: Rect,
    pub pages: Vec<Rect>,
    /// The hairline between the two first pages and the groups.
    page_rule: Option<Rect>,
    /// Where the apps show and scroll.
    pub body: Rect,
    /// How large the tiles are.
    pub grid: Grid,
    heads: Vec<(Rect, &'static str)>,
    /// The words over the newest files that show them all.
    lately: Option<Rect>,
    pub entries: Vec<Rect>,
    /// How tall everything that scrolls is.
    pub content: f32,
    /// The hairline between the search bar's line and what it found.
    under: Option<Rect>,
    /// None in the search bar.
    foot: Option<Foot>,
    /// The open folder's card.
    pub folder: Option<FolderPlace>,
}

/// Where the open folder lies on the card (M8.110f).
#[derive(Debug, Clone, PartialEq)]
pub struct FolderPlace {
    pub card: Rect,
    pub name: Rect,
    /// Each app's tile, None for one scrolled out of the card: it scrolls by
    /// whole rows.
    pub tiles: Vec<Option<Rect>>,
    pub across: usize,
    /// How many of its rows show, and how far it scrolls.
    pub rows: usize,
    pub most: f32,
}

impl FolderPlace {
    /// The part of the folder at `x`, `y`.
    fn hit(&self, x: f32, y: f32) -> Option<Part> {
        let at = |r: &Rect| r.contains(x, y);
        if at(&self.name) {
            return Some(Part::FolderName);
        }
        let tile = |r: &Option<Rect>| r.as_ref().is_some_and(at);
        self.tiles.iter().position(tile).map(Part::Inside)
    }

    /// Before which app something let go at `x`, `y` on the card lands.
    pub fn landing(&self, x: f32, y: f32) -> Landing {
        let past = |r: &Rect| y >= r.y + r.h || y >= r.y && x > r.x + r.w / 2.0;
        let last = self
            .tiles
            .iter()
            .rposition(|r| r.as_ref().is_some_and(past));
        let first = self.tiles.iter().position(Option::is_some).unwrap_or(0);
        Landing::Inside(last.map_or(first, |k| k + 1))
    }
}

/// The foot: its hairline, the person's pill and the round buttons.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Foot {
    rule: Rect,
    person: Rect,
    lock: Rect,
    settings: Option<Rect>,
    power: Rect,
}

impl Layout {
    /// The farthest the apps scroll.
    pub fn most(&self) -> f32 {
        (self.content - self.body.h).max(0.0)
    }

    /// Entry `n` as it lies on the card with the apps scrolled by `scroll`.
    pub fn shown(&self, n: usize, scroll: f32) -> Option<Rect> {
        let r = self.entries.get(n)?;
        Some(Rect::new(r.x, r.y + self.body.y - scroll, r.w, r.h))
    }

    /// The scroll nearest to `scroll` that shows entry `n` whole; the first
    /// row brings its heading with it.
    pub fn scroll_to(&self, n: usize, scroll: f32) -> f32 {
        let Some(r) = self.entries.get(n) else {
            return scroll.clamp(0.0, self.most());
        };
        let first = self.entries.first().map_or(0.0, |e| e.y);
        let top = if r.y <= first { 0.0 } else { r.y - FADE };
        let bottom = r.y + r.h + FADE - self.body.h;
        scroll.min(top).max(bottom).clamp(0.0, self.most())
    }

    /// The part at `x`, `y`, with the apps scrolled by `scroll`.
    pub fn hit(&self, x: f32, y: f32, scroll: f32) -> Option<Part> {
        let at = |r: &Rect| r.contains(x, y);
        // An open folder is all there is until it closes.
        if let Some(folder) = &self.folder {
            return folder.hit(x, y);
        }
        if at(&self.search) {
            return Some(Part::Search);
        }
        if let Some(i) = self.pages.iter().position(at) {
            return Some(Part::Page(i));
        }
        if at(&self.body) {
            let y = y - self.body.y + scroll;
            if self.lately.is_some_and(|r| r.contains(x, y)) {
                return Some(Part::Lately);
            }
            return self
                .entries
                .iter()
                .position(|r| r.contains(x, y))
                .map(Part::Entry);
        }
        let mut foot = self.foot().into_iter();
        foot.find(|(_, r)| at(r)).map(|(part, _)| part)
    }

    /// The foot's parts from left to right, each with its place; none in the
    /// search bar.
    pub fn foot(&self) -> Vec<(Part, Rect)> {
        let Some(foot) = &self.foot else {
            return Vec::new();
        };
        let mut out = vec![(Part::Person, foot.person), (Part::Lock, foot.lock)];
        out.extend(foot.settings.map(|r| (Part::Settings, r)));
        out.push((Part::Power, foot.power));
        out
    }

    /// The entry an arrow goes to from entry `n`: `by` rows down (up when
    /// negative), the one nearest under or over it; None past the ends.
    pub fn beside(&self, n: usize, by: i32) -> Option<usize> {
        let from = self.entries.get(n)?;
        let middle = |r: &Rect| r.x + r.w / 2.0;
        let mut here = *from;
        let mut found = None;
        for _ in 0..by.unsigned_abs() {
            // The next row that way, then its nearest entry.
            let ahead = |r: &&Rect| {
                if by > 0 {
                    r.y > here.y + 1.0
                } else {
                    r.y < here.y - 1.0
                }
            };
            let rows = self.entries.iter().filter(ahead).map(|r| r.y);
            let row = if by > 0 {
                rows.fold(None, |a: Option<f32>, y| Some(a.map_or(y, |a| a.min(y))))
            } else {
                rows.fold(None, |a: Option<f32>, y| Some(a.map_or(y, |a| a.max(y))))
            };
            let Some(row) = row else {
                break;
            };
            let next = self
                .entries
                .iter()
                .enumerate()
                .filter(|(_, r)| r.y == row)
                .min_by(|(_, a), (_, b)| {
                    let off = |r: &Rect| (middle(r) - middle(from)).abs();
                    off(a).total_cmp(&off(b))
                })
                .map(|(i, _)| i)?;
            here = self.entries[next];
            found = Some(next);
        }
        found
    }

    /// Where something let go at `x`, `y` lands among the first `count`
    /// tiles, the favourites: between two of them, or on one, where `onto`
    /// allows it and the pointer is on its icon, `icon` wide; None outside
    /// them.
    pub fn landing(
        &self,
        (x, y): (f32, f32),
        count: usize,
        scroll: f32,
        icon: f32,
        onto: bool,
    ) -> Option<Landing> {
        if !self.body.contains(x, y) {
            return None;
        }
        let y = y - self.body.y + scroll;
        let row = |r: &Rect| y >= r.y && y < r.y + r.h;
        let tiles = &self.entries[..count.min(self.entries.len())];
        let first = tiles.iter().position(row)?;
        let on = |r: &Rect| row(r) && (x - r.x - r.w / 2.0).abs() <= icon / 2.0;
        if let Some(k) = tiles.iter().position(on).filter(|_| onto) {
            return Some(Landing::Onto(k));
        }
        let along = tiles.iter().filter(|r| row(r));
        let before = along.filter(|r| x > r.x + r.w / 2.0).count();
        Some(Landing::Before(first + before))
    }

    /// The rows of entries that show at once, at least one: how far Page Up
    /// and Page Down go.
    pub fn rows_shown(&self) -> i32 {
        let step = self.entries.last().map_or(1.0, |r| r.h.max(1.0));
        ((self.body.h / step) as i32).max(1)
    }
}

/// The least size the menu can have with `pages`, at its side or along its
/// top.
pub fn least(form: Form, pages: usize) -> (u32, u32) {
    if pages == 0 {
        return LEAST;
    }
    if form.chips() {
        return (LEAST.0, LEAST.1 + CHIP as u32);
    }
    let side = pages_height(pages);
    let high = (SIDE + SEARCH + UNDER_SEARCH + side + FOOT).ceil() as u32;
    (
        (SIDE + PAGE_WIDTH + PAGE_GAP + 3.0 * TILE_LEAST + SIDE).ceil() as u32,
        high.max(LEAST.1),
    )
}

fn pages_height(pages: usize) -> f32 {
    pages as f32 * PAGE_STEP + if pages > 2 { PAGE_RULE } else { 0.0 }
}

/// How tall the menu is to show every one of `view`'s apps without
/// scrolling, for a machine with few.
pub fn whole_height(view: &View, tokens: &Tokens) -> u32 {
    let l = layout(view, tokens);
    (l.body.y + l.content + UNDER_SEARCH + FOOT).ceil() as u32
}

/// How wide each page's chip is.
pub fn chips(tokens: &Tokens, text: &mut Text) -> Vec<(Page, f32)> {
    let groups = Group::ALL.into_iter().map(Page::Group);
    let size = letters(tokens);
    [Page::Favourites, Page::All, Page::Recent]
        .into_iter()
        .chain(groups)
        .map(|page| {
            // As wide as its boldest, so choosing it moves nothing.
            let words = text.line_in(page.title(), size, Face::SEMIBOLD).width;
            (page, words.ceil() + 2.0 * CHIP_INSET)
        })
        .collect()
}

/// The chips `widths` wide, line by line in `across` from the top `y`, each
/// line in the middle when `middle`; and where the last ends.
fn chip_places(widths: &[f32], left: f32, across: f32, y: f32, middle: bool) -> (Vec<Rect>, f32) {
    let gaps = CHIP_GAP * widths.len().saturating_sub(1) as f32;
    let over = widths.iter().sum::<f32>() + gaps - across;
    let less = (over / widths.len().max(1) as f32).max(0.0).ceil();
    let less = if less <= CHIP_LESS { less } else { 0.0 };
    let filled = |across: f32| {
        let mut lines: Vec<(f32, Vec<f32>)> = Vec::new();
        for wide in widths.iter().map(|wide| wide - less) {
            match lines.last_mut() {
                Some((taken, line)) if *taken + CHIP_GAP + wide <= across => {
                    *taken += CHIP_GAP + wide;
                    line.push(wide);
                }
                _ => lines.push((wide, vec![wide])),
            }
        }
        lines
    };
    let mut lines = filled(across);
    if middle {
        // In the middle, lines of about one length: none holds one chip
        // alone while the others are full.
        let mut less = across - CHIP_INSET;
        while lines.len() > 1 && less > across / 2.0 {
            let shorter = filled(less);
            if shorter.len() > lines.len() {
                break;
            }
            (lines, less) = (shorter, less - CHIP_INSET);
        }
    }
    let (mut places, mut y) = (Vec::new(), y);
    for (taken, line) in lines {
        let mut x = left + if middle { (across - taken) / 2.0 } else { 0.0 };
        for wide in line {
            places.push(Rect::new(x, y, wide, CHIP));
            x += wide + CHIP_GAP;
        }
        y += CHIP + CHIP_GAP;
    }
    (places, y - CHIP_GAP)
}

/// How large the search bar is in `room`: its line alone until something is
/// typed, then as tall as what it found.
pub fn bar_size(view: &View, room: (u32, u32), tokens: &Tokens) -> (u32, u32) {
    let width = BAR_WIDTH.min(room.0);
    let mut high = BAR_LINE;
    if !view.query.trim().is_empty() {
        let size = (width, room.1);
        let l = layout(
            &View {
                size,
                ..view.clone()
            },
            tokens,
        );
        high = (l.body.y + l.content.max(BAR_NONE) + BAR_SIDE).min(BAR_MOST);
    }
    (width, (high.ceil() as u32).min(room.1))
}

/// How large the card of a folder on the panel is in `room`.
pub fn folder_size(folder: &OpenFolder, room: (u32, u32), tokens: &Tokens) -> (u32, u32) {
    let room = Rect::new(0.0, 0.0, room.0 as f32, room.1 as f32);
    let grid = Grid::of(Form::Folder, false, tokens);
    let card = folder_place(folder, (0.0, 0.0), room, grid).card;
    (card.w as u32, card.h as u32)
}

/// Where everything of `view` lies.
pub fn layout(view: &View, tokens: &Tokens) -> Layout {
    let (w, h) = (view.size.0 as f32, view.size.1 as f32);
    let grid = Grid::of(view.form, view.roomy, tokens);
    if view.form == Form::Folder {
        let (none, all) = (Rect::new(0.0, 0.0, 0.0, 0.0), Rect::new(0.0, 0.0, w, h));
        let place = |folder| folder_place(folder, (w / 2.0, h / 2.0), all, grid);
        return Layout {
            search: none,
            pages: Vec::new(),
            page_rule: None,
            body: none,
            grid,
            heads: Vec::new(),
            lately: None,
            entries: Vec::new(),
            content: 0.0,
            under: None,
            foot: None,
            folder: view.folder.as_ref().map(place),
        };
    }
    let bar = view.form == Form::Bar;
    let side = view.form.side();
    let search = if bar {
        Rect::new(0.0, 0.0, w, BAR_LINE)
    } else if view.form == Form::Large {
        let most = if view.roomy {
            LARGE_SEARCH_ROOMY
        } else {
            LARGE_SEARCH
        };
        let wide = (w - 2.0 * side).min(most);
        Rect::new(((w - wide) / 2.0).round(), SIDE, wide, SEARCH)
    } else {
        Rect::new(SIDE, SIDE, w - 2.0 * SIDE, SEARCH)
    };
    let mut top = search.y + search.h + UNDER_SEARCH;
    let foot = h - if bar { BAR_SIDE } else { FOOT };
    let mut pages = Vec::new();
    let mut page_rule = None;
    let mut y = top;
    if view.form.chips() && !view.pages.is_empty() {
        let across = w - 2.0 * side - 6.0;
        let middle = view.form == Form::Large;
        let end;
        (pages, end) = chip_places(&view.page_widths, side + 3.0, across, top, middle);
        top = end + UNDER_CHIPS;
    }
    let at_side = if view.form.chips() {
        0
    } else {
        view.pages.len()
    };
    // A rule stands between the menu's own pages and the groups.
    let is_group = |page: &Page| matches!(page, Page::Group(_));
    let groups = view.pages.iter().position(is_group);
    for i in 0..at_side {
        if Some(i) == groups {
            page_rule = Some(Rect::new(
                SIDE + 12.0,
                y + (PAGE_RULE - 1.0) / 2.0,
                PAGE_WIDTH - 24.0,
                1.0,
            ));
            y += PAGE_RULE;
        }
        pages.push(Rect::new(SIDE, y, PAGE_WIDTH, PAGE));
        y += PAGE_STEP;
    }
    let left = if at_side == 0 {
        side
    } else {
        SIDE + PAGE_WIDTH + PAGE_GAP
    };
    // What a large menu finds is a column in its middle: a line across it all
    // would be too long to read.
    let found = (view.sections.iter()).any(|s| !matches!(s.shape, Shape::Tiles | Shape::Pairs));
    let (left, right) = if bar {
        (BAR_SIDE, BAR_SIDE)
    } else if view.form == Form::Large && found {
        let column = ((w - LARGE_FOUND) / 2.0).max(side).round();
        (column, column)
    } else {
        (left, side)
    };
    let body = Rect::new(left, top, w - left - right, (foot - top).max(0.0));
    let mut heads = Vec::new();
    let mut lately = None;
    let mut entries = Vec::new();
    let mut y = 0.0;
    for (i, section) in view.sections.iter().enumerate() {
        if section.entries.is_empty() {
            continue;
        }
        if i > 0 && y > 0.0 {
            y += HEAD_GAP;
        }
        if let Some(title) = section.title {
            heads.push((
                Rect::new(body.x + HEAD_INSET, y, body.w - 2.0 * HEAD_INSET, HEAD),
                title,
            ));
            if section.shape == Shape::Pairs && view.page == Page::Favourites {
                let x = body.right() - HEAD_INSET - LATELY;
                lately = Some(Rect::new(x, y, LATELY, HEAD));
            }
            y += HEAD;
        }
        match section.shape {
            Shape::Tiles => {
                let across = (body.w / grid.least).floor().max(1.0) as usize;
                let wide = body.w / across as f32;
                let tile = grid.tile;
                for k in 0..section.entries.len() {
                    let (column, row) = (k % across, k / across);
                    entries.push(Rect::new(
                        body.x + column as f32 * wide,
                        y + row as f32 * tile,
                        wide,
                        tile,
                    ));
                }
                y += section.entries.len().div_ceil(across) as f32 * tile;
            }
            Shape::Pairs => {
                let across = if body.w >= PAIR { 2 } else { 1 };
                let wide = body.w / across as f32;
                for k in 0..section.entries.len() {
                    let (column, row) = (k % across, k / across);
                    let x = body.x + column as f32 * wide;
                    entries.push(Rect::new(x, y + row as f32 * RESULT, wide, RESULT));
                }
                y += section.entries.len().div_ceil(across) as f32 * RESULT;
            }
            shape => {
                let high = match shape {
                    Shape::Best => BEST,
                    Shape::Sum => SUM,
                    _ => RESULT,
                };
                for _ in &section.entries {
                    entries.push(Rect::new(body.x, y, body.w, high));
                    y += high;
                }
            }
        }
    }
    let button = |n: f32| {
        Rect::new(
            w - side - BUTTON - n * (BUTTON + BUTTON_GAP),
            foot + BUTTON_TOP,
            BUTTON,
            BUTTON,
        )
    };
    let person = PERSON_LEFT + view.person.1 + PERSON_RIGHT;
    let folder = view.folder.as_ref().and_then(|folder| {
        let tile = entries.get(folder.entry)?;
        let over = (
            tile.x + tile.w / 2.0,
            tile.middle() - 14.0 + body.y - view.scroll,
        );
        let within = Rect::new(
            w * FOLDER_SIDE,
            search.y + search.h + FOLDER_EDGE,
            w - 2.0 * w * FOLDER_SIDE,
            foot - search.y - search.h - 2.0 * FOLDER_EDGE,
        );
        let grid = Grid::of(Form::Folder, view.roomy, tokens);
        Some(folder_place(folder, over, within, grid))
    });
    Layout {
        folder,
        search,
        pages,
        page_rule,
        body,
        grid,
        heads,
        lately,
        entries,
        content: y,
        under: (bar && h > BAR_LINE).then(|| Rect::new(24.0, BAR_LINE, w - 48.0, 1.0)),
        foot: (!bar).then(|| Foot {
            rule: Rect::new(side + 6.0, foot, w - 2.0 * (side + 6.0), 1.0),
            person: Rect::new(side, foot + BUTTON_TOP, person, BUTTON),
            lock: button(if view.settings { 2.0 } else { 1.0 }),
            settings: view.settings.then(|| button(1.0)),
            power: button(0.0),
        }),
    }
}

/// Where `folder` opens: from the middle of its tile down, inside `within`,
/// three apps across, wider only when they would not all fit so.
fn folder_place(folder: &OpenFolder, over: (f32, f32), within: Rect, grid: Grid) -> FolderPlace {
    let count = folder.apps.len().max(1);
    let Grid { tile, least, .. } = grid;
    let top = FOLDER_PAD + FOLDER_NAME + FOLDER_GAP;
    let most = (((within.h - top - FOLDER_PAD) / tile) as usize).max(1);
    let widest = (((within.w - 2.0 * FOLDER_PAD) / least) as usize).max(1);
    let mut across = FOLDER_ACROSS.min(widest);
    while across < widest && count.div_ceil(across) > most {
        across += 1;
    }
    let all = count.div_ceil(across);
    let rows = all.min(most);
    let w = across as f32 * least + 2.0 * FOLDER_PAD;
    let h = top + rows as f32 * tile + FOLDER_PAD;
    let fit = |middle: f32, size: f32, from: f32, room: f32| {
        let last = (from + room - size).max(from);
        (middle - size / 2.0).clamp(from, last).round()
    };
    let card = Rect::new(
        fit(over.0, w, within.x, within.w),
        fit(over.1 + h / 2.0, h, within.y, within.h),
        w,
        h,
    );
    let name = (w - 2.0 * FOLDER_PAD).min(FOLDER_NAME_WIDE);
    let far = (all - rows) as f32 * tile;
    let skip = (folder.scroll.clamp(0.0, far) / tile).round() as usize;
    let tiles = (0..folder.apps.len()).map(|k| {
        let row = (k / across).checked_sub(skip).filter(|row| *row < rows)?;
        Some(Rect::new(
            card.x + FOLDER_PAD + (k % across) as f32 * least,
            card.y + top + row as f32 * tile,
            least,
            tile,
        ))
    });
    FolderPlace {
        tiles: tiles.collect(),
        name: Rect::new(
            card.x + (w - name) / 2.0,
            card.y + FOLDER_PAD,
            name,
            FOLDER_NAME,
        ),
        card,
        across,
        rows,
        most: far,
    }
}

/// The person's pill: the disc's inset and size, and where the name starts
/// and how much room follows it.
const DISC_INSET: f32 = 3.0;
const DISC: f32 = 30.0;
const PERSON_LEFT: f32 = DISC_INSET + DISC + 10.0;
const PERSON_RIGHT: f32 = 14.0;
/// The most room a person's name takes.
pub const PERSON_MOST: f32 = 150.0;

/// The letters' sizes from the panel's text (13 px in the release): the
/// search line's, a page's and result's, and a tile's name's.
fn search_letters(tokens: &Tokens) -> f32 {
    tokens.panel_text_size as f32 + 1.0
}
fn letters(tokens: &Tokens) -> f32 {
    tokens.panel_text_size as f32
}
fn small_letters(tokens: &Tokens) -> f32 {
    tokens.panel_text_size as f32 - 1.0
}

/// `name` as the foot draws it, at most [`PERSON_MOST`] wide, and its width
/// in logical pixels.
pub fn person(name: &str, tokens: &Tokens, text: &mut Text) -> (String, f32) {
    let line = text.fit_in(name, letters(tokens), PERSON_MOST, Face::SEMIBOLD);
    (line.text().to_string(), line.width.ceil())
}

/// Which edges a press at `x`, `y` takes hold of (M8.110), to resize the
/// menu: -1 the left, 1 the right, 0 neither, and whether the edge away
/// from its panel; near a corner both. `free` says which of the left and
/// the right edge have room to go, `up` whether the free edge is the top.
pub fn grip(
    (w, h): (u32, u32),
    x: f32,
    y: f32,
    free: (bool, bool),
    up: bool,
) -> Option<(i32, bool)> {
    let (w, h) = (w as f32, h as f32);
    let away = if up { y } else { h - y };
    for (open, side, way) in [(free.0, x, -1), (free.1, w - x, 1)] {
        if !open {
            continue;
        }
        // The card's own corner is round, so nothing else lies there.
        if side + away < CORNER {
            return Some((way, true));
        }
        if side < GRIP {
            return Some((way, false));
        }
    }
    (away < GRIP).then_some((0, true))
}

/// The card the menu is drawn on: the whole of it, in the control centre's
/// corners, or the search bar's, whose line alone is a pill.
pub fn card(form: Form, size: (u32, u32), tokens: &Tokens) -> Card {
    let radius = tokens.radius_quick as f32;
    Card {
        rect: Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32),
        radius: match form {
            Form::Classic | Form::Centred | Form::Large => radius,
            Form::Bar => radius.min(BAR_LINE / 2.0),
            Form::Folder => tokens.radius_centre as f32,
        },
    }
}

/// What the empty search line says it finds.
fn finds(settings: bool) -> &'static str {
    if settings {
        tr("Search apps, files and settings")
    } else {
        tr("Search apps and files")
    }
}

/// What a screen reader reads of the menu, in the keyboard's order: the
/// search line with what was typed, the pages, the apps or results, then
/// the foot.
pub fn nodes(view: &View, tokens: &Tokens) -> (Vec<Item>, Option<usize>) {
    let l = layout(view, tokens);
    let item = |role, label: String, r: Rect| Item {
        role,
        label,
        bounds: accesskit::Rect::new(r.x.into(), r.y.into(), r.right().into(), (r.y + r.h).into()),
        children: Vec::new(),
        toggled: None,
        value: None,
        value_text: None,
        disabled: false,
    };
    let mut items = vec![(
        Part::Search,
        Item {
            value_text: Some(view.query.clone()),
            ..item(
                Role::SearchInput,
                finds(view.settings).to_string(),
                l.search,
            )
        },
    )];
    if let (Some(folder), Some(place)) = (&view.folder, &l.folder) {
        // While a folder is open nothing under it can be reached.
        if view.form == Form::Folder {
            items.clear();
        }
        let name = match &folder.field {
            Some(field) => Item {
                value_text: Some(field.text.clone()),
                ..item(Role::TextInput, tr("Folder name").to_string(), place.name)
            },
            None => item(Role::Button, folder.name.clone(), place.name),
        };
        items.push((Part::FolderName, name));
        for (k, (app, r)) in folder.apps.iter().zip(&place.tiles).enumerate() {
            // One scrolled out is read where the card ends.
            let r = r.unwrap_or(Rect::new(place.card.x, place.card.y, 0.0, 0.0));
            items.push((Part::Inside(k), item(Role::ListItem, app.read(), r)));
        }
        let focus = items.iter().position(|(part, _)| *part == view.focus);
        return (items.into_iter().map(|(_, item)| item).collect(), focus);
    }
    for (i, (page, r)) in view.pages.iter().zip(&l.pages).enumerate() {
        items.push((
            Part::Page(i),
            Item {
                toggled: Some(*page == view.page),
                ..item(Role::Button, page.title().to_string(), *r)
            },
        ));
    }
    for n in 0..view.entries() {
        let (Some(entry), Some(r)) = (view.entry(n), l.shown(n, view.scroll)) else {
            break;
        };
        let node = match entry.picture {
            Picture::Switch(_, on) => Item {
                toggled: Some(on),
                ..item(Role::Switch, entry.read(), r)
            },
            _ => item(Role::ListItem, entry.read(), r),
        };
        items.push((Part::Entry(n), node));
    }
    for (part, r) in l.foot() {
        let label = match part {
            Part::Person => view.person.0.clone(),
            part => tip(part).to_string(),
        };
        items.push((part, item(Role::Button, label, r)));
    }
    let focus = items.iter().position(|(part, _)| *part == view.focus);
    (items.into_iter().map(|(_, item)| item).collect(), focus)
}

/// The words of a round button at the foot.
fn tip(part: Part) -> &'static str {
    match part {
        Part::Lock => tr("Lock"),
        Part::Settings => tr("Settings"),
        Part::Power => tr("Power"),
        _ => "",
    }
}

/// Where the menu and its parts lie, for the log line CI reads: the card,
/// the pages by name, the apps that show by name, and the foot.
pub fn places(view: &View, tokens: &Tokens) -> String {
    let l = layout(view, tokens);
    let at = |r: Rect| {
        format!(
            "{}+{}+{}x{}",
            r.x.round(),
            r.y.round(),
            r.w.round(),
            r.h.round()
        )
    };
    let mut out = vec![format!("card {}x{}", view.size.0, view.size.1)];
    if view.form != Form::Folder {
        out.push(format!("search {}", at(l.search)));
    }
    for (page, r) in view.pages.iter().zip(&l.pages) {
        out.push(format!("page {} {}", page.name(), at(*r)));
    }
    for n in 0..view.entries() {
        if let (Some(entry), Some(r)) = (view.entry(n), l.shown(n, view.scroll)) {
            if r.y < l.body.y + l.body.h {
                out.push(format!("app {} {}", entry.name, at(r)));
            }
        }
    }
    if let (Some(folder), Some(place)) = (&view.folder, &l.folder) {
        out.push(format!("folder {} {}", folder.name, at(place.name)));
        for (app, r) in folder.apps.iter().zip(&place.tiles) {
            out.extend(r.map(|r| format!("inside {} {}", app.name, at(r))));
        }
    }
    for (part, r) in l.foot() {
        let name = match part {
            Part::Person => "person",
            Part::Lock => "lock",
            Part::Settings => "settings",
            _ => "power",
        };
        out.push(format!("{name} {}", at(r)));
    }
    out.join(", ")
}

/// Draws `view` at scale `s` into `pixmap`, its size times `s`. Without
/// `text` no words are drawn, without `icons` no app's icon.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    mut text: Option<&mut Text>,
    mut icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    let l = layout(view, tokens);
    popup::cards(pixmap, tokens, s, &[card(view.form, view.size, tokens)]);
    let alone = view.form == Form::Folder;
    if !alone {
        search(pixmap, view, &l, tokens, text.as_deref_mut(), s);
    }
    pages(pixmap, view, &l, tokens, text.as_deref_mut(), s);
    body(
        pixmap,
        view,
        &l,
        tokens,
        text.as_deref_mut(),
        icons.as_deref_mut(),
        s,
    );
    if let Some(rule) = l.under {
        let (x, y, w, _) = rule.device(s);
        fill(pixmap, x, y, w, hairline(s), 0.0, tokens.line);
    }
    if let Some(place) = &l.foot {
        foot(pixmap, view, place, tokens, text.as_deref_mut(), s);
    }
    if let (Some(folder), Some(place)) = (&view.folder, &l.folder) {
        let icons = icons.as_deref_mut();
        open_folder(
            pixmap,
            view,
            folder,
            (place, l.grid),
            tokens,
            text,
            icons,
            s,
        );
    }
    let drag = view.drag.as_ref().filter(|drag| !drag.carried);
    if let (Some(drag), Some(icons)) = (drag, icons) {
        lifted(pixmap, drag, l.grid.icon, tokens, icons, s);
    }
}

fn hairline(s: f32) -> f32 {
    (0.5 * s).max(1.0)
}

/// A raised pill, edged with a hairline, as the control centre's tiles.
fn pill(pixmap: &mut Pixmap, r: Rect, radius: f32, tokens: &Tokens, s: f32) {
    let (x, y, w, h) = r.device(s);
    fill(pixmap, x, y, w, h, radius * s, raised(tokens));
    outline(pixmap, (x, y, w, h), radius * s, hairline(s), tokens.line);
}

/// Text in the middle of `r` up and down, from `x`; its width, device
/// pixels.
#[allow(clippy::too_many_arguments)]
fn words(
    pixmap: &mut Pixmap,
    text: &mut Text,
    label: &str,
    size: f32,
    face: Face,
    x: f32,
    r: Rect,
    room: f32,
    ink: Colour,
    s: f32,
) -> f32 {
    let size = size * s;
    let mut line = text.fit_in(label, size, room * s, face);
    let y = popup::middle(r.y, r.h, size, s);
    text.draw(pixmap, &mut line, (x * s).round(), y.round(), ink);
    line.width
}

fn search(
    pixmap: &mut Pixmap,
    view: &View,
    l: &Layout,
    tokens: &Tokens,
    text: Option<&mut Text>,
    s: f32,
) {
    let r = l.search;
    let bar = view.form == Form::Bar;
    // The glass's place and size, where the words start and how large they
    // are, and how wide the mark of the next letter is.
    let (inset, glass, start, size, mark) = if bar {
        (24.0, 23.0, 62.0, search_letters(tokens) + 6.0, 2.0)
    } else {
        pill(pixmap, r, r.h / 2.0, tokens, s);
        (17.0, 18.0, 47.0, search_letters(tokens), 1.5)
    };
    let place = Rect::new(r.x + inset, r.y, glass, r.h);
    icon_in(pixmap, "search", glass, place, s, dim(tokens));
    let left = r.x + start;
    let mut end = left * s;
    if let Some(text) = text {
        let mut room = r.right() - inset - 3.0 - left;
        if view.query.is_empty() {
            if bar && !view.keys.is_empty() {
                room -= keys(pixmap, text, &view.keys, r.right() - inset, r, tokens, s);
            }
            let hint = mix(tokens.panel_text, tokens.panel, 0.45);
            words(
                pixmap,
                text,
                finds(view.settings),
                size,
                Face::REGULAR,
                left + 8.0,
                r,
                room,
                hint,
                s,
            );
        } else {
            // A long search shows its end, where the letters come.
            let mut shown = view.query.as_str();
            while text.line(shown, size * s).width > room * s {
                let mut rest = shown.chars();
                rest.next();
                shown = rest.as_str();
            }
            end += words(
                pixmap,
                text,
                shown,
                size,
                Face::REGULAR,
                left,
                r,
                room,
                tokens.panel_text,
                s,
            ) + s;
        }
    }
    // Where the next letter goes.
    let high = (size + 5.0) * s;
    let y = (r.middle() * s - high / 2.0).round();
    let wide = (mark * s).round().max(1.0);
    fill(pixmap, end.round(), y, wide, high, 0.0, tokens.accent);
}

/// The keys that open the search bar, in a pill that ends at `right`; the
/// room it takes, logical pixels.
fn keys(
    pixmap: &mut Pixmap,
    text: &mut Text,
    keys: &str,
    right: f32,
    line: Rect,
    tokens: &Tokens,
    s: f32,
) -> f32 {
    let size = small_letters(tokens);
    let wide = text.line_in(keys, size * s, Face::REGULAR).width / s + 20.0;
    let r = Rect::new(right - wide, line.middle() - 12.0, wide, 24.0);
    let (x, y, w, h) = r.device(s);
    fill(pixmap, x, y, w, h, h / 2.0, veil(tokens, 0.085));
    let ink = dim(tokens);
    let left = r.x + 10.0;
    words(
        pixmap,
        text,
        keys,
        size,
        Face::REGULAR,
        left,
        r,
        wide,
        ink,
        s,
    );
    wide + 12.0
}

/// Page `i` as a chip, `on` in the accent, else raised on the card as the
/// search line is.
fn chip(
    pixmap: &mut Pixmap,
    view: &View,
    (i, page): (usize, Page),
    r: Rect,
    tokens: &Tokens,
    text: Option<&mut Text>,
    s: f32,
) {
    let (x, y, w, h) = r.device(s);
    let (ink, face) = if page == view.page {
        fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
        (tokens.accent_text, Face::SEMIBOLD)
    } else {
        pill(pixmap, r, r.h / 2.0, tokens, s);
        if view.hover == Some(Part::Page(i)) {
            fill(pixmap, x, y, w, h, h / 2.0, veil(tokens, 0.05));
        }
        (tokens.panel_text, Face::MEDIUM)
    };
    if let Some(text) = text {
        let size = letters(tokens);
        let wide = text.line_in(page.title(), size * s, face).width / s;
        let left = r.x + ((r.w - wide) / 2.0).max(4.0);
        let room = r.right() - left;
        words(
            pixmap,
            text,
            page.title(),
            size,
            face,
            left,
            r,
            room,
            ink,
            s,
        );
    }
    if view.focus == Part::Page(i) {
        focus_ring(pixmap, r, r.h / 2.0, s, tokens);
    }
}

fn pages(
    pixmap: &mut Pixmap,
    view: &View,
    l: &Layout,
    tokens: &Tokens,
    mut text: Option<&mut Text>,
    s: f32,
) {
    if let Some(rule) = l.page_rule {
        let (x, y, w, _) = rule.device(s);
        fill(pixmap, x, y, w, hairline(s), 0.0, tokens.line);
    }
    for (i, (page, r)) in view.pages.iter().zip(&l.pages).enumerate() {
        let on = *page == view.page;
        if view.form.chips() {
            chip(pixmap, view, (i, *page), *r, tokens, text.as_deref_mut(), s);
            continue;
        }
        let (x, y, w, h) = r.device(s);
        if on {
            fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
        } else if view.hover == Some(Part::Page(i)) {
            fill(pixmap, x, y, w, h, h / 2.0, veil(tokens, 0.05));
        }
        let (ink, face) = if on {
            (tokens.accent_text, Face::SEMIBOLD)
        } else {
            (dim(tokens), Face::MEDIUM)
        };
        let icon = Rect::new(r.x + 12.0, r.y, 17.0, r.h);
        icon_in(pixmap, page.icon(), 17.0, icon, s, ink);
        if let Some(text) = text.as_deref_mut() {
            let left = r.x + 39.0;
            words(
                pixmap,
                text,
                page.title(),
                letters(tokens),
                face,
                left,
                *r,
                r.right() - 6.0 - left,
                ink,
                s,
            );
        }
        if view.focus == Part::Page(i) {
            focus_ring(pixmap, *r, r.h / 2.0, s, tokens);
        }
    }
}

/// The apps or the results: drawn on a picture of their own as big as the
/// part they show in, so what is scrolled out is cut there, faded where
/// more follows, and laid on the card.
fn body(
    pixmap: &mut Pixmap,
    view: &View,
    l: &Layout,
    tokens: &Tokens,
    mut text: Option<&mut Text>,
    mut icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    let (bx, by, bw, bh) = l.body.device(s);
    let Some(mut page) = Pixmap::new(bw as u32, bh as u32) else {
        return;
    };
    let place = |r: &Rect| Rect::new(r.x - l.body.x, r.y - view.scroll, r.w, r.h);
    let shows = |r: &Rect| r.y < l.body.h && r.y + r.h > 0.0;
    for (r, title) in &l.heads {
        let r = place(r);
        if let (true, Some(text)) = (shows(&r), text.as_deref_mut()) {
            words(
                &mut page,
                text,
                title,
                small_letters(tokens),
                Face::SEMIBOLD,
                r.x,
                // A little higher than its middle: the tiles have room
                // over their icons.
                Rect::new(r.x, r.y - 2.0, r.w, r.h),
                r.w,
                dim(tokens),
                s,
            );
        }
    }
    if let (Some(r), Some(text)) = (l.lately.as_ref().map(place), text.as_deref_mut()) {
        let ink = if view.hover == Some(Part::Lately) {
            tokens.panel_text
        } else {
            mix(tokens.panel_text, tokens.panel, 0.45)
        };
        let size = small_letters(tokens) * s;
        let room = (r.w - LATELY_ARROW) * s;
        let mut line = text.fit_in(tr("Show all"), size, room, Face::MEDIUM);
        let end = r.right() - LATELY_ARROW;
        let y = popup::middle(r.y - 2.0, r.h, size, s).round();
        let x = (end * s - line.width).round();
        text.draw(&mut page, &mut line, x, y, ink);
        let arrow = Rect::new(end + 3.0, r.y - 2.0, LATELY_ARROW - 3.0, r.h);
        icon_in(
            &mut page,
            "chevron-right",
            LATELY_ARROW - 3.0,
            arrow,
            s,
            ink,
        );
    }
    let mut n = 0;
    for section in &view.sections {
        for entry in &section.entries {
            let at = n;
            n += 1;
            let Some(r) = l.entries.get(at).map(place) else {
                continue;
            };
            if !shows(&r) {
                continue;
            }
            let look = Mark {
                icon: l.grid.icon,
                shade: !view.flat,
                chosen: view.focus == Part::Entry(at),
                gone: view.lifted(Part::Entry(at)),
            };
            let (text, icons) = (text.as_deref_mut(), icons.as_deref_mut());
            match section.shape {
                Shape::Tiles => tile(&mut page, entry, r, look, tokens, text, icons, s),
                shape => result(&mut page, entry, shape, r, look, tokens, text, icons, s),
            }
        }
    }
    let landing = view.drag.as_ref().and_then(|d| d.to);
    if let Some(Landing::Onto(to)) = landing {
        if let Some(r) = l.entries.get(to).map(place) {
            joins(&mut page, r, l.grid.icon, tokens, s);
        }
    }
    let landing = match landing {
        Some(Landing::Before(to)) => Some(to),
        _ => None,
    };
    // After the last of them it stands at that one's end.
    let last = view.sections.first().map_or(0, |s| s.entries.len()).max(1) - 1;
    if let Some((to, r)) = landing.and_then(|to| Some((to, place(l.entries.get(to.min(last))?)))) {
        before(&mut page, (r, l.grid.icon), to > last, tokens, s);
    }
    if view.entries() == 0 {
        if let Some(text) = text {
            let size = letters(tokens) * s;
            let mut line = text.fit(tr("Nothing matches"), size, bw);
            let x = ((bw - line.width) / 2.0).round();
            text.draw(&mut page, &mut line, x, (bh * 0.4).round(), dim(tokens));
        }
    }
    let most = l.most();
    fade(
        &mut page,
        (FADE * s) as usize,
        view.scroll > 0.5,
        view.scroll < most - 0.5,
    );
    if most > 0.0 {
        let high = (l.body.h / l.content * l.body.h).max(24.0);
        let y = view.scroll / most * (l.body.h - high - 8.0) + 4.0;
        // Between the apps and the card's edge.
        let gap = (view.size.0 as f32 - l.body.right() - SCROLL_BAR) / 2.0;
        let bar = Rect::new(
            l.body.right() + gap.min(8.0),
            l.body.y + y,
            SCROLL_BAR,
            high,
        );
        let (x, y, w, h) = bar.device(s);
        fill(pixmap, x, y, w, h, w / 2.0, veil(tokens, 0.18));
    }
    pixmap.draw_pixmap(
        bx as i32,
        by as i32,
        page.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
}

/// How an entry is drawn now: chosen, and lifted off its place by a drag.
#[derive(Clone, Copy)]
struct Mark {
    /// How large its icon is as a tile.
    icon: f32,
    /// Whether its icon has a shadow of its own.
    shade: bool,
    chosen: bool,
    gone: bool,
}

/// Fades the first and the last `rows` rows of `page` out towards its edge.
fn fade(page: &mut Pixmap, rows: usize, top: bool, bottom: bool) {
    let (w, h) = (page.width() as usize, page.height() as usize);
    let rows = rows.min(h);
    let data = page.data_mut();
    for k in 0..rows {
        let part = (k * 255 / rows.max(1)) as u32;
        for (yes, row) in [(top, k), (bottom, h - 1 - k)] {
            if yes {
                for c in &mut data[row * w * 4..(row + 1) * w * 4] {
                    *c = (u32::from(*c) * part / 255) as u8;
                }
            }
        }
    }
}

/// An app's icon `side` logical pixels square at `x`, `y`, or the shell's
/// generic one, or a glyph of the shell's own on a raised disc.
#[allow(clippy::too_many_arguments)]
pub fn picture(
    pixmap: &mut Pixmap,
    what: &Picture,
    (x, y): (f32, f32),
    side: f32,
    tokens: &Tokens,
    icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    let r = Rect::new(x, y, side, side);
    match what {
        Picture::Switch(name, true) => {
            let (x, y, w, h) = r.device(s);
            fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
            icon_in(pixmap, name, side * 0.55, r, s, tokens.accent_text);
        }
        Picture::Shell(name) | Picture::Setting(name) | Picture::Switch(name, false) => {
            pill(pixmap, r, side / 2.0, tokens, s);
            icon_in(pixmap, name, side * 0.55, r, s, tokens.panel_text);
        }
        Picture::App(name) | Picture::ToGet(name) => {
            let px = (side * s).round();
            match icons.and_then(|icons| icons.apps.get(name, px as u32)) {
                Some(found) => pixmap.draw_pixmap(
                    (x * s).round() as i32,
                    (y * s).round() as i32,
                    found.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                ),
                None => icon_in(pixmap, "app-generic", side, r, s, dim(tokens)),
            }
        }
        Picture::Folder(apps) => {
            let corner = side * FOLDER_CORNER;
            pill(pixmap, r, corner, tokens, s);
            let (small, gap) = (side * FOLDER_ICON, side * FOLDER_ICON_GAP);
            let inset = (side - 2.0 * small - gap) / 2.0;
            let mut icons = icons;
            for (k, app) in apps.iter().take(4).enumerate() {
                let along = |n: usize| inset + n as f32 * (small + gap);
                let at = (x + along(k % 2), y + along(k / 2));
                let app = Picture::App(app.clone());
                picture(pixmap, &app, at, small, tokens, icons.as_deref_mut(), s);
            }
        }
        Picture::File(name) => {
            let px = (side * s).round();
            let icons = icons.and_then(|icons| icons.files.as_deref_mut());
            match icons.and_then(|icons| icons.get(name, px as u32)) {
                Some(found) => pixmap.draw_pixmap(
                    (x * s).round() as i32,
                    (y * s).round() as i32,
                    found.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                ),
                None => icon_in(pixmap, "document", side * 0.7, r, s, dim(tokens)),
            }
        }
    }
}

/// Where the icon of the tile `r` starts, its name under it.
fn tile_top(r: Rect, icon: f32, tokens: &Tokens) -> f32 {
    let line = small_letters(tokens) * 1.25;
    r.y + (r.h - icon - NAME_GAP - line) / 2.0
}

/// The soft shadow under the icon `name`, a little lower than it.
fn shade(
    pixmap: &mut Pixmap,
    name: &str,
    (x, y): (f32, f32),
    side: f32,
    tokens: &Tokens,
    icons: &mut Icons,
    s: f32,
) {
    let room = (ICON_SHADE * s).round();
    let colour = Colour {
        a: tokens.shadow.a * 0.7,
        ..tokens.shadow
    };
    let px = (side * s).round() as u32;
    if let Some(shade) = icons.shade(name, px, room as u32, colour) {
        pixmap.draw_pixmap(
            ((x * s).round() - room) as i32,
            ((y + ICON_FALL) * s).round() as i32 - room as i32,
            shade.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
}

/// An app's tile: its icon over its name, lit when chosen, with the accent's
/// mark under it while a window of it is open.
#[allow(clippy::too_many_arguments)]
fn tile(
    pixmap: &mut Pixmap,
    entry: &Entry,
    r: Rect,
    look: Mark,
    tokens: &Tokens,
    text: Option<&mut Text>,
    icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    if look.gone {
        return;
    }
    if look.chosen {
        // A pixel of room between two tiles' lights.
        let (x, y, w, h) = Rect::new(r.x + 1.0, r.y, r.w - 2.0, r.h).device(s);
        let corner = (tokens.radius_app_tile as f32 * s).min(h / 2.0);
        fill(pixmap, x, y, w, h, corner, lit(tokens));
    }
    let side = look.icon;
    let size = small_letters(tokens);
    let line = size * 1.25;
    let top = tile_top(r, side, tokens);
    let x = r.x + (r.w - side) / 2.0;
    let mut icons = icons;
    if let (true, Picture::App(name), Some(icons)) =
        (look.shade, &entry.picture, icons.as_deref_mut())
    {
        shade(pixmap, name, (x, top), side, tokens, icons.apps, s);
    }
    picture(pixmap, &entry.picture, (x, top), side, tokens, icons, s);
    if let Some(text) = text {
        // A new app's dot stands before its name, the two in the middle.
        let dot = if entry.new { NEW + NEW_ROOM } else { 0.0 };
        let mut name = text.fit_in(&entry.name, size * s, (r.w - 10.0 - dot) * s, Face::MEDIUM);
        let left = r.x + (r.w - name.width / s - dot) / 2.0;
        let x = ((left + dot) * s).round();
        if entry.new {
            let middle = top + side + NAME_GAP + line / 2.0;
            let (x, y, w, h) = Rect::new(left, middle - NEW / 2.0, NEW, NEW).device(s);
            fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
        }
        let y = ((top + side + NAME_GAP) * s).round();
        text.draw(pixmap, &mut name, x, y, tokens.panel_text);
    }
    if entry.open {
        let mark = Rect::new(
            r.x + (r.w - MARK.0) / 2.0,
            r.y + r.h - 3.0 - MARK.1,
            MARK.0,
            MARK.1,
        );
        let (x, y, w, h) = mark.device(s);
        fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
    }
}

/// A result: the best one large on a raised card, the others as rows, each
/// with its icon, its name and what it is.
#[allow(clippy::too_many_arguments)]
fn result(
    pixmap: &mut Pixmap,
    entry: &Entry,
    shape: Shape,
    r: Rect,
    look: Mark,
    tokens: &Tokens,
    text: Option<&mut Text>,
    icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    let sum = shape == Shape::Sum;
    let best = sum || shape == Shape::Best;
    let corner = if best {
        tokens.radius_centre
    } else {
        tokens.radius_app_tile
    };
    let corner = (corner as f32).min(r.h / 2.0);
    if best {
        pill(pixmap, r, corner, tokens, s);
    }
    // The best one shows that it is chosen by its button; the shell's own
    // actions have none, as they open nothing.
    let button = match entry.picture {
        _ if !best => None,
        _ if sum => Some(tr("Copy")),
        Picture::App(_) | Picture::File(_) | Picture::Setting(_) => Some(tr("Open")),
        Picture::ToGet(_) => Some(tr("Get")),
        Picture::Shell(_) | Picture::Switch(..) | Picture::Folder(_) => None,
    };
    if look.chosen && button.is_none() {
        let (x, y, w, h) = r.device(s);
        fill(pixmap, x, y, w, h, corner * s, lit(tokens));
    }
    let (side, inset, size, face) = if best {
        (
            tokens.app_tile_icon as f32,
            16.0,
            letters(tokens) + 3.0,
            Face::SEMIBOLD,
        )
    } else {
        (RESULT_ICON, 10.0, letters(tokens), Face::MEDIUM)
    };
    if !sum {
        let y = r.y + (r.h - side) / 2.0;
        let at = (r.x + inset, y);
        picture(pixmap, &entry.picture, at, side, tokens, icons, s);
    }
    let Some(text) = text else {
        return;
    };
    let left = r.x + inset + side + 14.0;
    let mut right = r.right() - 16.0;
    if let (Some(open), true) = (button, look.chosen) {
        // What Return does, as the pill at the right end says.
        let small = small_letters(tokens);
        let wide = text.line_in(open, small * s, Face::SEMIBOLD).width / s + 28.0;
        let pill = Rect::new(right - wide, r.middle() - 15.0, wide, 30.0);
        let (x, y, w, h) = pill.device(s);
        fill(pixmap, x, y, w, h, h / 2.0, tokens.accent);
        words(
            pixmap,
            text,
            open,
            small,
            Face::SEMIBOLD,
            pill.x + 14.0,
            pill,
            wide,
            tokens.accent_text,
            s,
        );
        right = pill.x - 12.0;
    }
    if let Picture::Switch(_, on) = entry.picture {
        let track = Rect::new(
            right - SWITCH.0,
            r.middle() - SWITCH.1 / 2.0,
            SWITCH.0,
            SWITCH.1,
        );
        switch(pixmap, track, on, tokens, s);
        right = track.x - 12.0;
    }
    if sum {
        return answer(pixmap, text, entry, r, right, tokens, s);
    }
    let small = small_letters(tokens);
    let gap = 1.0;
    let block = size * 1.25 + gap + small * 1.25;
    let top = r.y + (r.h - block) / 2.0;
    let room = right - left;
    let mut name = text.fit_in(&entry.name, size * s, room * s, face);
    let x = (left * s).round();
    text.draw(pixmap, &mut name, x, (top * s).round(), tokens.panel_text);
    let mut about = text.fit(&entry.about, small * s, room * s);
    let y = ((top + size * 1.25 + gap) * s).round();
    text.draw(pixmap, &mut about, x, y, dim(tokens));
}

/// A switch, its knob at the end that says whether it is on.
fn switch(pixmap: &mut Pixmap, r: Rect, on: bool, tokens: &Tokens, s: f32) {
    let track = if on {
        tokens.accent
    } else {
        veil(tokens, 0.16)
    };
    let (x, y, w, h) = r.device(s);
    fill(pixmap, x, y, w, h, h / 2.0, track);
    let side = r.h - 6.0;
    let x = if on {
        r.right() - 3.0 - side
    } else {
        r.x + 3.0
    };
    let (x, y, w, h) = Rect::new(x, r.y + 3.0, side, side).device(s);
    let ink = if on {
        tokens.accent_text
    } else {
        popup::knob(tokens)
    };
    fill(pixmap, x, y, w, h, h / 2.0, ink);
}

/// A sum's answer in large light letters under what was asked, up to
/// `right`.
fn answer(
    pixmap: &mut Pixmap,
    text: &mut Text,
    entry: &Entry,
    r: Rect,
    right: f32,
    tokens: &Tokens,
    s: f32,
) {
    let (small, size) = (small_letters(tokens), 2.0 * letters(tokens) + 2.0);
    let left = r.x + 16.0;
    let x = (left * s).round();
    let room = (right - left) * s;
    let top = r.y + (r.h - small * 1.25 - size * 1.25) / 2.0;
    let mut asked = text.fit(&entry.about, small * s, room);
    text.draw(pixmap, &mut asked, x, (top * s).round(), dim(tokens));
    let light = Face {
        weight: 300,
        ..Face::REGULAR
    };
    let mut line = text.fit_in(&entry.name, size * s, room, light);
    let y = ((top + small * 1.25) * s).round();
    text.draw(pixmap, &mut line, x, y, tokens.panel_text);
}

/// The foot: its hairline, the person's pill, and Lock, Settings and Power
/// as the control centre draws them.
fn foot(
    pixmap: &mut Pixmap,
    view: &View,
    l: &Foot,
    tokens: &Tokens,
    text: Option<&mut Text>,
    s: f32,
) {
    let (x, y, w, _) = l.rule.device(s);
    fill(pixmap, x, y, w, hairline(s), 0.0, tokens.line);
    let r = l.person;
    let (x, y, w, h) = r.device(s);
    let back = if view.hover == Some(Part::Person) {
        0.085
    } else {
        0.05
    };
    fill(pixmap, x, y, w, h, h / 2.0, veil(tokens, back));
    let disc = Rect::new(r.x + DISC_INSET, r.y + DISC_INSET, DISC, DISC);
    let (dx, dy, dw, dh) = disc.device(s);
    let top = mix(tokens.accent, tokens.backdrop_text, 0.18);
    fill_vertical(pixmap, (dx, dy, dw, dh), dw / 2.0, top, tokens.accent);
    if let Some(text) = text {
        let name = &view.person.0;
        let initial: String = name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        let size = search_letters(tokens) * s;
        let mut line = text.line_in(&initial, size, Face::SEMIBOLD);
        let ix = (dx + (dw - line.width) / 2.0).round();
        let iy = popup::middle(disc.y, disc.h, size, s).round();
        text.draw(pixmap, &mut line, ix, iy, tokens.accent_text);
        words(
            pixmap,
            text,
            name,
            letters(tokens),
            Face::SEMIBOLD,
            r.x + PERSON_LEFT,
            r,
            view.person.1 + 1.0,
            tokens.panel_text,
            s,
        );
    }
    if view.focus == Part::Person {
        focus_ring(pixmap, r, r.h / 2.0, s, tokens);
    }
    for (part, place, glyph) in [
        (Part::Lock, Some(l.lock), "lock"),
        (Part::Settings, l.settings, "gear"),
        (Part::Power, Some(l.power), "power"),
    ] {
        if let Some(place) = place {
            let (hovered, focused) = (view.hover == Some(part), view.focus == part);
            quick::round_button(pixmap, tokens, s, place, glyph, hovered, focused);
        }
    }
}

/// The ring round the icon of the tile `r` that a dragged app would make a
/// folder with, or join.
fn joins(pixmap: &mut Pixmap, r: Rect, icon: f32, tokens: &Tokens, s: f32) {
    let top = tile_top(r, icon, tokens);
    let side = icon * 1.3;
    let less = (side - icon) / 2.0;
    let ring = Rect::new(r.x + (r.w - side) / 2.0, top - less, side, side);
    let (x, y, w, h) = ring.device(s);
    let corner = side * FOLDER_CORNER * s;
    fill(pixmap, x, y, w, h, corner, veil(tokens, 0.08));
    outline(pixmap, (x, y, w, h), corner, 2.0 * s, tokens.accent);
}

/// The open folder: its card over the menu, its name and its apps.
#[allow(clippy::too_many_arguments)]
fn open_folder(
    pixmap: &mut Pixmap,
    view: &View,
    folder: &OpenFolder,
    (l, grid): (&FolderPlace, Grid),
    tokens: &Tokens,
    mut text: Option<&mut Text>,
    mut icons: Option<&mut Pictures<'_>>,
    s: f32,
) {
    let (x, y, w, h) = l.card.device(s);
    let corner = tokens.radius_centre as f32 * s;
    let room = paint::shadow_room(tokens, view.flat);
    if let Some(shadow) = (room > 0)
        .then(|| paint::shadow(w as u32, h as u32, room, corner, tokens, s))
        .flatten()
    {
        let room = (room as f32 * s).round();
        pixmap.draw_pixmap(
            (x - room) as i32,
            (y - room) as i32,
            shadow.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
    }
    // Raised over the menu, as its pills are.
    fill(pixmap, x, y, w, h, corner, tokens.panel);
    fill(pixmap, x, y, w, h, corner, raised(tokens));
    paint::rim(pixmap, (x, y, w, h), corner, s, tokens);
    if let Some(text) = text.as_deref_mut() {
        if let Some(field) = &folder.field {
            desktop_files_draw::field(pixmap, l.name, field, false, tokens, text, s);
        } else {
            let size = letters(tokens) * s;
            let mut line = text.fit_in(&folder.name, size, (l.name.w - 24.0) * s, Face::SEMIBOLD);
            let wide = line.width / s + 24.0;
            let (hover, focus) = (view.hover, view.focus);
            if hover == Some(Part::FolderName) || focus == Part::FolderName {
                let middle = l.name.x + (l.name.w - wide) / 2.0;
                let back = Rect::new(middle, l.name.y, wide, l.name.h);
                let (x, y, w, h) = back.device(s);
                fill(pixmap, x, y, w, h, h / 2.0, veil(tokens, 0.06));
                if focus == Part::FolderName {
                    focus_ring(pixmap, back, back.h / 2.0, s, tokens);
                }
            }
            let x = ((l.name.x + l.name.w / 2.0) * s - line.width / 2.0).round();
            let y = popup::middle(l.name.y, l.name.h, size, s).round();
            text.draw(pixmap, &mut line, x, y, tokens.panel_text);
        }
    }
    for (k, (app, r)) in folder.apps.iter().zip(&l.tiles).enumerate() {
        let Some(r) = *r else { continue };
        let look = Mark {
            icon: grid.icon,
            shade: !view.flat,
            chosen: view.focus == Part::Inside(k),
            gone: view.lifted(Part::Inside(k)),
        };
        let (text, icons) = (text.as_deref_mut(), icons.as_deref_mut());
        tile(pixmap, app, r, look, tokens, text, icons, s);
    }
    if let Some(Landing::Inside(to)) = view.drag.as_ref().and_then(|d| d.to) {
        let last = l.tiles.len().saturating_sub(1);
        if let Some(Some(r)) = l.tiles.get(to.min(last)) {
            before(pixmap, (*r, grid.icon), to > last, tokens, s);
        }
    }
    if l.most > 0.0 {
        let all = l.rows as f32 * grid.tile;
        let high = all * all / (all + l.most);
        let y = l.name.y + l.name.h + FOLDER_GAP;
        let y = y + folder.scroll.clamp(0.0, l.most) / l.most * (all - high);
        let x = l.card.right() - SCROLL_BAR - 4.0;
        let (x, y, w, h) = Rect::new(x, y, SCROLL_BAR, high).device(s);
        fill(pixmap, x, y, w, h, w / 2.0, veil(tokens, 0.18));
    }
}

/// The bar that says a dragged app lands before the tile `r`, or after it.
fn before(pixmap: &mut Pixmap, (r, high): (Rect, f32), after: bool, tokens: &Tokens, s: f32) {
    let x = if after { r.right() - 3.0 } else { r.x };
    let bar = Rect::new(x, r.y + (r.h - high) / 2.0, 3.0, high);
    let (x, y, w, h) = bar.device(s);
    fill(pixmap, x, y, w, h, w / 2.0, tokens.accent);
}

/// How much larger a dragged app's picture is.
const LIFTED: f32 = 1.15;

/// The dragged app's or folder's picture alone, for the pointer to carry.
pub fn lift(
    what: &Picture,
    icon: f32,
    tokens: &Tokens,
    apps: &mut Icons,
    s: f32,
) -> Option<Pixmap> {
    let side = (icon * LIFTED).round();
    let mut pixmap = Pixmap::new((side * s) as u32, (side * s) as u32)?;
    let mut icons = Pictures { apps, files: None };
    picture(
        &mut pixmap,
        what,
        (0.0, 0.0),
        side,
        tokens,
        Some(&mut icons),
        s,
    );
    Some(pixmap)
}

/// The dragged app's or folder's picture under the pointer, a little larger.
fn lifted(
    pixmap: &mut Pixmap,
    drag: &Drag,
    icon: f32,
    tokens: &Tokens,
    icons: &mut Pictures<'_>,
    s: f32,
) {
    let side = icon * LIFTED;
    let at = (drag.at.0 - side / 2.0, drag.at.1 - side / 2.0);
    picture(pixmap, &drag.picture, at, side, tokens, Some(icons), s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        Entry {
            name: name.into(),
            about: String::new(),
            picture: Picture::App(name.to_lowercase()),
            open: false,
            new: false,
        }
    }

    fn view(size: (u32, u32), pages: usize, tiles: usize) -> View {
        let mut all = vec![Page::Favourites, Page::All];
        all.extend(Group::ALL.map(Page::Group));
        all.truncate(pages);
        View {
            page_widths: vec![100.0; pages],
            form: Form::Classic,
            keys: String::new(),
            size,
            query: String::new(),
            pages: all,
            page: Page::Favourites,
            sections: vec![Section {
                title: Some("Favourites"),
                shape: Shape::Tiles,
                entries: (0..tiles).map(|i| entry(&format!("App {i}"))).collect(),
            }],
            focus: Part::Search,
            hover: None,
            scroll: 0.0,
            person: ("Ali".into(), 20.0),
            settings: true,
            drag: None,
            folder: None,
            flat: false,
            roomy: false,
        }
    }

    #[test]
    fn the_classic_menu_has_four_tiles_across_and_six_when_larger() {
        let tokens = Tokens::built_in();
        let l = layout(&view(SIZE, 11, 12), &tokens);
        assert_eq!(l.entries[3].y, l.entries[0].y);
        assert!(l.entries[4].y > l.entries[0].y, "four across");
        let l = layout(&view((852, 728), 11, 12), &tokens);
        assert_eq!(l.entries[5].y, l.entries[0].y);
        assert!(l.entries[6].y > l.entries[0].y, "six across");
        // A phone's width, without the pages: three.
        let l = layout(&view((376, 612), 0, 12), &tokens);
        assert_eq!(l.entries[2].y, l.entries[0].y);
        assert!(l.entries[3].y > l.entries[0].y);
    }

    #[test]
    fn each_shapes_tiles_are_as_large_as_drawn() {
        let tokens = Tokens::built_in();
        for (form, roomy, tile, icon) in [
            (Form::Classic, false, 92.0, 46.0),
            (Form::Classic, true, 104.0, 50.0),
            (Form::Centred, false, 104.0, 52.0),
            (Form::Centred, true, 110.0, 54.0),
            (Form::Large, false, 98.0, 50.0),
            (Form::Large, true, 118.0, 60.0),
            (Form::Folder, false, 88.0, 46.0),
        ] {
            let grid = Grid::of(form, roomy, &tokens);
            assert_eq!((grid.tile, grid.icon), (tile, icon), "{form:?} {roomy}");
        }
    }

    #[test]
    fn chips_in_the_middle_share_their_lines_evenly() {
        let widths = [100.0; 11];
        let (places, end) = chip_places(&widths, 0.0, 1000.0, 0.0, true);
        let first = places.iter().filter(|r| r.y == 0.0).count();
        assert_eq!((first, end), (6, 2.0 * CHIP + CHIP_GAP));
        let (places, _) = chip_places(&widths, 0.0, 1000.0, 0.0, false);
        assert_eq!(places.iter().filter(|r| r.y == 0.0).count(), 9);
        // A little too long for one line, each gives a little.
        let (places, end) = chip_places(&[90.0; 11], 0.0, 1000.0, 0.0, true);
        assert_eq!((end, places[0].w), (CHIP, 85.0));
        assert!(places[10].right() <= 1000.0);
    }

    #[test]
    fn everything_lies_on_the_card_and_nothing_on_another_part() {
        let tokens = Tokens::built_in();
        for (size, pages) in [
            (SIZE, 11),
            (least(Form::Classic, 11), 11),
            (least(Form::Classic, 0), 0),
        ] {
            let l = layout(&view(size, pages, 30), &tokens);
            let mut parts = l.pages.clone();
            parts.extend([l.search, l.body]);
            parts.extend(l.foot().into_iter().map(|(_, r)| r));
            for (i, a) in parts.iter().enumerate() {
                assert!(a.x >= 0.0 && a.right() <= size.0 as f32, "{size:?} {a:?}");
                assert!(a.y >= 0.0 && a.y + a.h <= size.1 as f32, "{size:?} {a:?}");
                for b in &parts[i + 1..] {
                    let apart = a.right() <= b.x
                        || b.right() <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{size:?}: {a:?} lies on {b:?}");
                }
            }
        }
    }

    #[test]
    fn the_arrows_go_to_the_nearest_tile_across_sections() {
        let tokens = Tokens::built_in();
        let mut v = view(SIZE, 11, 6);
        v.sections.push(Section {
            title: Some("All apps"),
            shape: Shape::Tiles,
            entries: (0..8).map(|i| entry(&format!("B {i}"))).collect(),
        });
        let l = layout(&v, &tokens);
        assert_eq!(l.beside(1, 1), Some(5));
        // Under the third tile nothing lies in the short row: the nearest.
        assert_eq!(l.beside(2, 1), Some(5));
        assert_eq!(l.beside(5, 1), Some(7), "into the next section");
        assert_eq!(l.beside(7, -1), Some(5));
        assert_eq!(l.beside(0, -1), None);
        assert_eq!(l.beside(13, 1), None);
        assert_eq!(l.beside(0, 9), Some(10), "as far as it goes");
    }

    #[test]
    fn a_click_finds_what_is_scrolled_under_it_and_nothing_outside_the_body() {
        let tokens = Tokens::built_in();
        let l = layout(&view(SIZE, 11, 40), &tokens);
        assert!(l.most() > 0.0);
        let first = l.shown(0, 0.0).unwrap();
        let (x, y) = (first.x + 5.0, first.middle());
        assert_eq!(l.hit(x, y, 0.0), Some(Part::Entry(0)));
        let tile = tokens.app_tile as f32;
        let (_, power) = l.foot().pop().unwrap();
        assert_eq!(l.hit(x, y, tile), Some(Part::Entry(4)));
        assert_eq!(
            l.hit(l.search.x + 9.0, l.search.middle(), tile),
            Some(Part::Search)
        );
        assert_eq!(
            l.hit(power.x + 9.0, power.middle(), tile),
            Some(Part::Power)
        );
        // The last app shows whole when it is gone to, the first with its
        // heading.
        let end = l.scroll_to(39, 0.0);
        assert_eq!(end, l.most());
        assert_eq!(l.scroll_to(0, end), 0.0);
    }

    #[test]
    fn only_the_free_edges_are_taken_hold_of() {
        let size = (600, 500);
        let bottom = |x, y| grip(size, x, y, (false, true), true);
        assert_eq!(bottom(300.0, 2.0), Some((0, true)));
        assert_eq!(bottom(598.0, 250.0), Some((1, false)));
        assert_eq!(bottom(590.0, 8.0), Some((1, true)), "the corner");
        assert_eq!(bottom(2.0, 250.0), None, "against the screen's side");
        assert_eq!(bottom(300.0, 498.0), None, "the panel's side");
        assert_eq!(bottom(300.0, 250.0), None);
        // Under a panel along the top, the bottom edge is the free one.
        assert_eq!(
            grip(size, 300.0, 498.0, (true, true), false),
            Some((0, true))
        );
        assert_eq!(
            grip(size, 5.0, 495.0, (true, true), false),
            Some((-1, true))
        );
    }

    #[test]
    fn a_screen_reader_reads_the_search_the_pages_the_apps_and_the_foot() {
        let tokens = Tokens::built_in();
        let mut v = view(SIZE, 3, 2);
        v.query = "ap".into();
        v.focus = Part::Entry(1);
        let (items, focus) = nodes(&v, &tokens);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            [
                "Search apps, files and settings",
                "Favourites",
                "All apps",
                "Internet",
                "App 0",
                "App 1",
                "Ali",
                "Lock",
                "Settings",
                "Power"
            ]
        );
        assert_eq!(items[0].value_text.as_deref(), Some("ap"));
        assert_eq!(items[1].toggled, Some(true));
        assert_eq!(items[2].toggled, Some(false));
        assert_eq!(items[4].role, Role::ListItem);
        assert_eq!(focus, Some(5), "the chosen app is focused");
        v.focus = Part::Search;
        assert_eq!(nodes(&v, &tokens).1, Some(0));
    }

    #[test]
    fn it_is_drawn_with_the_tokens_corners_and_the_chosen_tile_is_lit() {
        let tokens = Tokens::built_in();
        let mut v = view(SIZE, 11, 8);
        let draw = |v: &View| {
            let mut pixmap = Pixmap::new(SIZE.0, SIZE.1).unwrap();
            paint(&mut pixmap, v, &tokens, None, None, 1.0);
            pixmap
        };
        let l = layout(&v, &tokens);
        let tile = l.shown(1, 0.0).unwrap();
        let at = |p: &Pixmap| {
            let c = p.pixel(tile.x as u32 + 12, tile.middle() as u32).unwrap();
            [c.red(), c.green(), c.blue(), c.alpha()]
        };
        let plain = draw(&v);
        assert_eq!(plain.pixel(1, 1).unwrap().alpha(), 0, "a round corner");
        assert_eq!(at(&plain), tokens.panel.bytes());
        v.focus = Part::Entry(1);
        assert_ne!(at(&draw(&v)), tokens.panel.bytes());
    }
}

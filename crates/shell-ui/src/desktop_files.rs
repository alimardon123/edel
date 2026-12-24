//! The files on the desktop (M8.51): what the Desktop folder holds, in what
//! order, where each icon stands and which are selected. Plain data, tested
//! without a display; `desktop_files_card.rs` reads the folder, draws the
//! icons and takes the pointer and the keys, `file_work.rs` changes files.
//!
//! An icon stands in a slot, a column and a row counted from the edge the
//! icons start at. The files run down the first column, then the next, in
//! the chosen order, past the slots the desktop's widgets cover. A file the
//! person dragged keeps its slot (`State::places`), and a new file takes the
//! first free one without moving the others. Choosing an order lines all of
//! them up again, as Windows does.
//!
//! The order and the dragged places live in the person's state folder, not
//! in the settings file: they name the person's files, and the settings file
//! is one that people copy to other machines.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use edel::apps;
use edel::desktop_settings::IconSize;
use edel::i18n::{n_, tr};
use serde::{Deserialize, Serialize};

use crate::desktop_add;
use crate::desktop_menu::Sort;
use crate::popup::Rect;

/// The most files shown; the rest are found in the Files app. More than a
/// screen's slots, so it only bounds the work of a folder used as a dump.
pub const MOST: usize = 600;
/// The room left free along the usable area's edges.
const EDGE: f32 = 12.0;

/// What kind of file one is, by its ending: which icon it has, and how it
/// sorts by kind, in this order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Folder,
    /// A link to an installed app, which starts it (`desktop_add.rs`).
    App,
    Document,
    Sheet,
    Slides,
    Text,
    Picture,
    Video,
    Audio,
    Archive,
    Font,
    Web,
    Script,
    Other,
}

/// The endings of each kind, in lower case.
const ENDINGS: &[(Kind, &[&str])] = &[
    (
        Kind::Document,
        &["pdf", "odt", "doc", "docx", "rtf", "epub", "ps", "djvu"],
    ),
    (Kind::Sheet, &["ods", "xls", "xlsx", "csv", "tsv"]),
    (Kind::Slides, &["odp", "ppt", "pptx"]),
    (Kind::Text, &["txt", "md", "log", "toml", "ini", "conf"]),
    (
        Kind::Picture,
        &[
            "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "tif", "tiff", "heic", "avif", "ico",
        ],
    ),
    (
        Kind::Video,
        &["mp4", "mkv", "webm", "mov", "avi", "m4v", "ogv"],
    ),
    (
        Kind::Audio,
        &["mp3", "flac", "ogg", "oga", "opus", "wav", "m4a", "aac"],
    ),
    (
        Kind::Archive,
        &["zip", "7z", "rar", "tar", "gz", "xz", "zst", "bz2", "tgz"],
    ),
    (Kind::Font, &["ttf", "otf", "woff", "woff2"]),
    (Kind::Web, &["html", "htm"]),
    (Kind::Script, &["sh", "py", "rs", "js", "c", "json", "xml"]),
];

impl Kind {
    pub fn of(name: &OsStr, folder: bool) -> Kind {
        if folder {
            return Kind::Folder;
        }
        let Some(ending) = Path::new(name).extension().and_then(OsStr::to_str) else {
            return Kind::Other;
        };
        let ending = ending.to_ascii_lowercase();
        ENDINGS
            .iter()
            .find(|(_, endings)| endings.contains(&ending.as_str()))
            .map_or(Kind::Other, |(kind, _)| *kind)
    }

    /// The icon theme's name for it.
    pub fn icon(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::App => "application-x-executable",
            Kind::Document => "x-office-document",
            Kind::Sheet => "x-office-spreadsheet",
            Kind::Slides => "x-office-presentation",
            Kind::Text | Kind::Other => "text-x-generic",
            Kind::Picture => "image-x-generic",
            Kind::Video => "video-x-generic",
            Kind::Audio => "audio-x-generic",
            Kind::Archive => "package-x-generic",
            Kind::Font => "font-x-generic",
            Kind::Web => "text-html",
            Kind::Script => "text-x-script",
        }
    }

    /// The kind in words, for Properties and screen readers.
    pub fn words(self) -> &'static str {
        tr(match self {
            Kind::Folder => n_("Folder"),
            Kind::App => n_("App"),
            Kind::Document => n_("Document"),
            Kind::Sheet => n_("Spreadsheet"),
            Kind::Slides => n_("Presentation"),
            Kind::Text => n_("Text"),
            Kind::Picture => n_("Picture"),
            Kind::Video => n_("Video"),
            Kind::Audio => n_("Sound"),
            Kind::Archive => n_("Archive"),
            Kind::Font => n_("Font"),
            Kind::Web => n_("Web page"),
            Kind::Script => n_("Program text"),
            Kind::Other => n_("File"),
        })
    }
}

/// An installed app a link leads to.
#[derive(Debug, Clone, PartialEq)]
pub struct AppLink {
    pub id: String,
    /// Its icon, a name in the icon themes or a path.
    pub icon: Option<String>,
}

/// One file in the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: OsString,
    pub kind: Kind,
    /// Where it leads when it is a link, which a small arrow shows.
    pub to: Option<PathBuf>,
    /// The installed app it starts, when it is a link to one.
    pub app: Option<AppLink>,
    pub size: u64,
    pub changed: SystemTime,
}

impl Entry {
    /// The name as it is shown.
    pub fn label(&self) -> String {
        self.name.to_string_lossy().into_owned()
    }
}

/// What `dir` holds, hidden files left out, and how many files over [`MOST`]
/// were not read. A folder that is not there is an empty one.
pub fn read(dir: &Path) -> io::Result<(Vec<Entry>, usize)> {
    let list = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
        list => list?,
    };
    let installed = apps::dirs();
    let (mut out, mut over) = (Vec::new(), 0);
    for file in list.flatten() {
        let name = file.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        if out.len() == MOST {
            over += 1;
            continue;
        }
        // The file itself first, so a link whose file is gone still shows.
        let Ok(own) = file.path().symlink_metadata() else {
            continue;
        };
        let meta = if own.is_symlink() {
            file.path().metadata().unwrap_or_else(|_| own.clone())
        } else {
            own.clone()
        };
        let to = own
            .is_symlink()
            .then(|| std::fs::read_link(file.path()).ok())
            .flatten();
        let app = to.as_ref().and_then(|to| {
            let id = desktop_add::app_of(to, &installed)?;
            let text = std::fs::read_to_string(to).ok();
            let icon = text.and_then(|text| apps::parse(&text)?.icon);
            Some(AppLink { id, icon })
        });
        out.push(Entry {
            kind: match app {
                Some(_) => Kind::App,
                None => Kind::of(&name, meta.is_dir()),
            },
            name,
            to,
            app,
            size: if meta.is_dir() { 0 } else { meta.len() },
            changed: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        });
    }
    Ok((out, over))
}

/// Names in the order a person expects: case set aside, and numbers by
/// their value, so `Scan 2` comes before `Scan 10`.
pub fn by_name(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (Some(c), Some(d)) = (x.chars().next(), y.chars().next()) else {
            // One ran out: the shorter first, then the plain order, so two
            // names are equal only when they are the same.
            return x.len().cmp(&y.len()).then_with(|| a.cmp(b));
        };
        if c.is_ascii_digit() && d.is_ascii_digit() {
            let digits =
                |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let ((m, xs), (n, ys)) = (x.split_at(digits(x)), y.split_at(digits(y)));
            let (m, n) = (m.trim_start_matches('0'), n.trim_start_matches('0'));
            let order = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if order.is_ne() {
                return order;
            }
            (x, y) = (xs, ys);
            continue;
        }
        let order = c.to_lowercase().cmp(d.to_lowercase());
        if order.is_ne() {
            return order;
        }
        (x, y) = (&x[c.len_utf8()..], &y[d.len_utf8()..]);
    }
}

/// Puts `entries` in order: folders first, then as `sort` says, the newest
/// and the biggest first, and by name where that says nothing.
pub fn sort(entries: &mut [Entry], sort: Sort) {
    entries.sort_by(|a, b| {
        let folders = (a.kind != Kind::Folder).cmp(&(b.kind != Kind::Folder));
        let own = match sort {
            Sort::Name => Ordering::Equal,
            Sort::Kind => a.kind.cmp(&b.kind),
            Sort::Size => b.size.cmp(&a.size),
            Sort::Date => b.changed.cmp(&a.changed),
        };
        folders
            .then(own)
            .then_with(|| by_name(&a.name.to_string_lossy(), &b.name.to_string_lossy()))
    });
}

/// A column and a row, counted from the edge the icons start at.
pub type Slot = (u32, u32);

/// The sizes an icon is drawn with, logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    pub icon: f32,
    /// A slot's width and height.
    pub cell: (f32, f32),
}

/// The sizes for `size`, with room for two lines of `line` pixels each.
pub fn sizes(size: IconSize, line: f32) -> Sizes {
    let (icon, wide) = match size {
        IconSize::Small => (32.0, 84.0),
        IconSize::Normal => (48.0, 96.0),
        IconSize::Large => (72.0, 124.0),
    };
    Sizes {
        icon,
        cell: (wide, (icon + 2.0 * line + 14.0).ceil()),
    }
}

/// The slots of a usable area.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    pub area: (f32, f32),
    pub cell: (f32, f32),
    /// Whether the first column is at the right edge, as on a Mac.
    pub right: bool,
    pub columns: u32,
    pub rows: u32,
    /// What the icons keep clear of: the desktop's widgets.
    pub avoid: Vec<Rect>,
}

impl Grid {
    pub fn new(area: (f32, f32), sizes: Sizes, right: bool, avoid: Vec<Rect>) -> Grid {
        let fit = |room: f32, cell: f32| (((room - 2.0 * EDGE) / cell).floor().max(0.0)) as u32;
        Grid {
            area,
            cell: sizes.cell,
            right,
            columns: fit(area.0, sizes.cell.0),
            rows: fit(area.1, sizes.cell.1),
            avoid,
        }
    }

    /// Where `slot` lies in the usable area.
    pub fn rect(&self, (column, row): Slot) -> Rect {
        let (w, h) = self.cell;
        let x = if self.right {
            self.area.0 - EDGE - (column + 1) as f32 * w
        } else {
            EDGE + column as f32 * w
        };
        Rect::new(x, EDGE + row as f32 * h, w, h)
    }

    /// The slot nearest to the point `x`, `y` that an icon may stand in and
    /// that is not `taken`.
    pub fn nearest(&self, x: f32, y: f32, taken: &BTreeSet<Slot>) -> Option<Slot> {
        let far = |&slot: &Slot| {
            let r = self.rect(slot);
            (r.x + r.w / 2.0 - x).powi(2) + (r.y + r.h / 2.0 - y).powi(2)
        };
        self.slots()
            .filter(|slot| !taken.contains(slot))
            .min_by(|a, b| far(a).total_cmp(&far(b)))
    }

    /// Whether an icon may stand in `slot`.
    pub fn takes(&self, slot: Slot) -> bool {
        let r = self.rect(slot);
        slot.0 < self.columns && slot.1 < self.rows && !self.avoid.iter().any(|a| overlap(&r, a))
    }

    /// Every slot an icon may stand in, down each column in turn.
    pub fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        (0..self.columns)
            .flat_map(|column| (0..self.rows).map(move |row| (column, row)))
            .filter(|&slot| self.takes(slot))
    }
}

/// Whether two rectangles share more than an edge.
pub fn overlap(a: &Rect, b: &Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// Gives every file of `entries`, in their order, a slot: where the person
/// dragged it (`dragged`), else where it stood (`stood`), else the first
/// free one. A place that is off the grid or taken is passed over, and what
/// finds no slot is left out.
pub fn arrange(
    entries: &[Entry],
    dragged: &BTreeMap<String, Slot>,
    stood: &HashMap<OsString, Slot>,
    grid: &Grid,
) -> HashMap<OsString, Slot> {
    let mut at: HashMap<OsString, Slot> = HashMap::new();
    let mut taken = BTreeSet::new();
    for by_hand in [true, false] {
        for e in entries {
            if at.contains_key(&e.name) {
                continue;
            }
            let place = match by_hand {
                true => dragged.get(&e.label()),
                false => stood.get(&e.name),
            };
            if let Some(slot) = place.copied().filter(|&s| grid.takes(s))
                && taken.insert(slot)
            {
                at.insert(e.name.clone(), slot);
            }
        }
    }
    let mut free = grid.slots().filter(|slot| !taken.contains(slot));
    for e in entries {
        if !at.contains_key(&e.name) {
            let Some(slot) = free.next() else {
                break;
            };
            at.insert(e.name.clone(), slot);
        }
    }
    at
}

/// Where every file stands once the files `names`, dragged `by` this far,
/// are let go: each of them in the free slot nearest to where it was held,
/// the others where they stood.
pub fn dropped(
    at: &HashMap<OsString, Slot>,
    names: &BTreeSet<OsString>,
    by: (f32, f32),
    grid: &Grid,
) -> HashMap<OsString, Slot> {
    let stays = |(name, _): &(&OsString, &Slot)| !names.contains(*name);
    let mut now: HashMap<OsString, Slot> = at
        .iter()
        .filter(stays)
        .map(|(name, slot)| (name.clone(), *slot))
        .collect();
    let mut taken: BTreeSet<Slot> = now.values().copied().collect();
    let mut held: Vec<(Slot, &OsString)> = names
        .iter()
        .filter_map(|name| Some((*at.get(name)?, name)))
        .collect();
    held.sort();
    for (slot, name) in held {
        let r = grid.rect(slot);
        let (x, y) = (r.x + r.w / 2.0 + by.0, r.y + r.h / 2.0 + by.1);
        if let Some(slot) = grid.nearest(x, y, &taken) {
            taken.insert(slot);
            now.insert(name.clone(), slot);
        }
    }
    now
}

/// The next icon from `from` towards `dx`, `dy` (one of them 0): the one
/// least far away that way, its distance to the side counting double, so
/// the light keeps to its row or column where it can.
pub fn next(at: &HashMap<OsString, Slot>, from: &OsStr, dx: i32, dy: i32) -> Option<OsString> {
    let start = *at.get(from)?;
    at.iter()
        .filter_map(|(name, slot)| {
            let x = slot.0 as i32 - start.0 as i32;
            let y = slot.1 as i32 - start.1 as i32;
            let (ahead, aside) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
            (ahead > 0).then_some(((ahead + 2 * aside, *slot), name))
        })
        .min_by_key(|(far, _)| *far)
        .map(|(_, name)| name.clone())
}

/// Which files are selected, and the one the keys are on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chosen {
    pub names: BTreeSet<OsString>,
    pub lead: Option<OsString>,
    /// Where a run with Shift starts.
    anchor: Option<OsString>,
}

impl Chosen {
    /// A press on `name`: alone, or with Ctrl put in or taken out, or with
    /// Shift everything from the last one pressed without it, in `order`.
    pub fn press(&mut self, name: &OsStr, order: &[OsString], ctrl: bool, shift: bool) {
        let place = |n: &OsStr| order.iter().position(|o| o == n);
        if shift {
            let anchor = self.anchor.clone().unwrap_or_else(|| name.to_owned());
            if let (Some(a), Some(b)) = (place(&anchor), place(name)) {
                if !ctrl {
                    self.names.clear();
                }
                self.names
                    .extend(order[a.min(b)..=a.max(b)].iter().cloned());
                self.lead = Some(name.to_owned());
                self.anchor = Some(anchor);
                return;
            }
        }
        if ctrl {
            if !self.names.remove(name) {
                self.names.insert(name.to_owned());
            }
        } else {
            self.names = BTreeSet::from([name.to_owned()]);
        }
        self.lead = Some(name.to_owned());
        self.anchor = self.lead.clone();
    }

    /// Nothing is selected any more.
    pub fn clear(&mut self) {
        self.names.clear();
        self.lead = None;
        self.anchor = None;
    }

    /// Lets go of files that are not in `entries` any more.
    pub fn keep(&mut self, entries: &[Entry]) {
        let there = |n: &OsString| entries.iter().any(|e| e.name == *n);
        self.names.retain(there);
        self.lead.take_if(|n| !there(n));
        self.anchor.take_if(|n| !there(n));
    }
}

/// What the desktop remembers between logins, in the person's state folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The chosen order's name; by name when it is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<String>,
    /// Where the person dragged a file, by its name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<String, Slot>,
}

/// The state file's name in the person's state folder.
const STATE_FILE: &str = "desktop-files.toml";

impl State {
    /// The state in `dir`, empty when there is none or it cannot be read.
    pub fn load(dir: &Path) -> State {
        std::fs::read_to_string(dir.join(STATE_FILE))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the state to `dir`, whole or not at all.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let text = toml::to_string(self).map_err(io::Error::other)?;
        std::fs::create_dir_all(dir)?;
        let part = dir.join(format!(".{STATE_FILE}.part"));
        std::fs::write(&part, text)?;
        std::fs::rename(part, dir.join(STATE_FILE))
    }

    pub fn sorted(&self) -> Sort {
        self.sort
            .as_deref()
            .and_then(Sort::named)
            .unwrap_or(Sort::Name)
    }
}

/// The names of the files in the Templates folder `dir`, in order, for New
/// file: whole, as the file to copy is found by it.
pub fn templates(dir: &Path) -> Vec<OsString> {
    let mut entries = read(dir).map(|(list, _)| list).unwrap_or_default();
    entries.retain(|e| e.kind != Kind::Folder);
    sort(&mut entries, Sort::Name);
    entries.truncate(MOST_TEMPLATES);
    entries.into_iter().map(|e| e.name).collect()
}

/// The most templates New file lists, so its menu fits a small screen.
const MOST_TEMPLATES: usize = 12;

/// A file's size as people read it: `1.4 MB`, in steps of 1000.
pub fn size_words(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
    let (mut value, mut unit) = (bytes as f64, 0);
    while value >= 999.5 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 || value >= 99.5 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn entry(name: &str, folder: bool, size: u64, changed: u64) -> Entry {
        Entry {
            name: name.into(),
            kind: Kind::of(OsStr::new(name), folder),
            to: None,
            app: None,
            size,
            changed: SystemTime::UNIX_EPOCH + Duration::from_secs(changed),
        }
    }

    fn names(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(Entry::label).collect()
    }

    fn grid(avoid: Vec<Rect>) -> Grid {
        // Three columns of three.
        let sizes = Sizes {
            icon: 48.0,
            cell: (100.0, 100.0),
        };
        Grid::new((330.0, 330.0), sizes, false, avoid)
    }

    #[test]
    fn names_sort_as_people_count() {
        let mut list = ["scan 10", "Scan 2", "apple", "Scan 02b", "Zebra", "zebra"];
        list.sort_by(|a, b| by_name(a, b));
        assert_eq!(
            list,
            ["apple", "Scan 2", "Scan 02b", "scan 10", "Zebra", "zebra"]
        );
        assert_eq!(by_name("a", "a"), Ordering::Equal);
        assert_ne!(by_name("a 1", "a 01"), Ordering::Equal);
    }

    #[test]
    fn each_order_has_folders_first() {
        let mut list = vec![
            entry("b.txt", false, 5, 30),
            entry("a.png", false, 9, 10),
            entry("Work", true, 0, 1),
            entry("c.odt", false, 5, 20),
        ];
        sort(&mut list, Sort::Name);
        assert_eq!(names(&list), ["Work", "a.png", "b.txt", "c.odt"]);
        sort(&mut list, Sort::Kind);
        assert_eq!(names(&list), ["Work", "c.odt", "b.txt", "a.png"]);
        sort(&mut list, Sort::Size);
        assert_eq!(names(&list), ["Work", "a.png", "b.txt", "c.odt"]);
        sort(&mut list, Sort::Date);
        assert_eq!(names(&list), ["Work", "b.txt", "c.odt", "a.png"]);
    }

    #[test]
    fn a_kind_is_read_from_the_ending_whatever_its_case() {
        let of = |name: &str| Kind::of(OsStr::new(name), false);
        assert_eq!(of("Lake.JPG"), Kind::Picture);
        assert_eq!(of("photos.tar.gz"), Kind::Archive);
        assert_eq!(of("README"), Kind::Other);
        assert_eq!(Kind::of(OsStr::new("a.zip"), true), Kind::Folder);
    }

    #[test]
    fn files_run_down_the_columns_and_keep_clear_of_the_widgets() {
        let list: Vec<Entry> = (0..4)
            .map(|i| entry(&format!("{i}"), false, 0, 0))
            .collect();
        // A widget over the second row of the first column.
        let g = grid(vec![Rect::new(20.0, 130.0, 50.0, 20.0)]);
        let at = arrange(&list, &BTreeMap::new(), &HashMap::new(), &g);
        let slot = |n: &str| at[OsStr::new(n)];
        assert_eq!(
            [slot("0"), slot("1"), slot("2"), slot("3")],
            [(0, 0), (0, 2), (1, 0), (1, 1)]
        );
    }

    #[test]
    fn a_dragged_file_keeps_its_place_and_a_new_one_moves_nobody() {
        let list = vec![entry("a", false, 0, 0), entry("b", false, 0, 0)];
        let dragged = BTreeMap::from([("b".to_string(), (2, 1))]);
        let g = grid(vec![]);
        let at = arrange(&list, &dragged, &HashMap::new(), &g);
        assert_eq!(at[OsStr::new("b")], (2, 1));
        assert_eq!(at[OsStr::new("a")], (0, 0));
        // "0" would sort first, yet "a" stays where it stood.
        let more = [vec![entry("0", false, 0, 0)], list].concat();
        let now = arrange(&more, &dragged, &at, &g);
        assert_eq!(now[OsStr::new("a")], (0, 0));
        assert_eq!(now[OsStr::new("0")], (0, 1));
    }

    #[test]
    fn a_place_off_a_smaller_screen_is_passed_over_and_no_two_share_one() {
        let list = vec![entry("a", false, 0, 0), entry("b", false, 0, 0)];
        let g = grid(vec![]);
        let dragged = BTreeMap::from([("a".to_string(), (9, 9)), ("b".to_string(), (0, 0))]);
        let at = arrange(&list, &dragged, &HashMap::new(), &g);
        assert_eq!(at[OsStr::new("a")], (0, 1));
        let many: Vec<Entry> = (0..12)
            .map(|i| entry(&format!("{i}"), false, 0, 0))
            .collect();
        let at = arrange(&many, &BTreeMap::new(), &HashMap::new(), &g);
        assert_eq!(at.len(), 9, "what does not fit is left out");
        let slots: BTreeSet<Slot> = at.values().copied().collect();
        assert_eq!(slots.len(), 9);
    }

    #[test]
    fn a_mac_like_grid_starts_at_the_right() {
        let mut g = grid(vec![]);
        g.right = true;
        assert_eq!(g.rect((0, 0)).x, 330.0 - 12.0 - 100.0);
    }

    #[test]
    fn the_arrows_go_to_the_nearest_file_that_way() {
        let at: HashMap<OsString, Slot> =
            [("a", (0, 0)), ("b", (0, 1)), ("c", (1, 0)), ("d", (2, 1))]
                .map(|(n, s)| (OsString::from(n), s))
                .into();
        let go = |n: &str, x, y| {
            next(&at, OsStr::new(n), x, y).map(|n| n.to_string_lossy().into_owned())
        };
        assert_eq!(go("a", 0, 1).as_deref(), Some("b"));
        assert_eq!(go("a", 1, 0).as_deref(), Some("c"));
        assert_eq!(go("b", 1, 0).as_deref(), Some("d"), "its own row first");
        assert_eq!(go("a", -1, 0), None);
    }

    #[test]
    fn presses_select_one_more_or_a_run() {
        let order: Vec<OsString> = ["a", "b", "c", "d"].map(OsString::from).into();
        let mut chosen = Chosen::default();
        let mut press = |n: &str, ctrl, shift| {
            chosen.press(OsStr::new(n), &order, ctrl, shift);
            let names = chosen.names.iter().map(|n| n.to_string_lossy());
            names.collect::<Vec<_>>().concat()
        };
        assert_eq!(press("b", false, false), "b");
        assert_eq!(press("d", true, false), "bd");
        assert_eq!(press("d", true, false), "b");
        assert_eq!(press("a", false, false), "a");
        assert_eq!(press("c", false, true), "abc");
        assert_eq!(
            press("b", false, true),
            "ab",
            "the run starts at the first press"
        );
    }

    #[test]
    fn the_folder_is_read_without_hidden_files_and_with_broken_links() {
        let dir = std::env::temp_dir().join(format!("edel-desk-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Work")).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        std::fs::write(dir.join(".hidden"), "").unwrap();
        let _ = std::os::unix::fs::symlink("/gone/x.png", dir.join("x.png"));
        let (mut list, over) = read(&dir).unwrap();
        sort(&mut list, Sort::Name);
        assert_eq!(names(&list), ["Work", "a.txt", "x.png"]);
        assert_eq!((list[1].size, over), (5, 0));
        assert_eq!(list[2].to.as_deref(), Some(Path::new("/gone/x.png")));
        assert_eq!(list[2].app, None);
        assert_eq!(templates(&dir), ["a.txt", "x.png"].map(OsString::from));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read(&dir).unwrap().0, []);
    }

    #[test]
    fn the_state_comes_back_as_it_was_saved_and_a_broken_one_is_empty() {
        let dir = std::env::temp_dir().join(format!("edel-desk-state-{}", std::process::id()));
        assert_eq!(State::load(&dir), State::default());
        let state = State {
            sort: Some("date".into()),
            places: BTreeMap::from([("Lake at \"noon\".jpg".to_string(), (3, 1))]),
        };
        state.save(&dir).unwrap();
        assert_eq!(State::load(&dir), state);
        assert_eq!(State::load(&dir).sorted(), Sort::Date);
        std::fs::write(dir.join(STATE_FILE), "places = 3").unwrap();
        assert_eq!(State::load(&dir).sorted(), Sort::Name);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_words(0), "0 B");
        assert_eq!(size_words(999), "999 B");
        assert_eq!(size_words(1_400_000), "1.4 MB");
        assert_eq!(size_words(999_600), "1.0 MB");
        assert_eq!(size_words(250_000_000), "250 MB");
    }

    #[test]
    fn dragged_files_take_the_nearest_free_slots_and_the_others_stay() {
        let sizes = sizes(IconSize::Normal, 17.0);
        let grid = Grid::new((1280.0, 760.0), sizes, false, Vec::new());
        let name = |n: &str| OsString::from(n);
        let at = HashMap::from([
            (name("a"), (0, 0)),
            (name("b"), (0, 1)),
            (name("c"), (3, 0)),
        ]);
        let (w, h) = sizes.cell;
        let held = BTreeSet::from([name("a"), name("b")]);
        let now = dropped(&at, &held, (2.1 * w, 0.1 * h), &grid);
        assert_eq!((now[&name("a")], now[&name("b")]), ((2, 0), (2, 1)));
        let now = dropped(&at, &held, (3.0 * w, 0.0), &grid);
        assert_eq!(now[&name("c")], (3, 0), "a file not held is not pushed");
        assert_ne!(now[&name("a")], (3, 0));
        let now = dropped(&at, &held, (0.1 * w, 0.1 * h), &grid);
        assert_eq!(now, at, "a small move changes nothing");
        let now = dropped(&at, &held, (-9000.0, 9000.0), &grid);
        assert_eq!(now.len(), 3, "nothing is dropped off the desktop");
    }
}

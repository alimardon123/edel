//! The files on the desktop, drawn and used (M8.51): the shell's side of
//! `desktop_files.rs`, which says what stands where, and of
//! `desktop_files_draw.rs`, which draws it. What the menus and the keys do
//! to files is `desktop_files_do.rs`.
//!
//! One surface on the background layer of the first screen, only as big as
//! the slots in use, so a column of icons costs a column's pixels and not a
//! screen's. Its input region is the icons and their names: a press between
//! them reaches the compositor, which draws the selection rectangle and
//! tells it (`desktop_box`). It takes the keyboard when the person presses
//! it or the empty desktop, and loads the keys' tables only with the first
//! key: until then [`Listens`] alone waits for it.
//!
//! Resting it costs nothing: the kernel tells of a change in the folder
//! (inotify), nothing polls, and no thread waits. Whatever may wait on a
//! disk (reading the folder, changing files, drawing a small picture) runs
//! on a short thread (`Shell::files_work`), so a slow stick or a link to a
//! server that is gone never stops the panel.
//!
//! Logs: `desktop files on DIR`, `desktop files off`, and the line CI reads,
//! `desktop files places AREA: NAME X+Y+WxH, ...`, in the usable area's
//! coordinates as the widgets' are.

use std::collections::{BTreeSet, HashMap};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use accesskit::Role;
use edel::app_icons::Icons;
use edel::desktop_settings::{self, IconSize};
use edel::i18n::tr;
use edel::places;
use edel::presets::{Edge, Hide, Style};
use edel::tokens::Colour;
use edel::wallpapers::Wallpaper;
use rustix::fs::inotify::{self, CreateFlags, WatchFlags};
use smithay_client_toolkit::compositor::{FrameCallbackData, Region};
use smithay_client_toolkit::dispatch2::Dispatch2;
use smithay_client_toolkit::reexports::calloop::channel::{self, Sender};
use smithay_client_toolkit::reexports::calloop::generic::Generic;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay_client_toolkit::reexports::calloop::{Interest, Mode, PostAction, RegistrationToken};
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard::{self, WlKeyboard},
    wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle, WEnum};
use smithay_client_toolkit::seat::keyboard::{KeyEvent, Keymap, Keysym};
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, BTN_RIGHT, PointerEvent, PointerEventKind};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerSurface,
};
use smithay_client_toolkit::shm::slot::Buffer;
use tiny_skia::Pixmap;
use xkbcommon::xkb;

use crate::a11y::{self, Item};
use crate::desktop_files::{self as model, Chosen, Entry, Grid, Kind, Sizes, Slot, State};
use crate::desktop_files_do::{Change, Copying};
use crate::desktop_files_drag::Drag;
use crate::desktop_files_draw as draw;
use crate::name_field::{NameField, Typed};
use crate::popup::Rect;
use crate::{Shell, desktop, lock, messages, paint};

/// The surface's namespace, shell-ui's own.
const NAMESPACE: &str = "edel-desktop-files";
/// How soon a second press on a file opens it.
const DOUBLE_PRESS: u32 = 400;
/// How long the folder rests before it is read again: many files copied
/// into it are one reading, not one each.
const SETTLE: Duration = Duration::from_millis(150);
/// How long letters typed one after another make one name to look for.
const TYPING: Duration = Duration::from_millis(1000);
/// The biggest file a small picture is drawn from.
const PICTURE_MOST: u64 = 40 << 20;
/// How wide the small copy of the wallpaper is that the names' ink follows.
const BEHIND_WIDE: u32 = 128;

/// What a thread hands back: what the shell does with its result.
type Done = Box<dyn FnOnce(&mut Shell) + Send>;

/// A file's small picture, or none where it has none to draw, of the file
/// as it was then.
struct Preview {
    changed: SystemTime,
    px: u32,
    picture: Option<Pixmap>,
}

/// The wallpaper made small, and what it was made from.
struct Behind {
    of: PathBuf,
    small: Option<Pixmap>,
}

/// The name being typed.
pub struct Naming {
    pub name: OsString,
    pub field: NameField,
    /// The name is taken or no file can have it.
    pub wrong: bool,
}

/// The desktop's files and their surface.
#[derive(Default)]
pub struct Files {
    pub on: bool,
    pub size: IconSize,
    right: bool,
    pub dir: PathBuf,
    pub state: State,
    pub entries: Vec<Entry>,
    /// The Templates folder's files, for New file.
    pub templates: Vec<OsString>,
    pub at: HashMap<OsString, Slot>,
    pub chosen: Chosen,
    hover: Option<OsString>,
    pub naming: Option<Naming>,
    /// The file to name once the folder is read, just made.
    pub name_next: Option<OsString>,
    /// The files to select once the folder is read, just put there.
    pub choose_next: Vec<OsString>,
    /// Files cut, drawn faint until they are pasted.
    pub cut: BTreeSet<OsString>,
    /// The last press on a file: when, and which.
    pressed: Option<(u32, OsString)>,
    /// A press on one of several selected files, which selects it alone
    /// when it is let go without a drag.
    alone: Option<OsString>,
    /// The drag under way, of these files or over them.
    pub drag: Drag,
    /// What was selected before the rectangle.
    boxed: Option<BTreeSet<OsString>>,
    typed: Option<(Instant, String)>,

    icons: Option<Icons>,
    previews: HashMap<OsString, Preview>,
    drawing_preview: bool,
    behind: Option<Behind>,
    /// Each name's lines at this size of icons.
    lines: HashMap<OsString, Vec<String>>,

    done: Option<Sender<Done>>,
    watch: Option<RegistrationToken>,
    settle: Option<RegistrationToken>,
    reading: bool,
    read_again: bool,

    pub surface: Option<LayerSurface>,
    /// The size asked for, and the place given with the last drawing.
    asked: (u32, u32),
    pub place: Option<Rect>,
    pub scale: i32,
    waiting: bool,
    pub dirty: bool,
    shown: Option<Buffer>,
    logged: String,
    /// Tells when the keyboard comes and goes ([`Listens`]).
    listens: Option<WlKeyboard>,
    /// The keyboard that reads the keys, from the first one on.
    keyboard: Option<WlKeyboard>,
    /// The keys pressed before that one read them.
    early: Early,
    /// Whether the surface has the keyboard.
    pub focused: bool,
    reader: Option<a11y::Reader>,

    /// Where the selection's menu opened, for Properties.
    pub menu_at: (i32, i32),
    /// What can be put back, the latest last.
    pub changes: Vec<Change>,
    /// The copies under way, by a number of their own.
    pub copying: HashMap<u32, Copying>,
    pub copy_id: u32,
}

impl Files {
    /// The path of the file called `name`.
    pub fn path(&self, name: &OsStr) -> PathBuf {
        self.dir.join(name)
    }

    pub fn entry(&self, name: &OsStr) -> Option<&Entry> {
        self.entries.iter().find(|e| e.name == name)
    }

    /// The files shown, down each column in turn.
    fn order(&self) -> Vec<OsString> {
        let mut names: Vec<_> = self.at.iter().map(|(n, slot)| (*slot, n.clone())).collect();
        names.sort();
        names.into_iter().map(|(_, n)| n).collect()
    }

    /// The selected files' paths, in the order shown.
    pub fn chosen_paths(&self) -> Vec<PathBuf> {
        self.order()
            .iter()
            .filter(|n| self.chosen.names.contains(*n))
            .map(|n| self.path(n))
            .collect()
    }

    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// Something shown changed.
    pub fn changed(&mut self) {
        self.dirty = true;
    }
}

/// The folder called `key` in `text`, a `user-dirs.dirs` file: an absolute
/// path, or one from `$HOME/`. `$HOME` itself means the person has none.
fn user_dir(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().rev().find_map(|line| {
        let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
        value.trim().strip_prefix('"')?.strip_suffix('"')
    })?;
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path.as_path() != home).then_some(path)
}

/// The person's folder `key` names in their `user-dirs.dirs`, else `name`
/// in their home; none without a home.
pub fn person_folder(key: &str, name: &str) -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
    let text = places::person_dir()
        .and_then(|edel| Some(edel.parent()?.join("user-dirs.dirs")))
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    Some(user_dir(&text, key, &home).unwrap_or_else(|| home.join(name)))
}

/// The average colour of `small`, the wallpaper made small, behind `rect`,
/// both measured on a screen `screen` big.
fn average(small: &Pixmap, screen: (f32, f32), rect: &Rect) -> Colour {
    let (w, h) = (small.width(), small.height());
    let scale = (w as f32 / screen.0, h as f32 / screen.1);
    let span = |from: f32, to: f32, most: u32| {
        let a = (from.max(0.0) as u32).min(most - 1);
        a..(to.ceil().max(0.0) as u32).clamp(a + 1, most)
    };
    let (mut sum, mut n) = ([0u32; 3], 0u32);
    for y in span(rect.y * scale.1, (rect.y + rect.h) * scale.1, h) {
        for x in span(rect.x * scale.0, rect.right() * scale.0, w) {
            if let Some(p) = small.pixel(x, y) {
                sum[0] += u32::from(p.red());
                sum[1] += u32::from(p.green());
                sum[2] += u32::from(p.blue());
                n += 1;
            }
        }
    }
    let part = |sum: u32| sum as f32 / n.max(1) as f32 / 255.0;
    Colour {
        r: part(sum[0]),
        g: part(sum[1]),
        b: part(sum[2]),
        a: 1.0,
    }
}

/// The least rectangle of whole pixels round `rects`; none without any.
pub fn around(rects: impl IntoIterator<Item = Rect>) -> Option<Rect> {
    let mut all = rects.into_iter();
    let first = all.next()?;
    let (l, t, r, b) = all.fold(
        (first.x, first.y, first.right(), first.y + first.h),
        |(l, t, r, b), x| (l.min(x.x), t.min(x.y), r.max(x.right()), b.max(x.y + x.h)),
    );
    let (l, t) = (l.floor(), t.floor());
    Some(Rect::new(l, t, r.ceil() - l, b.ceil() - t))
}

impl Shell {
    // ---- The settings, the folder and the threads ----

    /// Follows `desktop.files`, `desktop.icon_size` and the preset at start
    /// and after each change of the settings files; whether the files went
    /// on or off.
    pub(crate) fn files_follow(&mut self, machine: Option<&str>, person: Option<&str>) -> bool {
        let now = desktop_settings::chosen(machine, person);
        let was = self.files.on;
        let theme = edel::settings::icon_theme_in(machine, person);
        if self
            .files
            .icons
            .as_ref()
            .is_some_and(|i| i.theme() != theme)
        {
            self.files.icons = None;
            self.files.dirty = true;
        }
        if (now.icon_size, now.right) != (self.files.size, self.files.right) {
            self.files.size = now.icon_size;
            self.files.right = now.right;
            self.files.at.clear();
            self.files.lines.clear();
            self.files.previews.clear();
            self.files_arrange();
        }
        let dir = person_folder("XDG_DESKTOP_DIR", "Desktop");
        let on = now.files && dir.is_some();
        if on == was {
            return false;
        }
        if !on {
            self.files_off();
            eprintln!("edel-shell-ui: desktop files off");
            return true;
        }
        self.files.on = true;
        self.files.scale = 1;
        self.files.dir = dir.unwrap_or_default();
        self.files.state = places::person_state_dir()
            .map(|state| State::load(&state))
            .unwrap_or_default();
        eprintln!(
            "edel-shell-ui: desktop files on {}",
            self.files.dir.display()
        );
        self.files_read();
        true
    }

    /// Lets go of everything the files hold.
    fn files_off(&mut self) {
        self.files_let_go();
        self.files_drop_surface();
        let files = std::mem::take(&mut self.files);
        for token in [files.watch, files.settle].into_iter().flatten() {
            self.handle.remove(token);
        }
        // The threads' channel is the loop's; it is kept for the next time.
        self.files.done = files.done;
        self.files.size = files.size;
        self.files.right = files.right;
    }

    /// Runs `work` on a thread of its own and `then` with its result on the
    /// event loop.
    pub(crate) fn files_work<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Shell, T) + Send + 'static,
    ) {
        if self.files.done.is_none() {
            let (send, results) = channel::channel::<Done>();
            let inserted = self
                .handle
                .insert_source(results, |event, _, shell: &mut Shell| {
                    if let channel::Event::Msg(done) = event {
                        done(shell);
                    }
                });
            if let Err(e) = inserted {
                eprintln!("edel-shell-ui: {}", messages::desktop_files_stuck(e));
                return;
            }
            self.files.done = Some(send);
        }
        let Some(send) = self.files.done.clone() else {
            return;
        };
        let started = std::thread::Builder::new()
            .name("desktop files".into())
            .spawn(move || {
                let result = work();
                let _ = send.send(Box::new(move |shell: &mut Shell| then(shell, result)));
            });
        if let Err(e) = started {
            eprintln!("edel-shell-ui: {}", messages::desktop_files_stuck(e));
        }
    }

    /// Reads the folder, one reading at a time: news that comes meanwhile
    /// is one more after it.
    pub(crate) fn files_read(&mut self) {
        if !self.files.on {
            return;
        }
        if self.files.reading {
            self.files.read_again = true;
            return;
        }
        self.files.reading = true;
        let dir = self.files.dir.clone();
        let models = person_folder("XDG_TEMPLATES_DIR", "Templates");
        let first = self.files.watch.is_none();
        self.files_work(
            move || {
                if first && let Err(e) = std::fs::create_dir_all(&dir) {
                    return Err(e);
                }
                let read = model::read(&dir)?;
                Ok((
                    read,
                    models.map(|m| model::templates(&m)).unwrap_or_default(),
                ))
            },
            |shell, read| {
                shell.files.reading = false;
                if !shell.files.on {
                    return;
                }
                if shell.files.watch.is_none() {
                    shell.files_watch();
                }
                match read {
                    Ok(((entries, over), templates)) => {
                        if over > 0 {
                            eprintln!("edel-shell-ui: {}", messages::desktop_files_many(over));
                        }
                        shell.files.templates = templates;
                        shell.files_take(entries);
                    }
                    Err(e) => eprintln!("edel-shell-ui: {}", messages::desktop_not_read(e)),
                }
                if std::mem::take(&mut shell.files.read_again) {
                    shell.files_read();
                }
            },
        );
    }

    /// Asks the kernel to tell of changes in the folder. What changed
    /// between the first reading and now is read once more.
    fn files_watch(&mut self) {
        let watch = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).and_then(|fd| {
            let what = WatchFlags::CREATE
                | WatchFlags::DELETE
                | WatchFlags::MOVED_FROM
                | WatchFlags::MOVED_TO
                | WatchFlags::CLOSE_WRITE
                | WatchFlags::DELETE_SELF
                | WatchFlags::MOVE_SELF
                | WatchFlags::ONLYDIR;
            inotify::add_watch(&fd, &self.files.dir, what).map(|_| fd)
        });
        let fd = match watch {
            Ok(fd) => fd,
            Err(e) => {
                eprintln!("edel-shell-ui: {}", messages::desktop_not_watched(e));
                return;
            }
        };
        let source = Generic::new(fd, Interest::READ, Mode::Level);
        let inserted = self
            .handle
            .insert_source(source, |_, fd, shell: &mut Shell| {
                let mut buffer = [std::mem::MaybeUninit::uninit(); 4096];
                let mut reader = inotify::Reader::new(&**fd, &mut buffer);
                let mut gone = false;
                while let Ok(event) = reader.next() {
                    use inotify::ReadFlags;
                    gone |= event
                        .events()
                        .intersects(ReadFlags::IGNORED | ReadFlags::MOVE_SELF);
                }
                shell.files_settle();
                if gone {
                    // The folder itself went: made and watched afresh.
                    shell.files.watch = None;
                    return Ok(PostAction::Remove);
                }
                Ok(PostAction::Continue)
            });
        match inserted {
            Ok(token) => {
                self.files.watch = Some(token);
                self.files_settle();
            }
            Err(e) => eprintln!("edel-shell-ui: {}", messages::desktop_not_watched(e)),
        }
    }

    /// Reads the folder once it has rested.
    fn files_settle(&mut self) {
        if self.files.settle.is_some() {
            return;
        }
        self.files.settle = self
            .handle
            .insert_source(Timer::from_duration(SETTLE), |_, _, shell: &mut Shell| {
                shell.files.settle = None;
                shell.files_read();
                TimeoutAction::Drop
            })
            .ok();
    }

    /// The folder holds `entries` now.
    fn files_take(&mut self, mut entries: Vec<Entry>) {
        model::sort(&mut entries, self.files.state.sorted());
        let files = &mut self.files;
        files.chosen.keep(&entries);
        let there = |n: &OsString| entries.iter().any(|e| e.name == *n);
        files.at.retain(|n, _| there(n));
        files.lines.retain(|n, _| there(n));
        files.previews.retain(|n, _| there(n));
        files.cut.retain(there);
        files.hover.take_if(|n| !there(n));
        files.naming.take_if(|n| !there(&n.name));
        let fresh: Vec<OsString> = std::mem::take(&mut files.choose_next);
        let fresh: Vec<OsString> = fresh.into_iter().filter(there).collect();
        if !fresh.is_empty() {
            files.chosen.lead = fresh.first().cloned();
            files.chosen.names = fresh.into_iter().collect();
        }
        let name = files.name_next.take_if(|n| there(n));
        files.entries = entries;
        self.files_arrange();
        if let Some(name) = name {
            self.files_name(&name);
        }
        self.draw_files();
        self.files_next_preview();
    }

    // ---- Where everything lies ----

    /// The sizes the icons are drawn with now.
    fn files_sizes(&self) -> Sizes {
        model::sizes(self.files.size, draw::line_height(&self.tokens))
    }

    /// The slots of the first screen's usable area, once it is known.
    pub(crate) fn files_grid(&mut self) -> Option<Grid> {
        let area = self.desktops.first()?.area()?;
        let area = (area.0 as f32, area.1 as f32);
        let at = lock::widgets_layout(
            area.0,
            area.1,
            &self.tokens,
            &self.desktop_parts,
            &mut self.text,
        );
        let clocks = at.clocks.iter().filter_map(|one| one.rect);
        let avoid = at.date.into_iter().chain(clocks).collect();
        Some(Grid::new(area, self.files_sizes(), self.files.right, avoid))
    }

    /// Gives every file its slot, those that have one keeping it.
    pub(crate) fn files_arrange(&mut self) {
        let Some(grid) = self.files_grid() else {
            return;
        };
        let files = &mut self.files;
        files.at = model::arrange(&files.entries, &files.state.places, &files.at, &grid);
        files.dirty = true;
    }

    /// The slot at the point `at`, in the global logical space.
    pub(crate) fn files_slot_at(&mut self, at: (i32, i32)) -> Option<Slot> {
        let origin = self.files_origin();
        let grid = self.files_grid()?;
        let taken = self.files.at.values().copied().collect();
        let (x, y) = ((at.0 - origin.0) as f32, (at.1 - origin.1) as f32);
        grid.nearest(x, y, &taken)
    }

    /// The person put `name` in `slot`: it stands there from now on.
    pub(crate) fn files_place(&mut self, name: &OsStr, slot: Slot) {
        let name = name.to_string_lossy().into_owned();
        self.files.state.places.insert(name, slot);
    }

    /// Lines every file up again in the chosen order.
    pub(crate) fn files_line_up(&mut self) {
        let sort = self.files.state.sorted();
        model::sort(&mut self.files.entries, sort);
        self.files.at.clear();
        self.files_arrange();
        self.draw_files();
    }

    /// The first screen's usable area is known or changed.
    pub(crate) fn files_area(&mut self) {
        if self.files.on {
            self.files_arrange();
            self.draw_files();
            self.files_next_preview();
        }
    }

    /// A new look: the names are measured and everything drawn again.
    pub(crate) fn files_redraw(&mut self) {
        self.files.lines.clear();
        self.files_arrange();
        self.draw_files();
    }

    /// Where the first screen's usable area starts, in the global logical
    /// space: past the panels at its top.
    pub(crate) fn files_origin(&self) -> (i32, i32) {
        let origin = self
            .desktops
            .first()
            .and_then(|d| self.outputs.info(d.output()))
            .and_then(|info| info.logical_position)
            .unwrap_or_default();
        let first = self.desktops.first().map(|d| d.output());
        let above: i32 = self
            .panels
            .iter()
            .filter(|p| p.edge == Edge::Top)
            .filter(|p| {
                p.output
                    .as_ref()
                    .or(p.entered.as_ref())
                    .is_none_or(|o| Some(o) == first)
            })
            .map(|p| self.panel_zone(p))
            .sum();
        (origin.0, origin.1 + above)
    }

    /// How much of the screen `panel` keeps free: nothing for a dock that
    /// hides while a window covers it.
    fn panel_zone(&self, panel: &crate::Panel) -> i32 {
        let hides = |spec: &edel::presets::Panel| {
            spec.edge == panel.edge && spec.style == panel.style && spec.hide == Hide::Covered
        };
        if panel.style == Style::Dock && self.panel_specs.iter().any(hides) {
            return 0;
        }
        self.panel_depth(panel.style, panel.size, panel.floating)
    }

    /// What lies behind `rect` of the usable area.
    fn files_behind(&self, rect: &Rect) -> Colour {
        match &self.wallpaper {
            Wallpaper::Background => self.tokens.backdrop_deep,
            Wallpaper::Colour(colour) => *colour,
            Wallpaper::Picture(_) => {
                let small = self.files.behind.as_ref().and_then(|b| b.small.as_ref());
                let screen = self.desktops.first().and_then(|d| {
                    let info = self.outputs.info(d.output())?;
                    Some((info.logical_position?, info.logical_size?))
                });
                let (Some(small), Some(((x, y), (w, h)))) = (small, screen) else {
                    return self.tokens.backdrop_deep;
                };
                let origin = self.files_origin();
                let mut rect = *rect;
                rect.x += (origin.0 - x) as f32;
                rect.y += (origin.1 - y) as f32;
                average(small, (w as f32, h as f32), &rect)
            }
        }
    }

    /// Makes the wallpaper small on a thread when it is a picture not made
    /// small yet; the names are drawn again once it is.
    fn files_follow_wallpaper(&mut self) {
        let Wallpaper::Picture(path) = &self.wallpaper else {
            self.files.behind = None;
            return;
        };
        if self.files.behind.as_ref().is_some_and(|b| b.of == *path) {
            return;
        }
        let size = self
            .desktops
            .first()
            .and_then(|d| self.outputs.info(d.output())?.logical_size)
            .unwrap_or((16, 9));
        let tall = (BEHIND_WIDE as i32 * size.1 / size.0.max(1)).clamp(1, 512) as u32;
        let path = path.clone();
        self.files.behind = Some(Behind {
            of: path.clone(),
            small: None,
        });
        let from = path.clone();
        self.files_work(
            move || edel::pictures::load(&from, (BEHIND_WIDE, tall)),
            move |shell, small| {
                if let Some(behind) = shell.files.behind.as_mut().filter(|b| b.of == path) {
                    behind.small = small.ok();
                    shell.files.dirty = true;
                    shell.draw_files();
                }
            },
        );
    }

    // ---- Small pictures ----

    /// Draws the next picture file's small picture on a thread, one at a
    /// time, until every picture shown has one.
    fn files_next_preview(&mut self) {
        if self.files.drawing_preview || self.files.surface.is_none() {
            return;
        }
        let px = (self.files_sizes().icon * self.files.scale.max(1) as f32) as u32;
        let files = &self.files;
        let next = files.entries.iter().find(|e| {
            e.kind == Kind::Picture
                && e.size <= PICTURE_MOST
                && edel::pictures::reads(Path::new(&e.name))
                && files.at.contains_key(&e.name)
                && files
                    .previews
                    .get(&e.name)
                    .is_none_or(|p| p.changed != e.changed || p.px != px)
        });
        let Some(next) = next else {
            return;
        };
        let (name, changed, path) = (next.name.clone(), next.changed, files.path(&next.name));
        self.files.drawing_preview = true;
        self.files_work(
            move || edel::pictures::fit(&path, (px, px)).ok(),
            move |shell, picture| {
                shell.files.drawing_preview = false;
                let preview = Preview {
                    changed,
                    px,
                    picture,
                };
                shell.files.previews.insert(name, preview);
                shell.files.dirty = true;
                shell.draw_files();
                shell.files_next_preview();
            },
        );
    }

    // ---- The surface ----

    pub(crate) fn is_files(&self, surface: &wl_surface::WlSurface) -> bool {
        self.files
            .surface
            .as_ref()
            .is_some_and(|s| s.wl_surface() == surface)
    }

    /// Lets go of the surface: its screen goes, or the files do.
    pub(crate) fn files_drop_surface(&mut self) {
        if let Some(surface) = self.files.surface.take() {
            desktop::let_go(surface);
        }
        self.files.place = None;
        self.files.asked = (0, 0);
        self.files.waiting = false;
        self.files.shown = None;
        self.files.reader = None;
        self.files.focused = false;
        self.files_let_go();
    }

    /// The compositor showed the last drawing, or gave the size asked for.
    pub(crate) fn files_settled(&mut self) {
        self.files.waiting = false;
        self.draw_files();
    }

    pub(crate) fn files_scaled(&mut self, factor: i32) {
        let factor = factor.clamp(1, 4);
        if factor != self.files.scale {
            self.files.scale = factor;
            self.files.dirty = true;
            self.draw_files();
            self.files_next_preview();
        }
    }

    /// Where the parts of the file in `slot` lie that take the pointer: its
    /// icon with a little room, and its name.
    fn files_parts(&self, name: &OsStr, slot: &Rect) -> [Rect; 2] {
        let icon = draw::picture_at(slot, self.files_sizes().icon);
        let lines = self.files.lines.get(name).map_or(1, Vec::len) as f32;
        let top = icon.y + icon.h;
        let tall = lines * draw::line_height(&self.tokens) + 6.0;
        [
            Rect::new(icon.x - 6.0, slot.y + 1.0, icon.w + 12.0, top - slot.y),
            Rect::new(slot.x + 4.0, top, slot.w - 8.0, tall),
        ]
    }

    /// The parts of the file in `slot` a press meets: once it is selected,
    /// all of its light, so a right click on that opens the file's menu.
    fn files_meets(&self, name: &OsStr, slot: &Rect) -> [Rect; 2] {
        let [icon, words] = self.files_parts(name, slot);
        if !self.files.chosen.names.contains(name) {
            return [icon, words];
        }
        let light = Rect::new(slot.x, slot.y, slot.w, words.y + words.h - slot.y);
        [light, words]
    }

    /// Draws the files if what they show changed and the compositor has
    /// shown the last drawing. A new size is asked for first, and the place
    /// changes only with the drawing that fits it, so nothing jumps.
    pub(crate) fn draw_files(&mut self) {
        if !self.files.on || !self.files.dirty || self.files.waiting {
            return;
        }
        let Some(grid) = self.files_grid() else {
            return;
        };
        self.files_follow_wallpaper();
        let sizes = self.files_sizes();
        for e in &self.files.entries {
            if !self.files.lines.contains_key(&e.name) {
                let lines = draw::lines(&e.label(), sizes.cell.0, &self.tokens, &mut self.text);
                self.files.lines.insert(e.name.clone(), lines);
            }
        }
        let slots: Vec<(usize, Rect)> = self
            .files
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| Some((i, grid.rect(*self.files.at.get(&e.name)?))))
            .collect();
        let field = self.files.naming.as_ref().and_then(|naming| {
            let slot = grid.rect(*self.files.at.get(&naming.name)?);
            let size = self.tokens.panel_text_size as f32;
            let typed = self.text.line(&naming.field.text, size).width;
            let wide = grid.area.0;
            Some(draw::field_at(&slot, sizes.icon, wide, typed, &self.tokens))
        });
        // With no files the first slot keeps the surface, which takes the
        // keys on an empty desktop.
        let used = slots.iter().map(|(_, r)| *r).chain(field);
        let place = around(used).unwrap_or_else(|| grid.rect((0, 0)));
        if self.files.surface.is_none() && !self.files_make_surface() {
            return;
        }
        let Some(surface) = &self.files.surface else {
            return;
        };
        let size = (place.w as u32, place.h as u32);
        if self.files.asked != size {
            surface.set_size(size.0, size.1);
            surface.commit();
            self.files.asked = size;
            self.files.waiting = true;
            return;
        }
        let scale = self.files.scale.max(1);
        let (w, h) = (size.0 * scale as u32, size.1 * scale as u32);
        let Some(mut pixmap) = Pixmap::new(w, h) else {
            return;
        };
        self.files_paint(&mut pixmap, &slots, &place, false);
        if let (Some(at), Some(naming)) = (field, &self.files.naming) {
            let at = Rect::new(at.x - place.x, at.y - place.y, at.w, at.h);
            draw::field(
                &mut pixmap,
                at,
                &naming.field,
                naming.wrong,
                &self.tokens,
                &mut self.text,
                scale as f32,
            );
        }
        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(w as i32, h as i32, w as i32 * 4, wl_shm::Format::Argb8888)
        else {
            return;
        };
        paint::to_argb(&pixmap, canvas);
        let region = Region::new(&self.compositor).ok();
        if let Some(region) = &region {
            let shown = |r: &Rect| {
                (
                    (r.x - place.x) as i32,
                    (r.y - place.y) as i32,
                    r.w as i32,
                    r.h as i32,
                )
            };
            for (i, slot) in &slots {
                for part in self.files_meets(&self.files.entries[*i].name, slot) {
                    let (x, y, w, h) = shown(&part);
                    region.add(x, y, w, h);
                }
            }
            if let Some(field) = &field {
                let (x, y, w, h) = shown(field);
                region.add(x, y, w, h);
            }
        }
        let Some(surface) = &self.files.surface else {
            return;
        };
        if self.files.place != Some(place) {
            surface.set_margin(place.y as i32, 0, 0, place.x as i32);
        }
        let wl = surface.wl_surface();
        wl.set_input_region(region.as_ref().map(Region::wl_region));
        wl.set_buffer_scale(scale);
        wl.damage_buffer(0, 0, w as i32, h as i32);
        if let Err(e) = buffer.attach_to(wl) {
            let why = messages::desktop_not_drawn(format!("{e:#}"));
            eprintln!("edel-shell-ui: {why}");
            return;
        }
        wl.frame(&self.qh, FrameCallbackData(wl.clone()));
        surface.commit();
        self.files.place = Some(place);
        self.files.waiting = true;
        self.files.dirty = false;
        if let Some(old) = self.files.shown.replace(buffer) {
            self.spent.push(old);
        }
        self.files_log(&slots, &grid);
        self.files_tell_reader(&slots, &place);
        self.files_next_preview();
    }

    /// Makes the surface on the first screen; whether there is one now.
    fn files_make_surface(&mut self) -> bool {
        let Some(screen) = self.desktops.first() else {
            return false;
        };
        let surface = self.compositor.create_surface(&self.qh);
        let surface = self.layers.create_layer_surface(
            &self.qh,
            surface,
            Layer::Background,
            Some(NAMESPACE),
            Some(screen.output()),
        );
        surface.set_anchor(Anchor::TOP | Anchor::LEFT);
        surface.set_exclusive_zone(0);
        surface.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        self.files.surface = Some(surface);
        self.files.reader = Some(a11y::Reader::new(tr("Desktop")));
        self.files_listen();
        true
    }

    /// Draws the files in `slots` into `pixmap`, whose corner is `place`'s;
    /// `held`, they are the picture a drag carries.
    pub(crate) fn files_paint(
        &mut self,
        pixmap: &mut Pixmap,
        slots: &[(usize, Rect)],
        place: &Rect,
        held: bool,
    ) {
        let sizes = self.files_sizes();
        let s = self.files.scale.max(1) as f32;
        let px = (sizes.icon * s) as u32;
        let behind: Vec<Colour> = slots
            .iter()
            .map(|(i, slot)| {
                let [_, name] = self.files_parts(&self.files.entries[*i].name, slot);
                self.files_behind(&name)
            })
            .collect();
        let mut icons = self.files.icons.take().unwrap_or_else(|| {
            let (machine, person) = crate::settings_texts();
            let theme = edel::settings::icon_theme_in(machine.as_deref(), person.as_deref());
            Icons::of_files(edel::apps::data_dirs(), &theme)
        });
        let files = &self.files;
        for ((i, slot), behind) in slots.iter().zip(behind) {
            let e = &files.entries[*i];
            let preview = files.previews.get(&e.name).and_then(|p| p.picture.as_ref());
            let app = e.app.as_ref().and_then(|app| app.icon.as_deref());
            let icon = app.and_then(|name| self.icons.get(name, px).cloned());
            let naming = files.naming.as_ref().is_some_and(|n| n.name == e.name);
            let one = draw::Shown {
                at: Rect::new(slot.x - place.x, slot.y - place.y, slot.w, slot.h),
                lines: match files.lines.get(&e.name) {
                    Some(lines) if !naming => lines,
                    _ => &[],
                },
                picture: preview
                    .or(icon.as_ref())
                    .or_else(|| icons.get(e.kind.icon(), px)),
                preview: preview.is_some(),
                link: e.to.is_some(),
                chosen: !held && files.chosen.names.contains(&e.name)
                    || files.drag.into.as_ref() == Some(&e.name),
                hover: !held && files.hover.as_ref() == Some(&e.name),
                strength: match (held, files.cut.contains(&e.name)) {
                    (true, _) => draw::HELD,
                    (_, true) => draw::CUT,
                    _ => 1.0,
                },
                lead: !held
                    && files.focused
                    && files.chosen.lead.as_ref() == Some(&e.name)
                    && !files.chosen.names.contains(&e.name),
                behind,
            };
            draw::file(pixmap, &one, sizes.icon, &self.tokens, &mut self.text, s);
        }
        self.files.icons = Some(icons);
    }

    /// The line CI reads, when it changed.
    fn files_log(&mut self, slots: &[(usize, Rect)], grid: &Grid) {
        let list: Vec<String> = slots
            .iter()
            .map(|(i, r)| {
                let name = self.files.entries[*i].label();
                format!("{name} {:.0}+{:.0}+{:.0}x{:.0}", r.x, r.y, r.w, r.h)
            })
            .collect();
        let line = format!(
            "desktop files places {:.0}x{:.0}: {}",
            grid.area.0,
            grid.area.1,
            if list.is_empty() {
                "none".to_owned()
            } else {
                list.join(", ")
            }
        );
        if line != self.files.logged {
            eprintln!("edel-shell-ui: {line}");
            self.files.logged = line;
        }
    }

    /// Tells a screen reader the files, which are selected and where the
    /// keys are.
    fn files_tell_reader(&mut self, slots: &[(usize, Rect)], place: &Rect) {
        let files = &mut self.files;
        let Some(reader) = &mut files.reader else {
            return;
        };
        let mut focus = None;
        let mut items: Vec<Item> = Vec::with_capacity(slots.len());
        for (n, (i, r)) in slots.iter().enumerate() {
            let e = &files.entries[*i];
            if files.chosen.lead.as_ref() == Some(&e.name) {
                focus = Some(n);
            }
            let (x, y) = (f64::from(r.x - place.x), f64::from(r.y - place.y));
            items.push(Item {
                role: Role::ListBoxOption,
                label: format!("{}, {}", e.label(), e.kind.words()),
                bounds: accesskit::Rect::new(x, y, x + f64::from(r.w), y + f64::from(r.h)),
                children: Vec::new(),
                toggled: Some(files.chosen.names.contains(&e.name)),
                value: None,
                value_text: None,
                disabled: false,
            });
        }
        if let Some(naming) = &files.naming {
            focus = Some(items.len());
            items.push(Item {
                role: Role::TextInput,
                label: tr("Name").to_string(),
                bounds: accesskit::Rect::new(0.0, 0.0, f64::from(place.w), f64::from(place.h)),
                children: Vec::new(),
                toggled: None,
                value: None,
                value_text: Some(naming.field.text.clone()),
                disabled: false,
            });
        }
        let size = (f64::from(place.w), f64::from(place.h));
        reader.update_focused(size, items, focus);
    }

    // ---- The pointer ----

    /// The file at `x`, `y` of the surface.
    pub(crate) fn files_hit(&mut self, x: f32, y: f32) -> Option<OsString> {
        let place = self.files.place?;
        let grid = self.files_grid()?;
        let (x, y) = (x + place.x, y + place.y);
        self.files.at.iter().find_map(|(name, slot)| {
            let parts = self.files_meets(name, &grid.rect(*slot));
            parts.iter().any(|r| r.contains(x, y)).then(|| name.clone())
        })
    }

    pub(crate) fn files_pointer(&mut self, event: &PointerEvent) {
        let (x, y) = (event.position.0 as f32, event.position.1 as f32);
        match &event.kind {
            PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                self.files_listen();
                if self.files_drag_begin(x, y) {
                    return;
                }
                let over = self.files_hit(x, y);
                self.files_hover(over);
            }
            PointerEventKind::Leave { .. } => {
                self.files_hover(None);
                self.files.alone = None;
                self.files.drag.press = None;
            }
            PointerEventKind::Press {
                button,
                time,
                serial,
            } => {
                self.close_popups();
                let Some(name) = self.files_hit(x, y) else {
                    return;
                };
                if self.files.naming.as_ref().is_some_and(|n| n.name == name) {
                    return;
                }
                self.files_named(false);
                if *button == BTN_LEFT {
                    self.files.drag.press = Some((x, y, *serial));
                    self.files_press(name, *time);
                } else if *button == BTN_RIGHT {
                    if !self.files.chosen.names.contains(&name) {
                        self.files.chosen.press(&name, &[], false, false);
                    }
                    self.files.dirty = true;
                    self.draw_files();
                    let place = self.files.place.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
                    let origin = self.files_origin();
                    let (x, y) = ((x + place.x) as i32, (y + place.y) as i32);
                    self.files_menu(origin.0 + x, origin.1 + y);
                }
            }
            PointerEventKind::Release { button, .. } if *button == BTN_LEFT => {
                self.files.drag.press = None;
                if let Some(name) = self.files.alone.take() {
                    self.files.chosen.press(&name, &[], false, false);
                    self.files.dirty = true;
                    self.draw_files();
                }
            }
            _ => {}
        }
    }

    /// The left button went down on `name`: a second press soon after opens
    /// it, one with Ctrl or Shift selects more.
    fn files_press(&mut self, name: OsString, time: u32) {
        let (ctrl, shift) = (self.ctrl, self.shift);
        let again = self
            .files
            .pressed
            .take()
            .is_some_and(|(at, last)| last == name && time.wrapping_sub(at) < DOUBLE_PRESS);
        if again && !ctrl && !shift {
            self.files.alone = None;
            self.files.drag.press = None;
            self.files_open();
            return;
        }
        self.files.pressed = Some((time, name.clone()));
        let several = self.files.chosen.names.len() > 1;
        if several && self.files.chosen.names.contains(&name) && !ctrl && !shift {
            // It may become a drag of all of them.
            self.files.alone = Some(name);
            return;
        }
        let order = self.files.order();
        self.files.chosen.press(&name, &order, ctrl, shift);
        self.files.dirty = true;
        self.draw_files();
    }

    fn files_hover(&mut self, over: Option<OsString>) {
        if self.files.hover != over {
            self.files.hover = over;
            self.files.dirty = true;
            self.draw_files();
        }
    }

    /// The compositor's selection rectangle over the desktop, from the
    /// usable area's corner: a press on the empty desktop first, which lets
    /// go of what was selected unless Ctrl is held, then what it touches.
    pub(crate) fn files_boxed(&mut self, (x, y, w, h): (i32, i32, i32, i32), done: bool) {
        if !self.files.on {
            return;
        }
        if self.files.boxed.is_none() {
            self.files_named(false);
            let kept = if self.ctrl {
                self.files.chosen.names.clone()
            } else {
                BTreeSet::new()
            };
            self.files.boxed = Some(kept);
        }
        let Some(grid) = self.files_grid() else {
            return;
        };
        let rect = Rect::new(x as f32, y as f32, w as f32, h as f32);
        let mut names = self.files.boxed.clone().unwrap_or_default();
        if w > 0 || h > 0 {
            for (name, slot) in &self.files.at {
                let parts = self.files_parts(name, &grid.rect(*slot));
                if parts.iter().any(|part| model::overlap(part, &rect)) {
                    names.insert(name.clone());
                }
            }
        }
        if done {
            self.files.boxed = None;
        }
        if names != self.files.chosen.names {
            self.files.chosen.lead = names.first().cloned();
            self.files.chosen.names = names;
            self.files.dirty = true;
            self.draw_files();
        }
    }

    // ---- The keyboard ----

    /// Waits for the keys while the files show, as the compositor gives them
    /// the keys whenever no window has them.
    fn files_listen(&mut self) {
        if self.files.listens.is_none()
            && let Some(seat) = self.seat.seats().next()
        {
            self.files.listens = Some(seat.get_keyboard(&self.qh, Listens));
        }
    }

    /// Lets go of the keyboard that reads the files' keys.
    fn files_let_go(&mut self) {
        if let Some(keyboard) = self.files.keyboard.take() {
            self.let_go(&keyboard);
        }
    }

    pub(crate) fn is_files_keyboard(&self, keyboard: &WlKeyboard) -> bool {
        self.files.keyboard.as_ref() == Some(keyboard)
    }

    /// Reads the keys from now on.
    fn files_read_keys(&mut self) {
        if self.files.keyboard.is_none() {
            self.files.early.reading = false;
            self.files.keyboard = self.grab_keyboard("desktop's files", Shell::files_key);
        }
    }

    /// The keyboard that reads the keys got the layout: the keys pressed
    /// before it are read with it.
    pub(crate) fn files_keymap(&mut self, keyboard: &WlKeyboard, keymap: Keymap<'_>) {
        if self.is_files_keyboard(keyboard) && !self.files.early.keys.is_empty() {
            self.files.early.keymap = Some(keymap.as_string());
        }
    }

    /// The keyboard that reads the keys has them from here on: the ones
    /// pressed before go first.
    pub(crate) fn files_keys_begin(&mut self, keyboard: &WlKeyboard) {
        if !self.is_files_keyboard(keyboard) {
            return;
        }
        self.files.early.reading = true;
        for (event, ctrl, shift) in self.files.early.take() {
            (self.ctrl, self.shift) = (ctrl, shift);
            self.files_key(event);
        }
    }

    /// The surface got the keyboard, or lost it.
    fn files_focus(&mut self, on: bool) {
        self.files.focused = on;
        if !on {
            self.files_named(false);
            self.files_let_go();
            self.files.early = Early::default();
        } else if self.files.naming.is_some() {
            // An accent typed first is composed by this one alone.
            self.files_read_keys();
        }
        self.files.dirty = true;
        self.draw_files();
    }

    /// A key while the files have the keyboard.
    pub(crate) fn files_key(&mut self, event: KeyEvent) {
        if !self.files.focused {
            return;
        }
        let (ctrl, shift) = (self.ctrl, self.shift);
        if let Some(naming) = &mut self.files.naming {
            match naming
                .field
                .key(event.keysym, event.utf8.as_deref(), shift, ctrl)
            {
                Typed::Nothing => return,
                Typed::Changed => naming.wrong = false,
                Typed::Done => return self.files_named(true),
                Typed::Dropped => self.files.naming = None,
            }
            self.files.dirty = true;
            return self.draw_files();
        }
        let step = match event.keysym {
            Keysym::Left => Some((-1, 0)),
            Keysym::Right => Some((1, 0)),
            Keysym::Up => Some((0, -1)),
            Keysym::Down => Some((0, 1)),
            _ => None,
        };
        if let Some((dx, dy)) = step {
            let next = match &self.files.chosen.lead {
                Some(from) => model::next(&self.files.at, from, dx, dy),
                None => self.files.order().first().cloned(),
            };
            return self.files_go(next, shift);
        }
        match event.keysym {
            Keysym::Home => {
                let first = self.files.order().first().cloned();
                self.files_go(first, shift);
            }
            Keysym::End => {
                let last = self.files.order().last().cloned();
                self.files_go(last, shift);
            }
            Keysym::Return | Keysym::KP_Enter => self.files_open(),
            Keysym::Escape => {
                self.files.chosen.clear();
                self.files.cut.clear();
                self.files.dirty = true;
                self.draw_files();
            }
            Keysym::Menu => self.files_key_menu(),
            Keysym::F10 if shift => self.files_key_menu(),
            Keysym::Delete | Keysym::KP_Delete => self.files_do("trash"),
            Keysym::F2 => self.files_do("rename"),
            Keysym::F5 => self.files_refresh(),
            _ if ctrl => match event.keysym {
                Keysym::a | Keysym::A => {
                    self.files.chosen.names = self.files.at.keys().cloned().collect();
                    self.files.dirty = true;
                    self.draw_files();
                }
                Keysym::c | Keysym::C => self.files_do("copy"),
                Keysym::x | Keysym::X => self.files_do("cut"),
                Keysym::v | Keysym::V => self.files_paste(),
                Keysym::z | Keysym::Z => self.files_undo(),
                Keysym::n | Keysym::N if shift => self.files_new("new-folder"),
                _ => {}
            },
            _ => {
                if let Some(text) = event.utf8.filter(|t| !t.chars().any(char::is_control)) {
                    self.files_type(&text);
                }
            }
        }
    }

    /// The keys move to `name`, or with Shift select up to it.
    fn files_go(&mut self, name: Option<OsString>, shift: bool) {
        let Some(name) = name else {
            return;
        };
        let order = self.files.order();
        self.files.chosen.press(&name, &order, false, shift);
        self.files.dirty = true;
        self.draw_files();
    }

    /// Letters typed go to the first file whose name starts with them.
    fn files_type(&mut self, text: &str) {
        let now = Instant::now();
        let mut typed = match self.files.typed.take() {
            Some((at, typed)) if now - at < TYPING => typed,
            _ => String::new(),
        };
        typed.push_str(&text.to_lowercase());
        let found = self
            .files
            .order()
            .into_iter()
            .find(|n| n.to_string_lossy().to_lowercase().starts_with(&typed));
        self.files.typed = Some((now, typed));
        self.files_go(found, false);
    }

    /// The menu key: the selection's menu under its file, or the desktop's
    /// in the usable area's corner.
    fn files_key_menu(&mut self) {
        let origin = self.files_origin();
        let lead = self.files.chosen.lead.as_ref();
        let slot = lead.and_then(|lead| self.files.at.get(lead)).copied();
        match (slot, self.files_grid()) {
            (Some(slot), Some(grid)) if !self.files.chosen.names.is_empty() => {
                let r = grid.rect(slot);
                let (x, y) = ((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32);
                self.files_menu(origin.0 + x, origin.1 + y);
            }
            _ => self.desktop_menu_shown(origin.0 + 24, origin.1 + 24),
        }
    }

    /// `old` is called `new` now, and stays where it stands.
    pub(crate) fn files_renamed(&mut self, old: &OsStr, new: &OsStr) {
        let files = &mut self.files;
        if let Some(e) = files.entries.iter_mut().find(|e| e.name == old) {
            if e.app.is_none() {
                e.kind = Kind::of(new, e.kind == Kind::Folder);
            }
            e.name = new.to_owned();
        }
        if let Some(slot) = files.at.remove(old) {
            files.at.insert(new.to_owned(), slot);
        }
        if let Some(preview) = files.previews.remove(old) {
            files.previews.insert(new.to_owned(), preview);
        }
        files.lines.remove(old);
        if files.chosen.names.remove(old) {
            files.chosen.press(new, &[], false, false);
        }
        let (old, new) = (old.to_string_lossy(), new.to_string_lossy());
        let placed = files.state.places.remove(old.as_ref());
        if let Some(slot) = placed {
            files.state.places.insert(new.into_owned(), slot);
            self.files_keep_state();
        }
        self.files.dirty = true;
        self.draw_files();
    }

    /// Lets every file but the dragged ones find its slot anew, and draws
    /// the small pictures again.
    pub(crate) fn files_forget_shown(&mut self) {
        self.files.at.clear();
        self.files.previews.clear();
    }

    /// Starts typing the name of `name`.
    pub(crate) fn files_name(&mut self, name: &OsStr) {
        let Some(e) = self.files.entry(name) else {
            return;
        };
        // A name that is not plain text cannot be typed back whole.
        let Some(text) = name.to_str() else {
            return;
        };
        let field = NameField::new(text, e.kind == Kind::Folder);
        self.files.chosen.press(name, &[], false, false);
        self.files.naming = Some(Naming {
            name: name.to_owned(),
            field,
            wrong: false,
        });
        if self.files.focused {
            self.files_read_keys();
        }
        self.files.dirty = true;
        self.draw_files();
    }
}

/// The keys pressed on the desktop before the keyboard that reads them has
/// them, so that a quick first tap is not lost on a slow machine.
#[derive(Default)]
struct Early {
    /// Each key's code, as xkb counts them, with Ctrl, Shift and the like
    /// as they were: held down, latched and locked, then the layout.
    keys: Vec<(u32, [u32; 4])>,
    mods: [u32; 4],
    keymap: Option<String>,
    /// Whether the keyboard that reads the keys has them.
    reading: bool,
}

impl Early {
    /// The keys, read with the layout, each with whether Ctrl and Shift
    /// were down.
    fn take(&mut self) -> Vec<(KeyEvent, bool, bool)> {
        let keys = std::mem::take(&mut self.keys);
        let Some(keymap) = self.keymap.take() else {
            return Vec::new();
        };
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let format = xkb::KEYMAP_FORMAT_TEXT_V1;
        let Some(keymap) =
            xkb::Keymap::new_from_string(&context, keymap, format, xkb::COMPILE_NO_FLAGS)
        else {
            return Vec::new();
        };
        let mut state = xkb::State::new(&keymap);
        keys.into_iter()
            .map(|(code, [down, latched, locked, layout])| {
                state.update_mask(down, latched, locked, 0, 0, layout);
                let text = state.key_get_utf8(code.into());
                let held = |name| state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE);
                let event = KeyEvent {
                    time: 0,
                    raw_code: code - 8,
                    keysym: state.key_get_one_sym(code.into()),
                    utf8: (!text.is_empty()).then_some(text),
                };
                (event, held(xkb::MOD_NAME_CTRL), held(xkb::MOD_NAME_SHIFT))
            })
            .collect()
    }
}

/// A keyboard that hears only when the files get the keys and lose them, and
/// the first keys between. One that reads keys holds the layout's and the
/// compose tables, half a MiB which the shell would keep all day for a
/// desktop nobody types on, and more each time a window closes.
struct Listens;

impl Dispatch2<WlKeyboard, Shell> for Listens {
    fn event(
        &self,
        shell: &mut Shell,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &Connection,
        _: &QueueHandle<Shell>,
    ) {
        match event {
            wl_keyboard::Event::Enter { surface, .. } if shell.is_files(&surface) => {
                shell.files_focus(true);
            }
            wl_keyboard::Event::Leave { surface, .. } if shell.is_files(&surface) => {
                shell.files_focus(false);
            }
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                shell.files.early.mods = [mods_depressed, mods_latched, mods_locked, group];
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } if shell.files.focused && !shell.files.early.reading => {
                let mods = shell.files.early.mods;
                // xkb counts a key 8 higher than the kernel does.
                shell.files.early.keys.push((key + 8, mods));
                shell.files_read_keys();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys pressed before the keyboard that reads them are read with its
    /// layout, in order, each with the Ctrl and Shift of its own moment.
    #[test]
    fn early_keys_are_read_in_order() {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let us = xkb::Keymap::new_from_names(
            &context,
            "evdev",
            "pc105",
            "us",
            "",
            None,
            xkb::COMPILE_NO_FLAGS,
        )
        .unwrap();
        let mut early = Early {
            // Delete, Shift+A and Ctrl+A; Shift is the first bit, Ctrl the third.
            keys: vec![(119, [0; 4]), (38, [1, 0, 0, 0]), (38, [4, 0, 0, 0])],
            keymap: Some(us.get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)),
            ..Early::default()
        };
        let read: Vec<_> = early
            .take()
            .into_iter()
            .map(|(event, ctrl, shift)| (event.keysym, ctrl, shift))
            .collect();
        assert_eq!(
            read,
            [
                (Keysym::Delete, false, false),
                (Keysym::A, false, true),
                (Keysym::a, true, false),
            ]
        );
        assert!(early.keys.is_empty() && early.take().is_empty());
    }

    #[test]
    fn the_desktop_folder_is_the_one_the_person_named() {
        let home = Path::new("/home/a");
        let text = "# c\nXDG_DESKTOP_DIR=\"$HOME/Schreibtisch\"\nXDG_TEMPLATES_DIR=\"$HOME/\"\nXDG_X=\"/data/x\"\n";
        let of = |key: &str| user_dir(text, key, home);
        assert_eq!(
            of("XDG_DESKTOP_DIR"),
            Some(PathBuf::from("/home/a/Schreibtisch"))
        );
        assert_eq!(of("XDG_TEMPLATES_DIR"), None, "the home itself is none");
        assert_eq!(of("XDG_X"), Some(PathBuf::from("/data/x")));
        assert_eq!(of("XDG_MUSIC_DIR"), None);
    }

    #[test]
    fn the_ink_follows_the_wallpaper_right_behind_a_name() {
        let mut small = Pixmap::new(10, 10).unwrap();
        small.fill(tiny_skia::Color::BLACK);
        let white = tiny_skia::Color::WHITE.premultiply().to_color_u8();
        for p in small.pixels_mut().iter_mut().take(50) {
            *p = white;
        }
        let at = |y: f32| average(&small, (100.0, 100.0), &Rect::new(10.0, y, 20.0, 10.0)).r;
        assert_eq!((at(10.0), at(70.0)), (1.0, 0.0));
        // Off the picture's end the last row counts.
        assert_eq!(at(400.0), 0.0);
    }

    #[test]
    fn the_surface_is_only_as_big_as_what_it_holds() {
        let a = Rect::new(12.0, 12.0, 96.0, 100.0);
        let b = Rect::new(12.0, 112.5, 96.0, 100.0);
        let all = around([a, b]).unwrap();
        assert_eq!((all.x, all.y, all.w, all.h), (12.0, 12.0, 96.0, 201.0));
        assert!(around([]).is_none());
    }
}

//! Outputs and window policies (ADR-002). Floating (M4.3) and dynamic
//! tiling (M4.5, `tiling.rs`) are two implementations of [`WindowPolicy`],
//! switchable per [`Workspace`], with title bars in both; nothing outside
//! this crate plugs into it (no extension API). A policy is one module and
//! one line in [`policies`]. The types here are plain data, so policies
//! are tested without a display.

use smithay::utils::{Logical, Physical, Point, Rectangle, Size, Transform};

use crate::room::{Kept, Room};
use crate::tiling::{Style, Tiling};

/// The space tiled windows keep (M5.12b2b): `inner` between two windows,
/// `outer` between a window and the area's edge. Both come from the
/// tokens' `gap` and `gap_outer`; the release's are 8 and 8.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    pub inner: i32,
    pub outer: i32,
}

impl Gaps {
    /// Each gap as the area allows: a gap is dropped where it would leave
    /// no room, that is where the area is not more than four times the
    /// gap on both sides.
    pub fn within(self, area: Rectangle<i32, Logical>) -> Gaps {
        let keep = |gap: i32| {
            if area.size.w > 4 * gap && area.size.h > 4 * gap {
                gap
            } else {
                0
            }
        };
        Gaps {
            inner: keep(self.inner),
            outer: keep(self.outer),
        }
    }

    /// The gaps the tokens give (`appearance.gaps` and `gaps_outer`).
    pub fn from_tokens(tokens: &edel::tokens::Tokens) -> Gaps {
        Gaps {
            inner: tokens.gap as i32,
            outer: tokens.gap_outer as i32,
        }
    }

    /// The same gap between windows and at the edge, `px` pixels.
    pub fn uniform(px: u32) -> Gaps {
        Gaps {
            inner: px as i32,
            outer: px as i32,
        }
    }
}

/// Every policy, the default first: what `layout.tiling` and Super+Y choose
/// between. Their names are what people see (ADR-008), never the
/// algorithm's, so a later tiling algorithm keeps everyone's setting.
pub fn policies<W: Clone + PartialEq + 'static>(gaps: Gaps) -> Vec<Box<dyn WindowPolicy<W>>> {
    vec![Box::new(Floating::default()), Box::new(Tiling::new(gaps))]
}

/// Where windows go on one workspace.
pub trait WindowPolicy<W> {
    /// The name the settings file and the state file use: `floating` or
    /// `tiling`.
    fn name(&self) -> &'static str;

    /// A window opened, asking for `wanted` (zero when it lets the
    /// compositor choose); returns its place in `area`, the workspace's
    /// usable part of the output.
    fn open(
        &mut self,
        window: W,
        wanted: Size<i32, Logical>,
        area: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical>;

    /// The size a window opening now would get in `area`, or None when the
    /// policy lets the window choose (M8.55): the first configure carries it.
    fn first_size(
        &self,
        _window: &W,
        _area: Rectangle<i32, Logical>,
    ) -> Option<Size<i32, Logical>> {
        None
    }

    /// A window closed.
    fn close(&mut self, window: &W);

    /// A person moved or resized `window` to `to`; returns where it stays.
    /// Floating keeps it there; tiling puts it back in its tile.
    fn moved(&mut self, window: &W, to: Rectangle<i32, Logical>) -> Rectangle<i32, Logical>;

    /// `window` drew itself at `to`, a size of its own choosing: as if a
    /// person had resized it, unless the policy keeps another for it.
    fn drew(&mut self, window: &W, to: Rectangle<i32, Logical>) {
        self.moved(window, to);
    }

    /// The whole screen's size, told before `arrange` when it changes, so
    /// floating tells a new scale or resolution from a panel that moved.
    fn set_screen(&mut self, _screen: Size<i32, Logical>) {}

    /// Every window's place, bottom of the stack first, after `area`
    /// changed: an output added, removed, resized or rescaled, or after
    /// the workspace switched to this policy.
    fn arrange(&mut self, area: Rectangle<i32, Logical>) -> Vec<(W, Rectangle<i32, Logical>)>;

    /// Whether opening or closing a window moves the others, so the
    /// compositor arranges them all again.
    fn rearranges(&self) -> bool {
        false
    }

    /// `window` took the keyboard: tiling's `split` halves it next, and
    /// `scroll` scrolls to it; whether the windows must be laid out again.
    fn focused(&mut self, _window: &W) -> bool {
        false
    }

    /// `window` takes the next width a column steps through (`scroll`'s
    /// Super+R); whether it changed.
    fn widen(&mut self, _window: &W) -> bool {
        false
    }

    /// `a` and `b` trade places; false when the policy leaves windows
    /// where people put them.
    fn swap(&mut self, _a: &W, _b: &W) -> bool {
        false
    }

    /// The tiling style (M5.16); floating has none.
    fn set_style(&mut self, _style: Style) {}

    /// The gaps between and round tiled windows (M5.12b2b); floating has
    /// none.
    fn set_gaps(&mut self, _gaps: Gaps) {}
}

/// The areas windows lie in, one per screen, by the screen's name: each
/// screen's part left to windows once panels have taken their room.
pub type Areas = [(String, Rectangle<i32, Logical>)];

/// The size of every screen, panels included, by the screen's name.
pub type ScreenSizes = Vec<(String, Size<i32, Logical>)>;

/// One workspace: on each screen, every policy follows that screen's
/// windows, and one of them, the active one, places them (M5.2g: each
/// screen its own area, so a window tiles and maximizes on its own).
/// Switching re-lays the windows out at once (ADR-002), and back in
/// floating they are where they were.
pub struct Workspace<W> {
    gaps: Gaps,
    /// The tiling style new screens' tiling starts in.
    style: Style,
    /// Each policy's name and whether it rearranges, in [`policies`]'
    /// order, asked once.
    kinds: Vec<(&'static str, bool)>,
    screens: Vec<Screen<W>>,
    /// Every lit screen's size, by name, for the policies.
    sizes: ScreenSizes,
    active: usize,
}

/// One screen's windows, in the order they opened, its policies and the
/// area they last placed windows in.
struct Screen<W> {
    name: String,
    area: Rectangle<i32, Logical>,
    windows: Vec<W>,
    /// The windows that float whatever the active policy (M8.54): dialogs
    /// and fixed-size windows, which only the floating policy places.
    floaters: Vec<W>,
    policies: Vec<Box<dyn WindowPolicy<W>>>,
}

/// The index of the floating policy among a screen's policies (M8.54).
fn floating_index<W>(policies: &[Box<dyn WindowPolicy<W>>]) -> usize {
    policies
        .iter()
        .position(|p| p.name() == "floating")
        .unwrap_or(0)
}

impl<W: Clone + PartialEq + 'static> Screen<W> {
    /// The places of a screen's windows under `active`, bottom first: the
    /// active policy's, then the floaters' from the floating policy, which
    /// stack above them (M8.54).
    fn placed(
        &mut self,
        active: usize,
        area: Rectangle<i32, Logical>,
    ) -> Vec<(W, Rectangle<i32, Logical>)> {
        let mut placed = self.policies[active].arrange(area);
        let floating = floating_index(&self.policies);
        if active != floating {
            let floaters = &self.floaters;
            placed.extend(
                self.policies[floating]
                    .arrange(area)
                    .into_iter()
                    .filter(|(w, _)| floaters.contains(w)),
            );
        }
        placed
    }
}

impl<W: Clone + PartialEq + 'static> Workspace<W> {
    /// A floating workspace with every policy of [`policies`].
    pub fn new(gaps: Gaps) -> Workspace<W> {
        Workspace {
            gaps,
            style: Style::default(),
            kinds: policies::<W>(gaps)
                .iter()
                .map(|p| (p.name(), p.rearranges()))
                .collect(),
            screens: Vec::new(),
            sizes: Vec::new(),
            active: 0,
        }
    }

    /// The active policy's name.
    pub fn name(&self) -> &'static str {
        self.kinds[self.active].0
    }

    /// Makes the policy called `name` the active one, on every screen;
    /// false if there is none, or it already is.
    pub fn switch(&mut self, name: &str) -> bool {
        match self.kinds.iter().position(|(n, _)| *n == name) {
            Some(i) if i != self.active => {
                self.active = i;
                true
            }
            _ => false,
        }
    }

    /// The next policy after the active one, for Super+Y.
    pub fn next(&self) -> &'static str {
        self.kinds[(self.active + 1) % self.kinds.len()].0
    }

    /// How many windows are on this workspace, on any screen.
    pub fn windows(&self) -> usize {
        self.screens.iter().map(|s| s.windows.len()).sum()
    }

    /// Whether no window is on this workspace.
    pub fn is_empty(&self) -> bool {
        self.windows() == 0
    }

    /// The screen `window` lies on, by name.
    pub fn screen_of(&self, window: &W) -> Option<&str> {
        self.screens
            .iter()
            .find(|s| s.windows.contains(window))
            .map(|s| s.name.as_str())
    }

    /// `window` opened on the screen called `screen`, whose area is
    /// `area`; returns its place there.
    pub fn open(
        &mut self,
        window: W,
        wanted: Size<i32, Logical>,
        screen: &str,
        area: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical> {
        self.close(&window);
        let i = self.screen_index(screen, area);
        let screen = &mut self.screens[i];
        screen.area = area;
        screen.windows.push(window.clone());
        let mut place = Rectangle::default();
        for (j, policy) in screen.policies.iter_mut().enumerate() {
            let at = policy.open(window.clone(), wanted, area);
            if j == self.active {
                place = at;
            }
        }
        place
    }

    /// The index of the screen called `screen`, made with its policies
    /// when it is new (M8.54: shared by `open` and `open_floating`).
    fn screen_index(&mut self, screen: &str, area: Rectangle<i32, Logical>) -> usize {
        match self.screens.iter().position(|s| s.name == screen) {
            Some(i) => i,
            None => {
                let mut policies = self.fresh_policies();
                for policy in &mut policies {
                    policy.set_screen(self.size_of(screen));
                }
                self.screens.push(Screen {
                    name: screen.to_string(),
                    area,
                    windows: Vec::new(),
                    floaters: Vec::new(),
                    policies,
                });
                self.screens.len() - 1
            }
        }
    }

    /// The size of the screen called `screen`, empty when it is not known.
    fn size_of(&self, screen: &str) -> Size<i32, Logical> {
        self.sizes
            .iter()
            .find(|(name, _)| name == screen)
            .map_or_else(Size::default, |(_, size)| *size)
    }

    /// The screens' sizes are `sizes` now, for every policy.
    pub fn set_screens(&mut self, sizes: ScreenSizes) {
        self.sizes = sizes;
        for i in 0..self.screens.len() {
            let size = self.size_of(&self.screens[i].name);
            for policy in &mut self.screens[i].policies {
                policy.set_screen(size);
            }
        }
    }

    /// The room `window`'s screen last had for windows.
    pub fn room_of(&self, window: &W) -> Option<Room> {
        self.screens
            .iter()
            .find(|s| s.windows.contains(window))
            .map(|s| Room {
                area: s.area,
                screen: self.size_of(&s.name),
            })
    }

    /// `window` drew itself at `to`, on its own screen.
    pub fn drew(&mut self, window: &W, to: Rectangle<i32, Logical>) {
        let (active, floats) = (self.active, self.floats(window));
        if let Some(screen) = self.screens.iter_mut().find(|s| s.windows.contains(window)) {
            let i = if floats {
                floating_index(&screen.policies)
            } else {
                active
            };
            screen.policies[i].drew(window, to);
        }
    }

    /// A new screen's policies, in the workspace's tiling style (M8.55:
    /// shared by `screen_index` and `first_size`).
    fn fresh_policies(&self) -> Vec<Box<dyn WindowPolicy<W>>> {
        let mut policies = policies(self.gaps);
        for policy in &mut policies {
            policy.set_style(self.style);
        }
        policies
    }

    /// The frame size a window opening on `screen` would get from the shown
    /// policy (M8.55), or None when it chooses its own. Asking changes
    /// nothing.
    pub fn first_size(
        &self,
        window: &W,
        screen: &str,
        area: Rectangle<i32, Logical>,
    ) -> Option<Size<i32, Logical>> {
        match self.screens.iter().find(|s| s.name == screen) {
            Some(screen) => screen.policies[self.active].first_size(window, area),
            None => self.fresh_policies()[self.active].first_size(window, area),
        }
    }

    /// `window` opened floating on the screen called `screen` (M8.54), at
    /// exactly `place`, whatever the active policy is: it is in the floating
    /// policy alone among the ones that place it, so the others ignore it.
    /// Returns its place, as the floating policy keeps it.
    pub fn open_floating(
        &mut self,
        window: W,
        place: Rectangle<i32, Logical>,
        screen: &str,
        area: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical> {
        self.close(&window);
        let i = self.screen_index(screen, area);
        let screen = &mut self.screens[i];
        screen.area = area;
        screen.windows.push(window.clone());
        screen.floaters.push(window.clone());
        let floating = floating_index(&screen.policies);
        let policy = &mut screen.policies[floating];
        policy.open(window.clone(), place.size, area);
        policy.moved(&window, place)
    }

    pub fn close(&mut self, window: &W) {
        for screen in &mut self.screens {
            if screen.windows.contains(window) {
                screen.windows.retain(|w| w != window);
                screen.floaters.retain(|w| w != window);
                for policy in &mut screen.policies {
                    policy.close(window);
                }
            }
        }
    }

    /// Whether `window` floats whatever the active policy is (M8.54).
    pub fn floats(&self, window: &W) -> bool {
        self.screens.iter().any(|s| s.floaters.contains(window))
    }

    /// A person moved or resized `window` to `to`, on the screen called
    /// `screen` with area `area` (where its middle now lies); returns
    /// where it stays. A floating window moved to another screen moves to
    /// that screen's policies; a tiled one goes back to its tile.
    pub fn moved(
        &mut self,
        window: &W,
        to: Rectangle<i32, Logical>,
        screen: &str,
        area: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical> {
        let from = self.screen_of(window).map(str::to_string);
        let floats = self.floats(window);
        if from.as_deref().is_some_and(|f| f != screen) {
            if floats {
                self.open_floating(window.clone(), to, screen, area);
            } else if !self.rearranges() {
                self.open(window.clone(), to.size, screen, area);
            }
        }
        let active = self.active;
        match self.screens.iter_mut().find(|s| s.windows.contains(window)) {
            // A floater stays where it is put, in any policy (M8.54).
            Some(screen) if floats => {
                let floating = floating_index(&screen.policies);
                screen.policies[floating].moved(window, to)
            }
            Some(screen) => screen.policies[active].moved(window, to),
            None => to,
        }
    }

    /// Every window's place, after a screen came, went, or changed its
    /// area, or after the workspace switched policies: each screen's
    /// windows in its area from `areas`. The windows of a screen no longer
    /// there move to the first screen, at their sizes.
    pub fn arrange(&mut self, areas: &Areas) -> Vec<(W, Rectangle<i32, Logical>)> {
        let Some((first, first_area)) = areas.first() else {
            return Vec::new();
        };
        let active = self.active;
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.screens)
            .into_iter()
            .partition(|s| areas.iter().all(|(name, _)| *name != s.name));
        self.screens = kept;
        for mut screen in gone {
            let was = screen.area;
            for (window, place) in screen.placed(active, was) {
                if screen.floaters.contains(&window) {
                    self.open_floating(window, place, first, *first_area);
                } else {
                    self.open(window, place.size, first, *first_area);
                }
            }
        }
        let mut placed = Vec::new();
        for screen in &mut self.screens {
            let Some((_, area)) = areas.iter().find(|(name, _)| *name == screen.name) else {
                continue;
            };
            screen.area = *area;
            placed.extend(screen.placed(active, *area));
        }
        placed
    }

    pub fn rearranges(&self) -> bool {
        self.kinds[self.active].1
    }

    /// `window` took the keyboard; whether the active policy must lay the
    /// windows out again, as `scroll` does to bring it into view.
    pub fn focused(&mut self, window: &W) -> bool {
        let active = self.active;
        let mut moved = false;
        for screen in &mut self.screens {
            if screen.windows.contains(window) {
                for (i, policy) in screen.policies.iter_mut().enumerate() {
                    moved |= policy.focused(window) && i == active;
                }
            }
        }
        moved
    }

    /// `window` takes the next width a column steps through, under the
    /// active policy; whether it changed.
    pub fn widen(&mut self, window: &W) -> bool {
        let active = self.active;
        self.screens
            .iter_mut()
            .find(|s| s.windows.contains(window))
            .is_some_and(|s| s.policies[active].widen(window))
    }

    /// `a` and `b`, on the same screen, trade places under the active
    /// policy and every other that keeps an order; false if they could not.
    pub fn swap(&mut self, a: &W, b: &W) -> bool {
        let active = self.active;
        let Some(screen) = self
            .screens
            .iter_mut()
            .find(|s| s.windows.contains(a) && s.windows.contains(b))
        else {
            return false;
        };
        let mut swapped = false;
        for (i, policy) in screen.policies.iter_mut().enumerate() {
            let traded = policy.swap(a, b);
            swapped |= traded && i == active;
        }
        swapped
    }

    /// Every screen's tiling lays its windows out in `style` from now on.
    pub fn set_style(&mut self, style: Style) {
        self.style = style;
        for screen in &mut self.screens {
            for policy in &mut screen.policies {
                policy.set_style(style);
            }
        }
    }

    /// Every screen's tiling keeps `gaps` from now on, and the screens
    /// that come later (M5.12b2b).
    pub fn set_gaps(&mut self, gaps: Gaps) {
        self.gaps = gaps;
        for screen in &mut self.screens {
            for policy in &mut screen.policies {
                policy.set_gaps(gaps);
            }
        }
    }
}

/// A way from one window to the next, for Super with an arrow (M5.16a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// `left`, `right`, `up` or `down`.
    pub fn name(self) -> &'static str {
        match self {
            Direction::Left => "left",
            Direction::Right => "right",
            Direction::Up => "up",
            Direction::Down => "down",
        }
    }

    /// `left`, `right`, `up` or `down`, as the shortcuts' names end.
    pub fn parse(name: &str) -> Option<Direction> {
        match name {
            "left" => Some(Direction::Left),
            "right" => Some(Direction::Right),
            "up" => Some(Direction::Up),
            "down" => Some(Direction::Down),
            _ => None,
        }
    }
}

/// The window of `others` that lies `way` from `from`: of those whose
/// middle is past `from`'s middle that way, first those beside it (their
/// span across that way meets `from`'s), then the nearest edge, then the
/// middle most in line; an older window wins a tie. None when nothing
/// lies that way.
pub fn toward<W: Clone>(
    from: Rectangle<i32, Logical>,
    others: &[(W, Rectangle<i32, Logical>)],
    way: Direction,
) -> Option<W> {
    let across = matches!(way, Direction::Left | Direction::Right);
    // A rectangle's span across the way, and its middle there, doubled.
    let span = |r: &Rectangle<i32, Logical>| {
        if across {
            (r.loc.y, r.loc.y + r.size.h)
        } else {
            (r.loc.x, r.loc.x + r.size.w)
        }
    };
    let middle = |r: &Rectangle<i32, Logical>| (r.loc.x * 2 + r.size.w, r.loc.y * 2 + r.size.h);
    let (fx, fy) = middle(&from);
    let (a0, a1) = span(&from);
    others
        .iter()
        .filter_map(|(w, r)| {
            let (x, y) = middle(r);
            let (past, gap) = match way {
                Direction::Left => (fx - x, from.loc.x - (r.loc.x + r.size.w)),
                Direction::Right => (x - fx, r.loc.x - (from.loc.x + from.size.w)),
                Direction::Up => (fy - y, from.loc.y - (r.loc.y + r.size.h)),
                Direction::Down => (y - fy, r.loc.y - (from.loc.y + from.size.h)),
            };
            let (b0, b1) = span(r);
            let beside = b0 < a1 && a0 < b1;
            let off = ((b0 + b1) - (a0 + a1)).abs();
            (past > 0).then_some(((!beside, gap.max(0), off), w))
        })
        .min_by_key(|(key, _)| *key)
        .map(|(_, w)| w.clone())
}

/// How far each new window moves down and right when its centre would
/// meet an open window's centre.
pub const CASCADE: i32 = 32;

/// Floating windows (M4.3): a new window opens centred in the area at the
/// size it asks for (two thirds of the area when it lets the compositor
/// choose), [`CASCADE`] down and right of any open window whose centre it
/// would share, and inside the area; then it stays where people put it.
/// The same windows in the same order always land in the same places, which
/// CI's pixel checks rely on.
#[derive(Debug)]
pub struct Floating<W> {
    /// Each window, the frame it was put at with the room it had then, and
    /// where it is now.
    windows: Vec<(W, Kept, Rectangle<i32, Logical>)>,
    room: Room,
}

impl<W> Default for Floating<W> {
    fn default() -> Self {
        Floating {
            windows: Vec::new(),
            room: Room::default(),
        }
    }
}

impl<W: Clone + PartialEq> WindowPolicy<W> for Floating<W> {
    fn name(&self) -> &'static str {
        "floating"
    }

    fn open(
        &mut self,
        window: W,
        wanted: Size<i32, Logical>,
        area: Rectangle<i32, Logical>,
    ) -> Rectangle<i32, Logical> {
        let size = if wanted.w > 0 && wanted.h > 0 {
            wanted
        } else {
            (area.size.w * 2 / 3, area.size.h * 2 / 3).into()
        };
        let size: Size<i32, Logical> = (size.w.min(area.size.w), size.h.min(area.size.h)).into();
        let centre = |r: &Rectangle<i32, Logical>| (r.loc.x * 2 + r.size.w, r.loc.y * 2 + r.size.h);
        let mut place = Rectangle::new(
            area.loc + Point::from(((area.size.w - size.w) / 2, (area.size.h - size.h) / 2)),
            size,
        );
        while self
            .windows
            .iter()
            .any(|(_, _, r)| centre(r) == centre(&place))
        {
            let moved = place.loc + Point::from((CASCADE, CASCADE));
            let fits = moved.x + size.w <= area.loc.x + area.size.w
                && moved.y + size.h <= area.loc.y + area.size.h;
            if !fits {
                break;
            }
            place.loc = moved;
        }
        self.room.area = area;
        self.windows.retain(|(w, ..)| *w != window);
        self.windows
            .push((window, Kept::new(place, self.room), place));
        place
    }

    fn close(&mut self, window: &W) {
        self.windows.retain(|(w, ..)| w != window);
    }

    fn moved(&mut self, window: &W, to: Rectangle<i32, Logical>) -> Rectangle<i32, Logical> {
        if let Some((_, kept, place)) = self.windows.iter_mut().find(|(w, ..)| w == window) {
            *kept = Kept::new(to, self.room);
            *place = to;
        }
        to
    }

    /// A window fitted to a changed screen draws the size it was given, or
    /// near it (a terminal draws whole letters): the frame it goes back to
    /// stays the person's.
    fn drew(&mut self, window: &W, to: Rectangle<i32, Logical>) {
        let fitted = self
            .windows
            .iter()
            .any(|(w, kept, _)| w == window && kept.room.screen != self.room.screen);
        if !fitted {
            self.moved(window, to);
        }
    }

    fn set_screen(&mut self, screen: Size<i32, Logical>) {
        self.room.screen = screen;
    }

    /// Every window where [`Kept::place`] puts it, so none is left off
    /// screen, and all are back where they were once the screen is.
    fn arrange(&mut self, area: Rectangle<i32, Logical>) -> Vec<(W, Rectangle<i32, Logical>)> {
        self.room.area = area;
        for (_, kept, place) in &mut self.windows {
            *place = kept.place(self.room);
            kept.settle(self.room);
        }
        self.windows
            .iter()
            .map(|(w, _, place)| (w.clone(), *place))
            .collect()
    }
}

/// Logical pixels per inch a scale aims for: built-in panels are seen from
/// closer than monitors on a desk.
pub const BUILT_IN_PPI: f64 = 125.0;
pub const EXTERNAL_PPI: f64 = 110.0;

/// The scale a screen gets when `displays.NAME.scale` is absent (M4.6,
/// ADR-008): its pixels per inch, from the EDID's physical width, over
/// [`BUILT_IN_PPI`] or [`EXTERNAL_PPI`], rounded to 0.25 and kept from 1
/// to 3; 1 when the screen does not say its size. Worked out whenever a
/// screen appears and never written to the settings file.
pub fn auto_scale(mode: Size<i32, Physical>, size_mm: Size<i32, Physical>, built_in: bool) -> f64 {
    if mode.w <= 0 || size_mm.w <= 0 || size_mm.h <= 0 {
        return 1.0;
    }
    let ppi = f64::from(mode.w) / (f64::from(size_mm.w) / 25.4);
    let target = if built_in { BUILT_IN_PPI } else { EXTERNAL_PPI };
    ((ppi / target * 4.0).round() / 4.0).clamp(1.0, 3.0)
}

/// `scale` snapped to the nearest 1/120 and kept between 1 and 4, in
/// 120ths, as `wp_fractional_scale_v1` sends it.
pub fn scale_120(scale: f64) -> u32 {
    let scale = if scale.is_finite() { scale } else { 1.0 };
    (scale.clamp(1.0, 4.0) * 120.0).round() as u32
}

/// `scale` as the compositor uses it: [`scale_120`] back as a number.
pub fn snap_scale(scale: f64) -> f64 {
    f64::from(scale_120(scale)) / 120.0
}

/// `displays.NAME.rotation` (M9.8) as the screen's transform: 90, 180 and
/// 270 degrees turn it, any other value leaves it as it is.
pub fn turned(degrees: Option<u32>) -> Transform {
    match degrees {
        Some(90) => Transform::_90,
        Some(180) => Transform::_180,
        Some(270) => Transform::_270,
        _ => Transform::Normal,
    }
}

/// The size of the glass of a screen turned by `turn` and laid out at
/// `size`: what an absolute device (a touchscreen, a graphics tablet)
/// spans, as the glass keeps its own way up when the picture turns (M9.8).
pub fn glass<N: smithay::utils::Coordinate>(
    turn: Transform,
    size: Size<N, Logical>,
) -> Size<N, Logical> {
    turn.transform_size(size)
}

/// Where `at`, a point on the glass of a screen turned by `turn`, falls in
/// the screen's turned layout (M9.8).
pub fn on_turned(
    turn: Transform,
    at: Point<f64, Logical>,
    glass: Size<f64, Logical>,
) -> Point<f64, Logical> {
    turn.transform_point_in(at, &glass)
}

/// `displays.NAME.resolution` and `refresh_rate` read: `1920x1080` or `1920x1080@60` (Hz, which
/// may have decimals).
pub fn parse_mode(text: &str) -> Option<(i32, i32, Option<f64>)> {
    let (size, refresh) = match text.trim().split_once('@') {
        Some((size, hz)) => (size, Some(hz.trim().parse::<f64>().ok()?)),
        None => (text.trim(), None),
    };
    let (w, h) = size.split_once('x')?;
    let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w > 0 && h > 0 && refresh.is_none_or(|r| r > 0.0)).then_some((w, h, refresh))
}

/// The sizes a screen offers as the state file lists them (M5.7a), `WIDTHxHEIGHT`
/// as `displays.NAME.resolution` is written, each once, the largest first,
/// whatever refresh rates it comes in.
pub fn mode_sizes(modes: impl IntoIterator<Item = (i32, i32)>) -> Vec<String> {
    let mut sizes: Vec<(i32, i32)> = modes.into_iter().collect();
    sizes.sort_by_key(|&(w, h)| std::cmp::Reverse((i64::from(w) * i64::from(h), w)));
    sizes.dedup();
    sizes.into_iter().map(|(w, h)| format!("{w}x{h}")).collect()
}

/// Which of a screen's `modes` (width, height, refresh in mHz) `wanted`
/// names: its size at the refresh nearest the one asked for, or at the
/// highest when none is asked for; none when the screen lacks the size.
pub fn pick_mode(modes: &[(i32, i32, i32)], wanted: (i32, i32, Option<f64>)) -> Option<usize> {
    let (w, h, hz) = wanted;
    let same = modes
        .iter()
        .enumerate()
        .filter(|(_, m)| m.0 == w && m.1 == h);
    match hz {
        Some(hz) => same
            .min_by_key(|(_, m)| (f64::from(m.2) - hz * 1000.0).abs() as i64)
            .map(|(i, _)| i),
        None => same.max_by_key(|(_, m)| m.2).map(|(i, _)| i),
    }
}

/// The order to try a screen's `modes` (width, height, refresh in mHz) in
/// (M8.57b): `first`, the one asked for or the preferred, then every other
/// mode from the largest down, the higher refresh first at each size, so a
/// mode the screen or the card refuses gives way to the next one down
/// rather than to a black screen.
pub fn mode_ladder(modes: &[(i32, i32, i32)], first: usize) -> Vec<usize> {
    let mut rest: Vec<usize> = (0..modes.len()).filter(|&i| i != first).collect();
    rest.sort_by_key(|&i| {
        let (w, h, hz) = modes[i];
        std::cmp::Reverse((i64::from(w) * i64::from(h), w, hz))
    });
    let mut ladder = Vec::with_capacity(modes.len());
    if first < modes.len() {
        ladder.push(first);
    }
    ladder.extend(rest);
    ladder
}

/// A screen's logical size and the place the settings file gives it.
pub type ScreenPlace = (Size<i32, Logical>, Option<Point<i32, Logical>>);

/// Where screens go: each at its `displays.NAME.position` if it has one,
/// else to the right of the screens before it, tops at 0, in the order
/// given (the GPU's connector order).
///
/// A lone screen is the whole layout, so it lies at 0,0 whatever its
/// place says: elsewhere only the numbers would move, and the pointer
/// with them (Alimardon's report of 2026-12-23).
pub fn place_screens(screens: &[ScreenPlace]) -> Vec<Point<i32, Logical>> {
    if screens.len() == 1 {
        return vec![(0, 0).into()];
    }
    let mut right = 0;
    screens
        .iter()
        .map(|(size, position)| {
            let at = position.unwrap_or_else(|| Point::from((right, 0)));
            right = right.max(at.x + size.w);
            at
        })
        .collect()
}

/// One screen as the compositor lays it out. M4.6 adds its position,
/// transform and whether it is on, from `[displays.NAME]` in the settings file.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputLayout {
    /// The connector's name, such as `eDP-1` or `Virtual-1`.
    pub name: String,
    /// The mode, in pixels.
    pub mode: Size<i32, Physical>,
    /// 1 or more; fractions in steps of 1/120, as `wp_fractional_scale_v1`
    /// sends them.
    pub scale: f64,
}

impl OutputLayout {
    /// `scale` snapped to the nearest 1/120 and kept between 1 and 4, the
    /// value every other number here is computed from.
    pub fn scale_120(&self) -> u32 {
        scale_120(self.scale)
    }

    /// The size windows are laid out in: the mode divided by the scale,
    /// rounded to whole logical pixels.
    pub fn logical_size(&self) -> Size<i32, Logical> {
        let scale = f64::from(self.scale_120()) / 120.0;
        let w = (f64::from(self.mode.w) / scale).round() as i32;
        let h = (f64::from(self.mode.h) / scale).round() as i32;
        (w, h).into()
    }
}

/// `size` kept between `least` and `most` (0 meaning no limit).
pub fn fit(size: i32, least: i32, most: i32) -> i32 {
    let size = if most > 0 { size.min(most) } else { size };
    size.max(least)
}

/// A tile's window place `place` kept to the window's least and most size
/// `min` and `max` (M8.54b, 0 meaning no limit): a window that may grow no
/// bigger is centred in its tile, one that may shrink no smaller keeps the
/// tile's top left corner and its least size, as an app cannot draw
/// itself smaller than that.
pub fn kept_to(
    place: Rectangle<i32, Logical>,
    min: Size<i32, Logical>,
    max: Size<i32, Logical>,
) -> Rectangle<i32, Logical> {
    let w = fit(place.size.w, min.w, max.w);
    let h = fit(place.size.h, min.h, max.h);
    let x = place.loc.x + ((place.size.w - w) / 2).max(0);
    let y = place.loc.y + ((place.size.h - h) / 2).max(0);
    Rectangle::new((x, y).into(), (w, h).into())
}

/// A screen's diagonal in inches to one decimal, as shops give it, from its
/// size in millimetres; none when it does not say, or says an aspect ratio
/// (16 by 9) in place of a size, as projectors do.
pub fn inches(w_mm: i32, h_mm: i32) -> Option<f64> {
    if w_mm < 50 || h_mm < 50 {
        return None;
    }
    let diagonal = f64::from(w_mm).hypot(f64::from(h_mm)) / 25.4;
    Some((diagonal * 10.0).round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_has_the_inches_shops_say() {
        assert_eq!(inches(410, 230), Some(18.5));
        assert_eq!(inches(344, 194), Some(15.5));
        assert_eq!(inches(16, 9), None);
        assert_eq!(inches(0, 0), None);
    }

    #[test]
    fn a_screen_lists_each_size_once_largest_first() {
        assert_eq!(
            mode_sizes([
                (1280, 720),
                (1920, 1080),
                (1280, 720),
                (1024, 768),
                (1920, 1080)
            ]),
            ["1920x1080", "1280x720", "1024x768"]
        );
        assert!(mode_sizes([]).is_empty());
    }

    fn output(w: i32, h: i32, scale: f64) -> OutputLayout {
        OutputLayout {
            name: "eDP-1".into(),
            mode: (w, h).into(),
            scale,
        }
    }

    #[test]
    fn logical_sizes_at_common_scales() {
        assert_eq!(output(1920, 1080, 1.0).logical_size(), (1920, 1080).into());
        assert_eq!(output(2560, 1600, 1.25).logical_size(), (2048, 1280).into());
        assert_eq!(output(1920, 1080, 1.5).logical_size(), (1280, 720).into());
        assert_eq!(output(2880, 1800, 2.0).logical_size(), (1440, 900).into());
        // 1.333... snaps to 160/120.
        let third = output(1920, 1200, 4.0 / 3.0);
        assert_eq!(third.scale_120(), 160);
        assert_eq!(third.logical_size(), (1440, 900).into());
    }

    /// The roadmap's table (M4.6): sizes as EDIDs give them, in mm.
    #[test]
    fn automatic_scales_for_common_screens() {
        let scale =
            |w, h, mm_w, mm_h, built_in| auto_scale((w, h).into(), (mm_w, mm_h).into(), built_in);
        // A 13.3-inch 1920x1080 laptop panel.
        assert_eq!(scale(1920, 1080, 294, 165, true), 1.25);
        // A 14-inch 2880x1800 laptop panel.
        assert_eq!(scale(2880, 1800, 302, 189, true), 2.0);
        // A 24-inch 1080p monitor.
        assert_eq!(scale(1920, 1080, 531, 299, false), 1.0);
        // A 27-inch 4K monitor.
        assert_eq!(scale(3840, 2160, 597, 336, false), 1.5);
        // No size: a projector, a VM's virtual screen.
        assert_eq!(scale(1280, 800, 0, 0, false), 1.0);
        // Never above 3, even on a phone-sized 4K panel.
        assert_eq!(scale(3840, 2160, 110, 62, true), 3.0);
    }

    #[test]
    fn modes_are_read_and_found_on_the_screen() {
        assert_eq!(parse_mode("1920x1080"), Some((1920, 1080, None)));
        assert_eq!(
            parse_mode("2560x1440@59.95"),
            Some((2560, 1440, Some(59.95)))
        );
        for bad in [
            "1920",
            "x1080",
            "0x1080",
            "1920x1080@",
            "1920x1080@-60",
            "big",
        ] {
            assert_eq!(parse_mode(bad), None, "{bad}");
        }
        let modes = [
            (1920, 1080, 60000),
            (1920, 1080, 144000),
            (1280, 720, 60000),
        ];
        assert_eq!(
            pick_mode(&modes, (1920, 1080, None)),
            Some(1),
            "the highest refresh"
        );
        assert_eq!(pick_mode(&modes, (1920, 1080, Some(59.94))), Some(0));
        assert_eq!(pick_mode(&modes, (3840, 2160, None)), None);
    }

    #[test]
    fn screens_go_left_to_right_unless_placed() {
        let laptop = Size::from((1280, 800));
        let monitor = Size::from((1920, 1080));
        assert_eq!(
            place_screens(&[(laptop, None), (monitor, None)]),
            [Point::from((0, 0)), Point::from((1280, 0))]
        );
        // Alone, a place left from another day moves nothing.
        assert_eq!(
            place_screens(&[(laptop, Some(Point::from((1920, 40))))]),
            [Point::from((0, 0))]
        );
        // A monitor placed left of the laptop; the next unplaced one goes
        // right of everything.
        assert_eq!(
            place_screens(&[
                (laptop, Some(Point::from((1920, 0)))),
                (monitor, Some(Point::from((0, 0)))),
                (laptop, None),
            ]),
            [
                Point::from((1920, 0)),
                Point::from((0, 0)),
                Point::from((3200, 0))
            ]
        );
    }

    #[test]
    fn scales_out_of_range_are_kept_usable() {
        assert_eq!(output(1280, 800, 0.5).scale_120(), 120);
        assert_eq!(output(1280, 800, 9.0).scale_120(), 480);
        assert_eq!(
            output(1280, 800, f64::NAN).logical_size(),
            (1280, 800).into()
        );
    }

    /// The smallest policy: every window fills the area, last on top.
    struct Fill(Vec<u32>);

    impl WindowPolicy<u32> for Fill {
        fn name(&self) -> &'static str {
            "fill"
        }
        fn open(
            &mut self,
            window: u32,
            _wanted: Size<i32, Logical>,
            area: Rectangle<i32, Logical>,
        ) -> Rectangle<i32, Logical> {
            self.0.push(window);
            area
        }
        fn close(&mut self, window: &u32) {
            self.0.retain(|w| w != window);
        }
        fn moved(
            &mut self,
            _window: &u32,
            _to: Rectangle<i32, Logical>,
        ) -> Rectangle<i32, Logical> {
            Rectangle::default()
        }
        fn arrange(
            &mut self,
            area: Rectangle<i32, Logical>,
        ) -> Vec<(u32, Rectangle<i32, Logical>)> {
            self.0.iter().map(|w| (*w, area)).collect()
        }
    }

    fn screen() -> Rectangle<i32, Logical> {
        Rectangle::from_size((1280, 800).into())
    }

    #[test]
    fn floating_windows_open_centred_and_cascade() {
        let mut floating = Floating::default();
        let one = floating.open(1, (300, 200).into(), screen());
        assert_eq!(one, Rectangle::new((490, 300).into(), (300, 200).into()));
        // Same centre as one: down and right, whatever its size.
        let two = floating.open(2, (200, 150).into(), screen());
        assert_eq!(two, Rectangle::new((572, 357).into(), (200, 150).into()));
        let three = floating.open(3, (400, 300).into(), screen());
        assert_eq!(three.loc, (504, 314).into());
        // A window that lets the compositor choose gets two thirds.
        let four = floating.open(4, (0, 0).into(), screen());
        assert_eq!(four.size, (853, 533).into());
        // Larger than the screen: the screen.
        let big = floating.open(5, (5000, 300).into(), screen());
        assert_eq!(big.size, (1280, 300).into());
        assert_eq!(big.loc.x, 0);
    }

    #[test]
    fn a_cascade_stops_at_the_edge_and_a_closed_window_frees_its_place() {
        let mut floating = Floating::default();
        let area = Rectangle::from_size((100, 100).into());
        let first = floating.open(1, (80, 80).into(), area);
        let second = floating.open(2, (80, 80).into(), area);
        assert_eq!(
            first, second,
            "no room to cascade: same place, still inside"
        );
        floating.close(&1);
        floating.close(&2);
        let third = floating.open(3, (300, 200).into(), screen());
        assert_eq!(third.loc, (490, 300).into());
    }

    #[test]
    fn moved_windows_stay_and_a_smaller_screen_pulls_them_in() {
        let mut floating = Floating::default();
        floating.open(1, (300, 200).into(), screen());
        let to = Rectangle::new((1000, 700).into(), (300, 200).into());
        assert_eq!(floating.moved(&1, to), to);
        let small = Rectangle::from_size((1024, 768).into());
        let arranged = floating.arrange(small);
        assert_eq!(
            arranged,
            [(1, Rectangle::new((724, 568).into(), (300, 200).into()))]
        );
        assert_eq!(floating.name(), "floating");
    }

    #[test]
    fn a_new_scale_fits_the_windows_and_undone_puts_them_back() {
        let mut workspace: Workspace<u32> = Workspace::new(Gaps::uniform(8));
        let size = |w, h| vec![("one".to_string(), Size::from((w, h)))];
        let area = |w, h| vec![("one".to_string(), Rectangle::from_size((w, h - 48).into()))];
        workspace.set_screens(size(1280, 800));
        let full = area(1280, 800);
        workspace.open(1, (600, 400).into(), "one", full[0].1);
        let put = Rectangle::new((640, 300).into(), (600, 400).into());
        workspace.moved(&1, put, "one", full[0].1);
        // Twice as big: the same share of the screen, and what the app
        // then draws, a little smaller, does not become its size.
        workspace.set_screens(size(640, 400));
        let small = workspace.arrange(&area(640, 400))[0].1;
        assert_eq!((small.loc.x, small.size.w), (320, 300));
        workspace.drew(&1, Rectangle::new(small.loc, (296, 180).into()));
        workspace.set_screens(size(1280, 800));
        assert_eq!(workspace.arrange(&full), [(1, put)]);
        // Moved by hand while the screen is small, that is its place.
        workspace.set_screens(size(640, 400));
        let there = Rectangle::new((0, 0).into(), (320, 176).into());
        workspace.arrange(&area(640, 400));
        workspace.moved(&1, there, "one", area(640, 400)[0].1);
        workspace.set_screens(size(1280, 800));
        assert_eq!(
            workspace.arrange(&full),
            [(1, Rectangle::from_size((640, 376).into()))]
        );
        // On its own screen, a window that draws another size keeps it.
        workspace.moved(&1, put, "one", full[0].1);
        let own = Rectangle::from_size((500, 300).into());
        workspace.drew(&1, own);
        assert_eq!(workspace.arrange(&full), [(1, own)]);
    }

    fn one_screen() -> Vec<(String, Rectangle<i32, Logical>)> {
        vec![("one".into(), screen())]
    }

    #[test]
    fn a_workspace_switches_policies_and_floating_keeps_its_places() {
        let mut workspace = Workspace::new(Gaps::uniform(8));
        assert_eq!(workspace.name(), "floating");
        assert_eq!(workspace.next(), "tiling");
        let one = workspace.open(1, (300, 200).into(), "one", screen());
        workspace.open(2, (200, 150).into(), "one", screen());
        let dragged = Rectangle::new((10, 10).into(), (300, 200).into());
        workspace.moved(&1, dragged, "one", screen());
        assert!(workspace.switch("tiling"));
        assert!(!workspace.switch("tiling"), "already tiling");
        assert!(!workspace.switch("spiral"), "no such policy");
        assert!(workspace.rearranges());
        let tiled = workspace.arrange(&one_screen());
        assert_eq!(tiled.len(), 2);
        assert!(!tiled[0].1.overlaps(tiled[1].1));
        // Dragging in tiling puts the window back; floating never hears it.
        assert_eq!(workspace.moved(&1, one, "one", screen()), tiled[0].1);
        assert!(workspace.switch("floating"));
        let floating = workspace.arrange(&one_screen());
        assert_eq!(floating[0], (1, dragged));
        assert_eq!(
            floating[1],
            (2, Rectangle::new((572, 357).into(), (200, 150).into()))
        );
        workspace.close(&1);
        assert!(workspace.switch("tiling"));
        assert_eq!(
            workspace.arrange(&one_screen()),
            [(2, Rectangle::new((8, 8).into(), (1264, 784).into()))]
        );
    }

    #[test]
    fn a_dialog_floats_in_tiling_and_the_tiles_ignore_it() {
        let mut workspace = Workspace::new(Gaps::uniform(8));
        workspace.switch("tiling");
        workspace.open(1, (0, 0).into(), "one", screen());
        workspace.open(2, (0, 0).into(), "one", screen());
        let before = workspace.arrange(&one_screen());
        let dialog = Rectangle::new((100, 100).into(), (200, 100).into());
        assert_eq!(workspace.open_floating(3, dialog, "one", screen()), dialog);
        assert!(workspace.floats(&3));
        assert!(!workspace.floats(&1));
        let after = workspace.arrange(&one_screen());
        assert_eq!(after.len(), 3);
        assert_eq!(&after[..2], &before[..], "the tiles keep their frames");
        assert_eq!(after[2], (3, dialog), "the dialog stands last, on top");
    }

    #[test]
    fn a_new_window_has_its_first_size_before_it_opens() {
        let mut workspace = Workspace::new(Gaps::uniform(8));
        workspace.switch("tiling");
        workspace.open(1, (0, 0).into(), "one", screen());
        let before = workspace.arrange(&one_screen());
        // Asking does not change the workspace (M8.55).
        let size = workspace.first_size(&2, "one", screen());
        assert_eq!(workspace.arrange(&one_screen()), before);
        let opened = workspace.open(2, (0, 0).into(), "one", screen());
        assert_eq!(size, Some(opened.size));
        // A screen not seen yet gets what a lone window gets there.
        let mut lone = Workspace::new(Gaps::uniform(8));
        lone.switch("tiling");
        let alone = lone.open(1, (0, 0).into(), "one", screen());
        assert_eq!(workspace.first_size(&3, "two", screen()), Some(alone.size));
        assert_eq!(workspace.arrange(&one_screen()).len(), 2);

        let floating = Workspace::<u32>::new(Gaps::uniform(8));
        assert_eq!(floating.first_size(&1, "one", screen()), None);
    }

    #[test]
    fn a_floater_moved_stays_where_it_is_put_in_tiling() {
        let mut workspace = Workspace::new(Gaps::uniform(8));
        workspace.switch("tiling");
        let at = Rectangle::new((100, 100).into(), (200, 100).into());
        workspace.open_floating(1, at, "one", screen());
        let to = Rectangle::new((300, 200).into(), (200, 100).into());
        assert_eq!(workspace.moved(&1, to, "one", screen()), to);
        assert_eq!(workspace.arrange(&one_screen()), [(1, to)]);
    }

    #[test]
    fn a_floater_closed_is_forgotten() {
        let mut workspace = Workspace::new(Gaps::uniform(8));
        workspace.switch("tiling");
        let at = Rectangle::new((100, 100).into(), (200, 100).into());
        workspace.open_floating(1, at, "one", screen());
        assert!(workspace.floats(&1));
        workspace.close(&1);
        assert!(!workspace.floats(&1));
        assert!(workspace.arrange(&one_screen()).is_empty());
    }

    #[test]
    fn each_screen_places_its_own_windows() {
        let left = screen();
        let right = Rectangle::new((1280, 0).into(), (1024, 768).into());
        let both = vec![("one".to_string(), left), ("two".to_string(), right)];
        let mut workspace = Workspace::new(Gaps::uniform(8));
        // Each opens centred on its own screen.
        let a = workspace.open(1, (300, 200).into(), "one", left);
        let b = workspace.open(2, (300, 200).into(), "two", right);
        assert_eq!(a.loc, (490, 300).into());
        assert_eq!(b.loc, (1280 + 362, 284).into());
        assert_eq!(workspace.screen_of(&2), Some("two"));
        // Tiled, each fills its own screen.
        workspace.switch("tiling");
        let tiled = workspace.arrange(&both);
        assert!(tiled.contains(&(1, Rectangle::new((8, 8).into(), (1264, 784).into()))));
        assert!(tiled.contains(&(2, Rectangle::new((1288, 8).into(), (1008, 752).into()))));
        // Floating, a window dragged onto the other screen moves there and
        // stays where it was put.
        workspace.switch("floating");
        let there = Rectangle::new((1400, 100).into(), (300, 200).into());
        assert_eq!(workspace.moved(&1, there, "two", right), there);
        assert_eq!(workspace.screen_of(&1), Some("two"));
        workspace.switch("tiling");
        assert_eq!(
            workspace
                .arrange(&both)
                .iter()
                .filter(|(_, at)| at.loc.x >= 1280)
                .count(),
            2
        );
        // The second screen goes: its windows join the first.
        workspace.switch("floating");
        let left_only = vec![("one".to_string(), left)];
        let placed = workspace.arrange(&left_only);
        assert_eq!(placed.len(), 2);
        assert!(placed.iter().all(|(_, at)| at.loc.x + at.size.w <= 1280));
        assert_eq!(workspace.screen_of(&2), Some("one"));
        assert!(workspace.arrange(&[]).is_empty(), "no screen, no places");
    }

    #[test]
    fn an_arrow_finds_the_window_beside_that_way() {
        let r = |x: i32, y: i32, w: i32, h: i32| Rectangle::new((x, y).into(), (w, h).into());
        // Split's four: 1 on the left half, 2 top right, 3 and 4 below it.
        let windows = [
            (1, r(8, 8, 628, 784)),
            (2, r(644, 8, 628, 388)),
            (3, r(644, 404, 310, 388)),
            (4, r(962, 404, 310, 388)),
        ];
        let from = |w: usize| windows[w - 1].1;
        let others = |w: u32| -> Vec<(u32, Rectangle<i32, Logical>)> {
            windows.iter().filter(|(x, _)| *x != w).cloned().collect()
        };
        assert_eq!(toward(from(4), &others(4), Direction::Left), Some(3));
        assert_eq!(toward(from(3), &others(3), Direction::Left), Some(1));
        assert_eq!(toward(from(4), &others(4), Direction::Up), Some(2));
        assert_eq!(toward(from(1), &others(1), Direction::Right), Some(2));
        assert_eq!(
            toward(from(2), &others(2), Direction::Down),
            Some(3),
            "a tie goes to the older"
        );
        assert_eq!(toward(from(4), &others(4), Direction::Right), None);
        assert_eq!(toward(from(1), &others(1), Direction::Left), None);
        assert_eq!(Direction::parse("up"), Some(Direction::Up));
        assert_eq!(Direction::parse("north"), None);
    }

    #[test]
    fn a_workspace_holds_any_policy() {
        let area = Rectangle::from_size((1280, 800).into());
        let mut policy: Box<dyn WindowPolicy<u32>> = Box::new(Fill(Vec::new()));
        assert_eq!(policy.open(1, Size::default(), area), area);
        policy.open(2, (300, 200).into(), area);
        policy.close(&1);
        let smaller = Rectangle::from_size((1024, 768).into());
        assert_eq!(policy.arrange(smaller), [(2, smaller)]);
        assert_eq!(policy.name(), "fill");
    }

    #[test]
    fn a_gap_is_dropped_only_where_it_leaves_no_room() {
        let gaps = Gaps {
            inner: 12,
            outer: 4,
        };
        let small = Rectangle::from_size((40, 40).into());
        assert_eq!(gaps.within(small), Gaps { inner: 0, outer: 4 });
        let screen = Rectangle::from_size((1280, 800).into());
        assert_eq!(gaps.within(screen), gaps);
        assert_eq!(
            Gaps::from_tokens(&edel::tokens::Tokens::built_in()),
            Gaps::uniform(8)
        );
    }

    #[test]
    fn a_screen_turns_only_by_the_quarter() {
        assert_eq!(turned(Some(90)), Transform::_90);
        assert_eq!(turned(Some(270)), Transform::_270);
        assert_eq!(turned(Some(45)), Transform::Normal);
        assert_eq!(turned(None), Transform::Normal);
    }

    #[test]
    fn a_touch_lands_where_the_turned_picture_drew() {
        // A 1280x800 screen turned 90 degrees is laid out 800 wide and 1280
        // tall. What is drawn at a point lands in the buffer where the
        // renderer puts it (smithay turns by the inverse); a touch there must
        // come back to the same point.
        let size = Size::<f64, Logical>::from((800.0, 1280.0));
        for turn in [
            Transform::Normal,
            Transform::_90,
            Transform::_180,
            Transform::_270,
        ] {
            let on = glass(turn, size);
            for drawn in [(0.0, 0.0), (100.0, 40.0), (799.0, 1279.0)] {
                let drawn = Point::<f64, Logical>::from(drawn);
                let on_glass = turn
                    .invert()
                    .transform_rect_in(Rectangle::new(drawn, (0.0, 0.0).into()), &size)
                    .loc;
                let back = on_turned(turn, on_glass, on);
                assert!(
                    (back.x - drawn.x).abs() < 1e-9 && (back.y - drawn.y).abs() < 1e-9,
                    "{turn:?}: {drawn:?} came back as {back:?}"
                );
            }
        }
    }

    #[test]
    fn a_tile_keeps_to_the_window_s_least_and_most_size() {
        let tile = Rectangle::new((100, 50).into(), (800, 600).into());
        let none = Size::from((0, 0));
        assert_eq!(kept_to(tile, none, none), tile);
        // Grows no wider than 400 and no taller than 300: centred.
        assert_eq!(
            kept_to(tile, none, (400, 300).into()),
            Rectangle::new((300, 200).into(), (400, 300).into())
        );
        // Shrinks no smaller than 1000x700: the top left corner kept.
        assert_eq!(
            kept_to(tile, (1000, 700).into(), none),
            Rectangle::new((100, 50).into(), (1000, 700).into())
        );
        // Only the width is limited.
        assert_eq!(
            kept_to(tile, none, (400, 0).into()),
            Rectangle::new((300, 50).into(), (400, 600).into())
        );
    }

    #[test]
    fn the_mode_ladder_starts_at_the_chosen_mode_then_goes_down() {
        let modes = [
            (1920, 1080, 60000),
            (2560, 1440, 60000),
            (1920, 1080, 144000),
            (1280, 720, 60000),
        ];
        assert_eq!(mode_ladder(&modes, 1), [1, 2, 0, 3]);
        assert_eq!(mode_ladder(&modes, 3), [3, 1, 2, 0]);
        assert!(mode_ladder(&[], 0).is_empty());
    }
}

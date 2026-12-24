//! The launcher (M5.3b): Super, tapped alone, or the menu button opens
//! it beside the panel's start, the preset's `[launcher] style = "menu"`.
//! A search line over the apps whose names, keywords or commands match
//! what was typed (`edel::apps`), the best first, each with its icon;
//! Up and Down choose, Page Up and Page Down jump a screenful, Home and
//! End go to the first and last, and the wheel or touchpad scrolls, so
//! every app is reachable however many there are (M8.73); Ctrl+Backspace
//! erases a word, Return or a click starts one, Escape, Super again or a
//! click elsewhere closes it. It holds the keyboard, its buffers and the app list only while open:
//! shell-ui's idle memory stays the panel's.
//! Drawing is plain and tested without a display. A typed website (`host.tld`
//! or an address) puts "Install ... as an app" first, a web app (M6.4).
//! Typed words also find the system's own actions: Lock, Suspend, Restart
//! and Shut down. They start no program: [`Launcher::action`] says which
//! one a row is, and the shell does it (M5.3b).

use edel::app_permissions::is_agent;
use edel::i18n::{tr, trf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use smithay_client_toolkit::reexports::calloop::LoopHandle;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};

use tiny_skia::{Pixmap, PixmapPaint, Transform};

use accesskit::{Rect, Role};
use edel::tokens::Tokens;

use crate::a11y::Item;
use crate::link::Link;
use crate::paint::{self, Text, fill, mix};
use crate::popup::{self, INSET, PAD, middle};
use crate::power;
use crate::widgets::Task;
use edel::apps::{self, App};

/// The id prefix of the system's own actions in the list (`edel-action:lock`),
/// which no desktop file has.
const ACTION: &str = "edel-action:";

/// One of the system's own actions the launcher finds by name (M5.3b): the
/// shell does it when the row is picked, and nothing is started from a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Lock,
    /// Suspend, Restart or Shut down, as the power list does them.
    Power(power::Choice),
}

impl Action {
    /// The name the log line says: `lock`, or the choice's own name.
    pub fn name(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Power(choice) => choice.name(),
        }
    }

    /// The shell's icon for the row: the lock, or the choice's.
    fn glyph(self) -> &'static str {
        match self {
            Action::Lock => "lock",
            Action::Power(choice) => choice.icon(),
        }
    }
}

/// The system's actions as entries of the list: Lock, then the power
/// choices, with the words the search finds them by, `;` apart.
fn system_actions() -> Vec<App> {
    let mut out = vec![apps::system_action(
        &format!("{ACTION}lock"),
        tr("Lock"),
        tr("lock screen"),
    )];
    for (choice, words) in [
        (power::Choice::Suspend, tr("sleep;standby")),
        (power::Choice::Restart, tr("reboot")),
        (power::Choice::ShutDown, tr("power off;turn off;shutdown")),
    ] {
        out.push(apps::system_action(
            &format!("{ACTION}{}", choice.name()),
            tr(choice.label()),
            words,
        ));
    }
    out
}

/// The action an entry of the list is, None for an app's file.
fn action_of(app: &App) -> Option<Action> {
    match app.id.strip_prefix(ACTION)? {
        "lock" => Some(Action::Lock),
        name => power::CHOICES
            .into_iter()
            .find(|choice| choice.name() == name)
            .map(Action::Power),
    }
}

/// Its width in logical pixels, its search line's height and how many
/// apps it shows at once: the same however many match, so it never changes
/// size as people type. The list scrolls past them.
pub const WIDTH: u32 = 360;
pub const ROWS: usize = 8;
const SEARCH: f32 = 40.0;

/// Its size in logical pixels: the search line and `ROWS` rows.
pub fn size(tokens: &Tokens) -> (u32, u32) {
    let rows = ROWS as f32 * tokens.row as f32;
    (WIDTH, (PAD + SEARCH + PAD + rows + PAD) as u32)
}

/// What the launcher shows: what was typed, the names of the rows shown
/// (from `top`), their icons (one per name: None for the install row) and
/// which shown row is chosen. `web` is the address the first row installs,
/// when what was typed is a website (M6.4); that row is then `names[0]`
/// while it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub query: String,
    pub names: Vec<String>,
    pub icons: Vec<Option<String>>,
    /// A system action's icon in the shell's set, per shown row, None for an
    /// app's row, which has `icons` instead.
    pub glyphs: Vec<Option<&'static str>>,
    pub selected: usize,
    pub top: usize,
    pub web: Option<String>,
}

/// What a screen reader reads of the launcher (M6.9): the search line
/// first, its typed text as its value, then one list item for each row
/// shown, named by its app. The focus is the chosen row, or the search
/// line when no app is listed.
pub fn nodes(view: &View, tokens: &Tokens) -> (Vec<Item>, Option<usize>) {
    let w = WIDTH as f64;
    let (pad, search) = (PAD as f64, SEARCH as f64);
    let first = PAD + SEARCH + PAD;
    let row = tokens.row as f64;
    let field = Item {
        role: Role::SearchInput,
        label: tr("Search apps").to_string(),
        bounds: Rect::new(pad, pad, w - pad, pad + search),
        children: vec![],
        toggled: None,
        value: None,
        value_text: Some(view.query.clone()),
        disabled: false,
    };
    let mut items = vec![field];
    for (i, name) in view.names.iter().enumerate() {
        let top = (first as f64) + i as f64 * row;
        items.push(Item {
            role: Role::ListItem,
            label: name.clone(),
            bounds: Rect::new(pad, top, w - pad, top + row),
            children: vec![],
            toggled: None,
            value: None,
            value_text: None,
            disabled: false,
        });
    }
    let focus = if view.names.is_empty() {
        0
    } else {
        1 + view.selected
    };
    (items, Some(focus))
}

/// The row at `y` logical pixels from the launcher's top, if any.
pub fn row_at(y: f32, tokens: &Tokens) -> Option<usize> {
    let top = PAD + SEARCH + PAD;
    if y < top {
        return None;
    }
    let row = ((y - top) / tokens.row as f32) as usize;
    (row < ROWS).then_some(row)
}

/// Draws `view` at `scale` into `pixmap`, its size times `scale`. `icons`
/// draws each app row's icon (its generic one when the app has none); None
/// draws the rows without icons, as the tests do. The names start after
/// the icon's room either way, so the layout never depends on `icons`.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    mut text: Option<&mut Text>,
    icons: Option<&mut edel::app_icons::Icons>,
    scale: f32,
) {
    let s = scale;
    popup::card(pixmap, tokens, s);
    let w = WIDTH as f32;
    // The search line, a little lighter than the launcher.
    let field = mix(tokens.panel, tokens.panel_text, 0.08);
    let r = tokens.radius_control as f32 * s;
    fill(
        pixmap,
        PAD * s,
        PAD * s,
        (w - 2.0 * PAD) * s,
        SEARCH * s,
        r,
        field,
    );
    let first = PAD + SEARCH + PAD;
    let row = tokens.row as f32;
    let chosen = (view.selected < view.names.len()).then_some(view.selected);
    // The lit row first (no labels: they come below, after the icons).
    popup::rows(
        pixmap,
        tokens,
        None,
        view.names.iter().map(String::as_str),
        first,
        chosen,
        s,
    );
    let px = (tokens.panel_icon as f32 * s).round();
    let icon_x = (PAD + INSET) * s;
    let label_x = icon_x + px + 8.0 * s;
    // A system action's row draws the shell's own icon, in the text colour.
    for (i, glyph) in view.glyphs.iter().enumerate() {
        let Some(glyph) = glyph else {
            continue;
        };
        let y = (first + i as f32 * row) * s + (row * s - px) / 2.0;
        paint::icon(pixmap, glyph, px, icon_x, y, tokens.panel_text);
    }
    if let Some(icons) = icons {
        for (i, icon) in view.icons.iter().enumerate() {
            let Some(name) = icon else {
                continue;
            };
            let x = icon_x;
            let y = (first + i as f32 * row) * s + (row * s - px) / 2.0;
            match icons.get(name, px as u32) {
                Some(picture) => pixmap.draw_pixmap(
                    x as i32,
                    y as i32,
                    picture.as_ref(),
                    &PixmapPaint::default(),
                    Transform::identity(),
                    None,
                ),
                None => paint::icon(
                    pixmap,
                    "app-generic",
                    px,
                    x,
                    y,
                    mix(tokens.panel_text, tokens.panel, 0.35),
                ),
            }
        }
    }
    let size = tokens.panel_text_size as f32 * s;
    if let Some(text) = text.as_deref_mut() {
        let label_room = (w - 2.0 * (PAD + INSET)) * s - px - 8.0 * s;
        for (i, label) in view.names.iter().enumerate() {
            let mut line = text.fit(label, size, label_room);
            let y = middle(first + i as f32 * row, row, size, s);
            text.draw(pixmap, &mut line, label_x, y, tokens.panel_text);
        }
    }
    let Some(text) = text else {
        return;
    };
    let room = (w - 2.0 * (PAD + INSET)) * s;
    let dim = mix(tokens.panel_text, tokens.panel, 0.45);
    let (words, ink) = if view.query.is_empty() {
        (tr("Type to search"), dim)
    } else {
        (view.query.as_str(), tokens.panel_text)
    };
    let mut line = text.fit(words, size, room);
    let left = (PAD + INSET) * s;
    text.draw(pixmap, &mut line, left, middle(PAD, SEARCH, size, s), ink);
    // Where the next letter goes: after the text, or just before the
    // hint.
    let x = if view.query.is_empty() {
        left - 4.0 * s
    } else {
        left + line.width + s
    };
    let (y, h) = ((PAD + 10.0) * s, (SEARCH - 20.0) * s);
    fill(pixmap, x, y, 2.0 * s, h, s, tokens.accent);
    if view.names.is_empty() {
        let mut line = text.fit(tr("No app matches"), size, room);
        let y = middle(first, tokens.row as f32, size, s);
        text.draw(pixmap, &mut line, left, y, dim);
    }
}

/// What the launcher knows while open, and the apps it started, until
/// they end.
#[derive(Default)]
pub struct Launcher {
    apps: Vec<App>,
    pub query: String,
    /// The chosen row, absolute: row 0 is the install row when there is one.
    pub selected: usize,
    /// The first row shown (absolute); the rows from here are `ROWS` at most.
    pub top: usize,
    children: Vec<(Child, String)>,
    /// The link that tells the compositor an app is starting (M8.52c).
    pub link: Link,
    /// The apps started and not yet showing a window, by desktop file id,
    /// with when (M8.52c): their panel cells pulse.
    starting: Vec<(String, Instant)>,
    /// Where the pulse's timer runs, and whether it does.
    handle: Option<LoopHandle<'static, crate::Shell>>,
    pulsing: bool,
    /// The AI agents among the children, by process id and app id
    /// (M8.89), and those that ended since [`Launcher::take_ended_agents`].
    agents: Vec<(u32, String)>,
    ended_agents: Vec<String>,
    /// Whether a default app still to come was started and not yet answered
    /// ([`Launcher::take_to_come`]).
    to_come: bool,
}

/// How long an app's cell pulses when it shows no window.
pub const STARTING: Duration = Duration::from_secs(20);
/// How often the pulse steps.
const PULSE_STEP: Duration = Duration::from_millis(125);

impl Launcher {
    /// A launcher that tells the compositor through `link` when it starts an
    /// app (M8.52c).
    pub fn new(link: Link, handle: LoopHandle<'static, crate::Shell>) -> Launcher {
        Launcher {
            link,
            handle: Some(handle),
            ..Launcher::default()
        }
    }

    /// The apps still starting, by desktop file id: those whose window has
    /// not shown among `windows` and whose [`STARTING`] has not passed.
    pub fn starting(&mut self, windows: &[Task]) -> Vec<String> {
        self.starting.retain(|(id, since)| {
            since.elapsed() < STARTING && !windows.iter().any(|t| apps::belongs(&t.app_id, id))
        });
        self.starting.iter().map(|(id, _)| id.clone()).collect()
    }

    /// Steps the pulse every [`PULSE_STEP`] while an app is starting, by
    /// `Shell::pulse`, from the first start until none is.
    fn pulse(&mut self) {
        if self.pulsing {
            return;
        }
        let Some(handle) = &self.handle else {
            return;
        };
        self.pulsing = true;
        let _ = handle.insert_source(Timer::immediate(), |_, _, shell: &mut crate::Shell| {
            if shell.pulse() {
                TimeoutAction::ToDuration(PULSE_STEP)
            } else {
                shell.launcher.pulsing = false;
                TimeoutAction::Drop
            }
        });
    }

    /// Reads the apps afresh, so one just installed is there, and the
    /// system's actions beside them.
    pub fn open(&mut self) {
        self.apps = apps::read_all(&apps::dirs());
        self.apps.extend(system_actions());
        self.query.clear();
        self.selected = 0;
        self.top = 0;
        self.reap();
    }

    /// Forgets the apps, to keep nothing while closed.
    pub fn close(&mut self) {
        self.apps = Vec::new();
        self.query = String::new();
        self.reap();
    }

    /// How many apps it offers: the system's actions are not counted.
    pub fn count(&self) -> usize {
        self.apps
            .iter()
            .filter(|app| action_of(app).is_none())
            .count()
    }

    /// The address the first row installs: what was typed, when it is a
    /// website (M6.4), as the scheme it opens with.
    fn web(&self) -> Option<String> {
        let typed = self.query.trim();
        edel::web_apps::is_url(typed).then(|| edel::web_apps::normalise(typed))
    }

    /// How many rows come before the apps: the install row, when there is one.
    fn offset(&self) -> usize {
        usize::from(self.web().is_some())
    }

    /// Every app the search matches, the best first: the whole list, which
    /// the view shows a screenful of at a time. With nothing typed the
    /// system's actions are not listed, only the apps.
    fn matches(&self) -> Vec<&App> {
        let found = apps::search(&self.apps, &self.query);
        if self.query.trim().is_empty() {
            found
                .into_iter()
                .filter(|app| action_of(app).is_none())
                .collect()
        } else {
            found
        }
    }

    /// Every row the list has now: the install row, if any, then the apps.
    fn rows(&self) -> usize {
        self.offset() + self.matches().len()
    }

    /// The absolute row of the shown row `row`, else the chosen row.
    fn absolute(&self, row: Option<usize>) -> usize {
        row.map(|r| self.top + r).unwrap_or(self.selected)
    }

    /// What is shown: the rows from `top`, `ROWS` at most, with their
    /// icons, and the chosen one among them.
    pub fn view(&self) -> View {
        let web = self.web();
        let mut rows: Vec<(String, Option<String>, Option<&'static str>)> = Vec::new();
        if web.is_some() {
            let install = trf("Install {url} as an app", &[("url", self.query.trim())]);
            rows.push((install, None, None));
        }
        rows.extend(self.matches().iter().map(|a| match action_of(a) {
            Some(action) => (a.name.clone(), None, Some(action.glyph())),
            None => {
                let icon = a.icon.clone().unwrap_or_else(|| a.id.clone());
                (a.name.clone(), Some(icon), None)
            }
        }));
        let total = rows.len();
        let top = self.top.min(total);
        let end = (top + ROWS).min(total);
        let shown = &rows[top..end];
        View {
            selected: self
                .selected
                .saturating_sub(top)
                .min(shown.len().saturating_sub(1)),
            query: self.query.clone(),
            names: shown.iter().map(|(name, _, _)| name.clone()).collect(),
            icons: shown.iter().map(|(_, icon, _)| icon.clone()).collect(),
            glyphs: shown.iter().map(|(_, _, glyph)| *glyph).collect(),
            top,
            web,
        }
    }

    /// The address the row (else the chosen one) installs, when it is the
    /// install row; None for an app's row. `row` is a shown row.
    pub fn install_url(&self, row: Option<usize>) -> Option<String> {
        let row = self.absolute(row);
        if row == 0 { self.web() } else { None }
    }

    /// Something typed: the search starts again from the best match.
    pub fn typed(&mut self, text: &str) {
        self.query.push_str(text);
        self.selected = 0;
        self.top = 0;
    }

    pub fn erase(&mut self) {
        self.query.pop();
        self.selected = 0;
        self.top = 0;
    }

    /// Ctrl+Backspace: removes the trailing spaces, then the word before
    /// them, as a text field does.
    pub fn erase_word(&mut self) {
        let kept = self.query.trim_end().len();
        self.query.truncate(kept);
        let kept = self
            .query
            .trim_end_matches(|c: char| !c.is_whitespace())
            .len();
        self.query.truncate(kept);
        self.selected = 0;
        self.top = 0;
    }

    /// Up (-1) or down (1), staying on the list, which follows the choice.
    pub fn step(&mut self, by: i32) {
        let last = self.rows().saturating_sub(1) as i32;
        self.selected = (self.selected as i32 + by).clamp(0, last.max(0)) as usize;
        self.keep_shown();
    }

    /// A screenful up (-1) or down (1).
    pub fn page(&mut self, by: i32) {
        self.step(by * ROWS as i32);
    }

    /// The first row, and the last.
    pub fn first(&mut self) {
        self.selected = 0;
        self.keep_shown();
    }

    pub fn last(&mut self) {
        self.selected = self.rows().saturating_sub(1);
        self.keep_shown();
    }

    /// Scrolls the list `by` rows (the wheel's, down positive), not past
    /// its ends. The choice moves only when it would leave the shown rows.
    pub fn scroll(&mut self, by: i32) {
        let max = self.rows().saturating_sub(ROWS) as i32;
        self.top = (self.top as i32 + by).clamp(0, max) as usize;
        if self.selected < self.top {
            self.selected = self.top;
        } else if self.selected >= self.top + ROWS {
            self.selected = self.top + ROWS - 1;
        }
    }

    /// Chooses the shown row `row` (a pointer's, from `row_at`), if it is
    /// a row of the list.
    pub fn choose(&mut self, row: usize) {
        let absolute = self.top + row;
        if absolute < self.rows() {
            self.selected = absolute;
        }
    }

    /// Makes the chosen row a valid one and shown: `top` moves so that
    /// `top <= selected < top + ROWS`, and `top` stays within the list.
    fn keep_shown(&mut self) {
        let rows = self.rows();
        self.selected = self.selected.min(rows.saturating_sub(1));
        if self.selected < self.top {
            self.top = self.selected;
        }
        if self.selected >= self.top + ROWS {
            self.top = self.selected + 1 - ROWS;
        }
        self.top = self.top.min(rows.saturating_sub(ROWS));
    }

    /// The desktop file id of the app on `row`, else the chosen one; none
    /// for the install row (M8.53c: its own menu opens on a right click) and
    /// for a system action, which has no menu.
    pub fn app_id(&self, row: Option<usize>) -> Option<String> {
        let row = self.absolute(row).checked_sub(self.offset())?;
        let app = self.matches().get(row).copied()?;
        action_of(app).is_none().then(|| app.id.clone())
    }

    /// The system action on `row`, else the chosen one; None for an app's
    /// row. The caller does the action, and then never calls `start`.
    pub fn action(&self, row: Option<usize>) -> Option<Action> {
        let row = self.absolute(row).checked_sub(self.offset())?;
        self.matches().get(row).and_then(|app| action_of(app))
    }

    /// Starts the app on `row`, else the chosen one; its name if one
    /// started. `row` is a shown row. A system action starts nothing: None.
    pub fn start(&mut self, row: Option<usize>) -> Option<String> {
        let row = self.absolute(row).checked_sub(self.offset())?;
        let app = (*self.matches().get(row)?).clone();
        if action_of(&app).is_some() {
            return None;
        }
        self.run(&app).then_some(app.name)
    }

    /// Starts `app`, kept as a child to collect when it ends; whether it
    /// started.
    pub fn run(&mut self, app: &App) -> bool {
        self.start_app(&apps::command(app), &app.name, &app.id)
    }

    /// Starts `argv` as `spawn` does, for the app whose desktop file id is
    /// `id`, and tells the compositor it is starting, so the pointer shows
    /// it is busy until the app's window maps (M8.52c). A default app that
    /// is still to come has no window: its download is asked for (M8.108).
    pub fn start_app(&mut self, argv: &[String], name: &str, id: &str) -> bool {
        let started = self.spawn(argv, name);
        if argv.iter().eq(edel::apps_fetch::NOW) {
            self.to_come |= started;
        } else if started {
            self.link.starting(id);
            self.starting.retain(|(s, _)| s != id);
            self.starting.push((id.to_string(), Instant::now()));
            self.pulse();
        }
        started
    }

    /// Starts `argv`, a program and its arguments, called `name` in what
    /// is logged, kept as a child to collect when it ends (quick settings
    /// start Settings this way too); whether it started.
    pub fn spawn(&mut self, argv: &[String], name: &str) -> bool {
        let Some((program, args)) = argv.split_first() else {
            return false;
        };
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(home) = std::env::var_os("HOME") {
            command.current_dir(home);
        }
        match command.spawn() {
            Ok(child) => {
                if let Some(id) = argv
                    .iter()
                    .find(|a| is_agent(crate::app_permissions::agents(), a))
                {
                    self.agents.push((child.id(), id.clone()));
                }
                self.children.push((child, name.to_string()));
                eprintln!("edel-shell-ui: launched {name} ({})", argv.join(" "));
                true
            }
            Err(e) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    crate::messages::app_not_started(name, e)
                );
                false
            }
        }
    }

    /// Collects the apps that ended, so none lingers as a zombie, and
    /// says which ended and how: a store whose window never showed is
    /// then told apart from one still starting.
    pub fn reap(&mut self) {
        let mut ended = Vec::new();
        self.children
            .retain_mut(|(child, name)| match child.try_wait() {
                Ok(Some(_)) | Err(_) => {
                    ended.push(child.id());
                    Self::said_ended(name, child.try_wait())
                }
                Ok(None) => true,
            });
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.agents)
            .into_iter()
            .partition(|(pid, _)| ended.contains(pid));
        self.agents = kept;
        self.ended_agents.extend(gone.into_iter().map(|(_, id)| id));
    }

    /// Whether a default app that is still to come was started since the last
    /// call (M8.108).
    pub fn take_to_come(&mut self) -> bool {
        std::mem::take(&mut self.to_come)
    }

    /// The AI agents that ended since the last call (M8.89), so shell-ui
    /// can say when one left changes in its copy.
    pub fn take_ended_agents(&mut self) -> Vec<String> {
        std::mem::take(&mut self.ended_agents)
    }

    /// Says how a child ended; false, so `retain_mut` drops it.
    fn said_ended(name: &str, status: std::io::Result<Option<std::process::ExitStatus>>) -> bool {
        match status {
            Ok(Some(status)) if status.success() => {
                eprintln!("edel-shell-ui: {name} ended");
                false
            }
            Ok(Some(status)) => {
                eprintln!(
                    "edel-shell-ui: {}",
                    crate::messages::app_failed(name, status)
                );
                false
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(pixmap: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = pixmap.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    #[test]
    fn the_chosen_row_is_lit_and_the_corners_are_round() {
        let tokens = Tokens::built_in();
        let view = View {
            query: "fo".into(),
            names: vec!["Foot".into(), "Foot Client".into()],
            icons: vec![None, None],
            glyphs: vec![None, None],
            selected: 1,
            top: 0,
            web: None,
        };
        let (_, height) = size(&tokens);
        let high = tokens.row;
        let mut pixmap = Pixmap::new(WIDTH, height).unwrap();
        paint(&mut pixmap, &view, &tokens, None, None, 1.0);
        assert_eq!(pixel(&pixmap, 0, 0)[3], 0, "a round corner");
        let back = pixel(&pixmap, WIDTH / 2, height - 4);
        assert_eq!(back, tokens.panel.bytes());
        // Row 1 is lit, row 0 is not; 4 px in from the left of each.
        let first = (PAD + SEARCH + PAD) as u32;
        let row = |i: u32| pixel(&pixmap, PAD as u32 + 4, first + i * high + high / 2);
        assert_eq!(row(0), back);
        assert_ne!(row(1), back);
        assert_eq!(row_at(0.0, &tokens), None);
        let y = PAD + SEARCH + PAD + high as f32 * 1.5;
        assert_eq!(row_at(y, &tokens), Some(1));
        assert_eq!(row_at(height as f32, &tokens), None);
    }

    #[test]
    fn a_screen_reader_reads_the_search_line_and_the_listed_apps() {
        let tokens = Tokens::built_in();
        let view = View {
            query: "fo".into(),
            names: vec!["Foot".into(), "Foot Client".into()],
            icons: vec![None, None],
            glyphs: vec![None, None],
            selected: 1,
            top: 0,
            web: None,
        };
        let (items, focus) = nodes(&view, &tokens);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].role, Role::SearchInput);
        assert_eq!(items[0].label, "Search apps");
        assert_eq!(items[0].value_text.as_deref(), Some("fo"));
        assert_eq!(
            (items[1].role, items[1].label.as_str()),
            (Role::ListItem, "Foot")
        );
        assert_eq!(items[2].label, "Foot Client");
        assert_eq!(focus, Some(2), "the chosen row is focused");
        let first = (PAD + SEARCH + PAD) as f64;
        assert_eq!(items[2].bounds.y0, first + tokens.row as f64);
        let (none, focus) = nodes(
            &View {
                query: "zz".into(),
                names: vec![],
                icons: vec![],
                glyphs: vec![],
                selected: 0,
                top: 0,
                web: None,
            },
            &tokens,
        );
        assert_eq!(none.len(), 1, "no app listed: the search line alone");
        assert_eq!(focus, Some(0), "the search line holds the focus");
    }

    #[test]
    fn shift_tab_moves_the_choice_back() {
        let app = |name: &str| {
            apps::parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"
            ))
            .unwrap()
        };
        let mut launcher = Launcher {
            apps: vec![app("Files"), app("Foot"), app("Text Editor")],
            ..Launcher::default()
        };
        launcher.step(popup::tab_step(false));
        launcher.step(popup::tab_step(false));
        assert_eq!(launcher.selected, 2);
        launcher.step(popup::tab_step(true));
        assert_eq!(launcher.selected, 1, "Shift+Tab goes back one row");
    }

    #[test]
    fn a_website_puts_the_install_row_first_and_a_name_does_not() {
        let app = |name: &str| {
            apps::parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"
            ))
            .unwrap()
        };
        let mut launcher = Launcher {
            apps: vec![app("Files"), app("Foot")],
            ..Launcher::default()
        };
        launcher.typed("example.org");
        let view = launcher.view();
        assert_eq!(view.web.as_deref(), Some("https://example.org"));
        assert_eq!(view.names, ["Install example.org as an app"]);
        assert_eq!(
            launcher.install_url(None).as_deref(),
            Some("https://example.org")
        );
        assert_eq!(launcher.start(None), None, "the install row starts no app");
        launcher.step(1);
        assert_eq!(launcher.selected, 0, "one row");
        launcher.query.clear();
        launcher.typed("fo");
        let view = launcher.view();
        assert_eq!(view.web, None);
        assert_eq!(view.names, ["Foot"]);
        assert_eq!(launcher.install_url(None), None);
        // A typed address with no app of that name shows the install row alone.
        launcher.query.clear();
        launcher.typed("https://files.org");
        assert_eq!(launcher.view().names.len(), 1);
        launcher.query = "files".into();
        let view = launcher.view();
        assert_eq!(view.web, None, "a name is not a website");
        assert_eq!(view.names, ["Files"]);
    }

    #[test]
    fn a_right_click_names_the_app_of_its_row_and_not_the_install_row() {
        let app = |id: &str, name: &str| {
            let mut app = apps::parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"
            ))
            .unwrap();
            app.id = id.into();
            app
        };
        let mut launcher = Launcher {
            apps: vec![app("files", "Files"), app("foot", "Foot")],
            ..Launcher::default()
        };
        assert_eq!(launcher.app_id(Some(1)).as_deref(), Some("foot"));
        assert_eq!(
            launcher.app_id(None).as_deref(),
            Some("files"),
            "the chosen row"
        );
        assert_eq!(launcher.app_id(Some(5)), None, "below the list");
        launcher.typed("example.org");
        assert_eq!(
            launcher.app_id(Some(0)),
            None,
            "the install row has no menu"
        );
    }

    #[test]
    fn typing_narrows_and_the_choice_stays_on_the_list() {
        let app = |name: &str| {
            apps::parse(&format!(
                "[Desktop Entry]\nType=Application\nName={name}\nExec=true\n"
            ))
            .unwrap()
        };
        let mut launcher = Launcher {
            apps: vec![app("Files"), app("Foot"), app("Text Editor")],
            ..Launcher::default()
        };
        assert_eq!(launcher.view().names.len(), 3);
        launcher.step(5);
        assert_eq!(launcher.selected, 2);
        launcher.typed("fo");
        assert_eq!(launcher.view().names, ["Foot"]);
        assert_eq!(launcher.selected, 0);
        launcher.step(1);
        assert_eq!(launcher.selected, 0, "one match");
        launcher.erase();
        assert_eq!(launcher.query, "f");
        launcher.typed("zz");
        assert!(launcher.view().names.is_empty());
        assert_eq!(launcher.start(None), None, "nothing to start");
        // `true` starts and ends at once.
        launcher.query.clear();
        assert_eq!(launcher.start(Some(1)), Some("Foot".to_string()));
        launcher.children[0].0.wait().unwrap();
        launcher.reap();
        assert!(launcher.children.is_empty());
        launcher.close();
        assert!(launcher.view().names.is_empty());
    }

    /// A launcher over twenty apps, "App 00" to "App 19", in that order.
    fn twenty() -> Launcher {
        let apps = (0..20)
            .map(|i| {
                apps::parse(&format!(
                    "[Desktop Entry]\nType=Application\nName=App {i:02}\nExec=true\n"
                ))
                .unwrap()
            })
            .collect();
        Launcher {
            apps,
            ..Launcher::default()
        }
    }

    #[test]
    fn a_long_list_scrolls_to_its_last_app() {
        let mut launcher = twenty();
        for _ in 0..19 {
            launcher.step(1);
        }
        assert_eq!(launcher.selected, 19);
        assert_eq!(launcher.top, 12);
        let view = launcher.view();
        assert_eq!(view.names.len(), 8);
        assert_eq!(view.names[7], "App 19");
        assert_eq!(view.selected, 7);
        launcher.first();
        assert_eq!((launcher.selected, launcher.top), (0, 0));
        launcher.last();
        assert_eq!((launcher.selected, launcher.top), (19, 12));
        launcher.page(-1);
        assert_eq!(launcher.selected, 11);
        assert_eq!(launcher.top, 11);
    }

    #[test]
    fn the_wheel_moves_the_list_and_keeps_the_choice_shown() {
        let mut launcher = twenty();
        launcher.scroll(3);
        assert_eq!(launcher.top, 3);
        assert_eq!(launcher.selected, 3, "the choice moves into the shown rows");
        launcher.scroll(100);
        assert_eq!(launcher.top, 12, "not past the last screenful");
        launcher.scroll(-100);
        assert_eq!(launcher.top, 0);
        assert!((0..8).contains(&launcher.view().selected));
    }

    #[test]
    fn a_shown_row_names_the_right_app() {
        let mut launcher = twenty();
        launcher.scroll(5);
        launcher.choose(2);
        assert_eq!(launcher.selected, 7);
        let view = launcher.view();
        assert_eq!(view.selected, 2);
        assert_eq!(view.names[2], "App 07");
    }

    #[test]
    fn ctrl_backspace_erases_a_word() {
        let mut launcher = Launcher::default();
        launcher.typed("text edi");
        launcher.erase_word();
        assert_eq!(launcher.query, "text ");
        launcher.erase_word();
        assert_eq!(launcher.query, "");
    }

    /// Twenty apps and the system's actions, as `open` lists them.
    fn with_actions() -> Launcher {
        let mut launcher = twenty();
        launcher.apps.extend(system_actions());
        launcher
    }

    #[test]
    fn the_system_actions_are_not_listed_until_something_is_typed() {
        let launcher = with_actions();
        assert_eq!(launcher.count(), 20, "the actions are not counted");
        let view = launcher.view();
        assert_eq!(view.names.len(), ROWS);
        assert!(view.names.iter().all(|n| n.starts_with("App ")), "{view:?}");
        assert_eq!(launcher.action(None), None);
    }

    #[test]
    fn typed_words_find_the_system_actions_with_their_action() {
        let cases = [
            ("reboot", Action::Power(power::Choice::Restart)),
            ("power off", Action::Power(power::Choice::ShutDown)),
            ("restart", Action::Power(power::Choice::Restart)),
            ("lock", Action::Lock),
            ("sleep", Action::Power(power::Choice::Suspend)),
        ];
        for (typed, want) in cases {
            let mut launcher = with_actions();
            launcher.typed(typed);
            assert_eq!(launcher.action(None), Some(want), "{typed}");
        }
    }

    #[test]
    fn a_system_action_row_has_no_menu_starts_nothing_and_draws_the_shells_icon() {
        let mut launcher = with_actions();
        launcher.typed("restart");
        let view = launcher.view();
        assert_eq!(view.names, vec!["Restart".to_string()]);
        assert_eq!(view.glyphs, vec![Some("restart")]);
        assert_eq!(view.icons, vec![None]);
        assert_eq!(launcher.app_id(None), None);
        assert_eq!(launcher.start(None), None);
        assert!(launcher.children.is_empty(), "nothing was started");
        // An app's row has no action.
        let mut apps = with_actions();
        apps.typed("app 03");
        assert_eq!(apps.action(None), None);
        assert_eq!(apps.app_id(None).as_deref(), Some(apps.apps[3].id.as_str()));
    }

    #[test]
    fn the_action_names_are_the_log_names() {
        assert_eq!(Action::Lock.name(), "lock");
        assert_eq!(Action::Power(power::Choice::ShutDown).name(), "shutdown");
        assert_eq!(Action::Power(power::Choice::Suspend).glyph(), "moon");
    }
}

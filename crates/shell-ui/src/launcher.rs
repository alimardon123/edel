//! The launcher (M5.3b): Super, tapped alone, or the menu button opens
//! it beside the panel's start, the preset's `[launcher] style = "menu"`.
//! A search line over the apps whose names, keywords or commands match
//! what was typed (`edel::apps`), the best first; Up and Down choose,
//! Return or a click starts one, Escape, Super again or a click
//! elsewhere closes it. It holds the keyboard, its buffers and the app
//! list only while open: shell-ui's idle memory stays the panel's.
//! Drawing is plain and tested without a display. A typed website (`host.tld`
//! or an address) puts "Install ... as an app" first, a web app (M6.4).

use edel::i18n::{tr, trf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use smithay_client_toolkit::reexports::calloop::LoopHandle;
use smithay_client_toolkit::reexports::calloop::timer::{TimeoutAction, Timer};

use tiny_skia::Pixmap;

use accesskit::{Rect, Role};
use edel::tokens::Tokens;

use crate::a11y::Item;
use crate::link::Link;
use crate::paint::{Text, fill, mix};
use crate::popup::{self, INSET, PAD, middle};
use crate::widgets::Task;
use edel::apps::{self, App};

/// Its width in logical pixels, its search line's height and how many
/// apps it shows: the same however many match, so it never changes size
/// as people type.
pub const WIDTH: u32 = 360;
pub const ROWS: usize = 8;
const SEARCH: f32 = 40.0;

/// Its size in logical pixels: the search line and `ROWS` rows.
pub fn size(tokens: &Tokens) -> (u32, u32) {
    let rows = ROWS as f32 * tokens.row as f32;
    (WIDTH, (PAD + SEARCH + PAD + rows + PAD) as u32)
}

/// What the launcher shows: what was typed, the matching apps' names
/// and which is chosen. `web` is the address the first row installs, when
/// what was typed is a website (M6.4); that row is then `names[0]`.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub query: String,
    pub names: Vec<String>,
    pub selected: usize,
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

/// Draws `view` at `scale` into `pixmap`, its size times `scale`.
pub fn paint(
    pixmap: &mut Pixmap,
    view: &View,
    tokens: &Tokens,
    mut text: Option<&mut Text>,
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
    let chosen = (view.selected < view.names.len()).then_some(view.selected);
    let names = view.names.iter().take(ROWS).map(String::as_str);
    popup::rows(pixmap, tokens, text.as_deref_mut(), names, first, chosen, s);
    let Some(text) = text else {
        return;
    };
    let size = tokens.panel_text_size as f32 * s;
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
    pub selected: usize,
    children: Vec<(Child, String)>,
    /// The link that tells the compositor an app is starting (M8.52c).
    pub link: Link,
    /// The apps started and not yet showing a window, by desktop file id,
    /// with when (M8.52c): their panel cells pulse.
    starting: Vec<(String, Instant)>,
    /// Where the pulse's timer runs, and whether it does.
    handle: Option<LoopHandle<'static, crate::Shell>>,
    pulsing: bool,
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

    /// Reads the apps afresh, so one just installed is there.
    pub fn open(&mut self) {
        self.apps = apps::read_all(&apps::dirs());
        self.query.clear();
        self.selected = 0;
        self.reap();
    }

    /// Forgets the apps, to keep nothing while closed.
    pub fn close(&mut self) {
        self.apps = Vec::new();
        self.query = String::new();
        self.reap();
    }

    /// How many apps it offers.
    pub fn count(&self) -> usize {
        self.apps.len()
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

    fn matches(&self) -> Vec<&App> {
        let mut found = apps::search(&self.apps, &self.query);
        found.truncate(ROWS - self.offset());
        found
    }

    /// Every row the list has now: the install row, if any, then the apps.
    fn rows(&self) -> usize {
        self.offset() + self.matches().len()
    }

    pub fn view(&self) -> View {
        let web = self.web();
        let mut names = Vec::new();
        if web.is_some() {
            names.push(trf(
                "Install {url} as an app",
                &[("url", self.query.trim())],
            ));
        }
        names.extend(self.matches().iter().map(|a| a.name.clone()));
        View {
            selected: self.selected.min(names.len().saturating_sub(1)),
            query: self.query.clone(),
            names,
            web,
        }
    }

    /// The address the row (else the chosen one) installs, when it is the
    /// install row; None for an app's row.
    pub fn install_url(&self, row: Option<usize>) -> Option<String> {
        let row = row.unwrap_or(self.selected);
        if row == 0 { self.web() } else { None }
    }

    /// Something typed: the search starts again from the best match.
    pub fn typed(&mut self, text: &str) {
        self.query.push_str(text);
        self.selected = 0;
    }

    pub fn erase(&mut self) {
        self.query.pop();
        self.selected = 0;
    }

    /// Up (-1) or down (1), staying on the list.
    pub fn step(&mut self, by: i32) {
        let last = self.rows().saturating_sub(1) as i32;
        self.selected = (self.selected as i32 + by).clamp(0, last.max(0)) as usize;
    }

    /// The desktop file id of the app on `row`, else the chosen one; none
    /// for the install row (M8.53c: its own menu opens on a right click).
    pub fn app_id(&self, row: Option<usize>) -> Option<String> {
        let row = row.unwrap_or(self.selected).checked_sub(self.offset())?;
        self.matches().get(row).map(|a| a.id.clone())
    }

    /// Starts the app on `row`, else the chosen one; its name if one
    /// started.
    pub fn start(&mut self, row: Option<usize>) -> Option<String> {
        let row = row.unwrap_or(self.selected).checked_sub(self.offset())?;
        let app = (*self.matches().get(row)?).clone();
        self.run(&app).then_some(app.name)
    }

    /// Starts `app`, kept as a child to collect when it ends; whether it
    /// started.
    pub fn run(&mut self, app: &App) -> bool {
        self.start_app(&apps::command(app), &app.name, &app.id)
    }

    /// Starts `argv` as `spawn` does, for the app whose desktop file id is
    /// `id`, and tells the compositor it is starting, so the pointer shows
    /// it is busy until the app's window maps (M8.52c).
    pub fn start_app(&mut self, argv: &[String], name: &str, id: &str) -> bool {
        let started = self.spawn(argv, name);
        if started {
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
        self.children
            .retain_mut(|(child, name)| match child.try_wait() {
                Ok(None) => true,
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
                Err(_) => false,
            });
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
            selected: 1,
            web: None,
        };
        let (_, height) = size(&tokens);
        let high = tokens.row;
        let mut pixmap = Pixmap::new(WIDTH, height).unwrap();
        paint(&mut pixmap, &view, &tokens, None, 1.0);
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
            selected: 1,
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
                selected: 0,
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
}

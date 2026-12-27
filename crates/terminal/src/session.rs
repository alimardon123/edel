//! One shell: Ghostty's engine that understands what it prints, the
//! pseudo-terminal it runs in and the commands it ran. The only file but
//! those in `ui/` that knows the toolkit, and the only one that knows the
//! engine, so another engine would replace this file alone.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use cpui::{Frame, Rect, Response, Ui, Waker};
use cpui_ghostty::{
    CopyOnSelect, CursorStyle, DetectedLinkKind, GridAnchor, KeyBinding, PtyConfig, PtySession,
    Rgb, Terminal, TerminalConfig, TerminalTheme, TerminalThemeName, ThemeSource,
};
use edel::i18n::trf;
use edel::tokens::{Colour, Tokens};

use crate::marks::{Commands, Mark, Scanner};
use crate::panes::Pane;
use crate::prefs::Prefs;
use crate::suggest::{self, Folder, Past, takes};

/// Between the edge of the terminal and its text, logical pixels: room for
/// the line beside each command.
pub const SIDE: f32 = 16.0;
pub const TOP: f32 = 8.0;
/// How many commands a shell remembers; the text they printed is kept as
/// long as the engine keeps its lines.
const COMMANDS: usize = 500;
/// A program that fails this soon never really ran: its tab stays, so that
/// what it said can be read.
const SOON: Duration = Duration::from_secs(2);

/// The keys that are the window's own, so the engine lets them pass. The
/// window reads them in `ui/keys.rs`.
const OURS: &[&str] = &[
    "ctrl+shift+t",
    "ctrl+shift+w",
    "ctrl+shift+n",
    "ctrl+shift+d",
    "ctrl+shift+e",
    "ctrl+shift+f",
    "ctrl+,",
    "ctrl+plus",
    "ctrl+shift+plus",
    "ctrl+minus",
    "ctrl+0",
    "ctrl+tab",
    "ctrl+shift+tab",
    "ctrl+page_up",
    "ctrl+page_down",
    "alt+shift+left",
    "alt+shift+right",
    "alt+shift+up",
    "alt+shift+down",
    "alt+1",
    "alt+2",
    "alt+3",
    "alt+4",
    "alt+5",
    "alt+6",
    "alt+7",
    "alt+8",
    "alt+9",
];

/// What to run, and where.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub dir: Option<PathBuf>,
    /// The program and its arguments; empty is the person's shell.
    pub command: Vec<String>,
}

/// How every terminal of the window looks and behaves.
#[derive(Debug, Clone, PartialEq)]
pub struct Dress {
    size: f32,
    /// Light and dark.
    themes: [TerminalTheme; 2],
    cursor: CursorStyle,
    copy: bool,
    /// The window paints the ground, not each terminal.
    clear: bool,
}

impl Dress {
    pub fn new(light: &Tokens, dark: &Tokens, prefs: &Prefs) -> Dress {
        Dress {
            size: prefs.text_size.unwrap_or(light.text_size) as f32,
            themes: match presets(&prefs.colours) {
                Some([light, dark]) => [
                    TerminalTheme::from_name(light, false),
                    TerminalTheme::from_name(dark, true),
                ],
                None => [ours(light), ours(dark)],
            },
            cursor: match prefs.cursor.as_str() {
                "bar" => CursorStyle::Bar,
                "underline" => CursorStyle::Underline,
                _ => CursorStyle::Block,
            },
            copy: prefs.copy_on_select,
            clear: prefs.opacity < 100,
        }
    }

    /// What lies behind the text.
    pub fn background(&self, dark: bool) -> cpui::Color {
        self.themes[usize::from(dark)].background.to_color()
    }

    fn config(&self) -> TerminalConfig {
        let [light, dark] = self.themes.clone().map(Box::new);
        TerminalConfig {
            font_size: self.size,
            // A little more than the font's own line, so the prompt's bar is
            // close to its words and still has room round them.
            line_height: 1.17,
            theme: ThemeSource::Adaptive { light, dark },
            cursor_style: self.cursor,
            // A blinking cursor would wake the computer twice a second.
            cursor_blink: false,
            // The session does it, as what it copies is made plain first.
            copy_on_select: CopyOnSelect::False,
            background_opacity: self.opacity(),
            // The window has its own.
            built_in_search_bar: false,
            built_in_context_menu: false,
            keybinds: OURS
                .iter()
                .filter_map(|keys| KeyBinding::parse_ghostty(&format!("{keys}=unbind")))
                .collect(),
            aria_label: edel::i18n::tr("Terminal").to_string(),
            ..TerminalConfig::default().padding_xy(SIDE, TOP)
        }
    }

    /// The pane behind the terminal paints the see-through ground.
    fn opacity(&self) -> f32 {
        if self.clear { 0.0 } else { 1.0 }
    }
}

/// Whether a set of colours is dark on a light desktop too, and the window
/// with it.
pub fn always_dark(name: &str) -> bool {
    name == "dark" || presets(name).is_some_and(|[light, dark]| light == dark)
}

/// The light and dark one of a set of colours by its name in the settings;
/// none for the desktop's own, `dark` and `desktop`. A set made for the dark alone is dark in
/// both.
fn presets(name: &str) -> Option<[TerminalThemeName; 2]> {
    use TerminalThemeName as N;
    Some(match name {
        "tokyo-night" => [N::TokyoNightDay, N::TokyoNight],
        "catppuccin" => [N::CatppuccinLatte, N::CatppuccinMocha],
        "solarized" => [N::SolarizedLight, N::SolarizedDark],
        "gruvbox" => [N::GruvboxLight, N::GruvboxDark],
        "dracula" => [N::Dracula; 2],
        "nord" => [N::Nord; 2],
        _ => return None,
    })
}

/// The background of a set of colours, for its round mark in the menu.
pub fn ground(name: &str, tokens: &Tokens, dark: bool) -> cpui::Color {
    let theme = match presets(name) {
        Some(both) => TerminalTheme::from_name(both[usize::from(dark)], dark),
        None => ours(tokens),
    };
    theme.background.to_color()
}

/// The desktop's own colours, from the tokens.
fn ours(tokens: &Tokens) -> TerminalTheme {
    let rgb = |colour: Colour| {
        let [r, g, b, _] = colour.bytes();
        Rgb(r, g, b)
    };
    let t = &tokens.terminal;
    let mark = |share: u16| {
        let [from, to] = [t.background.bytes(), t.yellow.bytes()];
        let mix = |i: usize| {
            ((u16::from(from[i]) * (100 - share) + u16::from(to[i]) * share) / 100) as u8
        };
        Rgb(mix(0), mix(1), mix(2))
    };
    TerminalTheme::from_ansi16(
        rgb(t.foreground),
        rgb(t.background),
        rgb(t.cursor),
        rgb(t.selection),
        None,
        mark(35),
        mark(70),
        [
            t.black,
            t.red,
            t.green,
            t.yellow,
            t.blue,
            t.magenta,
            t.cyan,
            t.white,
            t.bright_black,
            t.bright_red,
            t.bright_green,
            t.bright_yellow,
            t.bright_blue,
            t.bright_magenta,
            t.bright_cyan,
            t.bright_white,
        ]
        .map(rgb),
    )
}

/// How a command stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Running,
    Worked,
    Failed,
}

/// One command as the terminal shows it now.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// Its first and last line, counted from the top of what is shown;
    /// either may lie outside.
    pub first: i64,
    pub last: i64,
    pub standing: Standing,
    pub took: Duration,
    /// When it started, by the clock.
    pub clock: SystemTime,
    /// Whether its first line leaves room for the times at its end.
    pub free: bool,
    /// How wide the text of its first line is, and whether that is the
    /// prompt's coloured bar.
    pub wide: f32,
    pub bar: bool,
    /// Which command it is, for `output` and `line`: its place in the list.
    pub which: usize,
}

/// What came of one frame.
pub struct Shown {
    pub area: Response,
    /// A link or file the person pressed with Ctrl held.
    pub opened: Option<String>,
    /// The program asked for attention.
    pub bell: bool,
}

pub struct Session {
    tag: Pane,
    terminal: Terminal,
    /// What `signs` last said, already with the terminal.
    signs: Vec<(u16, u16, Rgb)>,
    pty: Option<PtySession>,
    /// The shell, until its place on the screen is known: one that starts
    /// in another size draws its first line for that size.
    waits: Option<PtyConfig>,
    /// Has the window look here again; the shell has it too, for when it
    /// prints.
    waker: Option<Waker>,
    scanner: Scanner,
    commands: Commands<GridAnchor>,
    /// The commands of before, read when the first line is typed.
    past: Option<Past>,
    /// What lies in the folder whose names are typed.
    folder: Option<Folder>,
    /// What is offered of both, in grey after the cursor.
    offer: String,
    /// Whether the shell has yet to answer what was sent: until then the
    /// offer is for a line that is no longer what is typed.
    sent: bool,
    /// Bytes on their way from the shell to the engine.
    bytes: Vec<u8>,
    size: (u16, u16),
    dress: Dress,
    started: Instant,
    /// The folder the shell is in, and the program running in it.
    dir: Option<PathBuf>,
    running: Option<String>,
    /// What the running program calls its window.
    title: Option<String>,
    /// The selected text last copied by itself.
    copied: Option<String>,
    /// How it ended, when it is still shown.
    ended: Option<Option<u32>>,
}

/// What a pane runs, and where.
fn program(start: &Start) -> PtyConfig {
    let mut command = match start.command.split_first() {
        Some((program, arguments)) => PtyConfig::command(program).args(arguments),
        None => PtyConfig {
            args: Vec::new(),
            ..PtyConfig::shell()
        },
    };
    command = command
        .shell_integration(false)
        // Known on every machine a person may sign in to from here.
        .env("TERM", "xterm-256color")
        .env("TERM_PROGRAM", "edel-terminal")
        .env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    command.cwd = (start.dir.clone())
        .filter(|dir| dir.is_dir())
        .or_else(|| std::env::home_dir().filter(|dir| dir.is_dir()));
    command
}

impl Session {
    /// Starts a shell. One that cannot start says why in its own place.
    pub fn start(tag: Pane, start: &Start, dress: &Dress) -> Session {
        Session {
            tag,
            signs: Vec::new(),
            terminal: Terminal::new(dress.config()).with_tag(tag),
            pty: None,
            waits: Some(program(start)),
            waker: None,
            scanner: Scanner::default(),
            commands: Commands::new(COMMANDS),
            past: None,
            folder: None,
            offer: String::new(),
            sent: false,
            bytes: Vec::new(),
            size: (0, 0),
            dress: dress.clone(),
            started: Instant::now(),
            dir: start.dir.clone(),
            running: None,
            title: None,
            copied: None,
            ended: None,
        }
    }

    /// Starts the shell that waited for its size.
    fn spawn(&mut self, (cols, rows): (u16, u16)) {
        let Some(command) = self.waits.take() else {
            return;
        };
        match PtySession::spawn(&command.size(cols, rows)) {
            Ok(pty) => self.pty = Some(pty),
            Err(why) => {
                self.terminal.feed(why.as_bytes());
                self.ended = Some(None);
            }
        }
        self.started = Instant::now();
    }

    /// Takes in what the shell printed. False once it has ended and its
    /// place can go.
    pub fn pump(&mut self, ui: &Ui<'_>) -> bool {
        let Some(pty) = &self.pty else {
            return true;
        };
        if self.waker.is_none() {
            pty.set_waker(ui.waker());
            self.waker = Some(ui.waker());
        }
        let mut bytes = std::mem::take(&mut self.bytes);
        let printed = pty.drain_into(&mut bytes);
        if printed {
            self.take(&bytes);
        } else if self.folder.as_mut().is_some_and(Folder::came) {
            self.offer();
        }
        bytes.clear();
        self.bytes = bytes;
        let Some(pty) = &self.pty else {
            return true;
        };
        if pty.is_alive() || pty.has_pending() && printed {
            return true;
        }
        let code = pty.exit_code();
        if code != Some(0) && self.started.elapsed() < SOON {
            self.ended = Some(code);
            self.pty = None;
            return true;
        }
        false
    }

    /// Gives the engine what the shell printed, stopping at every mark to
    /// remember where it stands.
    fn take(&mut self, bytes: &[u8]) {
        let now = Instant::now();
        let mut from = 0;
        for (end, mark) in self.scanner.scan(bytes) {
            self.terminal.feed(&bytes[from..end]);
            from = end;
            let engine = self.terminal.engine();
            let Some(at) = engine.track_cursor() else {
                continue;
            };
            if mark == Mark::Prompt
                && let Some((_, row)) = engine.resolve_anchor_screen(&at)
            {
                // A prompt above what came before it: the screen was cleared.
                self.commands.retain(|prompt| {
                    (engine.resolve_anchor_screen(prompt)).is_some_and(|(_, was)| was < row)
                });
            }
            self.commands.mark(mark, at, now);
            if mark == Mark::Prompt {
                // The command before may have made files or taken them away.
                self.folder = None;
            }
            if mark == Mark::Run
                && let Some(line) = self.sent_line()
                && let Some(past) = &mut self.past
            {
                past.add(&line);
            }
        }
        self.terminal.feed(&bytes[from..]);
        self.sent = false;
        self.offer();
    }

    /// Shows what can be offered for the line as it is now.
    fn offer(&mut self) {
        let offer = self.offered().unwrap_or_default();
        if offer != self.offer {
            self.terminal.set_ghost(&offer);
            self.offer = offer;
        }
    }

    /// The line at the prompt, while the cursor stands at its end.
    fn line_typed(&self) -> Option<String> {
        let engine = self.terminal.engine();
        if engine.is_alternate_screen() {
            return None;
        }
        let place = |at: &GridAnchor| engine.resolve_anchor_screen(at);
        let (from, row) = place(self.commands.input()?)?;
        let (to, now) = place(&engine.track_cursor()?)?;
        if now != row || to <= from {
            return None;
        }
        let line = engine.line(row);
        let (line, after) = line.split_at(byte_of(&line, to));
        if !after.trim().is_empty() {
            return None;
        }
        // The engine leaves out the spaces a line ends with.
        let spaces = usize::from(to).saturating_sub(cells(line) as usize);
        let typed = line.get(byte_of(line, from)..)?.trim_end();
        Some(typed.to_string() + &" ".repeat(spaces))
    }

    /// The rest of a command of before that begins as the line at the
    /// prompt, or else of a name in the folder being typed.
    fn offered(&mut self) -> Option<String> {
        let typed = self.line_typed()?;
        let home = std::env::home_dir().unwrap_or_default();
        // On another computer the folders are not these.
        let here = self.dir.clone().filter(|_| self.running.is_none());
        let name = here
            .as_ref()
            .and_then(|here| suggest::name(&typed, here, &home));
        let past = (self.past).get_or_insert_with(|| Past::read(&home.join(".bash_history")));
        let Some((here, name)) = here.zip(name) else {
            return past.rest(&typed, |_| true).map(String::from);
        };
        if !(self.folder.as_ref()).is_some_and(|folder| folder.is(&name.folder)) {
            let waker = self.waker.clone();
            let done = move || waker.iter().for_each(Waker::wake);
            self.folder = Some(Folder::read(&name.folder, done));
        }
        let folder = self.folder.as_mut()?;
        folder.came();
        if folder.waits() {
            return None;
        }
        let fits = |line: &str| !folder.is(&here) || folder.fits(line);
        let rest = past.rest(&typed, fits).map(String::from);
        rest.or_else(|| folder.rest(&name))
    }

    /// The line just sent, where it took one row: a longer one may hold what
    /// the shell itself wrote between its rows.
    fn sent_line(&self) -> Option<String> {
        let engine = self.terminal.engine();
        let command = self.commands.running()?;
        let (from, row) = engine.resolve_anchor_screen(command.input.as_ref()?)?;
        let (_, out) = engine.resolve_anchor_screen(command.output.as_ref()?)?;
        let line = engine.line(row);
        (out == row + 1).then(|| line[byte_of(&line, from)..].to_string())
    }

    /// Looks at what runs in the terminal now and in which folder. Cheap:
    /// three small files of the kernel.
    pub fn look_around(&mut self) {
        let Some(pty) = &self.pty else {
            self.running = None;
            return;
        };
        let shell = pty.child_id();
        let front = pty.foreground();
        if let Some(shell) = shell
            && let Ok(dir) = std::fs::read_link(format!("/proc/{shell}/cwd"))
        {
            self.dir = Some(dir);
        }
        self.running = (front.filter(|front| Some(*front) != shell))
            .and_then(|front| std::fs::read_to_string(format!("/proc/{front}/comm")).ok())
            .map(|name| name.trim().to_string());
        if self.running.is_none() {
            self.title = None;
        }
    }

    pub fn tag(&self) -> Pane {
        self.tag
    }

    /// Whether it printed something that is still to be taken in.
    pub fn waiting(&self) -> bool {
        self.pty.as_ref().is_some_and(PtySession::has_pending)
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// The program that has the terminal, when it is not the shell.
    pub fn running(&self) -> Option<&str> {
        self.running.as_deref()
    }

    /// What the running program calls its window.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The words for a shell that ended at once.
    pub fn ended(&self) -> Option<String> {
        self.ended.map(|code| match code {
            Some(code) => trf(
                "This ended right away ({code}).",
                &[("code", &code.to_string())],
            ),
            None => edel::i18n::tr("This could not be started.").into(),
        })
    }

    /// Whether a command runs whose time is counted.
    pub fn counting(&self) -> bool {
        self.commands.running().is_some()
    }

    /// The exit code of the last command, when it failed.
    pub fn failed(&self) -> Option<i32> {
        let last = self.commands.last_ended()?;
        last.ended
            .and_then(|(_, code)| code)
            .filter(|code| *code != 0)
    }

    /// Columns and rows.
    pub fn grid(&self) -> (u16, u16) {
        self.size
    }

    /// One line's height.
    pub fn line(&self) -> f32 {
        self.terminal.metrics().line_height
    }

    pub fn dress(&mut self, dress: &Dress) {
        if self.dress == *dress {
            return;
        }
        let ground = self.dress.clear != dress.clear;
        self.dress = dress.clone();
        let [light, dark] = dress.themes.clone();
        self.terminal.set_adaptive_theme(light, dark);
        self.terminal.set_font_size(dress.size);
        self.terminal.set_cursor_style(dress.cursor, false);
        if ground {
            let solid = format!("background-opacity = {}\n", dress.opacity());
            self.terminal.apply_ghostty_config_str(&solid);
        }
    }

    /// Draws the terminal in the room it is given.
    pub fn show(&mut self, ui: &mut Ui<'_>) -> Shown {
        let shown = self.terminal.show(ui);
        if !shown.outbound.is_empty() {
            // A line sent at the prompt starts a command's clock.
            if shown.outbound.contains(&b'\r') {
                self.commands.enter(Instant::now());
            }
            let offer = self.offer.as_bytes();
            let taken = !self.sent && !offer.is_empty() && takes(shown.outbound);
            if let Some(pty) = &self.pty {
                pty.write(if taken { offer } else { shown.outbound });
            }
            self.sent = true;
        }
        let grid = (shown.cols, shown.rows);
        // The toolkit knows a place from the frame before, so the size is
        // right once two frames agree on it.
        let known = self.size == grid && shown.response.rect().w > 0.0;
        if self.size != grid {
            self.size = grid;
            if let Some(pty) = &mut self.pty {
                let rect = shown.response.rect();
                let scale = ui.scale_factor();
                let pixels = |size: f32| (size * scale).round().clamp(0.0, 65535.0) as u16;
                pty.resize(grid.0, grid.1, pixels(rect.w), pixels(rect.h));
            }
        }
        if let Some(title) = shown.title_changed {
            self.title = Some(title.trim().to_string()).filter(|title| !title.is_empty());
        }
        let opened = shown.link_clicked.map(|link| {
            let near = self
                .dir
                .as_deref()
                .filter(|_| link.kind == DetectedLinkKind::FilePath);
            match near {
                Some(dir) => file_named(dir, &link.url),
                None => link.url,
            }
        });
        let (area, bell) = (shown.response, shown.bell);
        let signs = self.signs();
        if signs != self.signs {
            self.terminal.set_inks(signs.clone());
            self.signs = signs;
            ui.request_repaint();
        }
        if self.dress.copy && !ui.input().down {
            let now = self.selected();
            if let Some(text) = now.clone().filter(|_| now != self.copied) {
                ui.copy_text(text);
            }
            self.copied = now;
        }
        if self.waits.is_some() {
            if known {
                self.spawn(grid);
            }
            ui.request_repaint();
        }
        Shown { area, opened, bell }
    }

    pub fn paint(&mut self, tag: Pane, frame: &mut Frame<'_>, rect: Rect) -> bool {
        self.terminal.paint_if(tag, frame, rect)
    }

    /// The commands with a line on show, newest first. None while a
    /// program such as an editor has the whole terminal.
    pub fn blocks(&self) -> Vec<Block> {
        let engine = self.terminal.engine();
        let mut blocks = Vec::new();
        if engine.is_alternate_screen() {
            return blocks;
        }
        let row = |at: &GridAnchor| {
            let (_, row) = engine.resolve_anchor_screen(at)?;
            i64::try_from(row).ok()
        };
        let top = engine.scrollbar().offset as i64;
        let now = Instant::now();
        let lines = engine.line_count() as i64;
        // The line under the block being looked at.
        // A screen that was cleared has lost where a prompt was drawn first.
        let begins = |first: Option<&GridAnchor>, prompt: i64| {
            first
                .and_then(row)
                .map_or(prompt, |first| first.min(prompt))
        };
        let waits = self.commands.prompt().and_then(row);
        let mut next = waits.map_or(lines, |prompt| begins(self.commands.first(), prompt));
        let count = self.commands.list().count();
        for (which, command) in (0..count).rev().zip(self.commands.list().rev()) {
            let Some(first) = row(&command.prompt).filter(|first| *first < next) else {
                continue;
            };
            let mut last = next - 1;
            next = begins(command.first.as_ref(), first);
            if first >= top + i64::from(engine.rows()) {
                continue;
            }
            if last < top {
                break;
            }
            // Empty lines under it are not its own, a program's last few
            // or the one before a prompt.
            let shown = top + i64::from(engine.rows());
            if last >= shown {
                last = shown;
            } else {
                while last > first && engine.line(last as usize).is_empty() {
                    last -= 1;
                }
            }
            let over = engine.line(first as usize);
            blocks.push(Block {
                first: first - top,
                last: last - top,
                standing: match (command.ended.is_none(), command.failed()) {
                    (true, _) => Standing::Running,
                    (_, true) => Standing::Failed,
                    _ => Standing::Worked,
                },
                took: command.took(now),
                clock: command.clock,
                free: over.chars().count() + 20 < usize::from(engine.cols()),
                wide: cells(&over) * self.terminal.metrics().cell_width,
                // It begins with the round end the prompt draws.
                bar: over.starts_with('\u{E0B6}'),
                which,
            });
        }
        blocks
    }

    /// The sign each command was typed after, in the colour of how it went:
    /// its line, its column and the colour. Only our own prompt's, in its
    /// blue; one the person made stays as it is.
    pub fn signs(&self) -> Vec<(u16, u16, Rgb)> {
        let viewport = self.terminal.viewport();
        let sign = |first: i64, nth: i64| {
            let line = u16::try_from(first + nth).ok()?;
            let row = viewport.row(usize::from(line))?;
            let ours = |run: &&cpui_ghostty::CellRun| {
                run.attrs.fg_ansi_base == Some(4) && row.run_text(run).starts_with('❯')
            };
            Some((line, row.runs.iter().find(ours)?.col))
        };
        let blocks = self.blocks().into_iter();
        let signs = blocks.filter_map(|block| {
            let ink = match block.standing {
                Standing::Running => return None,
                Standing::Worked => viewport.palette[2],
                Standing::Failed => viewport.palette[1],
            };
            let (line, column) = sign(block.first, i64::from(block.bar))?;
            Some((line, column, ink))
        });
        signs.collect()
    }

    /// One of the sixteen colours, for the tests.
    #[cfg(test)]
    pub fn palette(&self, slot: usize) -> Rgb {
        self.terminal.viewport().palette[slot]
    }

    /// What is offered now, and the commands it is taken from, for the tests.
    #[cfg(test)]
    pub fn offers(&self) -> &str {
        &self.offer
    }

    #[cfg(test)]
    pub fn remember(&mut self, lines: &[&str]) {
        let past = self.past.insert(Past::default());
        lines.iter().for_each(|line| past.add(line));
    }

    /// Everything the terminal holds, for the tests.
    #[cfg(test)]
    pub fn text(&self) -> String {
        let engine = self.terminal.engine();
        let lines = (0..engine.line_count()).map(|n| engine.line(n));
        lines.collect::<Vec<_>>().join("\n").trim_end().to_string()
    }

    /// Everything a command printed.
    pub fn output(&mut self, which: usize) -> Option<String> {
        let engine = self.terminal.engine();
        let screen = |at: &GridAnchor| engine.resolve_anchor_screen(at);
        let list: Vec<_> = self.commands.list().collect();
        let command = list.get(which)?;
        let start = screen(command.output.as_ref()?)?;
        let next = match list.get(which + 1) {
            Some(next) => next.first.as_ref().or(Some(&next.prompt)),
            None => self.commands.first().or(self.commands.prompt()),
        };
        let end = match next.and_then(screen) {
            Some((_, row)) => row,
            None => engine.line_count(),
        };
        let last = (engine.cols().saturating_sub(1), end.checked_sub(1)?);
        if last.1 < start.1 {
            return Some(String::new());
        }
        let text = self.terminal.engine_mut().text_between(start, last)?;
        Some(text.trim_end().to_string())
    }

    /// The last command that ended, for the menu.
    pub fn newest(&self) -> Option<usize> {
        let ended = self.commands.list().filter(|c| c.ended.is_some());
        ended.count().checked_sub(1)
    }

    /// The line of a command, as it was typed.
    pub fn typed(&mut self, which: usize) -> Option<String> {
        let engine = self.terminal.engine();
        let command = self.commands.list().nth(which)?;
        let start = engine.resolve_anchor_screen(command.input.as_ref()?)?;
        let (_, end) = engine.resolve_anchor_screen(command.output.as_ref()?)?;
        let last = (engine.cols().saturating_sub(1), end.checked_sub(1)?);
        if last.1 < start.1 {
            return None;
        }
        let text = self.terminal.engine_mut().text_between(start, last)?;
        Some(text.trim().to_string()).filter(|text| !text.is_empty())
    }

    /// Whether a line can be typed now: the shell waits at its prompt.
    pub fn waits(&self) -> bool {
        self.commands.prompt().is_some() && self.running.is_none()
    }

    /// Runs a line as if the person had typed it.
    pub fn run(&mut self, line: &str) {
        self.terminal.paste(line);
        self.terminal.write_input(b"\r");
    }

    pub fn paste(&mut self, text: &str) {
        self.terminal.paste(text);
    }

    /// Takes files dropped on it: their paths go where the person types, and
    /// one folder on an empty line is gone to. A name with keys such as
    /// Enter or Escape in it could type a command of its own, so nothing
    /// with one is taken.
    pub fn dropped(&mut self, files: &[PathBuf]) {
        let typed = |file: &PathBuf| file.to_string_lossy().contains(char::is_control);
        if files.iter().any(typed) {
            return;
        }
        let paths: Vec<String> = files.iter().map(|file| quoted(file)).collect();
        match files {
            [] => {}
            [dir] if self.empty_line() && dir.is_dir() => self.run(&format!("cd {}", paths[0])),
            _ => self.paste(&format!("{} ", paths.join(" "))),
        }
    }

    /// Whether the shell waits and nothing is typed yet.
    fn empty_line(&self) -> bool {
        let engine = self.terminal.engine();
        let place = |at: &GridAnchor| engine.resolve_anchor_screen(at);
        let starts = self.commands.input().and_then(place);
        let cursor = engine.track_cursor();
        self.waits() && starts.is_some() && starts == cursor.as_ref().and_then(place)
    }

    pub fn selected(&self) -> Option<String> {
        let text = self.terminal.selection_text();
        text.map(|text| plain(&text))
            .filter(|text| !text.is_empty())
    }

    pub fn select_all(&mut self) {
        self.terminal.select_all();
    }

    /// To the command before what is shown, or after it.
    pub fn go(&mut self, forward: bool) {
        if forward {
            self.terminal.jump_to_next_prompt();
        } else {
            self.terminal.jump_to_prev_prompt();
        }
    }

    /// Looks for `words`; how many there are and which one is marked.
    pub fn find(&mut self, words: &str) -> (usize, Option<usize>) {
        self.terminal.search(words)
    }

    pub fn find_next(&mut self, forward: bool) -> Option<usize> {
        match forward {
            true => self.terminal.find_next(),
            false => self.terminal.find_prev(),
        }
    }

    pub fn find_none(&mut self) {
        self.terminal.clear_search();
    }

    /// Whether the program in it takes the pointer itself.
    pub fn takes_pointer(&self) -> bool {
        self.terminal.engine().is_mouse_tracking()
    }
}

/// A path as a shell reads it back, in quotes where it must be.
fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    match path.chars().all(suggest::plain) {
        true => path,
        false => format!("'{}'", path.replace('\'', r"'\''")),
    }
}

/// Where the cell `column` of a line begins in its text.
fn byte_of(line: &str, column: u16) -> usize {
    let mut at = 0.0;
    let before = |(_, c): &(usize, char)| {
        let here = at < f32::from(column);
        at += cell(*c);
        here
    };
    let place = line.char_indices().skip_while(before).next();
    place.map_or(line.len(), |(byte, _)| byte)
}

/// How many cells this text takes.
fn cells(text: &str) -> f32 {
    text.trim_end().chars().map(cell).sum()
}

/// How many cells a letter takes. Chinese and the like take two; the
/// prompt's own signs, which are in the private range, take one.
fn cell(c: char) -> f32 {
    let one = [
        '\0'..'\u{1100}',
        '\u{2000}'..'\u{2E80}',
        '\u{E000}'..'\u{F900}',
    ];
    match one.iter().any(|some| some.contains(&c)) {
        true => 1.0,
        false => 2.0,
    }
}

/// Selected text as other programs can show it: the prompt's bar, whose
/// shapes and pictures are empty boxes in any other font, and the line typed
/// under it as the one line everybody knows, `ann:~/work (main)$ ls`.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut under = false;
    for (nth, line) in text.split('\n').enumerate() {
        if let Some(typed) = line.strip_prefix('❯').filter(|_| under) {
            out.push_str(typed);
            under = false;
            continue;
        }
        if nth > 0 {
            out.push('\n');
        }
        under = line.contains(ARROW);
        match under {
            true => out.push_str(&bar_in_words(line)),
            false => out.push_str(line),
        }
    }
    out
}

/// What ends each part of the prompt's bar, and the pictures its person's
/// and its branch's begin with.
const ARROW: char = '\u{E0B0}';
const PERSON: char = '\u{F007}';
const BRANCH: char = '\u{F418}';

fn bar_in_words(line: &str) -> String {
    let (mut person, mut folder, mut branch) = Default::default();
    for part in line.split(ARROW) {
        let sign = |c| ('\u{E000}'..'\u{F900}').contains(&c);
        let words = part.trim_matches(|c| c == ' ' || sign(c));
        if words.is_empty() {
        } else if part.contains(PERSON) {
            person = format!("{words}:");
        } else if part.contains(BRANCH) {
            branch = format!(" ({words})");
        } else {
            folder = words;
        }
    }
    format!("{person}{folder}{branch}$")
}

/// The file a compiler's `src/main.rs:4:2` names, seen from `dir`.
fn file_named(dir: &Path, text: &str) -> String {
    let mut name = text;
    while let Some((rest, number)) = name.rsplit_once(':')
        && number.parse::<u32>().is_ok()
    {
        name = rest;
    }
    dir.join(name).display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_letters_take_two_cells_and_the_prompts_signs_one() {
        assert_eq!(cells("\u{E0B6}\u{F007} ann \u{E0B0}  "), 8.0);
        assert_eq!(cells("\u{E0B6}\u{F07C} 花 \u{E0B0}"), 7.0);
        assert_eq!(cells("ann:~$ ls"), 9.0);
    }

    #[test]
    fn copied_commands_read_well_anywhere() {
        let seen = "\u{E0B6}\u{F007} ann \u{E0B0} \u{F07C} ~/My work \u{E0B0} \u{F418} main \u{E0B0}\u{E0B0}\n\
                    ❯ ls\n❯ notes.txt\n\nend";
        assert_eq!(plain(seen), "ann:~/My work (main)$ ls\n❯ notes.txt\n\nend");
    }
}

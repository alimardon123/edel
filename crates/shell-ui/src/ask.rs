//! A question on a screen of its own (M8.114): `edel-shell-ui --ask`,
//! which `edel` starts through `edel-compositor --ask` before it does what
//! no program may say yes to. It draws the [`Question`] read from standard
//! input over every screen, in the login screen's look, with a number to
//! type or press, and writes what the person does to standard output;
//! `edel` compares the number (`edel::question`). Digits count by the
//! key's place, so a French keyboard's top row types them without Shift.
//! Logs `question shown, N screens` and `question places ...`, never the
//! number.

use std::io::{BufRead as _, Write as _};

use anyhow::{Context, Result};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, FrameCallbackData};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::calloop::EventLoop;
use smithay_client_toolkit::reexports::calloop::channel;
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::{
    wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface,
};
use smithay_client_toolkit::reexports::client::{Connection, QueueHandle};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::keyboard::{
    KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers,
};
use smithay_client_toolkit::seat::pointer::{
    BTN_LEFT, PointerEvent, PointerEventKind, PointerHandler,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{delegate_registry, registry_handlers};
use tiny_skia::Pixmap;

use edel::i18n::tr;
use edel::question::{Answer, DIGITS, END, Question, WRONG};
use edel::tokens::{Colour, Tokens};

use crate::lock;
use crate::messages;
use crate::paint::{self, Text};
use crate::popup::Rect;
use edel::draw::{fill, mix};
use edel::text::Face;

/// The card, in logical pixels; a smaller screen shows it smaller.
const CARD: (f32, f32) = (780.0, 500.0);
const CARD_ROUND: f32 = 24.0;
const PAD: f32 = 36.0;
/// At least this much is left round the card.
const MARGIN: f32 = 16.0;
/// The words' column, left of the number's.
const WORDS_W: f32 = 408.0;
const TITLE: f32 = 24.0;
const TITLE_LINE: f32 = 32.0;
const BODY: f32 = 14.0;
const BODY_LINE: f32 = 21.0;
const FACT_LINE: f32 = 44.0;
const FACT_NAME: f32 = 12.0;
const FACT_WORDS: f32 = 15.0;
const FACT_WORDS_TOP: f32 = 17.0;
const FACT_WORDS_LINE: f32 = 20.0;
/// The number to type.
const NUMBER: f32 = 40.0;
/// The boxes the typed digits stand in.
const BOX: (f32, f32) = (46.0, 46.0);
const GAP: f32 = 8.0;
const KEY: (f32, f32) = (64.0, 44.0);
const BUTTON_H: f32 = 44.0;

/// What a press or a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Do {
    Digit(u8),
    Back,
    Cancel,
    Go,
}

/// The keys on the screen, as a telephone has them.
const KEYS: [[Option<Do>; 3]; 4] = [
    [Some(Do::Digit(1)), Some(Do::Digit(2)), Some(Do::Digit(3))],
    [Some(Do::Digit(4)), Some(Do::Digit(5)), Some(Do::Digit(6))],
    [Some(Do::Digit(7)), Some(Do::Digit(8)), Some(Do::Digit(9))],
    [None, Some(Do::Digit(0)), Some(Do::Back)],
];

/// What the key at `code` (linux/input-event-codes.h) does, by its place.
fn key(code: u32) -> Option<Do> {
    Some(match code {
        1 => Do::Cancel,
        2..=10 => Do::Digit(code as u8 - 1),
        11 | 82 => Do::Digit(0),
        71..=73 => Do::Digit(code as u8 - 64),
        75..=77 => Do::Digit(code as u8 - 71),
        79..=81 => Do::Digit(code as u8 - 78),
        14 | 111 => Do::Back,
        28 | 96 => Do::Go,
        _ => return None,
    })
}

/// Where the parts stand on a screen, and how much smaller than usual.
struct Layout {
    card: Rect,
    f: f32,
    boxes: Vec<Rect>,
    keys: Vec<(Do, Rect)>,
    cancel: Rect,
    go: Rect,
}

fn layout(w: f32, h: f32) -> Layout {
    let f = ((w - 2.0 * MARGIN) / CARD.0)
        .min((h - 2.0 * MARGIN) / CARD.1)
        .clamp(0.2, 1.0);
    let card = Rect::new(
        ((w - CARD.0 * f) / 2.0).round(),
        ((h - CARD.1 * f) / 2.0).round(),
        CARD.0 * f,
        CARD.1 * f,
    );
    // From the card's corner, at the card's own size.
    let at =
        |x: f32, y: f32, w: f32, h: f32| Rect::new(card.x + x * f, card.y + y * f, w * f, h * f);
    let right = CARD.0 - PAD;
    let keys_w = 3.0 * KEY.0 + 2.0 * GAP;
    let left = right - keys_w;
    let boxes_w = DIGITS as f32 * BOX.0 + (DIGITS as f32 - 1.0) * GAP;
    let boxes = (0..DIGITS)
        .map(|i| {
            at(
                left + (keys_w - boxes_w) / 2.0 + i as f32 * (BOX.0 + GAP),
                PAD + 72.0,
                BOX.0,
                BOX.1,
            )
        })
        .collect();
    let keys_top = PAD + 72.0 + BOX.1 + 14.0;
    let keys = KEYS
        .iter()
        .enumerate()
        .flat_map(|(row, keys)| {
            keys.iter()
                .enumerate()
                .filter_map(move |(column, key)| Some((row, column, (*key)?)))
        })
        .map(|(row, column, key)| {
            (
                key,
                at(
                    left + column as f32 * (KEY.0 + GAP),
                    keys_top + row as f32 * (KEY.1 + GAP),
                    KEY.0,
                    KEY.1,
                ),
            )
        })
        .collect();
    let bottom = CARD.1 - PAD - BUTTON_H;
    Layout {
        card,
        f,
        boxes,
        keys,
        cancel: at(PAD, bottom, 150.0, BUTTON_H),
        go: at(left, bottom, keys_w, BUTTON_H),
    }
}

impl Layout {
    fn hit(&self, x: f32, y: f32) -> Option<Do> {
        self.keys
            .iter()
            .chain([&(Do::Cancel, self.cancel), &(Do::Go, self.go)])
            .find(|(_, r)| r.contains(x, y))
            .map(|(what, _)| *what)
    }

    /// The log line CI reads.
    fn places(&self) -> String {
        let place = |r: &Rect| format!("{:.0}+{:.0}+{:.0}x{:.0}", r.x, r.y, r.w, r.h);
        format!(
            "card {}, cancel {}, go {}",
            place(&self.card),
            place(&self.cancel),
            place(&self.go)
        )
    }
}

/// What shows beside the question's own words.
#[derive(Debug, Clone, Default, PartialEq)]
struct View {
    typed: String,
    wrong: bool,
    hover: Option<Do>,
}

/// `words` on as many lines of `room` as they need, `most` at most, the
/// last cut short.
fn wrap(text: &mut Text, words: &str, size: f32, room: f32, most: usize) -> Vec<String> {
    let mut lines: Vec<String> = vec![String::new()];
    for word in words.split_whitespace() {
        let full = lines.len() >= most;
        let Some(last) = lines.last_mut() else { break };
        let longer = if last.is_empty() {
            word.to_string()
        } else {
            format!("{last} {word}")
        };
        if last.is_empty() || text.line(&longer, size).width <= room {
            *last = longer;
        } else if !full {
            lines.push(word.to_string());
        } else {
            *last = longer;
        }
    }
    lines
}

/// Draws `line` in the middle of a box.
fn centred(
    pixmap: &mut Pixmap,
    text: &mut Text,
    mut line: edel::text::Line,
    (x, y, w, h): (f32, f32, f32, f32),
    size: f32,
    colour: Colour,
) {
    let left = x + (w - line.width) / 2.0;
    text.draw(pixmap, &mut line, left, y + (h - size * 1.24) / 2.0, colour);
}

/// Draws what stays as it is on a screen of `s` device pixels a logical
/// one: the backdrop, the card, the words and the number. Kept for each
/// screen, as it is most of the work and a key must show at once.
fn paint_still(
    pixmap: &mut Pixmap,
    question: &Question,
    at: &Layout,
    tokens: &Tokens,
    text: &mut Text,
    s: f32,
) {
    let ink = tokens.backdrop_text;
    let quiet = mix(ink, tokens.lock_backdrop_deep, 0.35);
    let z = at.f * s;
    lock::backdrop(pixmap, tokens);
    lock::lift(pixmap, at.card, CARD_ROUND * at.f, s, tokens);
    lock::frosted(pixmap, at.card.device(s), CARD_ROUND * z, s, tokens);

    // The words, from the top.
    let (left, top) = ((at.card.x + PAD * at.f) * s, at.card.y * s);
    let room = WORDS_W * z;
    let mut y = top + PAD * z;
    let semibold = |text: &mut Text, words: &str, size: f32, room: f32| {
        text.fit_in(words, size, room, Face::SEMIBOLD)
    };
    for words in wrap(text, &question.title, TITLE * z, room * 0.94, 2) {
        let mut line = semibold(text, &words, TITLE * z, room);
        text.draw(pixmap, &mut line, left, y, ink);
        y += TITLE_LINE * z;
    }
    y += 12.0 * z;
    // The warning keeps its place, and the facts share the room above it.
    let warning = wrap(text, &question.warning, BODY * z, room, 4);
    let warning_top = at.cancel.y * s - (18.0 + warning.len() as f32 * BODY_LINE) * z;
    let least = FACT_WORDS_TOP + FACT_WORDS_LINE;
    let facts = question.facts.len().max(1) as f32;
    let mut spare = ((warning_top - y) / z - 8.0 - facts * least).max(0.0);
    let mut second = false;
    if spare >= FACT_WORDS_LINE {
        // Kept for the second line one fact may take.
        spare -= FACT_WORDS_LINE;
    } else {
        second = true;
    }
    let gap = (spare / facts).min(FACT_LINE - least);
    for (name, words) in &question.facts {
        let mut line = text.fit(name, FACT_NAME * z, room);
        text.draw(pixmap, &mut line, left, y, quiet);
        y += FACT_WORDS_TOP * z;
        // The longest one, what is on the disk, may take a second line.
        let lines = wrap(
            text,
            words,
            FACT_WORDS * z,
            room,
            if second { 1 } else { 2 },
        );
        second |= lines.len() > 1;
        for words in lines {
            let mut line = text.fit(&words, FACT_WORDS * z, room);
            text.draw(pixmap, &mut line, left, y, ink);
            y += FACT_WORDS_LINE * z;
        }
        y += gap * z;
    }
    let mut y = warning_top;
    for words in warning {
        let mut line = text.fit(&words, BODY * z, room);
        text.draw(pixmap, &mut line, left, y, mix(ink, quiet, 0.4));
        y += BODY_LINE * z;
    }

    // Each digit in a cell of its own, so it reads apart from the next.
    let column = at.go.device(s);
    let cell = 32.0 * z;
    let first = column.0 + (column.2 - DIGITS as f32 * cell) / 2.0;
    for (i, digit) in question.number.chars().enumerate() {
        let line = text.line_in(&digit.to_string(), NUMBER * z, Face::SEMIBOLD.tabular());
        let row = (
            first + i as f32 * cell,
            top + (PAD + 20.0) * z,
            cell,
            46.0 * z,
        );
        centred(pixmap, text, line, row, NUMBER * z, ink);
    }
}

/// Draws what a key or the pointer changes, over [`paint_still`]'s.
fn paint_live(
    pixmap: &mut Pixmap,
    question: &Question,
    view: &View,
    at: &Layout,
    tokens: &Tokens,
    text: &mut Text,
    s: f32,
) {
    let ink = tokens.backdrop_text;
    let quiet = mix(ink, tokens.lock_backdrop_deep, 0.35);
    let tint = |a: f32| Colour { a, ..ink };
    let danger = tokens.title_close_hover;
    let z = at.f * s;
    let column = at.go.device(s);
    let says = if view.wrong {
        tr("Not that number. Type this one:")
    } else {
        tr("To go ahead, type this number:")
    };
    let line = text.fit(says, BODY * z, column.2 + 2.0 * PAD * z * 0.6);
    let row = (column.0, (at.card.y + PAD * at.f) * s, column.2, 18.0 * z);
    let colour = if view.wrong { ink } else { quiet };
    centred(pixmap, text, line, row, BODY * z, colour);
    let typed: Vec<char> = view.typed.chars().collect();
    for (i, place) in at.boxes.iter().enumerate() {
        let (x, y, w, h) = place.device(s);
        fill(pixmap, x, y, w, h, 12.0 * z, tint(0.08));
        if i == typed.len() {
            paint::outline(pixmap, (x, y, w, h), 12.0 * z, 2.0 * z, tokens.accent);
        }
        if let Some(digit) = typed.get(i) {
            let line = text.line_in(&digit.to_string(), 22.0 * z, Face::SEMIBOLD.tabular());
            centred(pixmap, text, line, (x, y, w, h), 22.0 * z, ink);
        }
    }
    for (what, place) in &at.keys {
        let (x, y, w, h) = place.device(s);
        let lit = if view.hover == Some(*what) { 0.2 } else { 0.1 };
        fill(pixmap, x, y, w, h, 12.0 * z, tint(lit));
        match what {
            Do::Digit(digit) => {
                // As the number above draws it, so the two look alike.
                let line = text.line_in(&digit.to_string(), 17.0 * z, Face::SEMIBOLD.tabular());
                centred(pixmap, text, line, (x, y, w, h), 17.0 * z, ink);
            }
            _ => {
                let side = 18.0 * z;
                let (x, y) = (x + (w - side) / 2.0, y + (h - side) / 2.0);
                paint::icon(pixmap, "back", side, x, y, ink);
            }
        }
    }

    // Cancel is always there; going ahead only with a whole number.
    let whole = typed.len() == DIGITS;
    let (x, y, w, h) = at.cancel.device(s);
    let lit = if view.hover == Some(Do::Cancel) {
        0.26
    } else {
        0.16
    };
    fill(pixmap, x, y, w, h, h / 2.0, tint(lit));
    let line = text.fit_in(tr("Cancel"), 15.0 * z, w * 0.9, Face::SEMIBOLD);
    centred(pixmap, text, line, (x, y, w, h), 15.0 * z, ink);
    let (x, y, w, h) = at.go.device(s);
    let colour = match (whole, view.hover == Some(Do::Go)) {
        (false, _) => tint(0.06),
        (true, false) => danger,
        (true, true) => mix(danger, ink, 0.12),
    };
    fill(pixmap, x, y, w, h, h / 2.0, colour);
    let line = text.fit_in(&question.go, 15.0 * z, w * 0.92, Face::SEMIBOLD);
    let colour = if whole {
        ink
    } else {
        Colour { a: 0.5, ..quiet }
    };
    centred(pixmap, text, line, (x, y, w, h), 15.0 * z, colour);
}

struct Ask {
    registry: RegistryState,
    outputs: OutputState,
    seat: SeatState,
    compositor: CompositorState,
    layers: LayerShell,
    shm: Shm,
    qh: QueueHandle<Ask>,
    screens: Vec<Screen>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    pointer: Option<wl_pointer::WlPointer>,
    tokens: Tokens,
    text: Text,
    question: Question,
    view: View,
    shown: bool,
    /// A number was sent, and `edel` has not said it was wrong.
    sent: bool,
    exit: bool,
}

/// One screen's surface.
struct Screen {
    surface: LayerSurface,
    output: wl_output::WlOutput,
    size: Option<(u32, u32)>,
    scale: u32,
    pool: Option<SlotPool>,
    /// What [`paint_still`] drew at this size and scale.
    still: Option<Pixmap>,
    drawn: Option<View>,
}

/// Shows the question until it is answered or `edel` closes the pipe.
pub fn run() -> Result<()> {
    edel::i18n::init("shell-ui");
    let mut messages = std::io::BufReader::new(std::io::stdin());
    let mut next = move || -> Option<String> {
        let mut bytes = Vec::new();
        messages.read_until(END, &mut bytes).ok()?;
        (bytes.pop() == Some(END)).then(|| String::from_utf8(bytes).ok())?
    };
    let question = next().context("no question came")?;
    let question = Question::from_text(&question).context("the question could not be read")?;
    let tokens = crate::load_tokens(edel::tokens::Scheme::default());

    let connection = Connection::connect_to_env().context(messages::NO_COMPOSITOR)?;
    let (globals, queue) = registry_queue_init(&connection).context(messages::NO_GLOBALS)?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<Ask> = EventLoop::try_new().context("starting the event loop")?;
    let (tx, rx) = channel::channel::<()>();
    event_loop
        .handle()
        .insert_source(rx, |event, _, ask: &mut Ask| match event {
            channel::Event::Msg(()) => {
                ask.view = View {
                    wrong: true,
                    ..View::default()
                };
                ask.sent = false;
                ask.draw();
            }
            channel::Event::Closed => ask.exit = true,
        })
        .map_err(|e| anyhow::anyhow!("listening for the question's end: {e}"))?;
    std::thread::Builder::new()
        .name("question".into())
        .spawn(
            move || {
                while next().is_some_and(|said| said == WRONG) && tx.send(()).is_ok() {}
            },
        )?;
    let mut ask = Ask {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        seat: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)
            .with_context(|| messages::missing("wl_compositor"))?,
        layers: LayerShell::bind(&globals, &qh)
            .with_context(|| messages::missing("zwlr_layer_shell_v1"))?,
        shm: Shm::bind(&globals, &qh).with_context(|| messages::missing("wl_shm"))?,
        qh: qh.clone(),
        screens: Vec::new(),
        keyboard: None,
        pointer: None,
        text: paint::text(&tokens.font),
        tokens,
        question,
        view: View::default(),
        shown: false,
        sent: false,
        exit: false,
    };
    WaylandSource::new(connection, queue)
        .insert(event_loop.handle())
        .map_err(|e| anyhow::anyhow!("watching the compositor: {e}"))?;
    while !ask.exit {
        event_loop
            .dispatch(None, &mut ask)
            .context(messages::COMPOSITOR_GONE)?;
    }
    Ok(())
}

impl Ask {
    /// Tells `edel`, whose end of the pipe closing ends the question.
    fn say(&mut self, answer: &Answer) {
        let mut out = std::io::stdout();
        let line = answer.to_line();
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            self.exit = true;
        }
    }

    fn act(&mut self, what: Do) {
        if self.sent || !self.shown {
            return;
        }
        match what {
            Do::Digit(digit) if self.view.typed.len() < DIGITS => {
                self.view.typed.push(char::from(b'0' + digit));
            }
            Do::Back => {
                self.view.typed.pop();
            }
            Do::Cancel => {
                self.sent = true;
                self.say(&Answer::Cancel);
            }
            Do::Go if self.view.typed.len() == DIGITS => {
                self.sent = true;
                self.say(&Answer::Number(self.view.typed.clone()));
            }
            Do::Digit(_) | Do::Go => return,
        }
        self.draw();
    }

    fn draw(&mut self) {
        for screen in &mut self.screens {
            let Some((w, h)) = screen.size else {
                continue;
            };
            if screen.drawn.as_ref() == Some(&self.view) {
                continue;
            }
            let s = screen.scale;
            let (pw, ph) = (w * s, h * s);
            let at = layout(w as f32, h as f32);
            if screen.still.is_none() {
                let Some(mut still) = Pixmap::new(pw, ph) else {
                    continue;
                };
                paint_still(
                    &mut still,
                    &self.question,
                    &at,
                    &self.tokens,
                    &mut self.text,
                    s as f32,
                );
                screen.still = Some(still);
            }
            let Some(mut pixmap) = screen.still.clone() else {
                continue;
            };
            paint_live(
                &mut pixmap,
                &self.question,
                &self.view,
                &at,
                &self.tokens,
                &mut self.text,
                s as f32,
            );
            if screen.drawn.is_none() {
                eprintln!("edel-shell-ui: question places {}", at.places());
            }
            if screen.pool.is_none() {
                screen.pool = SlotPool::new(2 * (pw * ph * 4) as usize, &self.shm).ok();
            }
            let Some(pool) = &mut screen.pool else {
                continue;
            };
            let (pw, ph) = (pw as i32, ph as i32);
            let Ok((buffer, canvas)) = pool.create_buffer(pw, ph, pw * 4, wl_shm::Format::Argb8888)
            else {
                continue;
            };
            paint::to_argb(&pixmap, canvas);
            let surface = screen.surface.wl_surface();
            surface.set_buffer_scale(s as i32);
            if screen.drawn.is_none() {
                surface.damage_buffer(0, 0, pw, ph);
            } else {
                let (x, y, w, h) = at.card.device(s as f32);
                surface.damage_buffer(x as i32, y as i32, w.ceil() as i32 + 1, h.ceil() as i32 + 1);
            }
            if screen.drawn.is_none() {
                // Comes back once the compositor drew it.
                surface.frame(&self.qh, FrameCallbackData(surface.clone()));
            }
            if buffer.attach_to(surface).is_err() {
                continue;
            }
            screen.surface.commit();
            screen.drawn = Some(self.view.clone());
        }
    }

    fn pointed(&mut self, event: &PointerEvent) {
        let Some((w, h)) = self
            .screens
            .iter()
            .find(|s| s.surface.wl_surface() == &event.surface)
            .and_then(|s| s.size)
        else {
            return;
        };
        let (x, y) = (event.position.0 as f32, event.position.1 as f32);
        let hit = layout(w as f32, h as f32).hit(x, y);
        match event.kind {
            PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                if let Some(what) = hit {
                    self.act(what);
                }
            }
            PointerEventKind::Leave { .. } => {
                self.view.hover = None;
                self.draw();
            }
            PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                self.view.hover = hit;
                self.draw();
            }
            _ => {}
        }
    }
}

impl LayerShellHandler for Ask {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &LayerSurface) {
        self.screens
            .retain(|s| s.surface.wl_surface() != surface.wl_surface());
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let size = configure.new_size;
        for screen in &mut self.screens {
            if screen.surface.wl_surface() == surface.wl_surface()
                && size.0 > 0
                && size.1 > 0
                && screen.size != Some(size)
            {
                screen.size = Some(size);
                screen.drawn = None;
                screen.pool = None;
                screen.still = None;
            }
        }
        self.draw();
    }
}

impl CompositorHandler for Ask {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        for screen in &mut self.screens {
            if screen.surface.wl_surface() == surface {
                screen.scale = factor.max(1) as u32;
                screen.drawn = None;
                screen.pool = None;
                screen.still = None;
            }
        }
        self.draw();
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    /// The question is on the screen: from now on an answer counts.
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {
        if !self.shown {
            self.shown = true;
            eprintln!(
                "edel-shell-ui: question shown, {} screens",
                self.screens.len()
            );
            self.say(&Answer::Shown);
        }
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Ask {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    /// A surface over everything on `output`, with the keyboard.
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let surface = self.compositor.create_surface(qh);
        let surface = self.layers.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("edel-question"),
            Some(&output),
        );
        surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        surface.set_exclusive_zone(-1);
        surface.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        surface.commit();
        let scale = self
            .outputs
            .info(&output)
            .map_or(1, |info| info.scale_factor.max(1) as u32);
        self.screens.push(Screen {
            surface,
            output,
            size: None,
            scale,
            pool: None,
            still: None,
            drawn: None,
        });
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.screens.retain(|s| s.output != output);
    }
}

impl ShmHandler for Ask {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Ask {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers!(OutputState, SeatState);
}

impl SeatHandler for Ask {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = self.seat.get_keyboard(qh, &seat, None).ok();
        }
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                keyboard.release();
            }
        }
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl KeyboardHandler for Ask {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
    }

    fn leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: &wl_surface::WlSurface,
        _: u32,
    ) {
    }

    fn press_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        event: KeyEvent,
    ) {
        if let Some(what) = key(event.raw_code) {
            self.act(what);
        }
    }

    /// A key held down answers once.
    fn repeat_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn release_key(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_keyboard::WlKeyboard,
        _: u32,
        _: Modifiers,
        _: RawModifiers,
        _: u32,
    ) {
    }
}

impl PointerHandler for Ask {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            self.pointed(event);
        }
    }
}

delegate_registry!(Ask);
smithay_client_toolkit::delegate_dispatch2!(Ask);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_read_by_the_keys_place() {
        let typed = |codes: &[u32]| -> Vec<Option<Do>> { codes.iter().map(|c| key(*c)).collect() };
        let digits =
            |from: &[u8]| -> Vec<Option<Do>> { from.iter().map(|d| Some(Do::Digit(*d))).collect() };
        assert_eq!(
            typed(&[2, 3, 4, 5, 6, 7, 8, 9, 10, 11]),
            digits(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0])
        );
        assert_eq!(
            typed(&[79, 80, 81, 75, 76, 77, 71, 72, 73, 82]),
            digits(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 0])
        );
        assert_eq!(key(30), None);
    }

    #[test]
    fn every_part_stands_on_the_card_and_none_on_another() {
        for (w, h) in [
            (1920.0, 1080.0),
            (1366.0, 768.0),
            (800.0, 600.0),
            (640.0, 480.0),
            (480.0, 800.0),
        ] {
            let at = layout(w, h);
            assert!(at.card.x >= 0.0 && at.card.right() <= w, "{w}x{h}");
            assert!(at.card.y >= 0.0 && at.card.y + at.card.h <= h, "{w}x{h}");
            let mut parts: Vec<Rect> = at.keys.iter().map(|(_, r)| *r).collect();
            parts.extend(at.boxes.iter().copied());
            parts.extend([at.cancel, at.go]);
            for (i, a) in parts.iter().enumerate() {
                assert!(a.x >= at.card.x && a.right() <= at.card.right(), "{w}x{h}");
                assert!(a.y >= at.card.y && a.y + a.h <= at.card.y + at.card.h);
                for b in &parts[i + 1..] {
                    let apart = a.right() <= b.x
                        || b.right() <= a.x
                        || a.y + a.h <= b.y
                        || b.y + b.h <= a.y;
                    assert!(apart, "{w}x{h}: {a:?} {b:?}");
                }
            }
        }
    }
}

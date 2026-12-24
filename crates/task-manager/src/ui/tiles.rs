//! The low row of tiles at the top, one for each thing a computer runs out
//! of, and the card with the larger graph that a click on one opens. A
//! computer with two graphics cards, or five disks, has no more tiles than
//! one with one: the tile shows them together, or the busier of the cards,
//! and its card lists each by name. Each tile is
//! one drawing, so it can take the keyboard and be a button to a screen
//! reader, which a box of the toolkit's cannot.

use std::collections::{HashMap, VecDeque};

use cpui::accesskit::Role;
use cpui::{FillRule, Font, FontWeight, Key, LineCap, LineJoin, Painter, Path, Rect, Sizing};
use cpui::{StrokeStyle, Ui};
use edel::i18n::{tr, trf};

use super::TIGHT;
use super::look::{PAD, colour, grown};
use super::order::Column;
use crate::model::{Card, Disk, Link, Machine, Place};
use crate::words;

/// How many readings a graph holds: a minute.
pub const KEPT: usize = 60;
/// The least readings a tile's graph spreads over its width, so that it is
/// a line across the tile soon after the start, not a tick at its edge.
const LEAST: usize = 8;
const TILE_HEIGHT: f32 = 76.0;
/// The part of a tile its graph takes.
const SPARK: f32 = 28.0;
const GRAPH_HEIGHT: f32 = 108.0;
/// The parts, such as disks, a card has room to name.
const PARTS: usize = 3;
/// From this width a card has room for its parts beside its facts.
const WIDE: f32 = 860.0;
/// The least a graph of a speed reaches to, bytes a second, so a quiet
/// line stays low: the disk's and the network's.
const QUIET_DISK: f32 = 2_000_000.0;
const QUIET_NETWORK: f32 = 200_000.0;

/// The last minute.
#[derive(Default)]
pub struct History {
    processor: VecDeque<f32>,
    memory: VecDeque<f32>,
    disk: VecDeque<f32>,
    received: VecDeque<f32>,
    sent: VecDeque<f32>,
    /// Each graphics card by its id: percent, or bytes of memory in use.
    cards: HashMap<String, VecDeque<f32>>,
}

impl History {
    pub fn add(&mut self, m: &Machine) {
        let push = |line: &mut VecDeque<f32>, value: f32| {
            if line.len() == KEPT {
                line.pop_front();
            }
            line.push_back(value);
        };
        push(&mut self.processor, m.processor);
        push(&mut self.memory, m.memory_used as f32);
        push(&mut self.disk, m.read.saturating_add(m.written) as f32);
        push(&mut self.received, m.received as f32);
        push(&mut self.sent, m.sent as f32);
        self.cards
            .retain(|id, _| m.cards.iter().any(|c| &c.id == id));
        for card in &m.cards {
            let line = self.cards.entry(card.id.clone()).or_default();
            push(line, level(card));
        }
    }

    /// The lines of a column's graph, the main one first, and what its top
    /// stands for.
    fn of(&self, column: Column, m: &Machine) -> (Vec<&VecDeque<f32>>, f32) {
        let most = |line: &VecDeque<f32>| line.iter().copied().fold(0.0, f32::max);
        match column {
            Column::Name | Column::Processor => (vec![&self.processor], 100.0),
            Column::Memory => (vec![&self.memory], (m.memory_total as f32).max(1.0)),
            Column::Disk => (vec![&self.disk], (most(&self.disk) * 1.1).max(QUIET_DISK)),
            Column::Network => {
                let top = most(&self.received).max(most(&self.sent)) * 1.1;
                (vec![&self.received, &self.sent], top.max(QUIET_NETWORK))
            }
            Column::Graphics => {
                let main = busier(m);
                let id = |card: &Card| self.cards.get(&card.id);
                let others = m
                    .cards
                    .iter()
                    .filter(|c| Some(&c.id) != main.map(|m| &m.id));
                let lines = main.into_iter().chain(others).filter_map(id).collect();
                (lines, main.map_or(100.0, top_of))
            }
        }
    }
}

/// What a card's line shows: how busy it is, or where its driver does not
/// tell, how much of its memory is in use.
fn level(card: &Card) -> f32 {
    let memory = card.memory_used.unwrap_or(0) as f32;
    card.busy.unwrap_or(if card.asleep { 0.0 } else { memory })
}

/// What the top of a card's line stands for.
fn top_of(card: &Card) -> f32 {
    match (card.busy, card.memory_total) {
        (None, Some(total)) if !card.asleep => (total as f32).max(1.0),
        _ => 100.0,
    }
}

/// The card the tile shows: the busier one, else the first that tells
/// anything, else the first.
fn busier(m: &Machine) -> Option<&Card> {
    let told = m.cards.iter().filter(|c| c.busy.is_some());
    told.max_by(|a, b| {
        a.busy
            .partial_cmp(&b.busy)
            .unwrap_or(std::cmp::Ordering::Equal)
    })
    .or_else(|| m.cards.iter().find(|c| c.memory_used.is_some()))
    .or_else(|| m.cards.first())
}

/// Where a card is, or its name where nobody knows.
fn place(card: &Card) -> &str {
    match card.place {
        Place::BuiltIn => tr("Built-in"),
        Place::Dedicated => tr("Dedicated"),
        Place::Unknown => &card.name,
    }
}

/// `340 MB of 2 GB`, as much of it as the driver tells.
fn memory(card: &Card) -> Option<String> {
    let used = words::size(card.memory_used?);
    Some(match card.memory_total {
        Some(total) => trf(
            "{used} of {total}",
            &[("used", &used), ("total", &words::size(total))],
        ),
        None => used,
    })
}

/// The name of a column and of its tile.
pub fn title(column: Column) -> &'static str {
    match column {
        Column::Name => tr("Name"),
        Column::Processor => tr("Processor"),
        Column::Memory => tr("Memory"),
        Column::Disk => tr("Disk"),
        Column::Network => tr("Network"),
        Column::Graphics => tr("Graphics"),
    }
}

/// A tile's large number, and the small one beside its name.
fn figures(column: Column, m: &Machine) -> (String, String) {
    match column {
        Column::Name | Column::Processor => (
            words::percent(m.processor),
            m.temperature.map_or_else(String::new, degrees),
        ),
        Column::Memory => (
            words::size(m.memory_used),
            trf("of {total}", &[("total", &words::size(m.memory_total))]),
        ),
        Column::Disk => (
            words::rate(m.read.saturating_add(m.written)),
            trf("{n} busy", &[("n", &words::percent(m.disk_busy))]),
        ),
        Column::Network => (
            words::rate(m.received),
            trf("{rate} up", &[("rate", &words::rate(m.sent))]),
        ),
        Column::Graphics => {
            let Some(card) = busier(m) else {
                return Default::default();
            };
            let total = (card.memory_total)
                .map(|total| trf("of {total}", &[("total", &words::size(total))]));
            match (card.busy, card.memory_used) {
                (Some(busy), _) if m.cards.len() > 1 => {
                    (words::percent(busy), place(card).to_string())
                }
                (Some(busy), used) => (
                    words::percent(busy),
                    (card.temperature.map(degrees))
                        .or(used.map(words::size))
                        .unwrap_or_default(),
                ),
                (None, Some(used)) => (words::size(used), total.unwrap_or_default()),
                (None, None) => (tr("Unknown").to_string(), String::new()),
            }
        }
    }
}

fn degrees(celsius: f32) -> String {
    trf("{n} °C", &[("n", &format!("{celsius:.0}"))])
}

/// One tile; whether it was clicked.
pub fn tile(ui: &mut Ui<'_>, column: Column, m: &Machine, past: &History, on: bool) -> bool {
    let (large, small) = figures(column, m);
    let (lines, top) = past.of(column, m);
    let radius = ui.theme().radius_lg;
    let height = grown(&ui.theme(), TILE_HEIGHT);
    let response = ui
        .canvas(Sizing::FILL, height)
        .focusable()
        .keys(&[Key::Enter, Key::Space])
        .rounded(radius)
        .aria_role(Role::Button)
        .aria_label(title(column))
        .aria_value(format_args!("{large}, {small}"))
        .paint(|p| {
            let t = *p.theme();
            let (w, h) = p.size();
            let (edge, line) = match (on, p.response().hovered()) {
                (true, _) => (t.accent, 2.0),
                (false, true) => (t.border_strong, 1.0),
                (false, false) => (t.border, 1.0),
            };
            let whole = Rect::new(0.0, 0.0, w, h);
            p.rounded(whole, radius, edge);
            p.rounded(whole.inset(line, line), radius - line, t.surface);
            // The graph first, across the whole tile, its foot in the
            // tile's own corners; the words lie over it.
            let tall = grown(&t, SPARK);
            let area = Rect::new(line, h - tall - line, w - line * 2.0, tall);
            if let Some(main) = lines.first() {
                spark(p, area, main, top, radius - line, t.accent);
            }
            let size = t.font_size;
            let name = Font::ui(size - 1.0).weight(FontWeight(550));
            p.text(name, (PAD, grown(&t, 9.0)), title(column), t.foreground);
            let note = Font::ui(size - 1.5).tabular_nums();
            let room = w - PAD * 2.0 - p.measure(name, title(column)) - 8.0;
            let wide = p.measure(note, &small);
            if wide <= room {
                p.text(
                    note,
                    (w - PAD - wide, grown(&t, 9.0) + 0.5),
                    &small,
                    t.muted_foreground,
                );
            }
            let big = Font::ui(size + 7.0).weight(FontWeight(650)).tabular_nums();
            let big = big.letter_spacing(TIGHT);
            p.text(big, (PAD, grown(&t, 25.0)), &large, t.foreground);
        });
    response.clicked()
        || ui.key_pressed_on(&response, Key::Enter)
        || ui.key_pressed_on(&response, Key::Space)
}

/// A tile's graph: from edge to edge, over the last minute or, before
/// there is one, over what there is.
fn spark(
    p: &mut Painter<'_>,
    area: Rect,
    line: &VecDeque<f32>,
    top: f32,
    radius: f32,
    colour: cpui::Color,
) {
    if line.len() < 2 || area.w <= 0.0 {
        return;
    }
    // The lowest reading stays above the round corners.
    let (foot, right) = (area.y + area.h, area.x + area.w);
    let step = area.w / (line.len().max(LEAST) - 1) as f32;
    let start = right - step * (line.len() - 1) as f32;
    let points = line.iter().enumerate().map(|(i, value)| {
        let part = (value / top).clamp(0.0, 1.0);
        (start + step * i as f32, foot - 4.0 - part * (area.h - 6.0))
    });
    let mut path = Path::new();
    for (i, (x, y)) in points.enumerate() {
        match i {
            0 => path.move_to(x, y),
            _ => path.line_to(x, y),
        };
    }
    // Under the line, along the tile's round corners: each is met where the
    // line's own end is, or where the corner begins.
    let corner = |y: f32| {
        let turn = ((radius - (foot - y).min(radius)) / radius.max(0.1)).acos();
        (radius * turn.sin(), radius * (turn / 2.0).tan())
    };
    let height = |value: Option<&f32>| {
        let part = (value.copied().unwrap_or(0.0) / top).clamp(0.0, 1.0);
        (foot - 4.0 - part * (area.h - 6.0)).max(foot - radius)
    };
    let mut under = path.clone();
    let y = height(line.back());
    let (out, bend) = corner(y);
    let middle = right - radius;
    under
        .line_to(middle + out, y)
        .quad_to(middle + bend, foot, middle, foot);
    if start <= area.x + 1.0 {
        let y = height(line.front());
        let (out, bend) = corner(y);
        let middle = area.x + radius;
        under
            .line_to(middle, foot)
            .quad_to(middle - bend, foot, middle - out, y);
    } else {
        under.line_to(start, foot);
    }
    under.close();
    p.fill_path(&under, FillRule::NonZero, colour.alpha(0.13));
    let style = StrokeStyle::new(1.5)
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    p.stroke_path(&path, style, colour);
}

/// One line of the larger graph, the newest reading at the right edge, with the
/// room under it filled when `filled`.
fn graph(
    p: &mut Painter<'_>,
    area: Rect,
    line: &VecDeque<f32>,
    top: f32,
    filled: bool,
    colour: cpui::Color,
) {
    if line.len() < 2 || area.w <= 0.0 {
        return;
    }
    let step = area.w / (KEPT - 1) as f32;
    let start = area.x + area.w - step * (line.len() - 1) as f32;
    let at = |i: usize, value: f32| {
        let part = (value / top).clamp(0.0, 1.0);
        (
            start + step * i as f32,
            area.y + area.h - 1.0 - part * (area.h - 2.0),
        )
    };
    let mut path = Path::new();
    for (i, value) in line.iter().enumerate() {
        let (x, y) = at(i, *value);
        match i {
            0 => path.move_to(x, y),
            _ => path.line_to(x, y),
        };
    }
    if filled {
        let mut under = path.clone();
        let bottom = area.y + area.h;
        under
            .line_to(area.x + area.w, bottom)
            .line_to(start, bottom)
            .close();
        p.fill_path(&under, FillRule::NonZero, colour.alpha(0.13));
    }
    let style = StrokeStyle::new(1.5)
        .cap(LineCap::Round)
        .join(LineJoin::Round);
    p.stroke_path(&path, style, colour);
}

/// The card under the tiles: the last minute larger, and what the tile has
/// no room for.
pub fn detail(
    ui: &mut Ui<'_>,
    tokens: &edel::tokens::Tokens,
    column: Column,
    m: &Machine,
    past: &History,
) {
    let (lines, top) = past.of(column, m);
    let radius = tokens.radius_window;
    let parts = parts(column, m);
    // Two of a kind are named one by one; one alone has its facts, and a
    // graphics card always its name.
    let several = parts.len() > 1 || column == Column::Graphics;
    let wide = ui.window_size().0 >= grown(&ui.theme(), WIDE);
    let facts = facts(column, m);
    let card = ui
        .row()
        .w_fill()
        .items_start()
        .p(PAD)
        .gap(18)
        .mb(10)
        .rounded(radius);
    let card = card.bg(colour(tokens.card)).border(1, colour(tokens.line));
    card.children(|ui| {
        ui.column().w_fill().children(|ui| {
            let height = grown(&ui.theme(), GRAPH_HEIGHT);
            ui.canvas(Sizing::FILL, height)
                .aria_role(Role::Image)
                .aria_label(trf("{name}, the last minute", &[("name", title(column))]))
                .paint(|p| {
                    let t = *p.theme();
                    let (w, h) = p.size();
                    for quarter in 0..=4 {
                        let y = (h - 1.0) * quarter as f32 / 4.0;
                        p.rect(Rect::new(0.0, y.round(), w, 1.0), t.border);
                    }
                    let area = Rect::new(0.0, 0.0, w, h);
                    for (i, line) in lines.iter().enumerate().rev() {
                        let ink = if i == 0 { t.accent } else { t.muted_foreground };
                        graph(p, area, line, top, i == 0, ink);
                    }
                    let label = match column {
                        Column::Name | Column::Processor => words::percent(top),
                        Column::Memory => words::size(m.memory_total),
                        Column::Disk | Column::Network => words::rate(top as u64),
                        Column::Graphics if busier(m).is_some_and(|c| top_of(c) > 100.0) => {
                            words::size(top as u64)
                        }
                        Column::Graphics => words::percent(top),
                    };
                    let font = Font::ui(t.font_size - 2.5).tabular_nums();
                    p.text(font, (4.0, 3.0), label, t.muted_foreground);
                });
        });
        if !facts.is_empty() && (wide || !several) {
            ui.column()
                .w(if several { 208 } else { 236 })
                .gap(6)
                .children(|ui| {
                    for (name, value) in &facts {
                        fact(ui, name, value);
                    }
                    if column == Column::Processor && m.cores.len() > 1 {
                        cores(ui, &m.cores);
                    }
                    if column == Column::Network && (m.apps_unknown || m.rest != (0, 0)) {
                        let small = ui.theme().font_size - 1.5;
                        ui.text(rest(m)).text_size(small).muted();
                    }
                });
        }
        if several {
            ui.column()
                .w(if wide { 250 } else { 220 })
                .gap(7)
                .children(|ui| {
                    let dots = column == Column::Graphics && parts.len() > 1;
                    for (i, part) in parts.iter().take(PARTS).enumerate() {
                        let t = ui.theme();
                        let ink = if i == 0 { t.accent } else { t.muted_foreground };
                        // Three things have room for a line each.
                        let notes = if parts.len() < PARTS { usize::MAX } else { 1 };
                        part.show(ui, dots.then_some(ink), notes);
                    }
                    let more = parts.len().saturating_sub(PARTS);
                    if more > 0 {
                        let small = ui.theme().font_size - 1.5;
                        let text = trf("and {n} more", &[("n", &more.to_string())]);
                        ui.text(text).text_size(small).muted();
                    }
                });
        }
    });
}

/// One of several things behind a tile: a disk, a network device or a
/// graphics card.
struct Part {
    name: String,
    value: String,
    /// The lines under it, what matters most first.
    notes: Vec<String>,
}

impl Part {
    /// Its name and number, with its graph's colour, and its first `notes`.
    fn show(&self, ui: &mut Ui<'_>, ink: Option<cpui::Color>, notes: usize) {
        let small = ui.theme().font_size - 1.5;
        ui.column().w_fill().gap(1).children(|ui| {
            ui.row().w_fill().gap(7).items_center().children(|ui| {
                if let Some(ink) = ink {
                    ui.row().w(8).h(8).rounded(4).bg(ink).children(|_| {});
                }
                ui.row().w_fill().children(|ui| {
                    ui.text(&self.name).font_weight(FontWeight(550)).truncate();
                });
                ui.row().tabular_nums(true).children(|ui| {
                    ui.text(&self.value);
                });
            });
            for note in self.notes.iter().take(notes) {
                ui.text(note).text_size(small).muted().truncate();
            }
        });
    }
}

/// The things behind a tile, the busiest first, so that those left out
/// are the quiet ones.
fn parts(column: Column, m: &Machine) -> Vec<Part> {
    match column {
        Column::Name | Column::Processor | Column::Memory => Vec::new(),
        Column::Disk => {
            let mut disks: Vec<&Disk> = m.disks.iter().collect();
            disks.sort_by_key(|d| std::cmp::Reverse(d.read.saturating_add(d.written)));
            let part = |d: &Disk| {
                let busy = trf("{n} busy", &[("n", &words::percent(d.busy))]);
                Part {
                    name: d.name.clone(),
                    value: words::rate(d.read.saturating_add(d.written)),
                    notes: vec![match d.usb {
                        true => format!("USB, {busy}"),
                        false => busy,
                    }],
                }
            };
            disks.into_iter().map(part).collect()
        }
        Column::Network => {
            let mut links: Vec<&Link> = m.links.iter().collect();
            links.sort_by_key(|l| std::cmp::Reverse(l.received.saturating_add(l.sent)));
            let part = |l: &Link| {
                let kind = if l.wifi { tr("Wi-Fi") } else { tr("Cable") };
                Part {
                    name: format!("{kind}, {}", l.name),
                    value: words::rate(l.received),
                    notes: vec![trf("{rate} up", &[("rate", &words::rate(l.sent))])],
                }
            };
            links.into_iter().map(part).collect()
        }
        Column::Graphics => {
            let main = busier(m).map(|c| &c.id);
            let mut cards: Vec<&Card> = m.cards.iter().collect();
            cards.sort_by_key(|c| Some(&c.id) != main);
            cards.into_iter().map(card_part).collect()
        }
    }
}

/// A graphics card: where it is, how busy, its name, and its memory.
fn card_part(card: &Card) -> Part {
    let value = match (card.asleep, card.busy) {
        (true, _) => tr("Asleep").to_string(),
        (false, Some(busy)) => words::percent(busy),
        (false, None) => tr("Unknown").to_string(),
    };
    let more = [memory(card), card.temperature.map(degrees)];
    let more = more.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let mut notes = vec![card.name.clone()];
    if !more.is_empty() {
        notes.push(more);
    }
    if !card.asleep && card.busy.is_none() {
        notes.push(tr("Its driver does not say how busy it is.").to_string());
    }
    Part {
        name: place(card).to_string(),
        value,
        notes,
    }
}

fn fact(ui: &mut Ui<'_>, name: &str, value: &str) {
    let small = ui.theme().font_size - 0.5;
    ui.row().w_fill().gap(10).children(|ui| {
        ui.text(name).text_size(small).muted();
        ui.spacer();
        ui.row().tabular_nums(true).children(|ui| {
            ui.text(value).text_size(small);
        });
    });
}

/// The names and values beside the larger graph.
fn facts(column: Column, m: &Machine) -> Vec<(&'static str, String)> {
    let mut facts = Vec::new();
    match column {
        Column::Name | Column::Processor => {
            if let Some(mhz) = m.speed {
                let ghz = format!("{:.1}", mhz as f32 / 1000.0);
                facts.push((tr("Speed now"), trf("{n} GHz", &[("n", &ghz)])));
            }
            if let Some(celsius) = m.temperature {
                facts.push((tr("Temperature"), degrees(celsius)));
            }
            facts.push((tr("On for"), words::duration(m.uptime)));
        }
        Column::Memory => {
            let free = m.memory_total.saturating_sub(m.memory_used);
            facts.push((tr("In use"), words::size(m.memory_used)));
            facts.push((tr("Free for apps"), words::size(free)));
            if m.swap_total > 0 {
                facts.push((tr("Moved out of the way"), words::size(m.swap_used)));
            }
        }
        Column::Disk => {
            facts.push((tr("Reading"), words::rate(m.read)));
            facts.push((tr("Writing"), words::rate(m.written)));
            facts.push((tr("Time busy"), words::percent(m.disk_busy)));
        }
        Column::Network => {
            facts.push((tr("Downloading"), words::rate(m.received)));
            facts.push((tr("Uploading"), words::rate(m.sent)));
            facts.push((
                tr("Downloaded since opened"),
                words::moved(m.received_total),
            ));
            facts.push((tr("Uploaded since opened"), words::moved(m.sent_total)));
        }
        Column::Graphics => {}
    }
    facts
}

/// What to say of traffic that could belong to several apps, or to none.
fn rest(m: &Machine) -> String {
    if m.apps_unknown {
        return tr("This system does not tell which app uses the network.").to_string();
    }
    let rate = words::rate(m.rest.0.saturating_add(m.rest.1));
    match m.rest_from.as_slice() {
        [] => trf(
            "{rate} belongs to no app that is known.",
            &[("rate", &rate)],
        ),
        names => trf(
            "{rate} more is from one of these: {apps}.",
            &[("rate", &rate), ("apps", &names.join(", "))],
        ),
    }
}

/// How busy each core is, one bar for each.
fn cores(ui: &mut Ui<'_>, cores: &[f32]) {
    const HEIGHT: f32 = 34.0;
    let list: Vec<String> = cores.iter().map(|c| words::percent(*c)).collect();
    ui.canvas(Sizing::FILL, HEIGHT)
        .aria_role(Role::Image)
        .aria_label(tr("Each core"))
        .aria_value(list.join(", "))
        .paint(|p| {
            let t = *p.theme();
            let (w, h) = p.size();
            let gap = if cores.len() > 24 { 1.0 } else { 3.0 };
            let one = ((w + gap) / cores.len() as f32 - gap).max(1.0);
            for (i, busy) in cores.iter().enumerate() {
                let x = i as f32 * (one + gap);
                let radius = 3.0_f32.min(one / 2.0);
                p.rounded(Rect::new(x, 0.0, one, h), radius, t.muted);
                let full = (h * busy / 100.0).clamp(0.0, h);
                if full >= 1.0 {
                    let radius = radius.min(full / 2.0);
                    p.rounded(Rect::new(x, h - full, one, full), radius, t.accent);
                }
            }
        });
}

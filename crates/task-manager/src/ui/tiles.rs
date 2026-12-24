//! The four tiles at the top, one for each thing a computer runs out of,
//! and the card with the larger graph that a click on one opens. Each is
//! one drawing, so it can take the keyboard and be a button to a screen
//! reader, which a box of the toolkit's cannot.

use std::collections::VecDeque;

use cpui::accesskit::Role;
use cpui::{FillRule, Font, FontWeight, Key, LineCap, LineJoin, Painter, Path, Rect, Sizing};
use cpui::{StrokeStyle, Ui};
use edel::i18n::{tr, trf};

use super::look::{PAD, colour};
use super::order::Column;
use crate::model::Machine;
use crate::words;

/// How many readings a graph holds: a minute.
pub const KEPT: usize = 60;
const TILE_HEIGHT: f32 = 96.0;
/// The part of a tile its graph takes.
const SPARK: f32 = 34.0;
const GRAPH_HEIGHT: f32 = 128.0;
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
        }
    }
}

/// The name of a column and of its tile.
pub fn title(column: Column) -> &'static str {
    match column {
        Column::Name => tr("Name"),
        Column::Processor => tr("Processor"),
        Column::Memory => tr("Memory"),
        Column::Disk => tr("Disk"),
        Column::Network => tr("Network"),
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
    let response = ui
        .canvas(Sizing::FILL, TILE_HEIGHT)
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
            let size = t.font_size;
            let name = Font::ui(size - 1.0).weight(FontWeight(550));
            p.text(name, (PAD, 10.0), title(column), t.foreground);
            let note = Font::ui(size - 1.5).tabular_nums();
            let room = w - PAD * 2.0 - p.measure(name, title(column)) - 8.0;
            let wide = p.measure(note, &small);
            if wide <= room {
                p.text(note, (w - PAD - wide, 10.5), &small, t.muted_foreground);
            }
            let big = Font::ui(size + 8.0).weight(FontWeight(650)).tabular_nums();
            p.text(big, (PAD, 10.0 + size + 4.0), &large, t.foreground);
            let area = Rect::new(PAD, h - SPARK - 6.0, w - PAD * 2.0, SPARK);
            graph(p, area, lines[0], top, true, t.accent);
        });
    response.clicked()
        || ui.key_pressed_on(&response, Key::Enter)
        || ui.key_pressed_on(&response, Key::Space)
}

/// One line of a graph, the newest reading at the right edge, with the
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
    let card = ui.row().w_fill().p(PAD).gap(18).mb(12).rounded(radius);
    let card = card.bg(colour(tokens.card)).border(1, colour(tokens.line));
    card.children(|ui| {
        ui.column().w_fill().children(|ui| {
            ui.canvas(Sizing::FILL, GRAPH_HEIGHT)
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
                    };
                    let font = Font::ui(t.font_size - 2.5).tabular_nums();
                    p.text(font, (4.0, 3.0), label, t.muted_foreground);
                });
        });
        ui.column().w(236).gap(6).children(|ui| {
            for (name, value) in facts(column, m) {
                fact(ui, name, &value);
            }
            if column == Column::Processor && m.cores.len() > 1 {
                cores(ui, &m.cores);
            }
            if column == Column::Network && (m.apps_unknown || m.rest != (0, 0)) {
                let small = ui.theme().font_size - 1.5;
                ui.text(rest(m)).text_size(small).muted();
            }
        });
    });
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

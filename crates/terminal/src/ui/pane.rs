//! One pane: the terminal, and over it what we know of its commands and
//! the search.

use std::time::SystemTime;

use cpui::{Theme, Ui};
use edel::i18n::{tr, trf};
use edel_look::{Look, colour, grown};

use super::tabs::round;
use super::{Find, Window};
use crate::marks::took_text;
use crate::panes::Pane;
use crate::session::{SIDE, Session, Shown, Standing, TOP};

/// Between a pane's round edge and its terminal.
const EDGE: f32 = 5.0;

/// What was pressed in a pane.
pub struct Pressed {
    pub shown: Shown,
    /// A command whose output to copy, or that is to run again.
    pub copy: Option<usize>,
    pub again: Option<usize>,
}

/// How far the bars of commands that ended fade into the ground, so the one
/// typed at now stands out. No more, as their words must read at 4.5 to 1.
const PAST: f32 = 0.15;

impl Window {
    pub(super) fn pane(
        &mut self,
        ui: &mut Ui<'_>,
        pane: Pane,
        (focused, one): (bool, bool),
    ) -> Option<Pressed> {
        let theme = ui.theme();
        let ground = self.dress.background(theme.is_dark());
        // On the see-through window a card is only a touch more solid than it.
        let alpha = if self.prefs.opacity < 100 { 0.25 } else { 1.0 };
        let find = self.find.as_mut().filter(|_| focused);
        let (look, session) = (&mut self.look, self.sessions.get_mut(&pane)?);
        let edge = if focused { theme.accent } else { theme.border };
        // A rounder edge needs more room, as the terminal's own corners are
        // square: a circle's corner lies 0.3 of its radius inside.
        let bend = theme.radius_lg + 2.0;
        let card = ui.row().fill();
        let card = match one {
            true => card.px(EDGE + 5.0).pt(EDGE + 5.0),
            false => (card.p(EDGE.max(bend * 0.3)).rounded(bend))
                .bg(ground.alpha(alpha))
                .border(1, edge),
        };
        Some(card.children(|ui| {
            ui.stack().fill().children(|ui| {
                let shown = session.show(ui);
                let (copy, again) = commands(ui, look, session, &shown, ground);
                if let Some(words) = session.ended() {
                    let note = ui.row().absolute().left(SIDE).bottom(TOP).px(12).py(8);
                    note.rounded(theme.radius)
                        .bg(theme.foreground.alpha(0.08))
                        .children(|ui| {
                            ui.text(words);
                        });
                }
                if let Some(find) = find {
                    search(ui, look, session, find);
                }
                Pressed { shown, copy, again }
            })
        }))
    }
}

/// The line beside each command, how long it took, and for the one under
/// the pointer what can be done with it.
fn commands(
    ui: &mut Ui<'_>,
    look: &mut Look,
    session: &Session,
    shown: &Shown,
    behind: cpui::Color,
) -> (Option<usize>, Option<usize>) {
    let theme = ui.theme();
    let tokens = look.tokens(theme.is_dark()).clone();
    let ground = colour(tokens.control());
    let area = shown.area.rect();
    let line = session.line();
    let rows = i64::from(session.grid().1);
    let pointer = ui.pointer().filter(|(x, y)| area.contains(*x, *y));
    let small = theme.font_size - 1.5;
    let (mut copy, mut again) = (None, None);
    for block in session.blocks() {
        let top = TOP + block.first.max(0) as f32 * line;
        let bottom = TOP + (block.last.min(rows - 1) + 1) as f32 * line;
        let under = pointer.is_some_and(|(_, y)| (top..bottom).contains(&(y - area.y)));
        let tint = match block.standing {
            Standing::Running => colour(tokens.accent),
            Standing::Worked => colour(tokens.terminal.green).alpha(0.65),
            Standing::Failed => colour(tokens.terminal.red),
        };
        ui.key(block.which, |ui| {
            let still = !ui.input().down;
            if under && still {
                let shade = ui.row().absolute().left(0).right(0).top(top - 3.0);
                let shade = shade.h(bottom - top + 6.0).rounded(theme.radius);
                shade
                    .bg(theme.foreground.alpha(edel::tokens::FILL))
                    .children(|_| {});
            }
            let mark = ui.row().absolute().left(5).top(top + 1.0).w(3);
            mark.h(bottom - top - 2.0)
                .rounded(1.5)
                .bg(tint)
                .children(|_| {});
            if block.first < 0 || block.first >= rows {
                return;
            }
            if block.bar && block.standing != Standing::Running {
                let veil = ui
                    .row()
                    .absolute()
                    .left(SIDE)
                    .top(top)
                    .w(block.wide)
                    .h(line);
                veil.bg(behind.alpha(PAST)).children(|_| {});
            }
            let ends = ui.row().absolute().right(16).top(top - 4.0).h(line + 8.0);
            // From the words to the times a thin line, which leads the eye
            // over and sets one command off from the next.
            let ends = match block.free {
                true => ends.left(SIDE + block.wide + 8.0),
                false => ends,
            };
            ends.gap(6).items_center().children(|ui| {
                if block.free {
                    ui.row()
                        .w_fill()
                        .h(1)
                        .bg(theme.border_strong)
                        .children(|_| {});
                    let time = ui.row().px(6).rounded(theme.radius_sm).bg(ground);
                    time.children(|ui| {
                        let words = [started_text(block.clock), took_text(block.took)];
                        let words = words.join("  ·  ");
                        let words = ui.text(words).text_size(small).tabular_nums(true);
                        words.text_color(theme.foreground.alpha(0.75));
                    });
                }
                if !under || !still || block.standing == Standing::Running {
                    return;
                }
                let ink = tokens.title_text;
                let label = tr("Copy what it printed");
                if boxed(ui, &theme, |ui| {
                    round(ui, look, "copy", label, ink, true).clicked()
                }) {
                    copy = Some(block.which);
                }
                let label = tr("Run it again");
                if session.waits()
                    && boxed(ui, &theme, |ui| {
                        round(ui, look, "restart", label, ink, true).clicked()
                    })
                {
                    again = Some(block.which);
                }
            });
        });
    }
    (copy, again)
}

/// When a command started: the time, with the day before it once that is over.
fn started_text(clock: SystemTime) -> String {
    let now = edel::timezones::now();
    let Ok(at) = jiff::Timestamp::try_from(clock) else {
        return String::new();
    };
    let at = at.to_zoned(now.time_zone().clone());
    let same = at.date() == now.date();
    at.strftime(if same { "%H:%M" } else { "%Y-%m-%d %H:%M" })
        .to_string()
}

/// A button that lies over text, so on a ground of its own.
fn boxed(ui: &mut Ui<'_>, theme: &Theme, f: impl FnOnce(&mut Ui<'_>) -> bool) -> bool {
    let ground = ui.row().rounded(12).border(1, theme.border);
    ground.bg(theme.surface).children(f)
}

/// The search at the bottom of the pane.
fn search(ui: &mut Ui<'_>, look: &mut Look, session: &mut Session, find: &mut Find) {
    let theme = ui.theme();
    let ink = look.tokens(theme.is_dark()).title_text;
    let tall = grown(&theme, 42.0);
    let pill = ui.row().absolute().right(8).bottom(6).h(tall).pl(16).pr(8);
    let pill = pill
        .gap(8)
        .rounded(tall / 2.0)
        .bg(theme.surface)
        .border(1, theme.border);
    pill.shadow_md().items_center().children(|ui| {
        look.icon(ui, "search", 15, ink);
        // Before the field, which takes the key for itself.
        let escaped = find.typing && ui.take_key(cpui::Key::Escape);
        let before = find.words.clone();
        let wide = grown(&theme, 150.0);
        let field = ui.text_input(&mut find.words).unframed().w(wide);
        let field = field
            .placeholder(tr("Search"))
            .aria_label(tr("Search"))
            .response();
        if std::mem::take(&mut find.fresh) {
            ui.focus(&field);
        }
        if find.words != before || find.pane != Some(session.tag()) {
            find.pane = Some(session.tag());
            find.found = match find.words.is_empty() {
                true => {
                    session.find_none();
                    (0, None)
                }
                false => session.find(&find.words),
            };
        }
        find.typing = field.focused();
        let (all, at) = find.found;
        if !find.words.is_empty() {
            let words = match at {
                Some(at) => trf(
                    "{n} of {all}",
                    &[("n", &(at + 1).to_string()), ("all", &all.to_string())],
                ),
                None => tr("Nothing found").to_string(),
            };
            ui.text(words).muted().tabular_nums(true);
        }
        let mut go = None;
        if field.submitted() {
            // As in a browser: Enter goes on, Shift and Enter back.
            go = Some(!ui.input().shift);
        }
        if round(ui, look, "chevron-up", tr("Previous"), ink, true).clicked() {
            go = Some(false);
        }
        if round(ui, look, "chevron-down", tr("Next"), ink, true).clicked() {
            go = Some(true);
        }
        if let Some(forward) = go {
            find.found.1 = session.find_next(forward);
            if field.submitted() {
                ui.focus(&field);
            }
        }
        let close = round(ui, look, "close", tr("Close search"), ink, true).clicked();
        if close || escaped {
            session.find_none();
            find.done = true;
        }
    });
}

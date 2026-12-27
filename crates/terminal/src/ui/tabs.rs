//! The tabs, on top once there is more than one, and the tools at the end of
//! the line at the bottom: a new tab, splitting, search and the menu.

use cpui::accesskit::Role;
use cpui::{IconName, IconSource, Response, Theme, Ui};
use edel::i18n::{tr, trf};
use edel::tokens::{Colour, FILL};
use edel_look::{Look, colour, grown};

use super::keys::Do;
use super::{Tab, Window};
use crate::panes::Way;
use crate::session::Session;

/// The bar's height and an icon's size in it.
const TALL: f32 = 36.0;
const ICON: u32 = 16;
/// The widest and the narrowest a tab's name is drawn.
const NAME: (f32, f32) = (180.0, 36.0);

/// What a tab's shell is doing, as its icon and colour say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Shell,
    Busy,
    /// On another computer.
    Away,
    /// With the rights of the administrator.
    Admin,
}

pub fn mood(session: &Session) -> Mood {
    match session.running() {
        None => Mood::Shell,
        Some("ssh" | "mosh-client" | "telnet" | "sftp") => Mood::Away,
        Some("su" | "sudo" | "doas") => Mood::Admin,
        Some(_) => Mood::Busy,
    }
}

impl Window {
    /// The tabs, where there are more than one; what was pressed in them.
    pub(super) fn bar(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        if self.tabs.len() < 2 {
            return None;
        }
        let mut out = None;
        let theme = ui.theme();
        let ink = self.look.tokens(theme.is_dark()).title_text;
        let (width, tall) = (ui.window_size().0, grown(&theme, TALL));
        ui.row().w_fill().px(10).py(8).children(|ui| {
            let row = ui.row().h(tall).gap(6);
            row.items_center().children(|ui| {
                self.tabs(ui, width - grown(&theme, 80.0));
                if round(ui, &mut self.look, "plus", tr("New tab"), ink, false).clicked() {
                    out = Some(Do::NewTab);
                }
            });
        });
        out
    }

    /// The tools, at the end of the line at the bottom. A new tab is made
    /// beside the tabs once there are some.
    pub(super) fn tools(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        let dark = ui.theme().is_dark();
        let tokens = self.look.tokens(dark);
        let (ink, accent) = (tokens.title_text, tokens.accent);
        let all = [
            ("plus", tr("New tab"), Do::NewTab),
            ("split-right", tr("Split right"), Do::Split(Way::Right)),
            ("split-down", tr("Split down"), Do::Split(Way::Down)),
            ("search", tr("Search"), Do::Find),
        ];
        // On one ground, as the buttons of Files, so they are seen by day.
        let pill = ui.row().rounded(99).px(3).gap(2).items_center();
        let pill = pill.bg(colour(tokens.control()));
        let (out, more) = pill.children(|ui| {
            let mut out = None;
            for (icon, label, what) in all {
                if what == Do::NewTab && self.tabs.len() > 1 {
                    continue;
                }
                let on = what == Do::Find && self.find.is_some();
                let ink = if on { accent } else { ink };
                if round(ui, &mut self.look, icon, label, ink, false).clicked() {
                    out = Some(what);
                }
            }
            let more = round(ui, &mut self.look, "more", tr("Menu"), ink, false);
            (out, more)
        });
        self.menu(ui, &more).or(out)
    }

    fn tabs(&mut self, ui: &mut Ui<'_>, room: f32) {
        let theme = ui.theme();
        let many = self.tabs.len() > 1;
        let each = room / self.tabs.len().max(1) as f32 - 70.0;
        let widest = grown(&theme, each.clamp(NAME.1, NAME.0));
        let shown = self.tabs.get(self.active).map(|tab| tab.id);
        // No line stands beside the open tab, nor before the first.
        let bare = [0, self.active, self.active + 1].map(|at| self.tabs.get(at).map(|tab| tab.id));
        let (mut chosen, mut closed) = (None, None);
        let (look, sessions, home) = (&mut self.look, &self.sessions, self.home.as_deref());
        let moved = ui
            .reorderable(&mut self.tabs, |tab| tab.id)
            .row()
            .gap(4)
            .show(|ui, tab: &mut Tab, item| {
                let on = shown == Some(tab.id);
                let session = sessions.get(&tab.focus);
                let mood = session.map_or(Mood::Shell, mood);
                let name = session.map_or(String::new(), |s| super::name(s, home));
                let tokens = look.tokens(theme.is_dark());
                let (text, yellow) = (tokens.title_text, tokens.terminal.yellow);
                let ground = colour(tokens.control());
                let quiet = on || item.hovered();
                let ink: Colour = match mood {
                    Mood::Away | Mood::Admin => yellow,
                    _ => text,
                };
                let icon = match mood {
                    Mood::Shell => "terminal",
                    Mood::Busy => "status-sync",
                    Mood::Away => "globe",
                    Mood::Admin => "lock",
                };
                let tall = grown(&theme, TALL) - 6.0;
                let line = match bare.contains(&Some(tab.id)) {
                    true => 0.0,
                    false => 0.25,
                };
                let line = theme.foreground.alpha(line);
                let whole = ui.row().gap(4).items_center();
                whole.children(|ui| {
                    ui.row().w(1).h(16).bg(line).children(|_| {});
                    let pill = ui.row().h(tall).pl(12).pr(if many && on { 4 } else { 12 });
                    let pill = pill.gap(8).rounded(tall / 2.0).items_center();
                    let pill = pill.opacity(if quiet { 1.0 } else { 0.65 });
                    // As the tabs of Files: only the open one has a shape, and a
                    // short line parts two that are not open.
                    let pill = match (on, item.hovered()) {
                        (true, _) => pill.bg(ground),
                        (false, true) => pill.bg(theme.foreground.alpha(FILL)),
                        (false, false) => pill,
                    };
                    pill.children(|ui| {
                        look.icon(ui, icon, ICON, ink);
                        let weight = if on { 600 } else { 400 };
                        ui.row().max_w(widest).children(|ui| {
                            ui.text(&name)
                                .font_weight(cpui::FontWeight(weight))
                                .text_color(colour(ink))
                                .truncate();
                        });
                        if tab.told {
                            let dot = ui.row().w(7).h(7).rounded(3.5).bg(theme.accent);
                            dot.children(|_| {});
                        }
                        if many && on {
                            let label = trf("Close {name}", &[("name", &name)]);
                            if round(ui, look, "close", &label, ink, true).clicked() {
                                closed = Some(tab.id);
                            }
                        }
                    });
                });
                if item.clicked() || item.pressed() {
                    chosen = Some(tab.id);
                }
                if item.middle_clicked() {
                    closed = Some(tab.id);
                }
            });
        let place = |id: Option<u32>, tabs: &[Tab]| tabs.iter().position(|tab| Some(tab.id) == id);
        if moved.is_some() {
            self.active = place(shown, &self.tabs).unwrap_or(0);
        }
        if let Some(id) = closed {
            self.ask_tab(id);
        } else if let Some(at) = place(chosen, &self.tabs)
            && at != self.active
        {
            self.show_tab(at);
            ui.request_repaint();
        }
    }
}

/// A round button with one of our icons.
pub fn round(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    label: &str,
    ink: Colour,
    small: bool,
) -> Response {
    let size = grown(&ui.theme(), if small { 24.0 } else { TALL - 6.0 });
    let picture = look.bitmap(ui, icon, if small { 13 } else { ICON }, ink);
    let picture = picture.map_or(IconSource::Named(IconName::Plus), IconSource::Bitmap);
    let whole = ui.theme();
    let theme = Theme {
        radius: size / 2.0,
        radius_sm: size / 2.0,
        control_height: size,
        control_height_sm: size,
        ..whole
    };
    ui.with_theme(theme, |ui| {
        let button = ui.button(label).ghost().icon(picture).icon_only();
        let button = if small { button.small() } else { button };
        button.aria_role(Role::Button).tooltip(label).response()
    })
}

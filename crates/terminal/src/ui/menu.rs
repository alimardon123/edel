//! The menu, the same one on a right click, and the settings.

use cpui::accesskit::Role;
use cpui::{Align, IconSource, Response, Ui};
use edel::i18n::tr;
use edel_look::{Look, grown};

use super::Window;
use super::keys::{Do, key};
use super::tabs::round;
use crate::panes::Way;
use crate::prefs::Prefs;
use crate::session::{Session, ground};

pub const SETTINGS: &str = "settings";

/// The sets of colours as people read them; the makers' names stay.
fn colours() -> Vec<(String, &'static str)> {
    edel::settings::choices(edel::settings::TERMINAL_COLOURS)
        .iter()
        .map(|name| {
            let words = match *name {
                "dark" => tr("Dark"),
                "desktop" => tr("The desktop's"),
                "tokyo-night" => "Tokyo Night",
                "catppuccin" => "Catppuccin",
                "solarized" => "Solarized",
                "gruvbox" => "Gruvbox",
                "dracula" => "Dracula",
                "nord" => "Nord",
                other => other,
            };
            (name.to_string(), words)
        })
        .collect()
}

impl Window {
    /// The menu under its button.
    pub(super) fn menu(&mut self, ui: &mut Ui<'_>, button: &Response) -> Option<Do> {
        let wide = grown(&ui.theme(), 290.0);
        let size = self.size();
        let (look, prefs) = (&mut self.look, &self.prefs);
        let session = self
            .tabs
            .get(self.active)
            .and_then(|t| self.sessions.get(&t.focus));
        let menu = ui.dropdown_menu(button).align(Align::End);
        menu.children(|ui| {
            ui.column().w(wide).children(|_| {});
            let mut out = items(ui, look, session);
            ui.menu_separator();
            line(ui, look, "text-size", tr("Text size"), |ui, look, ink| {
                if round(ui, look, "minimize", tr("Smaller text"), ink, true).clicked() {
                    out = Some(Do::TextSize(-1));
                }
                ui.text(size).muted().tabular_nums(true);
                if round(ui, look, "plus", tr("Larger text"), ink, true).clicked() {
                    out = Some(Do::TextSize(1));
                }
            });
            line(ui, look, "opacity", tr("Opacity"), |ui, look, ink| {
                let solid = prefs.opacity;
                if round(ui, look, "minimize", tr("More see-through"), ink, true).clicked() {
                    out = Some(Do::Opacity(-5));
                }
                ui.text(format!("{solid}%")).muted().tabular_nums(true);
                if round(ui, look, "plus", tr("More solid"), ink, true).clicked() {
                    out = Some(Do::Opacity(5));
                }
            });
            let words = tr("Status line");
            line(ui, look, "page-panels", words, |ui, _, _| {
                let mut on = prefs.status_line;
                if toggle(ui, &mut on, words) {
                    out = Some(Do::StatusLine(on));
                }
            });
            line(ui, look, "page-appearance", tr("Colours"), |ui, look, _| {
                for (name, words) in colours() {
                    if swatch(ui, look, &name, words, prefs.colours == name) {
                        out = Some(Do::Colours(name));
                    }
                }
            });
            if item(
                ui,
                look,
                "gear",
                tr("Terminal settings"),
                Do::Settings,
                true,
            ) {
                out = Some(Do::Settings);
            }
            out
        })
        .flatten()
    }

    /// The menu on a right click in a pane, which the program in it does
    /// not take itself.
    pub(super) fn context(&mut self, ui: &mut Ui<'_>, area: &Response) -> Option<Do> {
        let session = self
            .tabs
            .get(self.active)
            .and_then(|t| self.sessions.get(&t.focus));
        if session.is_some_and(|s| s.takes_pointer() && !ui.input().shift) {
            return None;
        }
        let look = &mut self.look;
        ui.context_menu(area)
            .children(|ui| {
                let mut out = items(ui, look, session);
                ui.menu_separator();
                for (icon, words, what) in [
                    ("output", tr("Select all"), Do::SelectAll),
                    ("plus", tr("New tab"), Do::NewTab),
                    ("window-new", tr("New window"), Do::NewWindow),
                    ("close", tr("Close"), Do::Close),
                ] {
                    if item(ui, look, icon, words, what.clone(), true) {
                        out = Some(what);
                    }
                }
                out
            })
            .flatten()
    }

    /// The settings, over the window.
    pub(super) fn settings(&mut self, ui: &mut Ui<'_>) -> Option<Do> {
        if !ui.is_dialog_open(SETTINGS) {
            return None;
        }
        let mut out = None;
        let font = self.look.tokens(false).monospace.clone();
        let mut prefs = self.prefs.clone();
        let own = self.look.tokens(false).text_size;
        let mut size = i64::from(prefs.text_size.unwrap_or(own));
        let range = edel::settings::whole_range(edel::settings::TERMINAL_TEXT_SIZE);
        let (least, most) = range.unwrap_or((8, 32));
        ui.dialog(SETTINGS).title(tr("Terminal settings")).children(|ui| {
            ui.column().w_fill().gap(14).pt(4).children(|ui| {
                setting(ui, tr("Text size"), "", |ui| {
                    let field = ui.number_input(&mut size, least..=most).w(120);
                    if field.aria_label(tr("Text size")).changed() {
                        prefs.text_size = u32::try_from(size).ok().filter(|size| *size != own);
                    }
                });
                let more = tr("The same in every app that shows code.");
                setting(ui, tr("Font"), more, |ui| {
                    let button = ui.button(font.as_str()).tooltip(tr("Choose it in Settings"));
                    if button.clicked() {
                        out = Some(Do::Font);
                    }
                });
                setting(ui, tr("Colours"), "", |ui| {
                    let all = colours();
                    let choice = ui.select(&mut prefs.colours, &all);
                    choice.aria_label(tr("Colours"));
                });
                setting(ui, tr("Cursor"), "", |ui| {
                    let choice = ui.segmented(&mut prefs.cursor).aria_label(tr("Cursor"));
                    choice.children(|group| {
                        group.item("block".to_string(), tr("Block"));
                        group.item("bar".to_string(), tr("Line"));
                        group.item("underline".to_string(), tr("Underline"));
                    });
                });
                let Prefs {
                    coloured_prompt,
                    status_line,
                    copy_on_select,
                    ..
                } = &mut prefs;
                for (on, words, more) in [
                    (
                        coloured_prompt,
                        tr("Coloured prompt"),
                        tr("Your name, the folder and the Git branch in a coloured bar. Off is a plain line. A prompt of your own always stays."),
                    ),
                    (
                        status_line,
                        tr("Status line"),
                        tr("The folder, the Git branch and how the last command ended, at the bottom."),
                    ),
                    (
                        copy_on_select,
                        tr("Copy what I select"),
                        tr("Selected text can be pasted at once."),
                    ),
                ] {
                    setting(ui, words, more, |ui| {
                        toggle(ui, on, words);
                    });
                }
            });
        });
        self.choose(prefs);
        out
    }
}

/// A switch that `words` beside it name; true when it was just turned. It
/// keeps room for a label of its own after it, which would stand out at the
/// edge.
fn toggle(ui: &mut Ui<'_>, on: &mut bool, words: &str) -> bool {
    let turned = ui.row().w(36).children(|ui| {
        let switch = ui.switch(on, "").aria_label(words);
        switch.changed()
    });
    turned
}

/// A setting's name, what it does, and its control at the end.
fn setting(ui: &mut Ui<'_>, name: &str, more: &str, control: impl FnOnce(&mut Ui<'_>)) {
    let small = ui.theme().font_size - 1.0;
    ui.row().w_fill().gap(20).items_center().children(|ui| {
        ui.column().w_fill().gap(2).children(|ui| {
            ui.text(name).font_weight(cpui::FontWeight(500));
            if !more.is_empty() {
                ui.text(more).text_size(small).muted();
            }
        });
        control(ui);
    });
}

/// What both menus begin with.
fn items(ui: &mut Ui<'_>, look: &mut Look, session: Option<&Session>) -> Option<Do> {
    let selected = session.is_some_and(|s| s.selected().is_some());
    let ran = session.is_some_and(|s| s.newest().is_some());
    let mut out = None;
    for (icon, words, what, can) in [
        ("copy", tr("Copy"), Do::Copy, selected),
        ("paste", tr("Paste"), Do::Paste, true),
        ("output", tr("Copy the last output"), Do::CopyOutput, ran),
        (
            "chevron-up",
            tr("Previous command"),
            Do::Command(false),
            ran,
        ),
    ] {
        if item(ui, look, icon, words, what.clone(), can) {
            out = Some(what);
        }
    }
    ui.menu_separator();
    for (icon, words, what) in [
        ("split-right", tr("Split right"), Do::Split(Way::Right)),
        ("split-down", tr("Split down"), Do::Split(Way::Down)),
        ("open", tr("Open folder in Files"), Do::OpenFolder),
    ] {
        if item(ui, look, icon, words, what.clone(), true) {
            out = Some(what);
        }
    }
    out
}

fn item(ui: &mut Ui<'_>, look: &mut Look, icon: &str, words: &str, what: Do, can: bool) -> bool {
    let ink = look.tokens(ui.theme().is_dark()).title_text;
    let picture = look.bitmap(ui, icon, 16, ink);
    let item = ui.menu_item(words).disabled(!can);
    let item = item.when_some(picture, |item, p| item.icon(IconSource::Bitmap(p)));
    item.when_some(key(&what), |item, key| item.shortcut(key))
        .clicked()
}

/// A line of the menu with controls of its own at the end.
fn line(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    words: &str,
    controls: impl FnOnce(&mut Ui<'_>, &mut Look, edel::tokens::Colour),
) {
    let ink = look.tokens(ui.theme().is_dark()).title_text;
    let tall = ui.theme().row_height;
    ui.row()
        .w_fill()
        .h(tall)
        .px(8)
        .gap(8)
        .items_center()
        .children(|ui| {
            look.icon(ui, icon, 16, ink);
            ui.text(words);
            ui.spacer();
            controls(ui, look, ink);
        });
}

/// One set of colours as a round spot of its background.
fn swatch(ui: &mut Ui<'_>, look: &Look, name: &str, words: &str, on: bool) -> bool {
    let theme = ui.theme();
    let shade = |dark| ground(name, look.tokens(dark), dark);
    // The desktop's own shows both of its halves.
    let (fill, half) = match name {
        "dark" => (shade(true), None),
        "desktop" => (shade(false), Some(shade(true))),
        _ => (shade(theme.is_dark()), None),
    };
    let mut canvas = ui.canvas(20, 20).focusable();
    canvas = canvas.aria_role(Role::RadioButton).aria_label(words);
    let spot = canvas.paint(|p| {
        let spot =
            |inset: f32| cpui::Rect::new(inset, inset, 20.0 - 2.0 * inset, 20.0 - 2.0 * inset);
        if on {
            p.rounded(spot(0.0), 10.0, theme.accent);
        }
        p.rounded(spot(2.0), 8.0, theme.muted_foreground);
        p.rounded(spot(3.0), 7.0, fill);
        if let Some(half) = half {
            let right = cpui::Rect::new(10.0, 3.0, 7.0, 14.0);
            p.rounded(right, [0.0, 7.0, 7.0, 0.0], half);
        }
    });
    ui.tooltip(&spot, words);
    spot.clicked()
}

//! The places at the side, a card of its own in the window, and the room on
//! the disk at its foot.

use cpui::Ui;
use edel::i18n::{tr, trf};
use edel_look::{colour, grown};

use super::bits::{Shades, place};
use super::tab::Where;
use super::{Go, Window};
use crate::{kinds, places};

pub const WIDE: f32 = 206.0;

/// What the side list shows, read again when the person comes back.
pub struct Side {
    own: Vec<places::Place>,
    pinned: Vec<places::Place>,
    disks: Vec<places::Place>,
}

impl Side {
    pub fn read() -> Side {
        Side {
            own: places::own(),
            pinned: places::pinned(),
            disks: places::disks(),
        }
    }
}

impl Window {
    pub(super) fn side(&mut self, ui: &mut Ui<'_>) -> Option<Go> {
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let shades = Shades::of(tokens);
        let (corner, small) = (tokens.radius_tile, theme.font_size - 1.0);
        let here = self.tab().map(|tab| tab.at.clone());
        let mut go = None;
        let (look, side) = (&mut self.look, &self.side);
        let (mut put, doing) = (None, &mut self.doing);
        let carried = &mut self.carried;
        let mut row = |ui: &mut Ui<'_>, look: &mut _, icon: &str, name: &str, to: Where| {
            let aimed = matches!(&to, Where::Folder(at) if carried.aimed.as_ref() == Some(at));
            let pressed = place(ui, look, icon, name, here.as_ref() == Some(&to), aimed);
            if let Where::Folder(at) = &to {
                put = carried.onto(ui, &pressed, at).or(put.take());
            }
            if pressed.middle_clicked() {
                go = Some(Go::Beside(to));
            } else if pressed.clicked() {
                go = Some(Go::Here(to));
            }
        };
        let words = |ui: &mut Ui<'_>, words: &str| {
            let head = ui.row().h(grown(&theme, 28.0)).px(15).items_center();
            head.children(|ui| {
                ui.text(words)
                    .text_size(small)
                    .text_color(shades.quiet)
                    .response()
            });
        };
        let wide = grown(&theme, WIDE);
        let card = ui.column().w(wide).h_fill().rounded(corner);
        let card = card.bg(shades.card).border(1, shades.line).p(10);
        card.children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                words(ui, tr("Places"));
                for one in &side.own {
                    row(
                        ui,
                        look,
                        one.icon,
                        &one.name,
                        Where::Folder(one.path.clone()),
                    );
                }
                let line = ui.row().w_fill().h(1).my(6).mx(10).bg(shades.line);
                line.children(|_| {});
                row(ui, look, "clock", tr("Recent"), Where::Recent);
                row(
                    ui,
                    look,
                    "trash",
                    tr("Trash"),
                    Where::Folder(places::trash()),
                );
                for (name, all) in [(tr("Pinned"), &side.pinned), (tr("Disks"), &side.disks)] {
                    if all.is_empty() {
                        continue;
                    }
                    words(ui, name);
                    for one in all {
                        row(
                            ui,
                            look,
                            one.icon,
                            &one.name,
                            Where::Folder(one.path.clone()),
                        );
                    }
                }
            });
            Window::jobs_line(ui, look, doing);
            if let Some((free, whole)) = self.room {
                ui.column()
                    .w_fill()
                    .px(17)
                    .pt(9)
                    .pb(4)
                    .gap(8)
                    .children(|ui| {
                        ui.row().gap(12).items_center().children(|ui| {
                            look.icon(ui, "disk", 16, shades.ink);
                            ui.text(tr("This computer")).text_size(small);
                        });
                        let used = 1.0 - free as f32 / whole as f32;
                        ui.canvas(cpui::Sizing::FILL, 5).paint(|p| {
                            let (w, h) = p.size();
                            let bar = |w| cpui::Rect::new(0.0, 0.0, w, h);
                            p.rounded(bar(w), h / 2.0, shades.press);
                            p.rounded(bar((w * used).max(h)), h / 2.0, colour(shades.accent));
                        });
                        let (free, whole) = (kinds::size(free), kinds::size(whole));
                        let left = trf(
                            "{free} free of {whole}",
                            &[("free", &free), ("whole", &whole)],
                        );
                        ui.text(left).text_size(small).text_color(shades.quiet);
                    });
            }
        });
        if let Some((what, to, own)) = put {
            self.put(ui, what, to, own);
        }
        go
    }
}

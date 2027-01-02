//! New names for many files at once, each shown beside the old one before
//! anything changes.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::PathBuf;

use cpui::Ui;
use edel::i18n::{tr, trf};
use edel_look::buttons::Shades;
use edel_look::{colour, grown};

use super::Window;
use super::change::name_of;
use super::tab::Tab;
use crate::jobs::Job;
use crate::names::{How, Wrong, wrong};

pub const NAMES: &str = "names";

pub struct Many {
    /// Each file in the order shown, and whether it is a folder.
    old: Vec<(PathBuf, bool)>,
    there: HashMap<PathBuf, HashSet<OsString>>,
    how: How,
    new: Vec<OsString>,
    wrong: Option<(usize, Wrong)>,
    fresh: bool,
}

impl Many {
    pub fn new(tab: &Tab) -> Many {
        // As they are shown, which is how they are numbered.
        let chosen: HashSet<u32> = tab.chosen.iter().copied().collect();
        let shown = tab.shown.iter().filter(|one| chosen.contains(one));
        let old: Vec<_> = shown
            .map(|one| (tab.path(*one), tab.all[*one as usize].is_folder()))
            .collect();
        let mut there = HashMap::new();
        for over in old.iter().filter_map(|(path, _)| path.parent()) {
            if !there.contains_key(over) {
                let names = std::fs::read_dir(over).into_iter().flatten().flatten();
                there.insert(
                    over.to_path_buf(),
                    names.map(|one| one.file_name()).collect(),
                );
            }
        }
        let mut many = Many {
            old,
            there,
            how: How::new(),
            new: Vec::new(),
            wrong: None,
            fresh: true,
        };
        many.think();
        many
    }

    fn think(&mut self) {
        self.new = self.how.names(&self.old);
        self.wrong = wrong(&self.old, &self.new, &self.there);
    }

    pub fn changes(&self) -> usize {
        let pairs = self.old.iter().zip(&self.new);
        pairs
            .filter(|((path, _), new)| path.file_name() != Some(new))
            .count()
    }
}

impl Window {
    pub(super) fn ask_names(&mut self, ui: &mut Ui<'_>) {
        let Some(many) = &mut self.many else { return };
        ui.open_dialog(NAMES);
        let theme = ui.theme();
        let tokens = self.look.tokens(theme.is_dark());
        let (shades, corner) = (Shades::of(tokens), tokens.radius_control);
        let (small, tall) = (theme.font_size - 1.0, grown(&theme, 26.0));
        let title = trf("Rename {n} files", &[("n", &many.old.len().to_string())]);
        let dialog = ui.dialog(NAMES).title(title);
        let yes = dialog.children(|ui| {
            let before = many.how.clone();
            let turned = ui.segmented(&mut many.how.number).aria_label(tr("How"));
            let turned = turned.children(|group| {
                group.item(false, tr("Find and replace"));
                group.item(true, tr("Name and number"));
            });
            let how = &mut many.how;
            let mut enter = false;
            ui.row().w_fill().gap(12).children(|ui| {
                let mut field = |ui: &mut Ui<'_>, words: &str, text: &mut String| {
                    ui.column().w_fill().gap(5).children(|ui| {
                        ui.text(words).text_size(small).text_color(shades.quiet);
                        let field = ui.text_input(text).w_fill().aria_label(words).response();
                        enter |= field.submitted();
                        field
                    })
                };
                let first = if how.number {
                    let first = field(ui, tr("Name"), &mut how.name);
                    ui.column().w(grown(&theme, 90.0)).gap(5).children(|ui| {
                        let words = tr("Start at");
                        ui.text(words).text_size(small).text_color(shades.quiet);
                        ui.number_input(&mut how.first, 0..=999_999)
                            .no_steppers()
                            .w_fill()
                            .aria_label(words);
                    });
                    first
                } else {
                    let first = field(ui, tr("Find"), &mut how.find);
                    field(ui, tr("Replace with"), &mut how.with);
                    first
                };
                if turned || std::mem::take(&mut many.fresh) {
                    ui.focus(&first);
                }
            });
            if before != many.how {
                many.think();
            }
            let bad = many.wrong.as_ref().map(|(at, _)| *at);
            let card = ui
                .column()
                .w_fill()
                .h(tall * 8.0 + 12.0)
                .p(6)
                .rounded(corner);
            card.bg(theme.background).children(|ui| {
                let list = ui.list(many.old.len()).row_height(tall).fill();
                list.show(|ui, at| {
                    let (old, new) = (&many.old[at].0, &many.new[at]);
                    let same = old.file_name() == Some(new);
                    ui.row()
                        .w_fill()
                        .h(tall)
                        .px(8)
                        .gap(12)
                        .items_center()
                        .children(|ui| {
                            let old = ui.text(name_of(old)).w_fill().truncate();
                            old.text_color(shades.quiet);
                            let new = ui.text(new.to_string_lossy()).w_fill().truncate();
                            if bad == Some(at) {
                                new.text_color(theme.danger);
                            } else if same {
                                new.text_color(shades.quiet);
                            } else {
                                new.text_color(colour(shades.ink));
                            }
                        });
                });
            });
            let changes = many.changes();
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let words = match &many.wrong {
                    Some((_, wrong)) => said(wrong),
                    None if changes == 0 => tr("No name changes yet.").to_owned(),
                    None => String::new(),
                };
                let words = ui.text(words).text_size(small).w_fill();
                words.text_color(if bad.is_some() {
                    theme.danger
                } else {
                    shades.quiet
                });
                let no = ui.button(tr("Cancel")).clicked();
                let ready = bad.is_none() && changes > 0;
                let yes = ui.button(tr("Rename")).primary().disabled(!ready).clicked();
                match (no, yes || (enter && ready)) {
                    (true, _) => Some(false),
                    (_, true) => Some(true),
                    _ => None,
                }
            })
        });
        let yes = yes.flatten();
        if yes.is_none() && !ui.dialog_dismissed(NAMES) {
            return;
        }
        ui.close_dialog(NAMES);
        if let (Some(many), Some(true)) = (self.many.take(), yes) {
            let old = many.old.into_iter().map(|(path, _)| path);
            self.start(Job::RenameAll(old.zip(many.new).collect()));
        }
    }
}

fn said(wrong: &Wrong) -> String {
    let about =
        |words: &'static str, name: &OsString| trf(words, &[("name", &name.to_string_lossy())]);
    match wrong {
        Wrong::Empty => tr("Every file needs a name.").into(),
        Wrong::Bad(name) => about(tr("A file cannot be called “{name}”."), name),
        Wrong::Long => tr("A name is too long.").into(),
        Wrong::Twice(name) => about(tr("Two files would be called “{name}”."), name),
        Wrong::Taken(name) => about(tr("“{name}” is already in this folder."), name),
        Wrong::Nested => tr("A folder and a file in it cannot be renamed together.").into(),
    }
}

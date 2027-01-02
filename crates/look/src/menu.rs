//! What a menu is made of, under a button or on a right click: an item with
//! one of our icons and its key, and one that opens more to the side. The
//! menu itself is the toolkit's (`Ui::dropdown_menu`, `Ui::context_menu`).

use cpui::{IconSource, Shortcut, Ui};

use crate::{Look, danger, grown};

/// An icon's size in a menu.
const ICON: u32 = 16;

/// One item of a menu.
///
/// ```ignore
/// if Item::new("copy", tr("Copy")).key(key(&Do::Copy)).show(ui, look) { ... }
/// ```
#[must_use = "an item is drawn by `show`"]
pub struct Item<'a> {
    icon: &'a str,
    words: &'a str,
    key: Option<Shortcut>,
    on: Option<bool>,
    red: bool,
    can: bool,
}

impl<'a> Item<'a> {
    /// Without an icon where `icon` is empty.
    pub fn new(icon: &'a str, words: &'a str) -> Item<'a> {
        Item {
            icon,
            words,
            key: None,
            on: None,
            red: false,
            can: true,
        }
    }

    /// The key that does the same.
    pub fn key(self, key: Option<Shortcut>) -> Self {
        Item { key, ..self }
    }

    /// A tick or the room for one, for what is on or off.
    pub fn on(self, on: Option<bool>) -> Self {
        Item { on, ..self }
    }

    /// Red, for what deletes or ends something.
    pub fn red(self, red: bool) -> Self {
        Item { red, ..self }
    }

    /// Whether it can be chosen now.
    pub fn can(self, can: bool) -> Self {
        Item { can, ..self }
    }

    /// Draws it; whether it was chosen.
    pub fn show(self, ui: &mut Ui<'_>, look: &mut Look) -> bool {
        let tokens = look.tokens(ui.theme().is_dark());
        let ink = match self.red {
            true => danger(tokens),
            false => tokens.title_text,
        };
        let picture = (!self.icon.is_empty())
            .then(|| look.bitmap(ui, self.icon, ICON, ink))
            .flatten();
        let item = ui.menu_item(self.words).disabled(!self.can);
        let item = item.when_some(picture, |item, p| item.icon(IconSource::Bitmap(p)));
        let item = item.when(self.red, |item| item.danger());
        let item = item.when_some(self.on, |item, on| item.checked(on));
        item.when_some(self.key, |item, key| item.shortcut(key))
            .clicked()
    }
}

/// An item that opens more of them to the side; what was chosen in there.
pub fn aside<R>(
    ui: &mut Ui<'_>,
    look: &mut Look,
    icon: &str,
    words: &str,
    inside: impl FnOnce(&mut Ui<'_>, &mut Look) -> Option<R>,
) -> Option<R> {
    let ink = look.tokens(ui.theme().is_dark()).title_text;
    let picture = look.bitmap(ui, icon, ICON, ink);
    let mut menu = ui.submenu(words);
    if let Some(picture) = picture {
        menu = menu.icon(IconSource::Bitmap(picture));
    }
    menu.children(|ui| inside(ui, look)).flatten()
}

/// Keeps the menu being drawn at least this wide at the usual text size.
pub fn wide(ui: &mut Ui<'_>, least: f32) {
    let least = grown(&ui.theme(), least);
    ui.column().w(least).children(|_| {});
}

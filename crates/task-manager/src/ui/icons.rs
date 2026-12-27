//! The picture beside a row: the app's own, or one of ours.

use cpui::{FontWeight, Ui};
use edel_look::Look;

use crate::model::{Group, Section};

/// An app's own icon; ours for the system's parts and for programs
/// without one.
pub fn app_icon(look: &mut Look, ui: &mut Ui<'_>, group: &Group, size: u32) {
    if let Some(icon) = &group.icon
        && look.file_icon(ui, icon, size)
    {
        return;
    }
    let own = match (group.section, group.key.as_str()) {
        (_, "system:desktop") => "page-workspaces",
        (_, "system:sound") => "page-sound",
        (_, "system:typing") => "page-region",
        (_, "system:others") => "person",
        (Section::System, _) => "gear",
        _ => return letter(ui, &group.name, size),
    };
    let muted = look.tokens(ui.theme().is_dark()).title_text_unfocused;
    look.icon(ui, own, size, muted);
}

/// A program without an icon: its first letter on a quiet square.
fn letter(ui: &mut Ui<'_>, name: &str, size: u32) {
    let first: String = name
        .chars()
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .collect();
    let t = ui.theme();
    let square = ui
        .row()
        .w(size)
        .h(size)
        .rounded(t.radius_sm)
        .bg(t.foreground.alpha(0.1));
    square.items_center().justify_center().children(|ui| {
        ui.text(first)
            .text_size(t.font_size - 2.0)
            .font_weight(FontWeight(650))
            .text_color(t.muted_foreground);
    });
}

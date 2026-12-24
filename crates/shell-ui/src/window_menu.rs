//! The window menu (M8.60): the small menu a right click on a window's
//! title bar opens, with the rows Minimize, Maximize (or Restore when the
//! window is maximized), Fullscreen, Move to next workspace, Move to
//! previous workspace (M8.60b) and Close. A row's choice goes back to
//! the compositor, which does what the title bar's buttons do to the window
//! the menu opened for.
//!
//! Plain data, tested without a display. The card and its keyboard are in
//! `point_menu_card.rs`, shared with the desktop's menu; the rows are drawn
//! by `app_windows`' painting, so the two menus share one copy of the rows,
//! their sizes and what a screen reader reads.

use edel::i18n::tr;

use crate::app_windows::View;

/// What a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Minimize,
    /// Maximizes the window, or restores it when it is maximized.
    Maximize,
    Fullscreen,
    /// Moves the window to the next workspace, which is then shown, as
    /// Super+Ctrl+Shift+Right does (M8.60b).
    NextWorkspace,
    PreviousWorkspace,
    Close,
}

/// The rows, top to bottom.
pub const ROWS: [Choice; 6] = [
    Choice::Minimize,
    Choice::Maximize,
    Choice::Fullscreen,
    Choice::NextWorkspace,
    Choice::PreviousWorkspace,
    Choice::Close,
];

impl Choice {
    /// The choice's name on `edel-shell-v1`, as the compositor reads it.
    pub fn name(self) -> &'static str {
        match self {
            Choice::Minimize => "minimize",
            Choice::Maximize => "maximize",
            Choice::Fullscreen => "fullscreen",
            Choice::NextWorkspace => "next_workspace",
            Choice::PreviousWorkspace => "previous_workspace",
            Choice::Close => "close",
        }
    }
}

/// The words of row `choice`: Maximize reads Restore when the window is
/// `maximized`.
pub fn words(choice: Choice, maximized: bool) -> String {
    match choice {
        Choice::Minimize => tr("Minimize").into(),
        Choice::Maximize if maximized => tr("Restore").into(),
        Choice::Maximize => tr("Maximize").into(),
        Choice::Fullscreen => tr("Fullscreen").into(),
        Choice::NextWorkspace => tr("Move to next workspace").into(),
        Choice::PreviousWorkspace => tr("Move to previous workspace").into(),
        Choice::Close => tr("Close").into(),
    }
}

/// The row at place `row` from the top, if there is one.
pub fn choice_at(row: usize) -> Option<Choice> {
    ROWS.get(row).copied()
}

/// What the menu shows for a window that is `maximized` or not, with the
/// row `lit` marked as the keyboard's choice. No row has an icon or a
/// focus mark, so the rows are plain words.
pub fn view(maximized: bool, lit: usize) -> View {
    View {
        titles: ROWS.iter().map(|&c| words(c, maximized)).collect(),
        focused: None,
        lit,
        split: None,
        icons: vec![None; ROWS.len()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_minimize_maximize_fullscreen_the_workspaces_close() {
        assert_eq!(
            ROWS,
            [
                Choice::Minimize,
                Choice::Maximize,
                Choice::Fullscreen,
                Choice::NextWorkspace,
                Choice::PreviousWorkspace,
                Choice::Close
            ]
        );
    }

    #[test]
    fn maximize_reads_restore_when_the_window_is_maximized() {
        assert_eq!(words(Choice::Maximize, false), "Maximize");
        assert_eq!(words(Choice::Maximize, true), "Restore");
        assert_eq!(words(Choice::Minimize, true), "Minimize");
        assert_eq!(words(Choice::Fullscreen, false), "Fullscreen");
        assert_eq!(words(Choice::Close, true), "Close");
    }

    #[test]
    fn the_choice_names_are_the_protocol_s() {
        let names: Vec<&str> = ROWS.iter().map(|c| c.name()).collect();
        assert_eq!(
            names,
            [
                "minimize",
                "maximize",
                "fullscreen",
                "next_workspace",
                "previous_workspace",
                "close"
            ]
        );
    }

    #[test]
    fn a_row_names_its_choice_and_none_past_the_last() {
        assert_eq!(choice_at(0), Some(Choice::Minimize));
        assert_eq!(choice_at(5), Some(Choice::Close));
        assert_eq!(choice_at(ROWS.len()), None);
    }

    #[test]
    fn the_view_lists_the_rows_with_the_lit_one_kept() {
        let v = view(true, 2);
        assert_eq!(
            v.titles,
            [
                "Minimize",
                "Restore",
                "Fullscreen",
                "Move to next workspace",
                "Move to previous workspace",
                "Close"
            ]
        );
        assert_eq!(v.lit, 2);
        assert_eq!(v.focused, None);
        assert_eq!(v.split, None);
        assert_eq!(v.icons.len(), ROWS.len());
    }
}

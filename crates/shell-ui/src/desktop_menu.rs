//! The desktop's menu (M8.107): the small menu a right click on the empty
//! desktop opens, with the rows Change wallpaper, Display settings and Open
//! terminal. The first two open a page of Settings; Open terminal asks the
//! compositor for the person's terminal, as Super+T does. The file rows,
//! New folder and Paste (M8.51), are to join these rows.
//!
//! Plain data, tested without a display. The card and its keyboard are in
//! `point_menu_card.rs`, shared with the window menu; the rows are drawn by
//! `app_windows`' painting, so the two menus share one copy of the rows,
//! their sizes and what a screen reader reads.

use edel::i18n::tr;

use crate::app_windows::View;
use crate::quick;

/// What a row does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Opens Settings' Appearance page at its wallpaper.
    Wallpaper,
    /// Opens Settings' Displays page.
    Displays,
    /// Opens the person's terminal.
    Terminal,
}

/// The rows, top to bottom.
pub const ROWS: [Choice; 3] = [Choice::Wallpaper, Choice::Displays, Choice::Terminal];

impl Choice {
    /// The choice's name, as the compositor and the logs read it.
    pub fn name(self) -> &'static str {
        match self {
            Choice::Wallpaper => "wallpaper",
            Choice::Displays => "displays",
            Choice::Terminal => "terminal",
        }
    }

    /// The icon the row shows, from `design/icons/`.
    pub fn icon(self) -> &'static str {
        match self {
            Choice::Wallpaper => "picture",
            Choice::Displays => "page-displays",
            Choice::Terminal => "terminal",
        }
    }

    /// The Settings page the row opens (its `--page` value), if it opens
    /// one: none for the terminal.
    pub fn page(self) -> Option<&'static str> {
        match self {
            Choice::Wallpaper => Some("appearance.wallpaper"),
            Choice::Displays => Some(quick::DISPLAYS_PAGE),
            Choice::Terminal => None,
        }
    }
}

/// The words of row `choice`.
pub fn words(choice: Choice) -> String {
    match choice {
        Choice::Wallpaper => tr("Change wallpaper").into(),
        Choice::Displays => tr("Display settings").into(),
        Choice::Terminal => tr("Open terminal").into(),
    }
}

/// The row at place `row` from the top, if there is one.
pub fn choice_at(row: usize) -> Option<Choice> {
    ROWS.get(row).copied()
}

/// What the menu shows, with the row `lit` marked as the keyboard's choice.
/// Each row has its icon, so the words line up after the icons' column.
pub fn view(lit: usize) -> View {
    View {
        titles: ROWS.iter().map(|&c| words(c)).collect(),
        focused: None,
        lit,
        split: None,
        icons: ROWS.iter().map(|&c| Some(c.icon())).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_wallpaper_displays_terminal() {
        assert_eq!(
            ROWS,
            [Choice::Wallpaper, Choice::Displays, Choice::Terminal]
        );
        let names: Vec<&str> = ROWS.iter().map(|c| c.name()).collect();
        assert_eq!(names, ["wallpaper", "displays", "terminal"]);
    }

    #[test]
    fn the_words_are_the_rows_in_order() {
        let words: Vec<String> = ROWS.iter().map(|&c| words(c)).collect();
        assert_eq!(
            words,
            ["Change wallpaper", "Display settings", "Open terminal"]
        );
    }

    #[test]
    fn every_icon_is_a_built_in_icon() {
        for c in ROWS {
            assert!(
                edel::icons::mask(c.icon(), 16).is_some(),
                "{} is a built-in icon",
                c.icon()
            );
        }
    }

    #[test]
    fn the_pages_are_settings_pages_and_the_terminal_opens_none() {
        assert_eq!(Choice::Wallpaper.page(), Some("appearance.wallpaper"));
        assert_eq!(Choice::Displays.page(), Some(quick::DISPLAYS_PAGE));
        assert_eq!(Choice::Terminal.page(), None);
    }

    #[test]
    fn a_row_names_its_choice_and_none_past_the_last() {
        assert_eq!(choice_at(0), Some(Choice::Wallpaper));
        assert_eq!(choice_at(2), Some(Choice::Terminal));
        assert_eq!(choice_at(ROWS.len()), None);
    }

    #[test]
    fn the_view_lists_the_rows_with_icons_and_the_lit_one_kept() {
        let v = view(1);
        assert_eq!(
            v.titles,
            ["Change wallpaper", "Display settings", "Open terminal"]
        );
        assert_eq!(v.lit, 1);
        assert_eq!(v.focused, None);
        assert_eq!(v.split, None);
        assert_eq!(
            v.icons,
            [Some("picture"), Some("page-displays"), Some("terminal")]
        );
    }
}

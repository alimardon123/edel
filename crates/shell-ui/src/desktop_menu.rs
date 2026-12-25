//! The desktop's menu (M8.107, M8.51): the small menu a right click on the
//! empty desktop opens, with Refresh, New file, New folder, Paste, View, Sort
//! by, Open terminal, Change wallpaper and Display settings. The file menu (M8.51)
//! is the one a right click on a selection opens. The wallpaper and
//! displays rows open a page of Settings and the terminal asks the
//! compositor for the person's terminal; the other rows are logged until the
//! desktop takes them over.
//!
//! Plain data, tested without a display. The card, its keyboard and the
//! choice are in `point_menu_card.rs`; the rows and their drawing are `menu`'s.

use edel::i18n::{tr, trf};

use edel::desktop_settings::IconSize;

use crate::menu::{self, Row};

/// How the desktop's icons are sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Kind,
    Size,
    Date,
}

impl Sort {
    /// The order called `name`, if there is one.
    pub fn named(name: &str) -> Option<Sort> {
        [Sort::Name, Sort::Kind, Sort::Size, Sort::Date]
            .into_iter()
            .find(|sort| sort.name() == name)
    }

    /// The order's name, as the desktop's state and the logs have it.
    pub fn name(self) -> &'static str {
        match self {
            Sort::Name => "name",
            Sort::Kind => "kind",
            Sort::Size => "size",
            Sort::Date => "date",
        }
    }
}

/// What the desktop shows now, which its menu reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    /// Whether files show on the desktop. Without them the rows that act on
    /// the desktop's files are disabled.
    pub files: bool,
    pub size: IconSize,
    pub sort: Option<Sort>,
    /// Whether something can be pasted.
    pub paste: bool,
    /// The names of the files in the person's Templates folder, without
    /// their endings: each is a row of New file.
    pub templates: Vec<String>,
}

/// What the desktop's menu shows for `now`.
pub fn view(now: &Now) -> menu::View {
    let files = now.files;
    let sizes = [
        ("size-large", tr("Large icons"), IconSize::Large),
        ("size-normal", tr("Normal icons"), IconSize::Normal),
        ("size-small", tr("Small icons"), IconSize::Small),
    ];
    let mut view_rows: Vec<Row> = sizes
        .into_iter()
        .map(|(id, words, size)| Row::new(id, words).mark(now.size == size).enabled(files))
        .collect();
    view_rows.push(
        Row::new("files", tr("Show files on the desktop"))
            .mark(files)
            .group(),
    );
    let sorts = [
        ("sort-name", tr("Name"), Sort::Name),
        ("sort-kind", tr("Kind"), Sort::Kind),
        ("sort-size", tr("Size"), Sort::Size),
        ("sort-date", tr("Date changed"), Sort::Date),
    ];
    let sort_rows: Vec<Row> = sorts
        .into_iter()
        .map(|(id, words, sort)| {
            Row::new(id, words)
                .mark(now.sort == Some(sort))
                .enabled(files)
        })
        .collect();
    let mut files_rows = vec![
        Row::new("new-text", tr("Text document")).icon("document"),
        Row::new("new-empty", tr("Empty file")).icon("plus"),
    ];
    for (i, name) in now.templates.iter().enumerate() {
        let row = Row::new(format!("{TEMPLATE}{i}"), name.as_str()).icon("document");
        files_rows.push(if i == 0 { row.group() } else { row });
    }
    menu::View::new(vec![
        Row::new("refresh", tr("Refresh"))
            .icon("restart")
            .keys("F5")
            .enabled(files),
        Row::new("new-file", tr("New file"))
            .icon("plus")
            .enabled(files)
            .sub(files_rows),
        Row::new("new-folder", tr("New folder"))
            .icon("folder-new")
            .enabled(files),
        Row::new("paste", tr("Paste"))
            .icon("paste")
            .keys("Ctrl+V")
            .enabled(files && now.paste),
        Row::new("view", tr("View"))
            .icon("grid")
            .group()
            .sub(view_rows),
        Row::new("sort", tr("Sort by"))
            .icon("sort")
            .enabled(files)
            .sub(sort_rows),
        Row::new("terminal", tr("Open terminal"))
            .icon("terminal")
            .group(),
        Row::new("wallpaper", tr("Change wallpaper")).icon("picture"),
        Row::new("displays", tr("Display settings")).icon("page-displays"),
    ])
}

/// How a template's row is named: this, then its place in `Now::templates`.
pub const TEMPLATE: &str = "template-";

/// The selection a file menu is for: how many files, whether one is a
/// picture and whether one is a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Files {
    pub count: usize,
    pub picture: bool,
    pub folder: bool,
    /// Whether all of them start apps.
    pub app: bool,
    /// Whether all of them are links, which leave the desktop alone: what
    /// they lead to stays.
    pub links: bool,
}

/// What the file menu shows for the selection `what`. The rows that need one
/// file, or two or more, show only for that many. Move to Trash stands
/// in red in a group of its own under the group of Cut and Copy, and
/// Properties is last (Alimardon, 2026-12-24).
pub fn file_view(what: &Files) -> menu::View {
    let one = what.count == 1;
    let mut rows = vec![Row::new("open", tr("Open")).icon("open").keys("Enter")];
    if one && !what.folder && !what.app {
        rows.push(Row::new("open-with", tr("Open with")).icon("grid"));
    }
    rows.push(
        Row::new("cut", tr("Cut"))
            .icon("cut")
            .keys("Ctrl+X")
            .group(),
    );
    rows.push(Row::new("copy", tr("Copy")).icon("copy").keys("Ctrl+C"));
    if one {
        if !what.app {
            rows.push(Row::new("copy-path", tr("Copy as path")).icon("link"));
        }
        rows.push(Row::new("rename", tr("Rename")).icon("edit").keys("F2"));
    }
    rows.push(away(what));
    let mut properties = Row::new("properties", tr("Properties")).icon("info");
    if what.app && one {
        properties = properties.group();
    } else if one {
        let mut show = Row::new("show", tr("Show in Files")).icon("folder");
        if what.picture {
            rows.push(
                Row::new("wallpaper-this", tr("Set as wallpaper"))
                    .icon("picture")
                    .group(),
            );
        } else {
            show = show.group();
        }
        rows.push(show);
    } else {
        let count = what.count.to_string();
        let words = trf("New folder with these {n}", &[("n", &count)]);
        rows.push(Row::new("folder-with", words).icon("folder-new").group());
    }
    rows.push(properties);
    menu::View::new(rows)
}

/// What the menu of a file in the app menu shows (M8.110): the file menu's
/// rows that change nothing, and Add to desktop or Remove from desktop, by
/// whether it is there (`desktop`); none where it cannot be.
pub fn found_view(folder: bool, desktop: Option<bool>) -> menu::View {
    let mut rows = vec![Row::new("open", tr("Open")).icon("open").keys("Enter")];
    if !folder {
        rows.push(Row::new("open-with", tr("Open with")).icon("grid"));
    }
    rows.push(Row::new("show", tr("Show in Files")).icon("folder"));
    rows.push(Row::new("copy", tr("Copy")).icon("copy").group());
    rows.push(Row::new("copy-path", tr("Copy as path")).icon("link"));
    if let Some(there) = desktop {
        let words = if there {
            tr("Remove from desktop")
        } else {
            tr("Add to desktop")
        };
        rows.push(Row::new("desktop", words).icon("page-displays").group());
    }
    menu::View::new(rows)
}

/// The row that takes the files away: Move to Trash, in red, or for links Remove from desktop,
/// which loses nothing.
fn away(what: &Files) -> Row {
    if what.links {
        return Row::new("trash", tr("Remove from desktop"))
            .icon("close")
            .keys("Del")
            .group();
    }
    Row::new("trash", tr("Move to Trash"))
        .icon("trash")
        .keys("Del")
        .group()
        .careful()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn now() -> Now {
        Now {
            files: true,
            size: IconSize::Normal,
            sort: None,
            paste: false,
            templates: vec![],
        }
    }

    fn ids(v: &menu::View) -> Vec<String> {
        v.rows.iter().map(|r| r.id.to_string()).collect()
    }

    fn row<'a>(v: &'a menu::View, id: &str) -> &'a Row {
        v.rows.iter().find(|r| r.id == id).unwrap()
    }

    fn groups(v: &menu::View) -> Vec<String> {
        let starts = v.rows.iter().filter(|r| r.starts_group);
        starts.map(|r| r.id.to_string()).collect()
    }

    #[test]
    fn a_found_file_is_opened_shown_copied_and_put_on_the_desktop() {
        let ids =
            |v: &menu::View| -> Vec<String> { v.rows.iter().map(|r| r.id.to_string()).collect() };
        let v = found_view(false, Some(false));
        let all = ["open", "open-with", "show", "copy", "copy-path", "desktop"];
        assert_eq!(ids(&v), all);
        assert_eq!(v.rows[5].words, "Add to desktop");
        assert_eq!(
            found_view(true, Some(true)).rows[4].words,
            "Remove from desktop"
        );
        assert_eq!(ids(&found_view(true, None)).len(), 4);
    }

    #[test]
    fn the_desktop_rows_are_in_order_with_their_groups() {
        let v = view(&now());
        let want = [
            "refresh",
            "new-file",
            "new-folder",
            "paste",
            "view",
            "sort",
            "terminal",
            "wallpaper",
            "displays",
        ];
        assert_eq!(ids(&v), want);
        assert_eq!(groups(&v), ["view", "terminal"]);
    }

    #[test]
    fn without_files_only_the_rows_that_need_none_can_be_chosen() {
        let v = view(&Now {
            files: false,
            paste: true,
            ..now()
        });
        let on: Vec<_> = v.rows.iter().filter(|r| r.enabled).collect();
        let on: Vec<&str> = on.iter().map(|r| r.id.as_ref()).collect();
        assert_eq!(on, ["view", "terminal", "wallpaper", "displays"]);
        let sub: Vec<bool> = row(&v, "view").sub.iter().map(|r| r.enabled).collect();
        assert_eq!(sub, [false, false, false, true], "files can be shown again");
    }

    #[test]
    fn paste_needs_something_to_paste() {
        assert!(!row(&view(&now()), "paste").enabled);
        let v = view(&Now {
            paste: true,
            ..now()
        });
        assert!(row(&v, "paste").enabled);
    }

    #[test]
    fn a_template_is_a_row_of_new_file_after_the_two_built_in() {
        let v = view(&Now {
            templates: vec!["Letter".into(), "Invoice".into()],
            ..now()
        });
        let sub = &row(&v, "new-file").sub;
        let ids: Vec<&str> = sub.iter().map(|r| r.id.as_ref()).collect();
        assert_eq!(ids, ["new-text", "new-empty", "template-0", "template-1"]);
        assert!(sub[2].starts_group && !sub[3].starts_group);
        assert_eq!(sub[2].words, "Letter");
    }

    #[test]
    fn the_marks_show_the_size_and_the_sort_and_no_sort_marks_none() {
        let v = view(&Now {
            sort: Some(Sort::Kind),
            size: IconSize::Small,
            ..now()
        });
        let marks = |v: &menu::View, id| -> Vec<Option<bool>> {
            row(v, id).sub.iter().map(|r| r.mark).collect()
        };
        assert_eq!(
            marks(&v, "sort"),
            [Some(false), Some(true), Some(false), Some(false)]
        );
        assert_eq!(marks(&v, "view")[2], Some(true));
        let none = view(&now());
        assert!(marks(&none, "sort").iter().all(|m| *m == Some(false)));
    }

    #[test]
    fn the_icons_the_rows_name_are_built_in() {
        let one = Files {
            count: 1,
            picture: true,
            folder: false,
            app: false,
            links: false,
        };
        let many = Files { count: 3, ..one };
        for v in [view(&now()), file_view(&one), file_view(&many)] {
            for r in v.rows.iter().flat_map(|r| std::iter::once(r).chain(&r.sub)) {
                if let Some(name) = r.icon {
                    assert!(edel::icons::mask(name, 16).is_some(), "{name} is built in");
                }
            }
        }
    }

    #[test]
    fn the_trash_is_alone_and_in_red_and_properties_last() {
        for (count, picture, folder) in [(1, true, false), (1, false, true), (3, false, false)] {
            let v = file_view(&Files {
                count,
                picture,
                folder,
                app: false,
                links: false,
            });
            let at = v.rows.iter().position(|r| r.id == "trash").unwrap();
            assert!(v.rows[at].careful && v.rows[at].starts_group);
            assert!(v.rows[at + 1].starts_group);
            assert_eq!(v.rows.last().unwrap().id, "properties");
            assert_eq!(v.rows.iter().filter(|r| r.careful).count(), 1);
        }
    }

    #[test]
    fn a_file_menu_offers_what_fits_the_selection() {
        let v = file_view(&Files {
            count: 1,
            picture: true,
            folder: false,
            app: false,
            links: false,
        });
        let want = [
            "open",
            "open-with",
            "cut",
            "copy",
            "copy-path",
            "rename",
            "trash",
            "wallpaper-this",
            "show",
            "properties",
        ];
        assert_eq!(ids(&v), want);
        assert_eq!(groups(&v), ["cut", "trash", "wallpaper-this"]);
        let v = file_view(&Files {
            count: 1,
            picture: false,
            folder: true,
            app: false,
            links: false,
        });
        assert!(!ids(&v).contains(&"open-with".to_string()));
        assert_eq!(groups(&v), ["cut", "trash", "show"]);
        let v = file_view(&Files {
            count: 2,
            picture: false,
            folder: false,
            app: false,
            links: false,
        });
        let want = ["open", "cut", "copy", "trash", "folder-with", "properties"];
        assert_eq!(ids(&v), want);
        assert_eq!(row(&v, "folder-with").words, "New folder with these 2");
    }

    #[test]
    fn a_link_is_removed_from_the_desktop_and_never_shown_as_a_loss() {
        let app = Files {
            count: 1,
            picture: false,
            folder: false,
            app: true,
            links: true,
        };
        let v = file_view(&app);
        let ids: Vec<_> = v.rows.iter().map(|r| r.id.to_string()).collect();
        assert_eq!(
            ids,
            ["open", "cut", "copy", "rename", "trash", "properties"]
        );
        assert_eq!(groups(&v), ["cut", "trash", "properties"]);
        assert_eq!(row(&v, "trash").words, "Remove from desktop");
        assert!(!row(&v, "trash").careful);
        let v = file_view(&Files { app: false, ..app });
        assert!(v.rows.iter().any(|r| r.id == "show"));
        assert_eq!(row(&v, "trash").words, "Remove from desktop");
    }
}

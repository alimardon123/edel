//! Folders of apps among the app menu's favourites (M8.110f). A folder is
//! one text of the list `panels.favourites`, its name and the apps in it:
//! `"Studio: gimp, inkscape"`. An app's name holds neither a colon nor a
//! comma, so the last colon ends the folder's name; what does not know
//! folders skips the text as an app that is not installed.
//!
//! Every change takes the list and gives the new one, plain data tested
//! without a menu. An app stands in the list once, and a folder an app was
//! taken out of is gone when it holds no more than one: that one takes its
//! place.

use std::fmt;

/// A folder: its name, empty until it has one, and the apps in it as the
/// list names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub apps: Vec<String>,
}

impl Folder {
    /// The folder `text` of the list is; None for an app.
    pub fn parse(text: &str) -> Option<Folder> {
        let (name, apps) = text.rsplit_once(':')?;
        let apps = apps.split(',').map(str::trim).filter(|a| !a.is_empty());
        Some(Folder {
            name: name.trim().to_string(),
            apps: apps.map(str::to_string).collect(),
        })
    }
}

impl fmt::Display for Folder {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}: {}", self.name, self.apps.join(", "))
    }
}

/// Every app `list` names, those in its folders too.
pub fn apps(list: &[String]) -> Vec<String> {
    let one = |text: &String| Folder::parse(text).map_or_else(|| vec![text.clone()], |f| f.apps);
    list.iter().flat_map(one).collect()
}

/// `text` without `app`: None when nothing is left of it.
fn less(text: &str, app: &str) -> Option<String> {
    let Some(mut folder) = Folder::parse(text) else {
        return (text != app).then(|| text.to_string());
    };
    let had = folder.apps.len();
    folder.apps.retain(|a| a != app);
    match folder.apps.len() {
        now if now == had => Some(text.to_string()),
        0 => None,
        1 => folder.apps.pop(),
        _ => Some(folder.to_string()),
    }
}

/// `list` without `app`, wherever it stands.
pub fn without(list: &[String], app: &str) -> Vec<String> {
    list.iter().filter_map(|text| less(text, app)).collect()
}

/// `list` with `what`, an app or a whole folder of it, before the text now
/// at `at`, or at the end, and nowhere else.
pub fn moved(list: &[String], what: &str, at: usize) -> Vec<String> {
    let (before, after) = list.split_at(at.min(list.len()));
    let mut out = without_text(before, what);
    out.push(what.to_string());
    out.extend(without_text(after, what));
    out
}

/// As [`without`], for a folder's own text too.
fn without_text(list: &[String], what: &str) -> Vec<String> {
    let rest = list.iter().filter(|text| *text != what);
    rest.filter_map(|text| less(text, what)).collect()
}

/// `list` with `app` dropped on the text at `at`: put last in the folder
/// there, or in a new one called `name` with the app there.
pub fn onto(list: &[String], app: &str, at: usize, name: &str) -> Vec<String> {
    let Some(target) = list.get(at).filter(|text| *text != app) else {
        return list.to_vec();
    };
    let mut folder = Folder::parse(target).unwrap_or_else(|| Folder {
        name: name.to_string(),
        apps: vec![target.clone()],
    });
    folder.apps.retain(|a| a != app);
    folder.apps.push(app.to_string());
    let mut out = without(&list[..at], app);
    out.push(folder.to_string());
    out.extend(without(&list[at + 1..], app));
    out
}

/// `list` with `change` made to the folder at `at`; as it is when there is
/// none.
fn changed(list: &[String], at: usize, change: impl FnOnce(&mut Folder)) -> Vec<String> {
    let mut out = list.to_vec();
    if let Some(mut folder) = list.get(at).and_then(|text| Folder::parse(text)) {
        change(&mut folder);
        out[at] = folder.to_string();
    }
    out
}

/// `list` with the folder at `at` called `name`.
pub fn named(list: &[String], at: usize, name: &str) -> Vec<String> {
    changed(list, at, |folder| folder.name = name.trim().to_string())
}

/// `list` with `app` before the one now at `to` in the folder at `at`, or
/// last in it.
pub fn moved_within(list: &[String], at: usize, app: &str, to: usize) -> Vec<String> {
    changed(list, at, |folder| {
        folder.apps = moved(&folder.apps, app, to);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(texts: &[&str]) -> Vec<String> {
        texts.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn a_folder_is_one_text_with_its_name_and_its_apps() {
        let folder = Folder::parse("Photos: raw: gimp, org.kde.krita").unwrap();
        assert_eq!(folder.name, "Photos: raw");
        assert_eq!(folder.apps, ["gimp", "org.kde.krita"]);
        assert_eq!(folder.to_string(), "Photos: raw: gimp, org.kde.krita");
        assert_eq!(Folder::parse("org.gimp.GIMP"), None);
        assert_eq!(Folder::parse(": a").unwrap().name, "");
        assert_eq!(apps(&list(&["a", "S: b, c", "d"])), ["a", "b", "c", "d"]);
    }

    #[test]
    fn an_app_dropped_on_another_makes_a_folder_and_joins_one() {
        let start = list(&["a", "b", "c"]);
        let one = onto(&start, "c", 0, "Studio");
        assert_eq!(one, ["Studio: a, c", "b"]);
        assert_eq!(onto(&one, "b", 0, "Other"), ["Studio: a, c, b"]);
        assert_eq!(onto(&one, "new", 1, "Two"), ["Studio: a, c", "Two: b, new"]);
        assert_eq!(onto(&start, "a", 0, "Self"), start);
        // From one folder onto another, the first left with one app.
        let two = list(&["X: a, b", "Y: c, d"]);
        assert_eq!(onto(&two, "a", 1, ""), ["b", "Y: c, d, a"]);
    }

    #[test]
    fn what_is_moved_stands_once_and_a_folder_of_one_is_that_app() {
        let start = list(&["S: a, b", "c", "d"]);
        assert_eq!(moved(&start, "a", 1), ["b", "a", "c", "d"]);
        assert_eq!(moved(&start, "d", 0), ["d", "S: a, b", "c"]);
        assert_eq!(moved(&start, "S: a, b", 3), ["c", "d", "S: a, b"]);
        assert_eq!(moved(&start, "new", 9), ["S: a, b", "c", "d", "new"]);
        assert_eq!(without(&start, "b"), ["a", "c", "d"]);
        assert_eq!(without(&start, "c"), ["S: a, b", "d"]);
    }

    #[test]
    fn a_folder_is_named_and_its_apps_are_put_in_order() {
        let start = list(&["a", "S: b, c, d"]);
        assert_eq!(named(&start, 1, " Work "), ["a", "Work: b, c, d"]);
        assert_eq!(named(&start, 0, "Work"), start);
        assert_eq!(moved_within(&start, 1, "d", 0), ["a", "S: d, b, c"]);
        assert_eq!(moved_within(&start, 1, "b", 9), ["a", "S: c, d, b"]);
    }
}

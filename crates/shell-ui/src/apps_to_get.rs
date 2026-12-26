//! The apps a person can get, for the app menu's search (M8.110b): what
//! `edel app find` answers from the lists of apps kept on this machine, so
//! what is typed never leaves it. Asked on a thread of its own once the
//! typing rests, and nothing is kept while the menu is closed.

use std::time::Duration;

use edel::apps::{self, App};
use edel::{apps_fetch, tool};

/// How long the typing rests before the apps are looked for.
pub const REST: Duration = Duration::from_millis(250);
/// The most shown, and the fewest letters worth asking for: two find a
/// thousand apps.
const MOST: usize = 4;
const LETTERS: usize = 3;
/// How long an answer may take: a machine without a list fetches one first.
const PATIENCE: Duration = Duration::from_secs(60);

/// An app that is not on this machine.
#[derive(Debug, Clone, PartialEq)]
pub struct ToGet {
    pub id: String,
    pub name: String,
    /// What it is for, in its makers' words.
    pub about: String,
    /// The file of its picture.
    pub icon: Option<String>,
}

/// Whether `words` are worth asking for.
pub fn worth(words: &str) -> bool {
    words.chars().filter(|c| c.is_alphanumeric()).count() >= LETTERS
}

/// The store among `installed`, where an app is got; none while it is
/// still to be downloaded itself.
pub fn store(installed: &[App]) -> Option<&App> {
    apps::pinned(installed, "store").filter(|store| !store.argv.iter().eq(apps_fetch::NOW))
}

/// What the store runs to show the app `id`.
pub fn shows(store: &App, id: &str) -> Vec<String> {
    let link = format!("appstream:{id}");
    apps::command(store).into_iter().chain([link]).collect()
}

/// The apps to get for `words`, the best first. Waits for the answer.
pub fn find(words: &str) -> Vec<ToGet> {
    let args = ["app", "find", "--toml", "--", words].map(String::from);
    match tool::run("edel", &args, PATIENCE) {
        Ok(done) if done.ok() => read(&done.out),
        // A machine without Flatpak, or without a list and a network, has
        // none to offer, and the menu says nothing about it.
        _ => Vec::new(),
    }
}

/// The apps to get in the answer `text`: no terminal tools, which a menu
/// cannot open, and none that is installed.
fn read(text: &str) -> Vec<ToGet> {
    let answer: toml::Table = text.parse().unwrap_or_default();
    let found = answer.get("app").and_then(toml::Value::as_array);
    let found = found.into_iter().flatten().filter_map(|app| {
        let text = |key: &str| app.get(key)?.as_str().map(String::from);
        let id = text("id").filter(|id| apps::is_flatpak_id(id))?;
        let here = app.get("installed")?.as_bool()?;
        (!here).then(|| ToGet {
            name: text("name").unwrap_or_else(|| id.clone()),
            about: text("summary").unwrap_or_default(),
            icon: text("icon"),
            id,
        })
    });
    found.take(MOST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_gives_the_apps_that_are_not_here_and_no_tools() {
        let app = |id: &str, more: &str| {
            format!("[[app]]\nid = \"{id}\"\nname = \"N\"\nsources = []\n{more}\n")
        };
        let text = app("org.kde.krita", "installed = false\nsummary = \"Paint\"")
            + &app("org.gimp.GIMP", "installed = true")
            + &app("alpine:krill", "installed = false");
        let found = read(&text);
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].id.as_str(), found[0].about.as_str()),
            ("org.kde.krita", "Paint")
        );
        assert_eq!(
            read(&app("org.a.B", "installed = false").repeat(9)).len(),
            MOST
        );
        assert!(read("not an answer").is_empty());
    }

    #[test]
    fn a_word_is_worth_asking_for_from_its_third_letter() {
        assert!(!worth("kr"));
        assert!(!worth("k  r"));
        assert!(worth("kri"));
    }

    #[test]
    fn the_store_opens_the_app_unless_it_is_still_to_come() {
        let entry = "[Desktop Entry]\nType=Application\nName=Bazaar\nExec=bazaar %U\nCategories=PackageManager;\n";
        let mut bazaar = apps::parse(entry).unwrap();
        assert_eq!(
            shows(&bazaar, "org.kde.krita"),
            ["bazaar", "appstream:org.kde.krita"]
        );
        assert!(store(std::slice::from_ref(&bazaar)).is_some());
        bazaar.argv = apps_fetch::NOW.map(String::from).to_vec();
        assert!(store(&[bazaar]).is_none());
    }
}

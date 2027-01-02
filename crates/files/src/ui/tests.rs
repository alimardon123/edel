//! The window as a person uses it, on made folders.

use std::path::PathBuf;

use cpui::accesskit::Role;
use cpui_test::{Harness, Setup};

use super::pictures::wait;
use super::*;

/// A folder of a test, gone with it.
pub struct Made(pub PathBuf);

impl Made {
    pub fn new(name: &str) -> Made {
        let place = std::env::temp_dir().join(format!("edel-files-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        std::fs::create_dir_all(place.join("Photos")).unwrap();
        for name in ["one.txt", "two.txt", "ten.txt"] {
            std::fs::write(place.join(name), name).unwrap();
        }
        Made(place)
    }

    pub fn open(&self) -> Harness<Window> {
        let window = Window::new(
            Look::built_in(Vec::new()),
            vec![First::Folder(self.0.clone())],
        );
        let mut harness = Harness::with(Setup::new().size(900.0, 600.0), window);
        wait(&mut harness, 100);
        harness
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn names(harness: &Harness<Window>) -> Vec<String> {
    let all = harness.all(Role::ListBoxOption).into_iter();
    all.map(|one| one.name().unwrap_or_default().to_string())
        .collect()
}

#[test]
fn a_folder_opens_with_two_clicks_and_keeps_its_own_view() {
    let made = Made::new("view");
    let mut harness = made.open();
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
    harness.click(Role::Button, "List");
    wait(&mut harness, 40);
    assert_eq!(harness.app.shown_as().view, View::List);
    harness.double_click(Role::ListBoxOption, "Photos");
    wait(&mut harness, 100);
    assert_eq!(
        harness.app.tab().unwrap().at,
        Where::Folder(made.0.join("Photos"))
    );
    assert_eq!(harness.app.shown_as().view, View::Grid);
    harness.click(Role::Button, "Back");
    wait(&mut harness, 100);
    assert_eq!(harness.app.shown_as().view, View::List);
}

#[test]
fn a_new_file_shows_up_and_letters_jump_to_a_name() {
    let made = Made::new("live");
    let mut harness = made.open();
    harness.type_text("tw");
    wait(&mut harness, 40);
    let tab = harness.app.tab().unwrap();
    assert_eq!(tab.cursor, Some(3));
    std::fs::write(made.0.join("new.txt"), "").unwrap();
    wait(&mut harness, 600);
    assert_eq!(
        names(&harness),
        ["Photos", "new.txt", "one.txt", "ten.txt", "two.txt"]
    );
    // What was chosen still is.
    assert_eq!(harness.app.tab().unwrap().cursor, Some(4));
}

/// Until every job ended and the folder was read again.
fn settle(harness: &mut Harness<Window>) {
    wait(harness, 60);
    for _ in 0..100 {
        if harness
            .app
            .doing
            .as_ref()
            .is_some_and(|doing| doing.all.iter().all(|one| one.question.is_some()))
        {
            break;
        }
        wait(harness, 20);
    }
    wait(harness, 400);
}

fn ctrl(harness: &mut Harness<Window>, key: char) {
    harness.shortcut(cpui::Shortcut::new(key).ctrl());
}

#[test]
fn a_new_folder_gets_its_name_at_once_and_undo_takes_both_back() {
    let made = Made::new("name");
    let mut harness = made.open();
    harness.click(Role::Button, "New folder");
    settle(&mut harness);
    assert!(made.0.join("New folder").is_dir());
    harness.type_text("Garden");
    harness.key(Key::Enter);
    settle(&mut harness);
    assert_eq!(
        names(&harness),
        ["Garden", "Photos", "one.txt", "ten.txt", "two.txt"]
    );
    // Enter named it and did not open it.
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(made.0.clone()));
    // Only the name before the ending is chosen in the field.
    harness.click(Role::ListBoxOption, "one.txt");
    harness.key(Key::F2);
    wait(&mut harness, 60);
    harness.type_text("first");
    harness.key(Key::Enter);
    settle(&mut harness);
    assert!(made.0.join("first.txt").exists());
    for _ in 0..3 {
        ctrl(&mut harness, 'z');
        settle(&mut harness);
    }
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
    // And all of it again.
    for _ in 0..4 {
        harness.shortcut(cpui::Shortcut::new('z').ctrl().shift());
        settle(&mut harness);
    }
    let all = ["Garden", "Photos", "first.txt", "ten.txt", "two.txt"];
    assert_eq!(names(&harness), all);
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert!(made.0.join("one.txt").exists());
    // Something new ends what could be done again.
    harness.click(Role::ListBoxOption, "two.txt");
    harness.key(Key::Delete);
    settle(&mut harness);
    ctrl(&mut harness, 'y');
    settle(&mut harness);
    assert_eq!(names(&harness), ["Garden", "Photos", "one.txt", "ten.txt"]);
}

#[test]
fn what_a_search_found_is_shown_in_its_folder() {
    let made = Made::new("there");
    std::fs::write(made.0.join("Photos/rose.txt"), "").unwrap();
    let mut harness = made.open();
    ctrl(&mut harness, 'f');
    wait(&mut harness, 60);
    harness.type_text("rose");
    wait(&mut harness, 600);
    harness.secondary_click(Role::ListBoxOption, "rose.txt");
    wait(&mut harness, 200);
    harness.click(Role::MenuItem, "Show in its folder");
    settle(&mut harness);
    let tab = harness.app.tab().unwrap();
    assert_eq!(tab.at, Where::Folder(made.0.join("Photos")));
    assert!(tab.find.is_none());
    assert_eq!(harness.app.chosen(), [made.0.join("Photos/rose.txt")]);
}

#[test]
fn a_search_is_narrowed_by_kind_and_looks_inside_files() {
    let made = Made::new("narrow");
    std::fs::write(made.0.join("Photos/rose.jpg"), "").unwrap();
    std::fs::write(made.0.join("Photos/notes.txt"), "Buy a red ROSE").unwrap();
    let mut harness = made.open();
    let photos = |harness: &mut Harness<Window>| {
        wait(harness, 400);
        names(harness)
    };
    ctrl(&mut harness, 'f');
    wait(&mut harness, 60);
    harness.type_text("rose");
    assert_eq!(photos(&mut harness), ["rose.jpg"]);
    assert_eq!(harness.app.shown_as().view, View::List);
    harness.click(Role::Switch, "Words inside");
    assert_eq!(photos(&mut harness), ["notes.txt", "rose.jpg"]);
    harness.click(Role::Button, "Any kind");
    wait(&mut harness, 200);
    harness.click(Role::MenuItemCheckBox, "Documents");
    assert_eq!(photos(&mut harness), ["notes.txt"]);
    // The way a search is shown is not kept for the folder.
    harness.click(Role::Button, "Compact");
    wait(&mut harness, 100);
    assert_eq!(harness.app.shown_as().view, View::Compact);
    harness.click(Role::Button, "Search");
    settle(&mut harness);
    assert_eq!(harness.app.shown_as().view, View::Grid);
}

#[test]
fn a_tag_is_put_from_the_menu_and_a_kept_search_finds_it_again() {
    let made = Made::new("tagged");
    let mut harness = made.open();
    let one = made.0.join("one.txt");
    harness.secondary_click(Role::ListBoxOption, "one.txt");
    wait(&mut harness, 200);
    harness.click(Role::CheckBox, "Green");
    wait(&mut harness, 200);
    let has = |tag| crate::tags::Tags::of(&one).has(tag);
    assert!(has(Tag::Green));
    assert!(harness.app.kept.tagged());
    ctrl(&mut harness, 'f');
    wait(&mut harness, 100);
    harness.type_text("n");
    harness.click(Role::Button, "Any tag");
    wait(&mut harness, 200);
    harness.click(Role::MenuItemCheckBox, "Green");
    wait(&mut harness, 400);
    assert_eq!(names(&harness), ["one.txt"]);
    harness.click(Role::Button, "Keep this search in the side list");
    wait(&mut harness, 100);
    harness.click(Role::Button, "Search");
    settle(&mut harness);
    assert_eq!(names(&harness).len(), 4);
    harness.click(Role::Link, "n, Green");
    wait(&mut harness, 400);
    assert_eq!(names(&harness), ["one.txt"]);
    // Pressed once more, the tag goes.
    harness.secondary_click(Role::ListBoxOption, "one.txt");
    wait(&mut harness, 200);
    harness.click(Role::CheckBox, "Green");
    wait(&mut harness, 200);
    assert!(!has(Tag::Green));
}

#[test]
fn a_picture_turns_and_a_smaller_copy_comes_from_the_menu() {
    use edel::pictures::size;
    let made = Made::new("photo");
    let photo = made.0.join("Lake.jpg");
    let encoder = jpeg_encoder::Encoder::new_file(&photo, 80).unwrap();
    let grey = vec![90; 1200 * 900 * 3];
    let kind = jpeg_encoder::ColorType::Rgb;
    encoder.encode(&grey, 1200, 900, kind).unwrap();
    let seen = |at: &Path| size(&std::fs::read(at).unwrap());
    let mut harness = made.open();
    let from_menu = |harness: &mut Harness<Window>, words: &str| {
        harness.secondary_click(Role::ListBoxOption, "Lake.jpg");
        wait(harness, 200);
        harness.click(Role::MenuItem, "Turn or make smaller");
        wait(harness, 200);
        harness.click(Role::MenuItem, words);
        // The jobs are quick, but a busy machine is not.
        for _ in 0..50 {
            wait(harness, 100);
            if harness
                .app
                .doing
                .as_ref()
                .is_none_or(|doing| doing.all.is_empty())
            {
                break;
            }
        }
        wait(harness, 200);
    };
    from_menu(&mut harness, "Turn right");
    assert_eq!(seen(&photo), Some((900, 1200)));
    ctrl(&mut harness, 'z');
    wait(&mut harness, 400);
    assert_eq!(seen(&photo), Some((1200, 900)));
    from_menu(&mut harness, "Small, 800 pixels");
    assert_eq!(seen(&made.0.join("Lake 800.jpg")), Some((800, 600)));
    // The new file moves the others when it comes into the list.
    for _ in 0..50 {
        let all = &harness.app.tab().unwrap().all;
        if all.iter().any(|one| one.name == "Lake 800.jpg") {
            break;
        }
        wait(&mut harness, 100);
    }
    wait(&mut harness, 100);
    // Other files have no such rows.
    harness.secondary_click(Role::ListBoxOption, "one.txt");
    wait(&mut harness, 200);
    let rows = harness.all(Role::MenuItem);
    let words: Vec<_> = rows.iter().filter_map(|one| one.name()).collect();
    assert!(
        words.iter().any(|one| one.contains("Compress")),
        "{words:?}"
    );
    assert!(!words.iter().any(|one| one.contains("Turn")), "{words:?}");
}

#[test]
fn folders_say_how_much_is_in_them_and_are_ordered_by_it() {
    let made = Made::new("weigh");
    for (name, size) in [
        ("Photos/a/deep", 3000),
        ("Films/b", 90_000),
        ("Notes/c", 10),
    ] {
        let at = made.0.join(name);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, vec![b'x'; size]).unwrap();
    }
    let mut harness = made.open();
    let first = |harness: &Harness<Window>| names(harness)[..3].join(" ");
    harness.click(Role::Button, "Sort");
    wait(&mut harness, 100);
    harness.click(Role::MenuItem, "Size");
    wait(&mut harness, 200);
    assert_eq!(first(&harness), "Films Notes Photos");
    harness.click(Role::Button, "Menu");
    wait(&mut harness, 100);
    harness.click(Role::MenuItemCheckBox, "Sizes of folders");
    wait(&mut harness, 400);
    assert_eq!(first(&harness), "Films Photos Notes");
    let ask = Ask::Weigh(made.0.join("Films"));
    assert!(matches!(
        harness.app.known.get(&ask),
        Some(Known::Weight(90_000, false))
    ));
    // Read again, the order stays.
    harness.key(Key::F5);
    wait(&mut harness, 400);
    assert_eq!(first(&harness), "Films Photos Notes");
}

#[test]
fn a_folder_is_pinned_and_unpinned_and_the_wheel_makes_icons_bigger() {
    let made = Made::new("pin");
    let mut harness = made.open();
    let photos = made.0.join("Photos");
    for (words, on) in [
        ("Pin to the side list", true),
        ("Unpin from the side list", false),
    ] {
        harness.secondary_click(Role::ListBoxOption, "Photos");
        wait(&mut harness, 200);
        harness.click(Role::MenuItem, words);
        wait(&mut harness, 200);
        assert_eq!(harness.app.side.pins(&photos), on);
    }
    let (was, at) = (harness.app.shown_as().icon, (500.0, 300.0));
    harness.hold_command(true);
    harness.scroll_at(at, 0.0, -40.0);
    assert!(harness.app.shown_as().icon > was);
    harness.scroll_at(at, 0.0, 40.0);
    assert_eq!(harness.app.shown_as().icon, was);
}

#[test]
fn a_file_is_added_to_the_desktop_and_only_its_link_leaves_again() {
    let made = Made::new("desktop");
    let desktop = std::env::temp_dir()
        .join(format!("edel-files-data-{}", std::process::id()))
        .join("Desktop");
    std::fs::create_dir_all(&desktop).unwrap();
    // The name is taken there, by something else.
    std::fs::write(desktop.join("one.txt"), "mine").unwrap();
    let (file, link) = (made.0.join("one.txt"), desktop.join("one (2).txt"));
    let mut harness = made.open();
    let press = |harness: &mut Harness<Window>, words: &str| {
        harness.secondary_click(Role::ListBoxOption, "one.txt");
        wait(harness, 200);
        harness.click(Role::MenuItem, words);
        settle(harness);
    };
    press(&mut harness, "Add to desktop");
    assert_eq!(std::fs::read_link(&link).unwrap(), file);
    press(&mut harness, "Remove from desktop");
    assert!(link.symlink_metadata().is_err() && file.is_file());
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert_eq!(std::fs::read_link(&link).unwrap(), file);
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert!(link.symlink_metadata().is_err());
    assert_eq!(std::fs::read(desktop.join("one.txt")).unwrap(), b"mine");
    std::fs::remove_dir_all(desktop).unwrap();
}

#[test]
fn names_alone_stand_beside_each_other_and_the_arrows_go_across() {
    let made = Made::new("compact");
    let mut harness = made.open();
    harness.click(Role::Button, "Compact");
    wait(&mut harness, 60);
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
    assert!(harness.app.across > 1);
    harness.click(Role::ListBoxOption, "Photos");
    harness.key(Key::Right);
    wait(&mut harness, 60);
    assert_eq!(harness.app.chosen(), [made.0.join("one.txt")]);
}

#[test]
fn folders_open_beside_each_other_in_columns() {
    let made = Made::new("columns");
    std::fs::create_dir_all(made.0.join("Photos/Lake")).unwrap();
    for name in ["Photos/a.txt", "Photos/Lake/b.txt"] {
        std::fs::write(made.0.join(name), name).unwrap();
    }
    let mut harness = made.open();
    let open = |harness: &Harness<Window>| harness.app.tab().unwrap().at.base();
    let seen = |harness: &Harness<Window>, name: &str| {
        let all = harness.all(Role::ListBoxOption);
        all.iter()
            .any(|one| one.name().is_some_and(|own| own == name))
    };
    harness.click(Role::Button, "Columns");
    settle(&mut harness);
    // One press shows what is in a folder, and the open one stays.
    harness.click(Role::ListBoxOption, "Photos");
    settle(&mut harness);
    assert_eq!(open(&harness), made.0);
    assert!(seen(&harness, "one.txt") && seen(&harness, "a.txt"));
    // A press on what is in it goes there, with the first beside it.
    harness.click(Role::ListBoxOption, "a.txt");
    settle(&mut harness);
    assert_eq!(open(&harness), made.0.join("Photos"));
    assert_eq!(harness.app.chosen(), [made.0.join("Photos/a.txt")]);
    assert!(seen(&harness, "one.txt"));
    // The arrows go in and out, and the folder left stays chosen.
    harness.key(Key::Up);
    settle(&mut harness);
    assert!(seen(&harness, "b.txt"));
    harness.key(Key::Right);
    settle(&mut harness);
    assert_eq!(harness.app.chosen(), [made.0.join("Photos/Lake/b.txt")]);
    harness.key(Key::Left);
    harness.key(Key::Left);
    settle(&mut harness);
    assert_eq!(open(&harness), made.0);
    assert_eq!(harness.app.chosen(), [made.0.join("Photos")]);
    // A right click in another column is about the file under it.
    harness.secondary_click(Role::ListBoxOption, "a.txt");
    settle(&mut harness);
    assert_eq!(harness.app.chosen(), [made.0.join("Photos/a.txt")]);
    harness.click(Role::MenuItem, "Rename");
    settle(&mut harness);
    harness.type_text("z");
    harness.key(Key::Enter);
    settle(&mut harness);
    assert!(made.0.join("Photos/z.txt").exists() && seen(&harness, "z.txt"));
    // Only the folder it was chosen in keeps this view.
    harness.click(Role::Button, "List");
    settle(&mut harness);
    assert_eq!(harness.app.shown_as().view, View::List);
    assert!(harness.app.tab().unwrap().sides.is_empty());
}

#[test]
fn files_there_twice_are_found_and_the_extra_ones_go() {
    let made = Made::new("twice");
    for (name, text) in [
        ("Photos/Lake.txt", "The lake at noon"),
        ("Photos/Lake (2).txt", "The lake at noon"),
        ("Lake.txt", "The lake at noon"),
        ("Letter.txt", "Dear Ann, all is well"),
        ("Old letter.txt", "Dear Ann, all is well"),
        ("Own.txt", "The only one of its kind"),
    ] {
        let at = made.0.join(name);
        std::fs::write(&at, text).unwrap();
        let day = std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::open(&at).unwrap().set_modified(day).unwrap();
    }
    let mut harness = made.open();
    harness.click(Role::Button, "Menu");
    wait(&mut harness, 100);
    harness.click(Role::MenuItem, "Find files that are there twice");
    wait(&mut harness, 400);
    let found = |harness: &Harness<Window>| {
        let tab = harness.app.tab().unwrap();
        let all = tab.all.iter().map(|one| one.name.to_string_lossy());
        all.map(|name| name.into_owned()).collect::<Vec<_>>()
    };
    let letters = ["Letter.txt", "Old letter.txt"];
    let lakes = ["Lake.txt", "Photos/Lake.txt", "Photos/Lake (2).txt"];
    assert_eq!(found(&harness), [&letters[..], &lakes].concat());
    harness.click(Role::Button, "Choose all but one of each");
    wait(&mut harness, 60);
    let extra = [letters[1], lakes[1], lakes[2]].map(|name| made.0.join(name));
    assert_eq!(harness.app.chosen(), extra);
    // One of them is thrown away: what is still twice stays in the list.
    harness.click(Role::ListBoxOption, "Old letter.txt");
    harness.key(Key::Delete);
    settle(&mut harness);
    if extra[0].exists() {
        // No Trash there, so it asks.
        harness.click(Role::Button, "Delete for good");
        settle(&mut harness);
    }
    assert!(!extra[0].exists() && made.0.join(letters[0]).exists());
    assert_eq!(found(&harness), lakes);
}

#[test]
fn a_server_gets_a_name_of_the_persons_own() {
    let made = Made::new("server-name");
    let mut harness = made.open();
    let servers = crate::servers::Servers::made_up(&[("sftp://ann@box/srv/Films", None)]);
    harness.app.servers = Some(servers);
    wait(&mut harness, 60);
    for (typed, shown) in [("Film night", "Film night"), (" ", "Films on box")] {
        let was = harness.app.servers.as_ref().unwrap().all[0].name();
        harness.secondary_click(Role::Link, &was);
        wait(&mut harness, 200);
        harness.click(Role::MenuItem, "Rename");
        wait(&mut harness, 200);
        harness.type_text(typed);
        harness.click(Role::Button, "Rename");
        wait(&mut harness, 200);
        assert_eq!(harness.app.servers.as_ref().unwrap().all[0].name(), shown);
    }
}

#[test]
fn a_file_handed_over_is_chosen_in_its_folder() {
    let made = Made::new("handed");
    let first = vec![First::Shown(made.0.clone(), vec!["ten.txt".into()])];
    let window = Window::new(Look::built_in(Vec::new()), first);
    let mut harness = Harness::with(Setup::new().size(900.0, 600.0), window);
    wait(&mut harness, 100);
    assert_eq!(harness.app.chosen(), [made.0.join("ten.txt")]);
}

#[test]
fn keys_in_a_field_never_touch_the_files() {
    let made = Made::new("keys");
    let mut harness = made.open();
    harness.click(Role::ListBoxOption, "one.txt");
    for how in [0, 1] {
        if how == 0 {
            harness.key(Key::F2);
        } else {
            ctrl(&mut harness, 'l');
        }
        wait(&mut harness, 60);
        ctrl(&mut harness, 'a');
        ctrl(&mut harness, 'x');
        harness.key(Key::Delete);
        harness.key(Key::Backspace);
        ctrl(&mut harness, 'v');
        harness.key(Key::Escape);
        settle(&mut harness);
        assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
        assert_eq!(harness.app.board, None);
        assert_eq!(harness.app.undo.len(), 0);
    }
}

#[test]
fn a_taken_name_is_asked_about_and_escape_changes_nothing() {
    let made = Made::new("taken");
    std::fs::write(made.0.join("Photos/one.txt"), "older").unwrap();
    std::fs::write(made.0.join("Photos/two.txt"), "older").unwrap();
    let mut harness = made.open();
    let read = |name: &str| std::fs::read_to_string(made.0.join(name)).unwrap_or_default();
    harness.click(Role::ListBoxOption, "one.txt");
    harness.hold_command(true);
    harness.click(Role::ListBoxOption, "two.txt");
    harness.hold_command(false);
    ctrl(&mut harness, 'c');
    harness.double_click(Role::ListBoxOption, "Photos");
    settle(&mut harness);
    ctrl(&mut harness, 'v');
    settle(&mut harness);
    // Delete would reach the files under the question, were they not held.
    harness.key(Key::Delete);
    harness.key(Key::Escape);
    settle(&mut harness);
    assert_eq!(read("Photos/one.txt"), "older");
    harness.click(Role::CheckBox, "Do the same for all the others");
    harness.click(Role::Button, "Replace");
    settle(&mut harness);
    assert_eq!(
        (read("Photos/one.txt"), read("Photos/two.txt")),
        ("older".into(), "two.txt".into())
    );
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert_eq!(read("Photos/two.txt"), "older");
}

#[test]
fn files_go_to_the_trash_with_a_way_back_and_are_deleted_only_after_a_question() {
    let made = Made::new("trash");
    let mut harness = made.open();
    harness.click(Role::ListBoxOption, "one.txt");
    harness.key(Key::Delete);
    settle(&mut harness);
    assert_eq!(names(&harness), ["Photos", "ten.txt", "two.txt"]);
    harness.click(Role::Button, "Undo");
    settle(&mut harness);
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
    harness.click(Role::ListBoxOption, "two.txt");
    for (press, left) in [("Cancel", true), ("Delete", false)] {
        harness.shortcut(cpui::Shortcut::new(cpui::KeyCode::from(Key::Delete)).shift());
        settle(&mut harness);
        assert!(made.0.join("two.txt").exists());
        harness.click(Role::Button, press);
        settle(&mut harness);
        assert_eq!(made.0.join("two.txt").exists(), left);
    }
}

#[test]
fn a_file_pulled_onto_a_folder_moves_into_it() {
    let made = Made::new("pull");
    let mut harness = made.open();
    let from = harness.get(Role::ListBoxOption, "one.txt").center();
    let to = harness.get(Role::ListBoxOption, "Photos").center();
    harness.press_at(from);
    harness.move_to((from.0 - 20.0, from.1));
    harness.move_to(to);
    wait(&mut harness, 40);
    assert_eq!(harness.app.carried.aimed, Some(made.0.join("Photos")));
    harness.release_at(to);
    settle(&mut harness);
    assert_eq!(names(&harness), ["Photos", "ten.txt", "two.txt"]);
    assert!(made.0.join("Photos/one.txt").exists());
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
}

#[test]
fn a_cut_file_moves_once_and_a_failure_says_why() {
    let made = Made::new("cut");
    let mut harness = made.open();
    harness.click(Role::ListBoxOption, "one.txt");
    ctrl(&mut harness, 'x');
    harness.double_click(Role::ListBoxOption, "Photos");
    settle(&mut harness);
    ctrl(&mut harness, 'v');
    settle(&mut harness);
    assert_eq!(names(&harness), ["one.txt"]);
    assert!(!made.0.join("one.txt").exists());
    assert_eq!(harness.app.board, None);
    // A folder into itself.
    harness.app.start(crate::jobs::Job::Copy {
        what: vec![made.0.clone()],
        to: made.0.join("Photos"),
    });
    settle(&mut harness);
    harness.click(Role::Button, "OK");
    settle(&mut harness);
    assert_eq!(names(&harness), ["one.txt"]);
}

#[test]
fn many_files_get_new_names_at_once_and_undo_gives_the_old_ones_back() {
    let made = Made::new("many");
    let mut harness = made.open();
    harness.click(Role::ListBoxOption, "one.txt");
    harness.app.tabs[0].press(2, false, true);
    harness.key(cpui::Key::F2);
    assert!(harness.app.many.is_some());
    wait(&mut harness, 100);
    assert!(harness.app.many.is_some());
    harness.type_text(".txt");
    wait(&mut harness, 60);
    assert!(harness.app.many.is_some());
    assert_eq!(harness.app.many.as_ref().unwrap().changes(), 2);
    harness.key(cpui::Key::Enter);
    wait(&mut harness, 400);
    assert_eq!(names(&harness), ["Photos", "one", "ten", "two.txt"]);
    harness.app.change(&Do::Undo);
    wait(&mut harness, 400);
    assert_eq!(names(&harness), ["Photos", "one.txt", "ten.txt", "two.txt"]);
}

#[test]
fn a_zip_opens_as_what_is_in_it_and_asks_for_its_password() {
    let there = |tool: &str| {
        std::process::Command::new(tool)
            .arg("--version")
            .output()
            .is_ok()
    };
    if !there("zip") || !there("bsdtar") {
        eprintln!("zip or bsdtar is not here");
        return;
    }
    let made = Made::new("zipped");
    let zip = |args: &[&str]| {
        let mut zip = std::process::Command::new("zip");
        assert!(
            zip.args(args)
                .current_dir(&made.0)
                .status()
                .unwrap()
                .success()
        );
    };
    std::fs::write(made.0.join("in.txt"), "in").unwrap();
    zip(&["-qm", "-P", "right", "a.zip", "in.txt"]);
    let mut harness = made.open();
    harness.double_click(Role::ListBoxOption, "a.zip");
    wait(&mut harness, 600);
    for word in ["wrong", "right"] {
        assert!(!made.0.join("in.txt").exists());
        harness.type_text(word);
        harness.key(cpui::Key::Enter);
        wait(&mut harness, 600);
    }
    assert_eq!(
        std::fs::read_to_string(made.0.join("in.txt")).unwrap(),
        "in"
    );
}

#[test]
fn a_disk_opens_and_leaves_its_tab_at_home_when_it_goes() {
    use crate::disks::{Disks, News};
    let made = Made::new("disks");
    let mut harness = made.open();
    let at = made.0.join("Photos");
    harness.app.disks = Some(Disks::made_up(&[("STICK", None, false)]));
    wait(&mut harness, 60);
    harness.app.opening = Some(harness.app.disks.as_ref().unwrap().all[0].clone());
    let open = Disks::made_up(&[("STICK", Some(&at), false)]).all;
    let disks = harness.app.disks.as_ref().unwrap();
    disks.tell(News::All(open));
    disks.tell(News::Opened("STICK".into(), Ok(at.clone())));
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(at));
    harness.click(Role::Button, "Eject");
    let disks = harness.app.disks.as_ref().unwrap();
    disks.tell(News::Out("STICK".into(), Ok(())));
    disks.tell(News::All(Vec::new()));
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(places::home()));
}

#[test]
fn a_server_opens_and_leaves_its_tab_at_home_when_it_goes() {
    use crate::servers::{Address, News, Servers};
    let made = Made::new("servers");
    let mut harness = made.open();
    let (at, text) = (made.0.join("Photos"), "smb://nas/Family");
    harness.app.servers = Some(Servers::made_up(&[(text, None)]));
    harness.app.new_server();
    wait(&mut harness, 60);
    assert!(harness.app.joining.is_some());
    harness.key(Key::Escape);
    wait(&mut harness, 60);
    assert!(harness.app.joining.is_none());
    harness.app.new_server();
    wait(&mut harness, 60);
    let open = Servers::made_up(&[(text, Some(&at))]).all.clone();
    let servers = harness.app.servers.as_ref().unwrap();
    servers.tell(News::All(open));
    servers.tell(News::In(Address::read(text).unwrap(), at.clone(), true));
    wait(&mut harness, 200);
    assert!(harness.app.joining.is_none());
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(at));
    let servers = harness.app.servers.as_ref().unwrap();
    servers.tell(News::All(Vec::new()));
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(places::home()));
}

#[test]
fn details_say_who_may_change_a_file_and_change_it() {
    use std::os::unix::fs::PermissionsExt;
    let made = Made::new("details");
    let file = made.0.join("one.txt");
    std::fs::set_permissions(&file, PermissionsExt::from_mode(0o644)).unwrap();
    let mode = || std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    let mut harness = made.open();
    harness.click(Role::ListBoxOption, "one.txt");
    harness.shortcut(cpui::Shortcut::new(cpui::KeyCode::from(Key::Enter)).alt());
    wait(&mut harness, 300);
    assert!(harness.app.details.is_some());
    harness.click(Role::CheckBox, "May be run as a program");
    wait(&mut harness, 60);
    assert_eq!(mode(), 0o755);
    harness.click(Role::Button, "Close");
    wait(&mut harness, 60);
    assert!(harness.app.details.is_none());
    // Nothing chosen: the folder itself, with all that is in it.
    harness.key(Key::Escape);
    harness.app.change(&Do::Details);
    wait(&mut harness, 300);
    assert!(harness.app.details.is_some());
}

#[test]
fn two_folders_stand_side_by_side_and_a_file_goes_from_one_to_the_other() {
    let made = Made::new("halves");
    let photos = made.0.join("Photos");
    std::fs::write(photos.join("rose.txt"), "").unwrap();
    let window = Window::new(
        Look::built_in(Vec::new()),
        vec![First::Folder(made.0.clone())],
    );
    let mut harness = Harness::with(Setup::new().size(1100.0, 700.0), window);
    wait(&mut harness, 100);
    harness.key(Key::F3);
    settle(&mut harness);
    // The new half has the keyboard, and what is pressed opens in it.
    harness.app.go(Go::Here(Where::Folder(photos.clone())));
    settle(&mut harness);
    let both = ["Photos", "one.txt", "ten.txt", "two.txt", "rose.txt"];
    assert_eq!(names(&harness), both);
    let here = |harness: &Harness<Window>| harness.app.tab().unwrap().at.base();
    assert_eq!(here(&harness), photos);
    let from = harness.get(Role::ListBoxOption, "one.txt").center();
    let rose = harness.get(Role::ListBoxOption, "rose.txt").center();
    let to = (rose.0, rose.1 + 300.0);
    harness.press_at(from);
    harness.move_to((from.0 - 20.0, from.1));
    harness.move_to(to);
    wait(&mut harness, 40);
    assert_eq!(here(&harness), made.0, "where the press was");
    assert_eq!(harness.app.carried.aimed, Some(photos.clone()));
    harness.release_at(to);
    settle(&mut harness);
    let moved = ["Photos", "ten.txt", "two.txt", "one.txt", "rose.txt"];
    assert_eq!(names(&harness), moved);
    // Let go where it was, a file stays.
    let from = harness.get(Role::ListBoxOption, "rose.txt").center();
    harness.press_at(from);
    harness.move_to((from.0 - 20.0, from.1));
    harness.move_to(to);
    wait(&mut harness, 40);
    assert_eq!(harness.app.carried.aimed, None);
    harness.release_at(to);
    settle(&mut harness);
    assert_eq!(names(&harness), moved);
    // The keyboard goes over, and one half closes.
    assert_eq!(here(&harness), photos);
    harness.key(Key::F6);
    settle(&mut harness);
    assert_eq!(here(&harness), made.0);
    harness.click(Role::Button, "Close Photos");
    settle(&mut harness);
    assert_eq!(names(&harness), ["Photos", "ten.txt", "two.txt"]);
    assert!(harness.app.tab().unwrap().beside.is_none());
}

#[test]
fn the_home_page_leads_on_and_keeps_nothing_chosen() {
    let made = Made::new("home");
    let (one, zip) = (made.0.join("one.txt"), made.0.join("two.zip"));
    std::fs::write(&zip, "").unwrap();
    let mark = |path: &Path, when: &str| {
        let at = path.display();
        format!("<bookmark href=\"file://{at}\" visited=\"{when}\"></bookmark>\n")
    };
    let text = mark(&one, "2199-01-02T10:00:00Z") + &mark(&zip, "2199-01-01T10:00:00Z");
    let list = places::trash_folder().with_file_name("recently-used.xbel");
    std::fs::create_dir_all(list.parent().unwrap()).unwrap();
    std::fs::write(&list, text).unwrap();
    let window = Window::new(Look::built_in(Vec::new()), vec![First::Home]);
    let mut harness = Harness::with(Setup::new().size(900.0, 900.0), window);
    wait(&mut harness, 400);
    assert_eq!(harness.app.tab().unwrap().at, Where::Home);
    // The newest first, and no key does anything to them.
    assert_eq!(harness.app.tab().unwrap().path(0), one);
    harness.shortcut(cpui::Shortcut::new('a').ctrl());
    harness.key(Key::Delete);
    harness.key(Key::Enter);
    wait(&mut harness, 60);
    assert!(harness.app.chosen().is_empty() && one.exists());
    assert!(!harness.app.can(&Do::NewFolder));
    // An archive is shown where it lies.
    harness.click(Role::Link, "two.zip");
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(made.0.clone()));
    assert_eq!(harness.app.chosen(), [zip]);
    harness.click(Role::Button, "Back");
    wait(&mut harness, 400);
    harness.click(Role::Link, "Home folder");
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Folder(places::home()));
    // A search from the page looks in all folders, in the usual view.
    harness.app.go(Go::Here(Where::Home));
    harness.app.seek(None, Want::default());
    wait(&mut harness, 60);
    let _ = std::fs::remove_file(list);
}

#[test]
fn a_part_of_the_home_page_is_hidden_from_its_menu_and_comes_back() {
    let window = Window::new(Look::built_in(Vec::new()), vec![First::Home]);
    let mut harness = Harness::with(Setup::new().size(900.0, 900.0), window);
    wait(&mut harness, 200);
    assert!(harness.find(Role::Link, "Home folder").is_some());
    harness.click(Role::Button, "Menu");
    wait(&mut harness, 60);
    // The menu stays open, to change more than one.
    for shown in [false, true] {
        harness.click(Role::MenuItemCheckBox, "Folders");
        wait(&mut harness, 60);
        assert_eq!(harness.find(Role::Link, "Home folder").is_some(), shown);
    }
}

#[test]
fn on_a_phone_the_bottom_leads_on_and_has_the_tools_for_what_is_chosen() {
    let made = Made::new("phone");
    let window = Window::new(
        Look::built_in(Vec::new()),
        vec![First::Folder(made.0.clone())],
    );
    let mut harness = Harness::with(Setup::new().size(390.0, 760.0), window);
    wait(&mut harness, 200);
    assert!(harness.find(Role::Button, "Trash").is_none());
    harness.click(Role::ListBoxOption, "one.txt");
    wait(&mut harness, 60);
    assert!(harness.find(Role::Button, "Home").is_none());
    harness.click(Role::Button, "Trash");
    wait(&mut harness, 400);
    assert!(!made.0.join("one.txt").exists());
    harness.click(Role::Button, "Home");
    wait(&mut harness, 200);
    assert_eq!(harness.app.tab().unwrap().at, Where::Home);
    harness.click(Role::Button, "Search");
    wait(&mut harness, 60);
    assert!(harness.app.tab().unwrap().find.is_some());
    harness.click(Role::Button, "Back");
    wait(&mut harness, 60);
    assert!(harness.app.on_page());
}

/// What the own-files case of the desktop test does in the whole system.
#[test]
fn a_file_another_app_shows_is_looked_after_by_keyboard_alone() {
    let made = Made::new("asked");
    let shown = First::Shown(made.0.clone(), vec!["one.txt".into()]);
    let mut harness = Harness::new(Window::new(Look::built_in(Vec::new()), vec![shown]));
    wait(&mut harness, 200);
    harness.key(Key::F2);
    wait(&mut harness, 60);
    harness.type_text("first");
    harness.key(Key::Enter);
    settle(&mut harness);
    ctrl(&mut harness, 'c');
    ctrl(&mut harness, 'v');
    settle(&mut harness);
    let twice = ["Photos", "first (2).txt", "first.txt", "ten.txt", "two.txt"];
    assert_eq!(names(&harness), twice);
    // The copy is what is chosen now.
    harness.key(Key::Delete);
    settle(&mut harness);
    assert_eq!(
        names(&harness),
        ["Photos", "first.txt", "ten.txt", "two.txt"]
    );
    assert!(harness.find(Role::Button, "Undo").is_some());
    ctrl(&mut harness, 'z');
    settle(&mut harness);
    assert_eq!(names(&harness), twice);
    // The note's Undo would be about something older now.
    assert!(harness.find(Role::Button, "Undo").is_none());
}

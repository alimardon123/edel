//! The window without a screen: found by role and name as a screen reader
//! finds things, and used by pointer and keyboard.

use std::sync::Arc;
use std::sync::mpsc::Receiver;

use cpui_test::{Harness, Setup};

use super::*;
use crate::model::{Card, Identity, Machine, Place, ProcessId};

const GIB: u64 = 1024 * 1024 * 1024;

fn process(pid: i32, program: &str, comm: &str, usage: Usage) -> Process {
    Process {
        id: ProcessId {
            pid,
            started: 100 * TICKS,
        },
        parent: 1,
        identity: Arc::new(Identity {
            comm: comm.into(),
            argv: vec![program.into(), "--secret".into()],
            ..Identity::default()
        }),
        threads: 1,
        usage,
    }
}

fn usage(processor: f32, mib: u64, received: u64) -> Usage {
    Usage {
        processor,
        memory: mib * 1024 * 1024,
        disk: Some(0),
        received,
        ..Usage::default()
    }
}

fn group(key: &str, name: &str, section: Section, usage: Usage, processes: Vec<Process>) -> Group {
    Group {
        key: key.into(),
        name: name.into(),
        note: String::new(),
        icon: None,
        section,
        usage,
        processes,
    }
}

fn news(files: f32) -> News {
    let web = vec![
        process(21, "web", "Web Content", usage(12.0, 800, 0)),
        process(20, "web", "web", usage(0.4, 300, 8_100_000)),
    ];
    let groups = vec![
        group(
            "web",
            "Web",
            Section::Apps,
            usage(12.4, 1100, 8_100_000),
            web,
        ),
        group(
            "files",
            "Files",
            Section::Apps,
            usage(files, 64, 0),
            vec![process(30, "files", "files", usage(files, 64, 0))],
        ),
        group(
            "program:sync",
            "sync",
            Section::Background,
            usage(0.1, 20, 0),
            vec![process(40, "sync", "sync", usage(0.1, 20, 0))],
        ),
        group(
            "system:desktop",
            "Desktop",
            Section::System,
            usage(3.0, 61, 0),
            vec![process(5, "shell", "shell", usage(3.0, 61, 0))],
        ),
    ];
    let machine = Machine {
        processor: 31.0,
        cores: vec![20.0, 42.0],
        temperature: Some(54.0),
        memory_used: 2 * GIB,
        memory_total: 4 * GIB,
        received: 8_400_000,
        uptime: 100 + 7800,
        ..Machine::default()
    };
    let story = Story {
        title: "Web is downloading".into(),
        line: "8.1 MB/s".into(),
        calm: false,
    };
    News {
        sample: Some((Sample { machine, groups }, story)),
        ..News::default()
    }
}

fn window(width: f32) -> (Harness<TaskManager>, Receiver<Ask>) {
    let (sampler, asked) = Sampler::still(news(0.3));
    let look = Look::built_in(Vec::new());
    let theme = look.themes().0;
    let window = TaskManager::new("test", look, View::default(), Some(sampler));
    let setup = Setup::new().size(width, 640.0).theme(theme);
    let mut harness = Harness::with(setup, window);
    harness.settle();
    (harness, asked)
}

fn names(harness: &Harness<TaskManager>) -> Vec<String> {
    let groups = &harness.app.sample.groups;
    let app = &harness.app;
    let rows = app.order.rows(groups, &app.open, &app.find);
    let named = rows.iter().filter_map(|r| r.target(groups));
    named.map(|t| app.name(&t)).collect()
}

/// The middle of the row a name stands in.
fn point(harness: &Harness<TaskManager>, name: &str) -> (f32, f32) {
    harness.get(Role::Label, name).center()
}

#[test]
fn the_window_says_what_matters_and_names_every_control() {
    let (harness, _) = window(980.0);
    harness.get(Role::Heading, "Web is downloading");
    let tile = harness.get(Role::Button, "Processor");
    assert_eq!(tile.node.value(), Some("31%, 54 °C"));
    harness.get(Role::TextInput, "Find an app");
    for column in ["Name", "Processor", "Memory", "Disk", "Network"] {
        harness.get(Role::ColumnHeader, column);
    }
    assert_eq!(names(&harness), ["Web", "Files", "sync", "Desktop"]);
}

#[test]
fn a_number_sorts_everything_together_and_the_name_in_categories() {
    let (mut harness, _) = window(980.0);
    harness.get(Role::Label, "Apps");
    harness.click(Role::ColumnHeader, "Processor");
    harness.settle();
    assert_eq!(names(&harness), ["Web", "Desktop", "Files", "sync"]);
    assert!(harness.find(Role::Label, "Apps").is_none());
    // Without its category above it, a row says which it is in.
    harness.get(Role::Label, "In the background");
    harness.get(Role::Label, "Edel OS");
    harness.click(Role::ColumnHeader, "Name");
    harness.settle();
    assert_eq!(names(&harness), ["Files", "Web", "sync", "Desktop"]);
    harness.get(Role::Label, "Apps");
}

#[test]
fn a_tile_opens_its_card_and_sorts_only_where_asked_to() {
    let (mut harness, _) = window(980.0);
    let opened = harness.app.sorted;
    assert_eq!(opened, Sorted::in_categories(Column::Processor));
    harness.click(Role::Button, "Network");
    assert_eq!(harness.app.sorted, opened);
    harness.get(Role::Label, "Downloaded since opened");
    harness.click(Role::Button, "Network");
    assert_eq!(harness.app.detail, None);
    // The same from the keyboard.
    harness.shortcut(Shortcut::command('2'));
    assert_eq!(harness.app.detail, Some(Column::Memory));
    // Escape empties the search first, then closes the card.
    harness.app.find = "web".into();
    harness.settle();
    harness.key(Key::Escape);
    assert_eq!(harness.app.find, "");
    assert_eq!(harness.app.detail, Some(Column::Memory));
    harness.key(Key::Escape);
    assert_eq!(harness.app.detail, None);
}

#[test]
fn network_use_no_kernel_tells_is_unknown_and_not_none() {
    let mut told = news(0.3);
    if let Some((sample, _)) = &mut told.sample {
        sample.machine.apps_unknown = true;
        for group in &mut sample.groups {
            (group.usage.received, group.usage.sent) = (0, 0);
        }
    }
    let (sampler, _asked) = Sampler::still(told);
    let look = Look::built_in(Vec::new());
    let setup = Setup::new().size(980.0, 640.0).theme(look.themes().0);
    let window = TaskManager::new("test", look, View::default(), Some(sampler));
    let mut harness = Harness::with(setup, window);
    harness.settle();
    let web = Target::Group("web".into());
    assert!(harness.app.about(&web).contains("Network unknown"));
    harness.click(Role::Button, "Network");
    harness.settle();
    harness.get(
        Role::Label,
        "This system does not tell which app uses the network.",
    );
}

/// The window on a computer with these graphics cards.
fn with_cards(cards: Vec<Card>, app: Option<f32>) -> Harness<TaskManager> {
    let (mut harness, _asked) = window(980.0);
    let mut next = news(0.3);
    let (sample, _) = next.sample.as_mut().unwrap();
    sample.machine.cards = cards;
    sample.groups[0].usage.graphics = app;
    harness.app.sampler.as_ref().unwrap().tell(next);
    harness.settle();
    harness
}

fn card(id: &str, name: &str, place: Place) -> Card {
    Card {
        id: id.into(),
        name: name.into(),
        place,
        ..Card::default()
    }
}

#[test]
fn two_graphics_cards_share_a_tile_that_names_both() {
    let intel = Card {
        busy: Some(14.0),
        ..card("card0", "Intel Iris Xe Graphics", Place::BuiltIn)
    };
    let radeon = Card {
        busy: Some(38.0),
        memory_used: Some(2 * GIB),
        memory_total: Some(8 * GIB),
        ..card("card1", "AMD Radeon RX 6600M", Place::Dedicated)
    };
    let mut harness = with_cards(vec![intel.clone(), radeon.clone()], Some(31.0));
    harness.get(Role::ColumnHeader, "Graphics");
    let tiles = harness.all(Role::Button);
    let of_graphics = tiles.iter().filter(|t| t.name() == Some("Graphics"));
    assert_eq!(of_graphics.count(), 1);
    harness.click(Role::Button, "Graphics");
    harness.settle();
    for text in [
        "Dedicated",
        "Built-in",
        "Intel Iris Xe Graphics",
        "AMD Radeon RX 6600M",
        "38%",
        "14%",
        "2.0 GB of 8.0 GB",
    ] {
        harness.get(Role::Label, text);
    }
    // One that sleeps is left asleep, and says so.
    let asleep = Card {
        asleep: true,
        busy: None,
        memory_used: None,
        ..radeon
    };
    let mut harness = with_cards(vec![intel, asleep], Some(1.0));
    harness.click(Role::Button, "Graphics");
    harness.settle();
    harness.get(Role::Label, "Asleep");
}

#[test]
fn a_card_whose_driver_is_silent_shows_its_memory_and_no_column() {
    let old = Card {
        memory_used: Some(GIB / 4),
        memory_total: Some(GIB),
        ..card("card0", "NVIDIA GeForce GTX 650", Place::Dedicated)
    };
    let mut harness = with_cards(vec![old], None);
    assert!(harness.find(Role::ColumnHeader, "Graphics").is_none());
    harness.click(Role::Button, "Graphics");
    harness.settle();
    harness.get(Role::Label, "256 MB of 1.0 GB");
    harness.get(Role::Label, "Its driver does not say how busy it is.");
    let harness = with_cards(Vec::new(), None);
    assert!(harness.find(Role::Button, "Graphics").is_none());
}

/// Chooses `item` in the View menu, which stays open for the next one.
fn choose(harness: &mut Harness<TaskManager>, item: &str) {
    if harness.find(Role::MenuItemCheckBox, item).is_none() {
        harness.click(Role::Button, "View");
        harness.settle();
    }
    harness.click(Role::MenuItemCheckBox, item);
    harness.settle();
}

#[test]
fn the_view_menu_changes_the_categories_and_what_a_tile_does() {
    let (mut harness, _) = window(980.0);
    assert!(harness.find(Role::Label, "1.1 GB").is_some());
    // An order is seen at once, and brings the categories back.
    harness.click(Role::ColumnHeader, "Memory");
    choose(&mut harness, "Name");
    assert_eq!(names(&harness), ["Files", "Web", "sync", "Desktop"]);
    assert_eq!(harness.app.view.order, "name");
    // The two apps' memory together, 1100 and 64 MB.
    let apps = words::size(1164 * 1024 * 1024);
    assert_eq!(
        harness
            .all(Role::Label)
            .iter()
            .filter(|l| l.name() == Some(&apps))
            .count(),
        1
    );
    choose(&mut harness, "Category totals");
    assert!(harness.app.view.totals);
    assert_eq!(
        harness
            .all(Role::Label)
            .iter()
            .filter(|l| l.name() == Some(&apps))
            .count(),
        2
    );
    choose(&mut harness, "Tiles sort the list");
    harness.press(Key::Escape);
    harness.settle();
    harness.click(Role::Button, "Network");
    assert_eq!(harness.app.sorted, Sorted::by(Column::Network));
}

#[test]
fn a_header_sorts_and_turns_round_and_never_unsorts() {
    let (mut harness, _) = window(980.0);
    for first in ["Files", "Web", "Files"] {
        harness.click(Role::ColumnHeader, "Name");
        assert_eq!(names(&harness)[0], first);
    }
}

#[test]
fn quitting_an_app_asks_its_windows_and_force_quitting_asks_the_person() {
    let (mut harness, asked) = window(980.0);
    let at = point(&harness, "Files");
    harness.click_at(at);
    harness.get(Role::Label, "Open for 2 h 10 min");
    harness.click(Role::Button, "Quit");
    let files = Target::Group("files".into());
    assert_eq!(asked.try_recv(), Ok(Ask::End(files.clone(), How::Ask)));

    harness.click(Role::Button, "Force quit");
    assert!(asked.try_recv().is_err());
    harness.settle();
    harness.key(Key::Escape);
    harness.settle();
    assert!(asked.try_recv().is_err());
    assert_eq!(harness.app.forcing, None);

    harness.click(Role::Button, "Force quit");
    harness.settle();
    harness.click(Role::Button, "Force quit");
    assert_eq!(asked.try_recv(), Ok(Ask::End(files, How::Force)));
}

#[test]
fn the_system_can_be_looked_at_and_not_ended() {
    let (mut harness, asked) = window(980.0);
    let at = point(&harness, "Desktop");
    harness.click_at(at);
    harness.get(Role::Label, "Part of Edel OS");
    assert!(harness.find(Role::Button, "Quit").is_none());
    assert!(harness.find(Role::Button, "Force quit").is_none());
    harness.key(Key::Delete);
    assert!(asked.try_recv().is_err());
}

#[test]
fn the_keyboard_does_everything() {
    let (mut harness, asked) = window(980.0);
    harness.shortcut(Shortcut::command('f'));
    harness.type_text("e");
    assert_eq!(names(&harness), ["Web", "Files", "Desktop"]);
    harness.key(Key::Down);
    // The first row is a heading, which is never what is selected.
    let web = Target::Group("web".into());
    assert_eq!(harness.app.selected, Some(web.clone()));
    harness.key(Key::Right);
    assert_eq!(names(&harness).len(), 5);
    harness.key(Key::Down);
    assert!(matches!(harness.app.selected, Some(Target::Process(_))));
    harness.key(Key::Left);
    assert_eq!(harness.app.selected, Some(web.clone()));
    assert_eq!(names(&harness).len(), 3);
    harness.key(Key::Enter);
    assert_eq!(asked.try_recv(), Ok(Ask::SwitchTo("web".into())));
    harness.key(Key::Delete);
    assert_eq!(asked.try_recv(), Ok(Ask::End(web, How::Ask)));
    // Up from the first row stays on it.
    harness.key(Key::Up);
    assert!(harness.app.selected.is_some());
}

#[test]
fn rows_stay_under_the_pointer_and_move_when_it_leaves() {
    let (mut harness, _) = window(980.0);
    harness.click(Role::ColumnHeader, "Processor");
    harness.settle();
    let at = point(&harness, "Files");
    harness.move_to(at);
    harness.frame();
    let tell = |harness: &mut Harness<TaskManager>| {
        let sampler = harness.app.sampler.as_ref().expect("the still sampler");
        sampler.tell(news(90.0));
        harness.frame();
    };
    for _ in 0..4 {
        tell(&mut harness);
    }
    assert_eq!(names(&harness)[0], "Web");
    harness.leave();
    harness.frame();
    tell(&mut harness);
    assert_eq!(names(&harness)[0], "Files");
}

#[test]
fn an_app_that_ended_is_no_longer_selected_and_a_stuck_one_says_so() {
    let (mut harness, _) = window(980.0);
    let at = point(&harness, "Files");
    harness.click_at(at);
    let sampler = harness.app.sampler.as_ref().expect("the still sampler");
    sampler.tell(News {
        stuck: vec!["files".into()],
        ..News::default()
    });
    harness.frame();
    harness.get(
        Role::Label,
        "It has not quit yet. It may be asking you something.",
    );
    let mut gone = news(0.3);
    if let Some((sample, _)) = &mut gone.sample {
        sample.groups.remove(1);
    }
    let sampler = harness.app.sampler.as_ref().expect("the still sampler");
    sampler.tell(gone);
    harness.frame();
    assert_eq!(harness.app.selected, None);
}

#[test]
fn copied_details_hold_no_command_line() {
    let (harness, _) = window(980.0);
    let text = harness.app.about(&Target::Group("web".into()));
    assert!(text.starts_with("Web: Processor 12%, Memory 1.1 GB"));
    assert!(text.contains("web (21)"));
    assert!(!text.contains("--secret"));
}

#[test]
fn a_narrow_window_shows_the_number_it_is_sorted_by() {
    let (mut harness, _) = window(380.0);
    assert!(harness.find(Role::ColumnHeader, "Memory").is_none());
    choose(&mut harness, "Memory");
    harness.get(Role::ColumnHeader, "Memory");
    assert!(harness.find(Role::ColumnHeader, "Processor").is_none());
}

#[test]
fn a_right_click_shows_what_can_be_done_with_the_row_under_it() {
    let (mut harness, asked) = window(980.0);
    harness.secondary_click(Role::Label, "Files");
    harness.settle();
    assert_eq!(harness.app.selected, Some(Target::Group("files".into())));
    for item in ["Show window", "Quit", "Force quit", "Copy details"] {
        assert!(harness.find(Role::MenuItem, item).is_some(), "{item}");
    }
    harness.click(Role::MenuItem, "Show window");
    assert_eq!(asked.try_recv(), Ok(Ask::SwitchTo("files".into())));
}

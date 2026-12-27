//! The window without a screen: found by role and name as a screen reader
//! finds things, used by pointer and keyboard, with real programs in it.

use std::time::Instant;

use cpui::accesskit::Role;
use cpui::{Key, KeyCode, Shortcut};
use cpui_test::{Harness, Setup};

use super::*;
use crate::session::{SIDE, TOP};

/// A window with this program in it, once it has printed.
fn window(script: &str) -> Harness<Window> {
    let look = Look::built_in(Vec::new());
    let theme = look.themes().0;
    let start = Start {
        dir: Some(std::env::temp_dir()),
        command: ["sh", "-c", script].map(String::from).to_vec(),
    };
    let setup = Setup::new().size(900.0, 600.0).theme(theme);
    let window = Window::new(look, Prefs::default(), start);
    let mut harness = Harness::with(setup, window);
    let first = |w: &Window| {
        w.sessions
            .values()
            .next()
            .is_some_and(|s| !s.text().is_empty())
    };
    until(&mut harness, "the program printed", first);
    harness
}

/// Draws frames until `done`, for at most ten seconds.
fn until(harness: &mut Harness<Window>, what: &str, done: impl Fn(&Window) -> bool) {
    let from = Instant::now();
    while !done(&harness.app) {
        assert!(from.elapsed() < Duration::from_secs(10), "{what}: never");
        std::thread::sleep(Duration::from_millis(10));
        harness.advance(Duration::from_millis(20));
    }
    harness.settle();
}

fn both(key: impl Into<KeyCode>) -> Shortcut {
    Shortcut::new(key).ctrl().shift()
}

fn panes(harness: &Harness<Window>) -> usize {
    harness.app.tabs[harness.app.active].tree.panes().len()
}

/// Two commands with their marks, one that worked and one that failed.
const TWO: &str = r"printf '\033]133;A\a$ \033]133;B\aone\n\033]133;C\afirst\n\033]133;D;0\a\033]133;A\a$ \033]133;B\atwo\n\033]133;C\asecond\n\033]133;D;1\a\033]133;A\a$ \033]133;B\a'; sleep 60";

#[test]
fn everything_has_a_name() {
    let mut harness = window("echo hello; sleep 60");
    for name in ["New tab", "Split right", "Split down", "Search", "Menu"] {
        harness.get(Role::Button, name);
    }
    harness.get(Role::Terminal, "Terminal");
    harness.click(Role::Button, "Menu");
    harness.settle();
    for name in ["Paste", "Split right", "Terminal settings"] {
        harness.get(Role::MenuItem, name);
    }
    harness.click(Role::MenuItem, "Terminal settings");
    harness.settle();
    for name in ["Coloured prompt", "Status line", "Copy what I select"] {
        harness.get(Role::Switch, name);
    }
    harness.click(Role::Switch, "Coloured prompt");
    harness.settle();
    assert!(!harness.app.prefs.coloured_prompt);
}

/// The status line says the folder from the start, with or without the bar,
/// until its switch in the menu is turned off.
#[test]
fn the_status_line_says_the_folder_until_it_is_turned_off() {
    let said = |harness: &Harness<Window>| {
        let app = &harness.app;
        let dir = app.session().unwrap().dir().unwrap();
        let words = folder::short(dir, app.home.as_deref());
        harness.find(Role::Label, &words).is_some()
    };
    let mut harness = window("echo hello; sleep 60");
    assert!(said(&harness));
    harness.app.prefs.coloured_prompt = false;
    harness.settle();
    assert!(said(&harness));
    harness.click(Role::Button, "Menu");
    harness.settle();
    harness.click(Role::Switch, "Status line");
    harness.settle();
    assert!(!harness.app.prefs.status_line);
    assert!(!said(&harness));
}

#[test]
fn the_tabs_show_once_there_are_two() {
    let mut harness = window("echo hello; sleep 60");
    let rows = |harness: &Harness<Window>| harness.app.session().unwrap().grid().1;
    let alone = rows(&harness);
    harness.click(Role::Button, "New tab");
    let fewer = move |w: &Window| w.session().is_some_and(|s| s.grid().1 < alone);
    until(&mut harness, "the tabs on top", fewer);
    harness.get(Role::Button, "New tab");
    harness.shortcut(both('w'));
    harness.settle();
    if harness.app.closing.is_some() {
        harness.click(Role::Button, "Close");
        harness.settle();
    }
    until(&mut harness, "one shell again", |w| w.tabs.len() == 1);
    assert_eq!(rows(&harness), alone);
}

#[test]
fn the_branch_is_the_one_of_the_tab_gone_to() {
    let top = std::env::temp_dir().join(format!("edel-tabs-{}", std::process::id()));
    std::fs::create_dir_all(top.join(".git")).unwrap();
    std::fs::write(top.join(".git/HEAD"), "ref: refs/heads/garden\n").unwrap();
    let mut harness = window(&format!("cd {}; echo hello; sleep 60", top.display()));
    let garden = |w: &Window| w.branch.as_deref() == Some("garden");
    until(&mut harness, "its branch", garden);
    let away = Start {
        dir: Some("/".into()),
        command: ["sleep", "60"].map(String::from).to_vec(),
    };
    harness.app.open_tab(&away);
    until(&mut harness, "no branch", |w| w.branch.is_none());
    harness.shortcut(Shortcut::new(Key::PageUp).ctrl());
    until(&mut harness, "its branch again", garden);
    std::fs::remove_dir_all(top).unwrap();
}

#[test]
fn what_tab_lists_is_not_the_command_before() {
    // The prompt is drawn again under the list, with no command between.
    let again = r"cat \nREADME notes\n\033]133;A\a$ \033]133;B\acat ";
    let mut harness = window(&TWO.replace(r"B\a'; sleep", &format!(r"B\a{again}'; sleep")));
    let blocks = |w: &Window| w.session().unwrap().blocks();
    until(&mut harness, "the list", |w| shown(w).contains("README"));
    let ends: Vec<i64> = blocks(&harness.app).iter().map(|b| b.last).collect();
    assert_eq!(ends, [3, 1]);
}

#[test]
fn a_command_that_failed_is_said_so_and_its_output_copied() {
    let mut harness = window(TWO);
    let two = |w: &Window| w.session().is_some_and(|s| s.blocks().len() >= 2);
    until(&mut harness, "both commands", two);
    let blocks = harness.app.session().unwrap().blocks();
    let standing: Vec<_> = (blocks.iter().rev()).map(|b| b.standing).take(2).collect();
    use crate::session::Standing::{Failed, Worked};
    assert_eq!(standing, [Worked, Failed]);
    let session = harness.app.session_mut().unwrap();
    let output = session.newest().and_then(|which| session.output(which));
    assert_eq!(output.as_deref().map(str::trim), Some("second"));
}

#[test]
fn the_keys_split_go_and_close() {
    let mut harness = window("echo hello; sleep 60");
    harness.shortcut(both('d'));
    harness.settle();
    assert_eq!(panes(&harness), 2);
    let right = harness.app.tabs[0].focus;
    harness.shortcut(Shortcut::new(Key::Left).alt().shift());
    harness.settle();
    assert_ne!(harness.app.tabs[0].focus, right);
    harness.shortcut(Shortcut::new(Key::Right).alt().shift());
    harness.settle();
    assert_eq!(harness.app.tabs[0].focus, right);
    harness.shortcut(both('t'));
    harness.settle();
    assert_eq!((harness.app.tabs.len(), harness.app.active), (2, 1));
    harness.shortcut(Shortcut::new('1').alt());
    harness.settle();
    assert_eq!(harness.app.active, 0);
    harness.shortcut(Shortcut::new(Key::Tab).ctrl());
    harness.settle();
    assert_eq!(harness.app.active, 1);
}

#[test]
fn closing_a_pane_with_a_running_program_asks_first() {
    let mut harness = window("set -m; echo hello; sleep 60; true");
    let busy = |w: &Window| w.sessions.values().any(|s| s.running().is_some());
    until(&mut harness, "the program runs", busy);
    harness.shortcut(both('d'));
    harness.shortcut(Shortcut::new(Key::Left).alt().shift());
    harness.settle();
    harness.shortcut(both('w'));
    harness.settle();
    assert_eq!(panes(&harness), 2, "nothing closes before the answer");
    harness.click(Role::Button, "Cancel");
    harness.settle();
    assert_eq!(panes(&harness), 2);
    harness.shortcut(both('w'));
    harness.settle();
    harness.click(Role::Button, "Close");
    harness.settle();
    assert_eq!(panes(&harness), 1);
}

#[test]
fn the_search_counts_what_it_finds() {
    let mut harness = window("echo roses and roses; echo tulips; sleep 60");
    harness.shortcut(both('f'));
    harness.settle();
    harness.type_text("roses");
    let found = |w: &Window| w.find.as_ref().is_some_and(|f| f.found.0 == 2);
    until(&mut harness, "two found", found);
    harness.key(Key::Escape);
    harness.settle();
    assert!(harness.app.find.is_none());
}

#[test]
fn a_larger_text_makes_fewer_columns() {
    let mut harness = window("echo hello; sleep 60");
    let before = harness.app.session().unwrap().grid();
    for _ in 0..4 {
        harness.shortcut(Shortcut::new('+').ctrl());
    }
    let fewer = move |w: &Window| w.session().is_some_and(|s| s.grid().0 < before.0);
    until(&mut harness, "fewer columns", fewer);
    harness.shortcut(Shortcut::new('0').ctrl());
    let same = move |w: &Window| w.session().is_some_and(|s| s.grid() == before);
    until(&mut harness, "the same columns again", same);
}

#[test]
fn a_shell_that_ends_closes_its_pane_and_starts_in_its_size() {
    let mut harness = window("stty size; sleep 1.2");
    let (cols, rows) = harness.app.session().unwrap().grid();
    let said = harness.app.session().unwrap().text();
    assert!(said.contains(&format!("{rows} {cols}")), "{said}");
    until(&mut harness, "the pane closed", |w| w.sessions.is_empty());
}

#[test]
fn what_is_typed_while_a_frame_is_slow_keeps_its_order() {
    let mut harness = window("printf ready; read -r a; read -r b; echo \"<$a|$b>\"; sleep 60");
    // All of it arrives before the next frame is drawn, as on a busy computer.
    let input = &mut harness.ctx.input;
    for word in ["one two", "three"] {
        for c in word.chars() {
            if c == ' ' {
                input.push_shortcut(Shortcut::new(Key::Space));
            } else {
                input.push_shortcut(Shortcut::new(c));
                input.text.push(c);
            }
        }
        input.push_shortcut(Shortcut::new(Key::Enter));
    }
    harness.frame();
    let said = |w: &Window| {
        w.sessions
            .values()
            .any(|s| s.text().contains("<one two|three>"))
    };
    until(&mut harness, "both lines in order", said);
}

/// Everything the only shell shows.
fn shown(window: &Window) -> String {
    window.sessions.values().map(Session::text).collect()
}

#[test]
fn a_dropped_folder_is_gone_to_and_files_are_pasted() {
    let folder = std::env::temp_dir();
    let mut harness = window(&TWO.replace("sleep 60", "cat"));
    let drop = |harness: &mut Harness<Window>, files: &[PathBuf]| {
        for session in harness.app.sessions.values_mut() {
            session.dropped(files);
        }
    };
    // A name that would press Enter by itself is not typed at all.
    drop(&mut harness, &[PathBuf::from("/tmp/a\nreboot")]);
    drop(&mut harness, std::slice::from_ref(&folder));
    let gone = format!("cd {}", folder.display());
    until(&mut harness, "the folder", |w| shown(w).contains(&gone));
    let files = ["/tmp/my notes", "/tmp/it's"].map(PathBuf::from);
    drop(&mut harness, &files);
    let names = r"'/tmp/my notes' '/tmp/it'\''s' ";
    until(&mut harness, "the files", |w| {
        shown(w).contains(names.trim())
    });
    assert!(!shown(&harness.app).contains("reboot"));
}

#[test]
fn the_opacity_goes_in_steps_and_stays_in_its_range() {
    let mut harness = window("echo hello; sleep 60");
    harness.click(Role::Button, "Menu");
    harness.settle();
    harness.click(Role::Button, "More see-through");
    harness.settle();
    assert_eq!(harness.app.prefs.opacity, 95);
    for _ in 0..12 {
        harness.click(Role::Button, "More see-through");
        harness.settle();
    }
    assert_eq!(harness.app.prefs.opacity, 50);
    for _ in 0..12 {
        harness.click(Role::Button, "More solid");
        harness.settle();
    }
    assert_eq!(harness.app.prefs.opacity, 100);
}

#[test]
fn many_commands_are_selected_across_and_copied_plain() {
    let bar = r"\033]133;A\a\356\202\266\357\200\207 ann \356\202\260\357\201\274 ~ \356\202\260\n❯ \033]133;B\a";
    let one = |typed: &str, said: &str, code: u8| {
        format!(r"{bar}{typed}\n\033]133;C\a{said}\n\033]133;D;{code}\a")
    };
    let all = one("one", "first", 0) + &one("two", "second", 1) + bar;
    let mut harness = window(&format!("printf '{all}'; sleep 60"));
    harness.app.prefs.copy_on_select = true;
    harness.app.dress_all();
    harness.settle();
    let area = harness.get(Role::Terminal, "Terminal").rect();
    let line = harness.app.session().unwrap().line();
    // From the first bar into the last command's output, over the marks,
    // the times and the shade under the pointer.
    let row = |row: f32| area.y + TOP + line * (row + 0.5);
    harness.press_at((area.x + SIDE + 1.0, row(0.0)));
    for step in 1..=5 {
        harness.move_to((area.x + 300.0, row(step as f32)));
    }
    let copied = harness.release_at((area.x + 300.0, row(5.0))).clipboard;
    let copied = copied.unwrap_or_default();
    assert_eq!(copied.trim_end(), "ann:~$ one\nfirst\nann:~$ two\nsecond");
}

/// The sign before a command that ended is green or red as its line is; the
/// one typed at now keeps the prompt's blue, and so does a stranger's sign.
#[test]
fn the_signs_say_how_the_commands_went() {
    let prompt = r"\033]133;A\a~ \033[1;34m❯\033[0m \033]133;B\a";
    let one =
        |typed: &str, code: u8| format!(r"{prompt}{typed}\n\033]133;C\aout\n\033]133;D;{code}\a");
    let other = r"\033]133;A\a~ \033[32m❯\033[0m \033]133;B\aa\n\033]133;C\a\033]133;D;1\a";
    let all = one("one", 0) + &one("two", 1) + other + prompt;
    let mut harness = window(&format!("printf '{all}'; sleep 60"));
    let three = |w: &Window| w.session().is_some_and(|s| s.blocks().len() == 3);
    until(&mut harness, "three commands", three);
    harness.settle();
    let session = harness.app.session().unwrap();
    let mut signs = session.signs();
    signs.sort_unstable_by_key(|sign| sign.0);
    let [good, bad] = [2, 1].map(|slot| session.palette(slot));
    assert_eq!(signs, [(0, 2, good), (2, 2, bad)]);
}

#[test]
fn the_rest_of_a_command_of_before_is_offered_and_taken() {
    let mut harness = window(r"printf '\033]133;A\a$ \033]133;B\a'; exec cat");
    let offers = |rest: &'static str| {
        move |w: &Window| w.sessions.values().all(|session| session.offers() == rest)
    };
    let session = harness.app.sessions.values_mut().next().unwrap();
    session.remember(&["ls -l", "cd ~/Projects/garden", "ls"]);
    harness.type_text("cd");
    until(&mut harness, "the rest", offers(" ~/Projects/garden"));
    // A space at the end of the line is one the person typed.
    harness.type_text(" ");
    until(&mut harness, "less of it", offers("~/Projects/garden"));
    assert!(!shown(&harness.app).contains("garden"), "only drawn");
    harness.key(Key::Right);
    let whole = |w: &Window| shown(w).contains("$ cd ~/Projects/garden");
    until(&mut harness, "the whole line", whole);
    until(&mut harness, "nothing more", offers(""));
}

#[test]
fn a_file_in_the_folder_is_offered_where_no_command_fits() {
    let file = format!("edel-offer-{}", std::process::id());
    std::fs::write(std::env::temp_dir().join(&file), "").unwrap();
    let mut harness = window(r"printf '\033]133;A\a$ \033]133;B\a'; exec cat");
    let session = harness.app.sessions.values_mut().next().unwrap();
    session.remember(&["cd edel-offer-gone"]);
    // No folder of that name is there, so the command is not offered.
    harness.type_text("cd edel-off");
    until(&mut harness, "the line", |w| shown(w).contains("edel-off"));
    assert_eq!(harness.app.session().unwrap().offers(), "");
    harness.type_text(" edel-off");
    let rest = |w: &Window| w.session().is_some_and(|s| s.offers().starts_with("er-"));
    until(&mut harness, "the rest of its name", rest);
    std::fs::remove_file(std::env::temp_dir().join(file)).unwrap();
}

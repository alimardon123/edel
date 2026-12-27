//! Pictures of the window with real shells in it, for looking at while
//! designing it: `cargo test -p edel-terminal pictures -- --ignored` writes
//! them into `out/look/`. The shells run in a home folder made for them, so
//! nothing of the person's own is in a picture.

use std::path::{Path, PathBuf};
use std::process::Command;

use cpui::accesskit::Role;
use cpui_test::{Harness, Setup};
use edel::tokens::Tokens;

use super::*;

// The mark is for ci/seams.sh: from here on, what a test runs.
#[cfg(test)]
/// The example's folder: a few files, a Git history and a script.
const MADE: &str = r#"
set -e
mkdir -p Projects/garden/photos Projects/garden/plans && cd Projects/garden
git init -q -b main
git config user.name Example && git config user.email example@example.org
for step in 'First sketch of the beds' 'Plant the roses' 'Add the spring plan'; do
    echo "$step" >>notes.md
    git add notes.md && git commit -qm "$step"
done
cat >water.sh <<'END'
#!/bin/sh
g=$(printf '\033[32m\342\234\223\033[0m') y=$(printf '\033[33m!\033[0m')
printf '%s roses      2 l\n%s tomatoes   4 l\n' "$g" "$g"
sleep 1
printf '%s lavender   skipped, rain today\n' "$y"
END
chmod +x water.sh
"#;

struct Example {
    name: &'static str,
    dark: bool,
    change: fn(&mut Tokens),
    prefs: fn(&mut Prefs),
    then: fn(&mut Harness<Window>),
}

/// Lets the shells work for a moment and draws what they said.
fn wait(harness: &mut Harness<Window>, millis: u64) {
    for _ in 0..millis.div_ceil(20) {
        std::thread::sleep(Duration::from_millis(20));
        harness.advance(Duration::from_millis(20));
    }
}

fn run(harness: &mut Harness<Window>, line: &str, millis: u64) {
    harness.type_text(line);
    harness.key(cpui::Key::Enter);
    wait(harness, millis);
}

/// Four commands, as in the sketch.
fn work(harness: &mut Harness<Window>) {
    run(harness, "ls --color=auto", 200);
    run(harness, "git log --oneline -3", 200);
    run(harness, "./water.sh --dry-run", 1300);
    run(harness, "cat rose.txt", 200);
}

/// Three panes, the search open in the first.
fn rich(harness: &mut Harness<Window>) {
    work(harness);
    harness.click(Role::Button, "Split right");
    wait(harness, 400);
    run(harness, "git status", 300);
    harness.click(Role::Button, "Split down");
    wait(harness, 400);
    run(harness, "./water.sh; sleep 9", 1300);
    harness.click_at((200.0, 500.0));
    harness.click(Role::Button, "Search");
    wait(harness, 100);
    harness.type_text("roses");
    wait(harness, 200);
}

fn picture(home: &Path, look: &Example) {
    let folder = home.join("Projects/garden");
    let tokens = Look::built_in(Vec::new()).changed(look.change);
    let themes = tokens.themes();
    let theme = if look.dark { themes.1 } else { themes.0 };
    let mut fonts = cpui_test::fonts();
    fonts.ui = vec![FontSpec::Name(tokens.tokens(false).font.clone())];
    fonts.mono = vec![FontSpec::Name(tokens.tokens(false).monospace.clone())];
    let setup = Setup::new().size(980.0, 640.0).scale(2.0);
    let mut prefs = Prefs::default();
    (look.prefs)(&mut prefs);
    let start = Start {
        dir: Some(folder),
        command: Vec::new(),
    };
    let window = Window::new(tokens, prefs, start);
    let mut harness = Harness::with(setup.theme(theme).fonts(fonts), window);
    wait(&mut harness, 500);
    (look.then)(&mut harness);
    harness.settle();
    let shot = harness.snapshot();
    let mut out = tiny_skia::Pixmap::new(shot.width, shot.height).unwrap();
    for (pixel, colour) in out.pixels_mut().iter_mut().zip(&shot.pixels) {
        let [_, r, g, b] = colour.to_be_bytes();
        *pixel = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/look");
    std::fs::create_dir_all(&folder).unwrap();
    out.save_png(folder.join(format!("terminal-{}.png", look.name)))
        .unwrap();
}

/// The home folder of the example, and this test again with it as home:
/// a shell takes its home from what started it.
fn again(home: &Path) {
    let _ = std::fs::remove_dir_all(home);
    std::fs::create_dir_all(home).unwrap();
    let prompt = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../features/terminal/etc/bash/edel-prompt.sh");
    std::fs::write(
        home.join(".bashrc"),
        format!("PS1='\\s-\\v\\$ '\n. '{}'\n", prompt.display()),
    )
    .unwrap();
    let mut made = Command::new("sh");
    made.args(["-c", MADE]).current_dir(home).env("HOME", home);
    assert!(made.status().unwrap().success());
    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["pictures", "--ignored", "--nocapture"]);
    // The fonts stay the person's, whose folders hang off their home.
    let fonts = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let fonts = fonts.or_else(|| Some(std::env::home_dir()?.join(".local/share")));
    again.envs(fonts.map(|place| ("XDG_DATA_HOME", place)));
    again.env("HOME", home).env("SHELL", "/bin/bash");
    again.env("LC_ALL", "C.UTF-8").env_remove("SSH_CONNECTION");
    let done = again.env("EDEL_LOOK_HOME", home).status().unwrap();
    let _ = std::fs::remove_dir_all(home);
    assert!(done.success());
}

#[test]
#[ignore = "draws pictures to look at"]
fn pictures() {
    let Some(home) = std::env::var_os("EDEL_LOOK_HOME").map(PathBuf::from) else {
        let name = format!("edel-terminal-look-{}", std::process::id());
        return again(&std::env::temp_dir().join(name));
    };
    let plain = Example {
        name: "light",
        dark: false,
        change: |_| {},
        prefs: |_| {},
        then: work,
    };
    let looks = [
        Example {
            name: "light-rich",
            then: rich,
            ..plain
        },
        Example {
            name: "dark-rich",
            dark: true,
            then: |harness| {
                rich(harness);
                harness.click(Role::Button, "Menu");
            },
            ..plain
        },
        Example {
            name: "dark-settings",
            dark: true,
            then: |harness| {
                work(harness);
                harness.click(Role::Button, "Menu");
                harness.click(Role::MenuItem, "Terminal settings");
            },
            ..plain
        },
        // The desktop restyled later, by its tokens alone.
        Example {
            name: "restyled",
            dark: true,
            change: |t| {
                (t.window, t.line) = (t.lock_backdrop_deep, t.glass_rim);
                (t.title_text, t.radius_window) = (t.backdrop_text, t.radius_card);
                t.radius_control = t.radius_tile;
            },
            then: rich,
            ..plain
        },
        Example {
            name: "dark",
            dark: true,
            ..plain
        },
        Example {
            name: "tabs",
            then: |harness| {
                work(harness);
                harness.click(Role::Button, "New tab");
                wait(harness, 400);
                run(harness, "cd plans", 200);
            },
            ..plain
        },
        Example {
            name: "colours",
            prefs: |prefs| prefs.colours = "tokyo-night".into(),
            ..plain
        },
        plain,
    ];
    std::thread::scope(|all| {
        for look in &looks {
            let home = &home;
            all.spawn(move || picture(home, look));
        }
    });
}

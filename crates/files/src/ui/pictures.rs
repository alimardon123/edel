//! Pictures of the window, for looking at while designing it. They need a
//! home folder with the example files in it, made by whoever looks:
//! `EDEL_LOOK_HOME=/tmp/ann HOME=/tmp/ann cargo test -p edel-files pictures
//! -- --ignored` writes them into `out/look/`.

use std::path::{Path, PathBuf};

use cpui::accesskit::Role;
use cpui_test::{Harness, Setup};

use super::*;

/// Lets the readers work for a moment and draws what they said.
pub fn wait(harness: &mut Harness<Window>, millis: u64) {
    for _ in 0..millis.div_ceil(20) {
        std::thread::sleep(Duration::from_millis(20));
        harness.advance(Duration::from_millis(20));
    }
}

struct Example {
    name: &'static str,
    folder: &'static str,
    dark: bool,
    size: (f32, f32),
    then: fn(&mut Harness<Window>),
}

fn picture(home: &Path, example: &Example) {
    // As on a machine nobody has changed: the accent's breath included.
    let look = Look::built_in(Vec::new());
    let look = look.changed(|t| *t = t.clone().with_appearance(None, None, t.scheme, None).0);
    let themes = look.themes();
    let theme = if example.dark { themes.1 } else { themes.0 };
    let mut fonts = cpui_test::fonts();
    fonts.ui = vec![FontSpec::Name(look.tokens(false).font.clone())];
    fonts.mono = vec![FontSpec::Name(look.tokens(false).monospace.clone())];
    let setup = Setup::new().size(example.size.0, example.size.1).scale(2.0);
    let window = Window::new(look, vec![home.join(example.folder)]);
    let mut harness = Harness::with(setup.theme(theme).fonts(fonts), window);
    wait(&mut harness, 600);
    (example.then)(&mut harness);
    wait(&mut harness, 600);
    let shot = harness.snapshot();
    let mut out = tiny_skia::Pixmap::new(shot.width, shot.height).unwrap();
    for (pixel, colour) in out.pixels_mut().iter_mut().zip(&shot.pixels) {
        let [_, r, g, b] = colour.to_be_bytes();
        *pixel = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/look");
    std::fs::create_dir_all(&folder).unwrap();
    out.save_png(folder.join(format!("files-{}.png", example.name)))
        .unwrap();
}

#[test]
#[ignore = "draws pictures to look at"]
fn pictures() {
    let home =
        PathBuf::from(std::env::var_os("EDEL_LOOK_HOME").expect("a home with example files"));
    let usual = (983.0, 634.0);
    let choose: fn(&mut Harness<Window>) = |harness| {
        harness.click(Role::ListBoxOption, "Invoices");
    };
    for example in [
        Example {
            name: "documents",
            folder: "Documents",
            dark: false,
            size: usual,
            then: choose,
        },
        Example {
            name: "documents-dark",
            folder: "Documents",
            dark: true,
            size: usual,
            then: choose,
        },
        Example {
            name: "preview",
            folder: "Pictures",
            dark: false,
            size: (1180.0, 720.0),
            then: |harness| {
                harness.click(Role::ListBoxOption, "Lighthouse.jpg");
                harness.key(Key::Space);
            },
        },
        Example {
            name: "list-dark",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::ListBoxOption, "Shopping.txt");
                harness.click(Role::Button, "List");
            },
        },
        Example {
            name: "small",
            folder: "Pictures",
            dark: false,
            size: (390.0, 700.0),
            then: |_| {},
        },
        Example {
            name: "question",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base();
                // The same name with another picture in it, in a folder of its own.
                let (new, old) = (
                    at.join("Lighthouse.jpg"),
                    at.join("Question/Lighthouse.jpg"),
                );
                let other = std::fs::read_dir(&at)
                    .unwrap()
                    .flatten()
                    .map(|one| one.path());
                let other = other
                    .into_iter()
                    .find(|one| one.extension().is_some_and(|e| e == "jpg") && *one != new);
                std::fs::create_dir_all(at.join("Question")).unwrap();
                std::fs::copy(other.unwrap(), &old).unwrap();
                let what = vec![new, at.join("Question")];
                harness.app.start(crate::jobs::Job::Copy {
                    what,
                    to: at.join("Question"),
                });
            },
        },
        Example {
            name: "copying",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base();
                let big = std::env::temp_dir().join("Holiday film.mp4");
                // From a run before; a taken name would ask.
                let _ = std::fs::remove_file("/dev/shm/Holiday film.mp4");
                std::fs::write(&big, vec![1; 900 << 20]).unwrap();
                harness.app.start(crate::jobs::Job::Copy {
                    what: vec![big],
                    to: "/dev/shm".into(),
                });
                while harness.app.doing.as_ref().unwrap().all[0].far().0 < 400 << 20 {}
                harness.app.doing.as_ref().unwrap().all[0].pause();
                harness
                    .app
                    .start(crate::jobs::Job::NewFolder(at.join("New folder")));
            },
        },
        Example {
            name: "trashed",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::ListBoxOption, "New folder");
                harness.key(Key::Delete);
            },
        },
        Example {
            name: "menu",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                harness.secondary_click(Role::ListBoxOption, "Shopping.txt");
            },
        },
    ] {
        picture(&home, &example);
    }
}

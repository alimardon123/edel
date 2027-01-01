//! Pictures of the window, for looking at while designing it. They need a
//! home folder with the example files in it, made by whoever looks:
//! `EDEL_LOOK_HOME=/tmp/ann HOME=/tmp/ann cargo test -p edel-files pictures
//! -- --ignored` writes them into `out/look/`.

use std::path::{Path, PathBuf};

use cpui::accesskit::Role;
use cpui_test::{Harness, Setup};

use super::*;
use crate::clouds::{Cloud, Clouds};
use crate::servers::Servers;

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
    let window = Window::new(look, vec![First::Folder(home.join(example.folder))]);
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
    crate::disk::HOLD.store(false, std::sync::atomic::Ordering::Relaxed);
}

/// Tags on some of the files.
fn tagged(harness: &mut Harness<Window>) {
    let at = harness.app.tab().unwrap().at.base();
    for (name, tag) in [
        ("Invoices", Tag::Red),
        ("Shopping.txt", Tag::Green),
        ("Shopping.txt", Tag::Yellow),
        ("Song idea.flac", Tag::Green),
        ("Budget.ods", Tag::Blue),
    ] {
        crate::tags::put(&at.join(name), tag, true).unwrap();
    }
    harness.app.kept.use_tags();
    harness.key(Key::F5);
    wait(harness, 200);
}

/// The home page with two disks and two servers.
fn at_home(harness: &mut Harness<Window>) {
    let at = harness.app.tab().unwrap().at.base();
    harness.app.side.pin(&at.join("Invoices"), true);
    harness.app.disks = Some(crate::disks::Disks::made_up(&[
        ("Holiday photos", Some(&at.join("Invoices")), false),
        ("Private", None, true),
    ]));
    harness.app.servers = Some(Servers::made_up(&[
        ("smb://ann@nas/Family", Some(&at.join("Holiday 2026"))),
        ("sftp://ann@box/srv/Films", None),
    ]));
    harness.app.go(Go::Here(Where::Home));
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
            name: "home",
            folder: "Documents",
            dark: false,
            size: usual,
            then: at_home,
        },
        Example {
            name: "home-parts",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                at_home(harness);
                wait(harness, 400);
                harness.click(Role::Button, "Menu");
            },
        },
        Example {
            name: "home-dark",
            folder: "Documents",
            dark: true,
            size: usual,
            then: at_home,
        },
        Example {
            name: "home-small",
            folder: "Documents",
            dark: false,
            size: (390.0, 760.0),
            then: at_home,
        },
        Example {
            name: "home-small-dark",
            folder: "Documents",
            dark: true,
            size: (390.0, 760.0),
            then: at_home,
        },
        Example {
            name: "phone",
            folder: "Pictures",
            dark: true,
            size: (390.0, 760.0),
            then: |harness| {
                harness.shortcut(cpui::Shortcut::new('a').ctrl());
            },
        },
        Example {
            name: "phone-search",
            folder: "Documents",
            dark: false,
            size: (390.0, 760.0),
            then: |harness| {
                at_home(harness);
                wait(harness, 400);
                harness.click(Role::Button, "Search");
                wait(harness, 200);
            },
        },
        Example {
            name: "phone-light",
            folder: "Documents",
            dark: false,
            size: (390.0, 760.0),
            then: |_| {},
        },
        Example {
            name: "home-wide",
            folder: "Documents",
            dark: false,
            size: (1500.0, 820.0),
            then: at_home,
        },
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
            size: (390.0, 760.0),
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
            then: |harness| copies(harness, 1),
        },
        Example {
            name: "copying-paused",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                copies(harness, 1);
                std::thread::sleep(std::time::Duration::from_millis(500));
                wait(harness, 100);
                harness.click(Role::Button, "Pause");
                assert!(harness.app.doing.as_ref().unwrap().all[0].paused());
                wait(harness, 300);
            },
        },
        Example {
            name: "copies",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| copies(harness, 3),
        },
        Example {
            name: "copies-dark",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                copies(harness, 3);
                wait(harness, 100);
                harness.click(Role::Button, "Pause");
                assert!(harness.app.doing.as_ref().unwrap().all[0].paused());
            },
        },
        Example {
            name: "disks",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base();
                harness.app.disks = Some(crate::disks::Disks::made_up(&[
                    ("Holiday photos", Some(&at.join("Invoices")), false),
                    ("16.0 GB disk", None, false),
                    ("Private", None, true),
                ]));
            },
        },
        Example {
            name: "disks-locked",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base();
                harness.app.disks = Some(crate::disks::Disks::made_up(&[
                    ("Holiday photos", Some(&at.join("Invoices")), false),
                    ("16.0 GB disk", None, false),
                    ("Private", None, true),
                ]));
                wait(harness, 100);
                harness.click(Role::Link, "Private");
                wait(harness, 100);
                harness.type_text("a password");
            },
        },
        Example {
            name: "server",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.servers = Some(Servers::made_up(&[
                    ("smb://ann@nas/Family", Some(&at)),
                    ("sftp://ann@box/srv/Films", None),
                ]));
                harness.app.new_server();
                wait(harness, 100);
                harness.type_text("nas");
            },
        },
        Example {
            name: "clouds",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.clouds = Some(some_clouds(&at));
                harness.app.go(Go::Here(Where::Folder(at)));
                wait(harness, 200);
                harness.click(Role::Button, "Add a cloud");
            },
        },
        Example {
            name: "clouds-key",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.clouds = Some(some_clouds(&at));
                harness.app.go(Go::Here(Where::Folder(at)));
                wait(harness, 200);
                harness.click(Role::Button, "Add a cloud");
                wait(harness, 200);
                harness.click(Role::Button, "Google Drive");
            },
        },
        Example {
            name: "clouds-open",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.clouds = Some(some_clouds(&at));
                harness.app.go(Go::Here(Where::Folder(at)));
            },
        },
        Example {
            name: "server-wrong",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.servers = Some(Servers::made_up(&[
                    ("smb://ann@nas/Family", Some(&at)),
                    ("sftp://ann@box/srv/Films", None),
                ]));
                harness.app.made_up_joining("sftp://ann@box/srv", None);
            },
        },
        Example {
            name: "server-new",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                harness.app.servers = Some(Servers::made_up(&[
                    ("smb://ann@nas/Family", Some(&at)),
                    ("sftp://ann@box/srv/Films", None),
                ]));
                let mark = "SHA256:2ZQmc7pVf0sKkzq1bUuY8hYwJ5xT3nRr9eLdGaBoWiE";
                harness
                    .app
                    .made_up_joining("sftp://ann@box/srv", Some(mark));
            },
        },
        Example {
            name: "with",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::ListBoxOption, "Shopping.txt");
                harness.app.change(&Do::OpenWith);
                wait(harness, 500);
            },
        },
        Example {
            name: "details",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::ListBoxOption, "Shopping.txt");
                harness.app.change(&Do::Details);
                wait(harness, 500);
            },
        },
        Example {
            name: "details-dark",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| {
                harness.app.change(&Do::Details);
                wait(harness, 500);
            },
        },
        Example {
            name: "names",
            folder: "Pictures",
            dark: false,
            size: usual,
            then: |harness| names(harness, "Beach"),
        },
        Example {
            name: "names-dark",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| names(harness, "a/b"),
        },
        Example {
            name: "trashed",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base();
                harness
                    .app
                    .start(crate::jobs::Job::NewFolder(at.join("New folder")));
                wait(harness, 600);
                harness.key(Key::Escape);
                wait(harness, 100);
                harness.click(Role::ListBoxOption, "New folder");
                harness.key(Key::Delete);
            },
        },
        Example {
            name: "pin",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let folder = harness.app.tab().unwrap().path(0);
                harness.app.side.pin(&folder, true);
                let name = folder.file_name().unwrap().to_string_lossy().into_owned();
                harness.secondary_click(Role::ListBoxOption, &name);
            },
        },
        Example {
            name: "halves",
            folder: "Pictures",
            dark: false,
            size: (1240.0, 780.0),
            then: halves,
        },
        Example {
            name: "halves-dark",
            folder: "Pictures",
            dark: true,
            size: (1240.0, 780.0),
            then: halves,
        },
        Example {
            name: "halves-usual",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.key(Key::F3);
                wait(harness, 200);
                harness.click(Role::Button, "List");
            },
        },
        Example {
            name: "many-list",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "List");
            },
        },
        Example {
            name: "many-list-dark-big",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "List");
                harness.app.show_as(|shown| shown.zoom(2));
            },
        },
        Example {
            name: "many-list-small",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "List");
                harness.app.show_as(|shown| shown.zoom(-1));
            },
        },
        Example {
            name: "many-compact",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Compact");
            },
        },
        Example {
            name: "many-compact-dark",
            folder: "Work",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Compact");
            },
        },
        Example {
            name: "search",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Search");
                wait(harness, 100);
                harness.type_text("report");
            },
        },
        Example {
            name: "tags",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                tagged(harness);
                harness.secondary_click(Role::ListBoxOption, "Shopping.txt");
            },
        },
        Example {
            name: "tags-found-dark",
            folder: "Documents",
            dark: true,
            size: usual,
            then: |harness| {
                tagged(harness);
                harness.click(Role::Button, "Search");
                wait(harness, 100);
                harness.type_text("o");
                harness.click(Role::Button, "Any tag");
                wait(harness, 200);
                harness.click(Role::MenuItemCheckBox, "Green");
                wait(harness, 200);
                harness.key(Key::Escape);
                harness.click(Role::Button, "Keep this search in the side list");
            },
        },
        Example {
            name: "weights-dark",
            folder: "",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "List");
                harness.app.show_as(|shown| {
                    (shown.weigh, shown.sort, shown.down) = (true, By::Size, true);
                });
            },
        },
        Example {
            name: "search-narrow",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Search");
                wait(harness, 100);
                harness.type_text("li");
                harness.click(Role::Button, "Any kind");
                wait(harness, 200);
                harness.click(Role::MenuItemCheckBox, "Pictures");
            },
        },
        Example {
            name: "search-kinds",
            folder: "Work",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Search");
                wait(harness, 100);
                harness.type_text("invoice");
                wait(harness, 100);
                harness.click(Role::Button, "Any date");
            },
        },
        Example {
            name: "search-thin",
            folder: "Work",
            dark: false,
            size: (390.0, 760.0),
            then: |harness| {
                harness.click(Role::Button, "Search");
                wait(harness, 100);
                harness.type_text("report");
            },
        },
        Example {
            name: "search-empty",
            folder: "Work",
            dark: true,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Search");
            },
        },
        Example {
            name: "called",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let at = harness.app.tab().unwrap().at.base().join("Invoices");
                let mut servers = Servers::made_up(&[
                    ("smb://ann@nas/Family", Some(&at)),
                    ("sftp://ann@box/srv/Films", None),
                ]);
                servers.all[0].called = "Family photos".into();
                harness.app.servers = Some(servers);
                wait(harness, 100);
                harness.secondary_click(Role::Link, "Films on box");
                wait(harness, 200);
                harness.click(Role::MenuItem, "Rename");
                wait(harness, 200);
                harness.type_text("Film night");
            },
        },
        Example {
            name: "menu-light",
            folder: "Documents",
            dark: false,
            size: usual,
            then: |harness| {
                let desktop = std::env::temp_dir()
                    .join(format!("edel-files-data-{}", std::process::id()))
                    .join("Desktop");
                std::fs::create_dir_all(desktop).unwrap();
                harness.secondary_click(Role::ListBoxOption, "Invoices");
            },
        },
        Example {
            name: "columns-dark",
            folder: "",
            dark: true,
            size: (1000.0, 640.0),
            then: |harness| {
                harness.click(Role::Button, "Columns");
                wait(harness, 200);
                harness.click(Role::ListBoxOption, "Pictures");
                wait(harness, 400);
                harness.click(Role::ListBoxOption, "Harbour.jpg");
                harness.app.preview = true;
            },
        },
        Example {
            name: "columns",
            folder: "",
            dark: false,
            size: usual,
            then: |harness| {
                harness.click(Role::Button, "Columns");
                wait(harness, 200);
                harness.click(Role::ListBoxOption, "Pictures");
                wait(harness, 400);
                harness.click(Role::ListBoxOption, "Harbour.jpg");
            },
        },
        Example {
            name: "twice-dark",
            folder: "",
            dark: true,
            size: usual,
            then: |harness| {
                let home = harness.app.tab().unwrap().at.base();
                let copies = [
                    ("Pictures/Lighthouse.jpg", "Documents/Lighthouse.jpg"),
                    (
                        "Pictures/Harbour.jpg",
                        "Pictures/Summer 2026/Harbour (2).jpg",
                    ),
                    ("Pictures/Harbour.jpg", "Downloads/Harbour.jpg"),
                ];
                for (from, to) in copies {
                    std::fs::copy(home.join(from), home.join(to)).unwrap();
                }
                harness.click(Role::Button, "Menu");
                wait(harness, 100);
                harness.click(Role::MenuItem, "Find files that are there twice");
                wait(harness, 500);
                harness.click(Role::Button, "Choose all but one of each");
                wait(harness, 400);
                for (_, to) in copies {
                    std::fs::remove_file(home.join(to)).unwrap();
                }
            },
        },
        Example {
            name: "actions",
            folder: "Pictures",
            dark: false,
            size: usual,
            then: |harness| {
                let home = harness.app.tab().unwrap().at.base();
                let share = home.parent().unwrap().join(".local/share/nemo");
                std::fs::create_dir_all(share.join("actions")).unwrap();
                for (name, fits) in [
                    ("Send to my phone", "any"),
                    ("Set as wallpaper", "jpg"),
                    ("Scan for viruses", "any"),
                    ("Play as a film", "mp4"),
                ] {
                    let text = format!(
                        "[Nemo Action]\nName={name}\nExec=true %F\nSelection=s\nExtensions={fits};"
                    );
                    let file = format!("actions/{name}.nemo_action");
                    std::fs::write(share.join(file), text).unwrap();
                }
                harness.secondary_click(Role::ListBoxOption, "Harbour.jpg");
                std::fs::remove_dir_all(share).unwrap();
                wait(harness, 200);
                harness.click(Role::MenuItem, "Actions");
            },
        },
        Example {
            name: "photo-menu",
            folder: "Pictures",
            dark: true,
            size: usual,
            then: |harness| {
                harness.secondary_click(Role::ListBoxOption, "Harbour.jpg");
                wait(harness, 200);
                harness.click(Role::MenuItem, "Turn or make smaller");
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
        // EDEL_ONLY=names draws those whose name begins so.
        let only = std::env::var("EDEL_ONLY").unwrap_or_default();
        if example.name.starts_with(&only) {
            picture(&home, &example);
        }
    }
}

fn halves(harness: &mut Harness<Window>) {
    harness.key(Key::F3);
    wait(harness, 200);
    let docs = harness.app.tab().unwrap().at.base();
    let docs = docs.parent().unwrap().join("Documents");
    harness.app.go(Go::Here(Where::Folder(docs)));
    harness.key(Key::F6);
    wait(harness, 300);
    for name in ["Bridge.jpg", "Harbour.jpg"] {
        harness.hold_command(name != "Bridge.jpg");
        harness.click(Role::ListBoxOption, name);
    }
    harness.hold_command(false);
}

/// So many copies, the first in its middle; the panel open for several.
fn copies(harness: &mut Harness<Window>, many: usize) {
    use crate::disk::HOLD;
    use crate::jobs::Job;
    use std::sync::atomic::Ordering::Relaxed;
    let (from, to) = (
        std::env::temp_dir().join("edel-copies"),
        "/dev/shm/edel-copies",
    );
    let to = PathBuf::from(to);
    for at in [&from, &to] {
        let _ = std::fs::remove_dir_all(at);
    }
    for name in ["Videos", "Backup", "Photos"] {
        std::fs::create_dir_all(to.join(name)).unwrap();
    }
    std::fs::create_dir_all(&from).unwrap();
    let film = from.join("Holiday film.mp4");
    std::fs::write(&film, vec![1; 900 << 20]).unwrap();
    let photos = (1..=24).map(|n| from.join(format!("{n}.jpg")));
    let photos: Vec<_> = photos.collect();
    for photo in &photos {
        std::fs::write(photo, "photo").unwrap();
    }
    let (letters, backup) = (from.join("Letters"), to.join("Backup"));
    std::fs::create_dir_all(&letters).unwrap();
    let jobs = [
        Job::Copy {
            what: vec![film],
            to: to.join("Videos"),
        },
        Job::Copy {
            what: photos,
            to: to.join("Photos"),
        },
        Job::Move {
            what: vec![letters],
            to: backup,
        },
    ];
    for job in jobs.iter().cycle().take(many).cloned() {
        harness.app.start(job);
    }
    while harness.app.doing.as_ref().unwrap().all[0].far().0 < 400 << 20 {}
    HOLD.store(true, Relaxed);
    if many > 1 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        wait(harness, 100);
        let line = harness.all(Role::Button).into_iter();
        let mut names = line.filter_map(|one| one.name().map(|name| name.to_string()));
        let line = names.find(|name| name.contains('%')).unwrap();
        harness.click(Role::Button, &line);
    }
}

/// All files of the folder with one name and a number.
fn names(harness: &mut Harness<Window>, name: &str) {
    let tab = &mut harness.app.tabs[0];
    tab.chosen = tab.shown.iter().copied().collect();
    harness.app.change(&Do::Rename);
    wait(harness, 200);
    harness.click(Role::RadioButton, "Name and number");
    wait(harness, 100);
    harness.type_text(name);
}

fn some_clouds(at: &Path) -> Clouds {
    let one = |name: &str, at: Option<&Path>, waiting| Cloud {
        name: name.into(),
        at: at.map(Path::to_owned),
        waiting,
    };
    Clouds::made_up(vec![
        one("Google Drive", Some(at), 3),
        one("OneDrive", None, 0),
    ])
}

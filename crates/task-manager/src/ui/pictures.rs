//! Pictures of the window with made-up numbers, for looking at while
//! designing it, as no machine that builds it has two graphics cards:
//! `cargo test -p edel-task-manager pictures -- --ignored` writes them into
//! `out/look/`. The numbers are an example's, never a measurement.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cpui_test::{Harness, Setup};

use edel::tokens::Tokens;

use super::tiles::KEPT;
use super::*;
use crate::model::{Card, Disk, Identity, Link, Place, ProcessId};
use crate::sampler::News;

const MIB: u64 = 1 << 20;

/// An app of the example: key, name, colour of its icon, how many
/// processes, and its use.
type Example = (&'static str, &'static str, &'static str, usize, [f32; 5]);

// The mark is for ci/one-place.sh: from here on, a test's own colours.
#[cfg(test)]
/// Processor, memory in MiB, disk, network in KB/s, graphics.
const APPS: [Example; 5] = [
    (
        "web",
        "Firefox",
        "#e8731f",
        14,
        [12.4, 1126.0, 900.0, 8100.0, 9.0],
    ),
    (
        "game",
        "Steam",
        "#1f3b66",
        6,
        [6.1, 412.0, 200.0, 300.0, 38.0],
    ),
    (
        "files",
        "Portfolio",
        "#7a4fd6",
        1,
        [0.3, 64.0, 0.0, 0.0, 0.0],
    ),
    (
        "terminal",
        "Terminal",
        "#2b2f36",
        1,
        [0.1, 18.0, 0.0, 0.0, 0.0],
    ),
    (
        "writer",
        "Text Editor",
        "#2c8f5a",
        1,
        [0.1, 41.0, 0.0, 0.0, 0.0],
    ),
];
const BACKGROUND: [Example; 3] = [
    ("store", "Bazaar", "#0f7f86", 1, [0.2, 88.0, 0.0, 0.0, 0.0]),
    ("sync", "syncthing", "", 2, [0.4, 52.0, 30.0, 12.0, 0.0]),
    ("python3", "python3", "", 1, [0.0, 9.0, 0.0, 0.0, 0.0]),
];
const SYSTEM: [Example; 5] = [
    (
        "system:desktop",
        "Desktop",
        "",
        1,
        [3.9, 61.0, 0.0, 0.0, 4.2],
    ),
    ("system:sound", "Sound", "", 3, [0.8, 21.0, 0.0, 0.0, 0.0]),
    (
        "system:typing",
        "Input method",
        "",
        2,
        [0.0, 26.0, 0.0, 0.0, 0.0],
    ),
    (
        "system:services",
        "Services",
        "",
        9,
        [0.1, 34.0, 0.0, 0.0, 0.0],
    ),
    (
        "system:others",
        "Other people",
        "",
        2,
        [0.0, 12.0, 0.0, 0.0, 0.0],
    ),
];

fn groups(graphics: bool) -> Vec<Group> {
    let one = |(section, example): (Section, &Example)| {
        let (key, name, ink, count, [processor, mib, disk, network, card]) = *example;
        let usage = Usage {
            processor,
            memory: mib as u64 * MIB,
            disk: Some(disk as u64 * 1000),
            received: network as u64 * 1000,
            graphics: graphics.then_some(card),
            ..Usage::default()
        };
        let process = |n: usize| Process {
            id: ProcessId {
                pid: key.len() as i32 * 1000 + n as i32,
                started: 100 * TICKS,
            },
            parent: 1,
            identity: Arc::new(Identity::default()),
            threads: 1,
            usage: Usage::default(),
        };
        Group {
            key: key.into(),
            name: name.into(),
            note: match key {
                "system:desktop" => "Windows, panel and menus".into(),
                _ => String::new(),
            },
            icon: (!ink.is_empty()).then(|| key.to_string()),
            section,
            usage,
            processes: (0..count).map(process).collect(),
        }
    };
    let apps = APPS.iter().map(|e| (Section::Apps, e));
    let background = BACKGROUND.iter().map(|e| (Section::Background, e));
    let system = SYSTEM.iter().map(|e| (Section::System, e));
    apps.chain(background).chain(system).map(one).collect()
}

/// The computer at reading `n`, its lines moving as real ones do.
fn machine(n: usize, cards: &[Card]) -> Machine {
    let x = n as f32;
    let wave = |a: f32, b: f32| (x * a).sin() * 0.5 + (x * b + 1.0).sin() * 0.5;
    let rise = (x / KEPT as f32).powf(0.7);
    let read = (1_200_000.0 * (0.5 + wave(0.9, 2.3).abs())) as u64;
    let received = (8_400_000.0 * (rise * (0.93 + 0.07 * wave(1.1, 0.4)))) as u64;
    let mut cards = cards.to_vec();
    for (i, card) in cards.iter_mut().enumerate() {
        let shift = 1.0 + 0.35 * wave(0.7 + i as f32 * 0.2, 1.9);
        card.busy = card.busy.map(|b| b * shift);
        card.memory_used = card
            .memory_used
            .map(|m| (m as f32 * (0.8 + 0.2 * rise)) as u64);
    }
    Machine {
        processor: 31.0 + 9.0 * wave(0.8, 1.7),
        cores: vec![34.0, 22.0, 41.0, 27.0],
        temperature: Some(54.0),
        speed: Some(3100),
        memory_used: ((2.6 + 0.05 * wave(0.2, 0.5)) * 1024.0) as u64 * MIB,
        memory_total: 3891 * MIB,
        read,
        written: 60_000,
        disk_busy: 3.0,
        disks: vec![Disk {
            name: "Lexar SSD NS100".into(),
            read,
            written: 60_000,
            busy: 3.0,
            ..Disk::default()
        }],
        links: vec![Link {
            name: "eth0".into(),
            received,
            sent: 210_000,
            ..Link::default()
        }],
        cards,
        received,
        sent: 210_000,
        received_total: 1_900_000_000,
        sent_total: 41_000_000,
        uptime: 100 + 7800,
        ..Machine::default()
    }
}

fn card(name: &str, place: Place) -> Card {
    Card {
        id: name.into(),
        name: name.into(),
        place,
        ..Card::default()
    }
}

/// The icons of the example's apps: a square of each one's colour with a
/// light mark, as no maker's own picture belongs in this repository. A folder
/// named by `EDEL_LOOK_ICONS` holds the real ones, by the example's keys.
fn icons() -> PathBuf {
    let root = std::env::temp_dir().join(format!("edel-tm-icons-{}", std::process::id()));
    let folder = root.join("icons/hicolor/scalable/apps");
    std::fs::create_dir_all(&folder).unwrap();
    let real = std::env::var_os("EDEL_LOOK_ICONS").map(PathBuf::from);
    for (key, _, ink, ..) in APPS.iter().chain(&BACKGROUND).filter(|e| !e.2.is_empty()) {
        let own = |end: &&str| {
            real.as_ref()?
                .join(format!("{key}.{end}"))
                .canonicalize()
                .ok()
        };
        if let Some((end, file)) = ["svg", "png"].iter().find_map(|e| Some((e, own(e)?))) {
            let size = if *end == "svg" { "scalable" } else { "128x128" };
            let folder = root.join(format!("icons/hicolor/{size}/apps"));
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::copy(file, folder.join(format!("{key}.{end}"))).unwrap();
            continue;
        }
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 20 20\"><rect width=\"20\" height=\"20\" rx=\"6\" fill=\"{ink}\"/><circle cx=\"10\" cy=\"10\" r=\"4.2\" fill=\"none\" stroke=\"#fff\" stroke-width=\"1.8\"/></svg>"
        );
        std::fs::write(folder.join(format!("{key}.svg")), svg).unwrap();
    }
    root
}

/// One picture: its name, its size, the cards, whether it is dark, and the
/// tile that is open.
fn picture(name: &str, size: (f32, f32), cards: &[Card], dark: bool, open: Option<&str>) {
    picture_in(name, size, cards, (dark, |_| {}), open);
}

/// The same with the design tokens changed.
fn picture_in(
    name: &str,
    size: (f32, f32),
    cards: &[Card],
    (dark, change): (bool, fn(&mut Tokens)),
    open: Option<&str>,
) {
    let icons = icons();
    let look = Look::built_in(vec![icons.clone()]).changed(change);
    let themes = look.themes();
    let theme = if dark { themes.1 } else { themes.0 };
    // The interface's own font where the machine has it, as the app asks for
    // it: the toolkit's test font has two weights alone.
    let mut fonts = cpui_test::fonts();
    fonts.ui = vec![FontSpec::Name(look.tokens(false).font.clone())];
    let setup = (Setup::new().size(size.0, size.1).scale(2.0)).theme(theme);
    let setup = setup.fonts(fonts);
    let view = View {
        totals: name.contains("-totals"),
        ..View::default()
    };
    let (sampler, _asked) = Sampler::still(News::default());
    let window = TaskManager::new("test", look, view, Some(sampler));
    let mut harness = Harness::with(setup, window);
    for n in 0..KEPT {
        let sample = Sample {
            machine: machine(n, cards),
            groups: groups(cards.iter().any(|c| c.busy.is_some())),
        };
        let mut teller = crate::story::Teller::default();
        let story = teller.tell(&sample);
        let news = News {
            sample: Some((sample, story)),
            ..News::default()
        };
        harness.app.sampler.as_ref().unwrap().tell(news);
        harness.frame();
    }
    if name.contains("-sorted") {
        harness.click(Role::ColumnHeader, "Processor");
    }
    if let Some(open) = open {
        harness.click(Role::Button, open);
    }
    harness.click(Role::Label, "Firefox");
    harness.leave();
    if name.contains("-menu") {
        harness.click(Role::Button, "View");
    }
    harness.settle();
    let shot = harness.snapshot();
    let mut out = tiny_skia::Pixmap::new(shot.width, shot.height).unwrap();
    for (pixel, colour) in out.pixels_mut().iter_mut().zip(&shot.pixels) {
        let [_, r, g, b] = colour.to_be_bytes();
        *pixel = tiny_skia::PremultipliedColorU8::from_rgba(r, g, b, 255).unwrap();
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../out/look");
    std::fs::create_dir_all(&folder).unwrap();
    out.save_png(folder.join(format!("tm-{name}.png"))).unwrap();
    let _ = std::fs::remove_dir_all(icons);
}

#[test]
#[ignore = "draws pictures to look at"]
fn pictures() {
    let old = Card {
        memory_used: Some(312 * MIB),
        memory_total: Some(1024 * MIB),
        temperature: Some(47.0),
        ..card("NVIDIA GeForce GTX 650", Place::Dedicated)
    };
    let iris = Card {
        busy: Some(12.0),
        ..card("Intel Iris Xe Graphics", Place::BuiltIn)
    };
    let radeon = Card {
        busy: Some(38.0),
        memory_used: Some(1740 * MIB),
        memory_total: Some(8192 * MIB),
        temperature: Some(61.0),
        ..card("AMD Radeon RX 6600M", Place::Dedicated)
    };
    let asleep = Card {
        asleep: true,
        busy: None,
        memory_used: None,
        temperature: None,
        ..radeon.clone()
    };
    let one = std::slice::from_ref(&old);
    let both = [iris.clone(), radeon];
    let resting = [iris, asleep];
    let usual = (980.0, 680.0);
    let full = (1366.0, 700.0);
    let graphics = Some("Graphics");
    picture("one-light", usual, one, false, None);
    picture("two-light", usual, &both, false, None);
    picture("two-dark", usual, &both, true, None);
    picture("one-light-graphics", usual, one, false, graphics);
    picture("two-light-graphics", usual, &both, false, graphics);
    picture("two-dark-graphics", usual, &both, true, graphics);
    picture("two-asleep-graphics", usual, &resting, false, graphics);
    picture("two-light-network", usual, &both, false, Some("Network"));
    picture("two-light-sorted", usual, &both, false, None);
    picture("two-dark-sorted", usual, &both, true, None);
    picture("two-light-menu", usual, &both, false, None);
    picture("two-dark-menu-totals", usual, &both, true, None);
    picture("two-light-full", full, &both, false, None);
    picture("two-narrow", (360.0, 640.0), &both, false, None);
    // The desktop restyled after the lock screen, and larger text: the
    // tokens alone change, never this app.
    let restyled = |t: &mut Tokens| {
        (t.window, t.card, t.line) = (t.lock_backdrop_deep, t.glass, t.glass_rim);
        (t.title_text, t.radius_window) = (t.backdrop_text, t.radius_card);
        t.radius_control = t.radius_tile;
    };
    picture_in("restyled", usual, &both, (true, restyled), graphics);
    let larger = |t: &mut Tokens| t.text_size = 20;
    picture_in("larger-text", full, &both, (false, larger), graphics);
}

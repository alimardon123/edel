//! Every job on throwaway files, on the disks of `EDEL_TEST_DISKS` (folders
//! with a `:` between them) or on the temporary folder and the memory disk.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt, symlink};

use super::*;

/// A folder of a test on one disk, gone with it.
struct Place(PathBuf);

impl Place {
    fn new(on: &Path, name: &str) -> Place {
        let at = on.join(format!("edel-files-job-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&at);
        fs::create_dir_all(&at).unwrap();
        Place(at)
    }

    fn file(&self, name: &str, text: &str) -> PathBuf {
        let at = self.0.join(name);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(&at, text).unwrap();
        at
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn disks() -> Vec<PathBuf> {
    match std::env::var("EDEL_TEST_DISKS") {
        Ok(all) => all.split(':').map(PathBuf::from).collect(),
        Err(_) => vec![std::env::temp_dir(), "/dev/shm".into()]
            .into_iter()
            .filter(|at: &PathBuf| at.is_dir())
            .collect(),
    }
}

/// Every pair of disks, each with itself too.
fn pairs(name: &str, test: impl Fn(&Place, &Place)) {
    let disks = disks();
    for (a, from) in disks.iter().enumerate() {
        for (b, to) in disks.iter().enumerate() {
            eprintln!("{name}: {} to {}", from.display(), to.display());
            test(
                &Place::new(from, &format!("{name}-{a}{b}-a")),
                &Place::new(to, &format!("{name}-{a}{b}-b")),
            );
        }
    }
}

/// All in a folder: each path, with a file's text or a link's target.
fn tree(at: &Path) -> BTreeMap<String, String> {
    fn walk(top: &Path, at: &Path, out: &mut BTreeMap<String, String>) {
        for one in fs::read_dir(at).unwrap().flatten() {
            let (path, kind) = (one.path(), one.file_type().unwrap());
            let name = path
                .strip_prefix(top)
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let what = if kind.is_symlink() {
                format!("-> {}", fs::read_link(&path).unwrap_or_default().display())
            } else if kind.is_dir() {
                walk(top, &path, out);
                "folder".into()
            } else {
                fs::read_to_string(&path).unwrap_or_else(|_| "bytes".into())
            };
            out.insert(name, what);
        }
    }
    let mut out = BTreeMap::new();
    walk(at, at, &mut out);
    out
}

fn go(job: Job, answer: Answer) -> Report {
    run(job, &Progress::default(), &mut |_| answer)
}

fn clean(job: Job, answer: Answer) -> Vec<Change> {
    let report = go(job, answer);
    assert_eq!((report.left, report.stopped), (vec![], false));
    report.changes
}

/// Undone; what cannot go to a Trash stays, says so, and is deleted here.
fn undone(changes: Vec<Change>) {
    let report = go(Job::Undo(changes), Answer::Stop);
    assert!(!report.stopped);
    for (at, why) in report.left {
        assert!(why == Why::NoTrash && !trash::there(&at), "{at:?} {why:?}");
        match at.is_dir() {
            true => fs::remove_dir_all(at).unwrap(),
            false => fs::remove_file(at).unwrap(),
        }
    }
}

/// Undone, done again and undone once more.
fn back_and_again<T: PartialEq + std::fmt::Debug>(
    changes: Vec<Change>,
    look: impl Fn() -> T,
    before: T,
) {
    let after = look();
    let back = clean(Job::Undo(changes), Answer::Stop);
    assert_eq!(look(), before);
    let again = clean(Job::Redo(back), Answer::Stop);
    assert_eq!(look(), after);
    clean(Job::Undo(again), Answer::Stop);
    assert_eq!(look(), before);
}

/// Whether links cannot be kept there; some servers refuse only one to a
/// file that is there.
fn unlinked(place: &Place) -> bool {
    let (file, link) = (place.file("link-to", ""), place.0.join("link-test"));
    let made = symlink("link-to", &link).is_ok();
    // A server may make it all the same.
    let _ = fs::remove_file(link);
    fs::remove_file(file).unwrap();
    !made
}

fn fill(place: &Place) -> PathBuf {
    place.file("Trip/one.txt", "one");
    place.file("Trip/two/deep.txt", "deep");
    place.file("Trip/two/.hidden", "hidden");
    fs::create_dir(place.0.join("Trip/empty")).unwrap();
    if !unlinked(place) {
        symlink("one.txt", place.0.join("Trip/link")).unwrap();
        symlink("/nowhere", place.0.join("Trip/broken")).unwrap();
    }
    place.0.join("Trip")
}

#[test]
fn a_folder_is_copied_and_moved_whole_and_undone() {
    pairs("whole", |from, to| {
        if unlinked(to) != unlinked(from) {
            fill(from);
            let what = vec![from.0.join("Trip")];
            let to_ = to.0.clone();
            let left = go(Job::Copy { what, to: to_ }, Answer::Stop).left;
            assert!(left.iter().all(|one| one.1 == Why::NoLinks), "{left:?}");
            assert_eq!(tree(&to.0)["Trip/two/deep.txt"], "deep");
            return;
        }
        let trip = fill(from);
        let before = (tree(&from.0), tree(&to.0));
        let copy = clean(
            Job::Copy {
                what: vec![trip.clone()],
                to: to.0.clone(),
            },
            Answer::Stop,
        );
        assert_eq!(
            (tree(&from.0), tree(&to.0)),
            (before.0.clone(), before.0.clone())
        );
        undone(copy);
        assert_eq!((tree(&from.0), tree(&to.0)), before);
        let moved = clean(
            Job::Move {
                what: vec![trip],
                to: to.0.clone(),
            },
            Answer::Stop,
        );
        assert_eq!(
            (tree(&from.0), tree(&to.0)),
            (before.1.clone(), before.0.clone())
        );
        undone(moved);
        assert_eq!((tree(&from.0), tree(&to.0)), before);
    });
}

#[test]
fn a_taken_name_is_asked_about_and_nothing_is_ever_lost() {
    for moving in [false, true] {
        let job = |what: &PathBuf, to: &Place| match moving {
            true => Job::Move {
                what: vec![what.clone()],
                to: to.0.clone(),
            },
            false => Job::Copy {
                what: vec![what.clone()],
                to: to.0.clone(),
            },
        };
        pairs("taken", |from, to| {
            let new = from.file("a.txt", "new");
            to.file("a.txt", "old");
            let before = (tree(&from.0), tree(&to.0));
            assert_eq!(clean(job(&new, to), Answer::Skip), []);
            assert_eq!((tree(&from.0), tree(&to.0)), before);
            assert!(go(job(&new, to), Answer::Stop).stopped);
            assert_eq!((tree(&from.0), tree(&to.0)), before);
            let both = clean(job(&new, to), Answer::KeepBoth);
            assert_eq!(tree(&to.0)["a.txt"], "old");
            assert_eq!(tree(&to.0)["a (2).txt"], "new");
            undone(both);
            assert_eq!((tree(&from.0), tree(&to.0)), before);
            let over = clean(job(&new, to), Answer::Replace);
            assert_eq!(
                tree(&to.0),
                BTreeMap::from([("a.txt".into(), "new".into())])
            );
            assert_eq!(from.0.join("a.txt").exists(), !moving);
            if !trash::there(&to.0.join("a.txt")) {
                // The old one is gone, as the question said.
                return assert_eq!(fs::read_dir(&to.0).unwrap().count(), 1);
            }
            back_and_again(over, || (tree(&from.0), tree(&to.0)), before);
        });
    }
}

#[test]
fn two_folders_become_one_and_two_again() {
    for moving in [false, true] {
        pairs("merge", |from, to| {
            from.file("Trip/both.txt", "new");
            from.file("Trip/in/only-new.txt", "n");
            to.file("Trip/both.txt", "old");
            to.file("Trip/in/only-old.txt", "o");
            let before = (tree(&from.0), tree(&to.0));
            let (what, to_) = (vec![from.0.join("Trip")], to.0.clone());
            let job = if moving {
                Job::Move { what, to: to_ }
            } else {
                Job::Copy { what, to: to_ }
            };
            let changes = clean(job, Answer::Replace);
            let now = tree(&to.0);
            let words = [
                "Trip/both.txt",
                "Trip/in/only-new.txt",
                "Trip/in/only-old.txt",
            ]
            .map(|name| now[name].as_str());
            assert_eq!(words, ["new", "n", "o"]);
            assert_eq!(from.0.join("Trip").exists(), !moving);
            if !trash::there(&to.0.join("Trip")) {
                return;
            }
            back_and_again(changes, || (tree(&from.0), tree(&to.0)), before);
        });
    }
}

#[test]
fn a_stopped_copy_leaves_nothing_and_a_stopped_move_loses_nothing() {
    pairs("stopped", |from, to| {
        let big = from.0.join("big");
        let bytes: Vec<u8> = (0..40 << 20).map(|n| (n * 7 / 3) as u8).collect();
        fs::write(&big, &bytes).unwrap();
        for moving in [false, true] {
            let progress = Progress::default();
            let (what, to_) = (vec![big.clone()], to.0.clone());
            let job = if moving {
                Job::Move { what, to: to_ }
            } else {
                Job::Copy { what, to: to_ }
            };
            let report = std::thread::scope(|scope| {
                let done = scope.spawn(|| run(job, &progress, &mut |_| Answer::Stop));
                while progress.done.load(Relaxed) == 0 && !done.is_finished() {
                    std::hint::spin_loop();
                }
                progress.stop.store(true, Relaxed);
                done.join().unwrap()
            });
            if report.changes.is_empty() {
                assert!(report.stopped);
                assert_eq!(
                    fs::read_dir(&to.0).unwrap().count(),
                    0,
                    "a rest of a copy stayed"
                );
                assert!(fs::read(&big).unwrap() == bytes);
            } else {
                // It was quicker than the word to stop.
                assert!(fs::read(to.0.join("big")).unwrap() == bytes);
                undone(report.changes);
            }
        }
    });
}

#[test]
fn what_changes_while_it_moves_to_another_disk_stays() {
    let disks = disks();
    let (from, to) = (
        Place::new(&disks[0], "change-a"),
        Place::new(disks.last().unwrap(), "change-b"),
    );
    let (a, b) = (from.file("Trip/a", "a"), from.file("Trip/b", "b"));
    // The steps of a move by hand, with a change in the middle.
    let (dir, over) = (Dir::open(&from.0).unwrap(), Dir::open(&to.0).unwrap());
    let progress = Progress::default();
    let mut copying = Copying {
        progress: &progress,
        strict: true,
        left: vec![],
    };
    let copied = copying
        .copy(
            &dir,
            "Trip".as_ref(),
            &over,
            "Trip".as_ref(),
            &from.0.join("Trip"),
        )
        .unwrap();
    fs::write(&a, "a, and something new").unwrap();
    let late = from.file("Trip/late", "late");
    let mut left = vec![];
    disk::remove_copied(&dir, &copied, &from.0.join("Trip"), &mut left);
    assert_eq!(
        left,
        [
            (a.clone(), Why::Changed),
            (from.0.join("Trip"), Why::NotEmpty)
        ]
    );
    assert!(!b.exists() && late.exists());
    assert_eq!(fs::read_to_string(a).unwrap(), "a, and something new");
}

#[test]
fn a_folder_never_goes_into_itself_and_a_file_never_over_itself() {
    let place = Place::new(&std::env::temp_dir(), "itself");
    let trip = fill(&place);
    let before = tree(&place.0);
    for moving in [false, true] {
        let (what, to) = (vec![trip.clone()], trip.join("two"));
        let job = if moving {
            Job::Move { what, to }
        } else {
            Job::Copy { what, to }
        };
        assert_eq!(
            go(job, Answer::Replace).left,
            [(trip.clone(), Why::IntoItself)]
        );
    }
    // Through a link to its own folder as well.
    let around = Place::new(&std::env::temp_dir(), "around");
    symlink(trip.join("two"), around.0.join("way")).unwrap();
    let report = go(
        Job::Move {
            what: vec![trip.clone()],
            to: around.0.join("way"),
        },
        Answer::Replace,
    );
    assert_eq!(report.left, [(trip.clone(), Why::IntoItself)]);
    let one = trip.join("one.txt");
    fs::hard_link(&one, around.0.join("one.txt")).unwrap();
    let report = go(
        Job::Copy {
            what: vec![one],
            to: around.0.clone(),
        },
        Answer::Replace,
    );
    assert_eq!(report.left[0].1, Why::SameFile);
    assert_eq!(tree(&place.0), before);
}

#[test]
fn a_copy_beside_itself_gets_a_number() {
    let place = Place::new(&std::env::temp_dir(), "number");
    let one = place.file("Notes.tar.gz", "n");
    for _ in 0..2 {
        clean(
            Job::Copy {
                what: vec![one.clone()],
                to: place.0.clone(),
            },
            Answer::Stop,
        );
    }
    let names: Vec<_> = tree(&place.0).into_keys().collect();
    assert_eq!(
        names,
        ["Notes (2).tar.gz", "Notes (3).tar.gz", "Notes.tar.gz"]
    );
    assert_eq!(numbered(".bashrc".as_ref(), 2), ".bashrc (2)");
    let long = OsString::from("ä".repeat(125) + ".txt");
    let short = numbered(&long, 12);
    assert!(short.len() <= 255 && short.to_str().unwrap().ends_with("ä (12).txt"));
}

#[test]
fn dates_rights_marks_and_holes_come_along() {
    let place = Place::new(&std::env::temp_dir(), "dress");
    let to = Place::new(&std::env::temp_dir(), "dress-to");
    let run_me = place.file("run.sh", "#!/bin/sh\n");
    fs::set_permissions(&run_me, fs::Permissions::from_mode(0o4750)).unwrap();
    let file = fs::File::options().write(true).open(&run_me).unwrap();
    file.write_at(b"end", 64 << 20).unwrap();
    let marked =
        rustix::fs::fsetxattr(&file, "user.note", b"kept", rustix::fs::XattrFlags::empty()).is_ok();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000))
        .unwrap();
    // A folder that allows no new files is copied as well.
    let shut = place.0.join("shut");
    place.file("shut/in.txt", "in");
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o555)).unwrap();
    clean(
        Job::Copy {
            what: vec![run_me.clone(), shut.clone()],
            to: to.0.clone(),
        },
        Answer::Stop,
    );
    let of = fs::metadata(to.0.join("run.sh")).unwrap();
    assert_eq!(
        (of.mode() & 0o7777, of.mtime(), of.len()),
        (0o750, 1_000_000, (64 << 20) + 3)
    );
    assert!(of.blocks() * 512 < 1 << 20, "the hole was filled");
    if marked {
        let mut value = [0; 8];
        let copy = fs::File::open(to.0.join("run.sh")).unwrap();
        assert_eq!(
            rustix::fs::fgetxattr(&copy, "user.note", &mut value[..]),
            Ok(4)
        );
    }
    assert_eq!(
        fs::metadata(to.0.join("shut")).unwrap().mode() & 0o777,
        0o555
    );
    assert!(fs::read(to.0.join("run.sh")).unwrap() == fs::read(&run_me).unwrap());
    for at in [shut, to.0.join("shut")] {
        fs::set_permissions(at, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn what_cannot_be_read_is_named_and_the_rest_comes() {
    let (place, to) = (
        Place::new(&std::env::temp_dir(), "pipe"),
        Place::new(&std::env::temp_dir(), "pipe-to"),
    );
    let trip = fill(&place);
    rustix::fs::mkfifoat(rustix::fs::CWD, trip.join("pipe"), rustix::fs::Mode::RWXU).unwrap();
    let report = go(
        Job::Copy {
            what: vec![trip.clone()],
            to: to.0.clone(),
        },
        Answer::Stop,
    );
    assert_eq!(report.left, [(trip.join("pipe"), Why::Special)]);
    assert_eq!(tree(&to.0)["Trip/two/deep.txt"], "deep");
}

#[test]
fn the_trash_gives_back_and_keeps_equal_names_apart() {
    for disk in disks() {
        let place = Place::new(&disk, "trash");
        if !trash::there(&place.0.join("a")) {
            let one = place.file("a", "a");
            let report = go(Job::Trash(vec![one.clone()]), Answer::Stop);
            assert_eq!(report.left, [(one, Why::NoTrash)]);
            continue;
        }
        let long = "l".repeat(250);
        let names = ["ä 100%.txt", "two\nlines", &long];
        // Not every disk takes such names.
        let names: Vec<_> = names
            .into_iter()
            .filter(|name| fs::write(place.0.join(name), "x").is_ok())
            .collect();
        let all: Vec<_> = names.iter().map(|name| place.0.join(name)).collect();
        let before = tree(&place.0);
        let first = clean(Job::Trash(all.clone()), Answer::Stop);
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 0);
        let again = place.file(names[0], "second");
        let second = clean(Job::Trash(vec![again.clone()]), Answer::Stop);
        // Another program finds the way back in the note alone.
        for change in &first {
            let Change::Trashed(one) = change else {
                panic!()
            };
            assert_eq!(
                trash::from_item(&one.item)
                    .unwrap()
                    .from
                    .canonicalize()
                    .ok(),
                None
            );
            assert_eq!(
                trash::from_item(&one.item).unwrap().from.file_name(),
                one.from.file_name()
            );
        }
        clean(Job::Undo(second), Answer::Stop);
        assert_eq!(fs::read_to_string(&again).unwrap(), "second");
        // The first cannot come back over it.
        let report = go(Job::Undo(first.clone()), Answer::Stop);
        assert_eq!(report.left, [(again.clone(), Why::Taken)]);
        fs::remove_file(&again).unwrap();
        let Change::Trashed(one) = &first[0] else {
            panic!()
        };
        clean(Job::Restore(vec![one.item.clone()]), Answer::Stop);
        assert_eq!(tree(&place.0), before);
    }
}

#[test]
fn deleting_for_good_stays_out_of_links() {
    let (place, other) = (
        Place::new(&std::env::temp_dir(), "gone"),
        Place::new(&std::env::temp_dir(), "stays"),
    );
    let trip = fill(&place);
    other.file("precious.txt", "p");
    symlink(&other.0, trip.join("way out")).unwrap();
    clean(Job::Delete(vec![trip]), Answer::Stop);
    assert_eq!(tree(&place.0), BTreeMap::new());
    assert_eq!(tree(&other.0).len(), 1);
}

#[test]
fn names_are_given_checked_and_undone() {
    for disk in disks() {
        let place = Place::new(&disk, "rename");
        let (a, _) = (place.file("a.txt", "a"), place.file("b.txt", "b"));
        let rename = |name: &str| Job::Rename {
            what: a.clone(),
            name: name.into(),
        };
        assert_eq!(go(rename("b.txt"), Answer::Replace).left[0].1, Why::Taken);
        for bad in ["", ".", "..", "x/y"] {
            assert_eq!(go(rename(bad), Answer::Replace).left[0].1, Why::BadName);
        }
        let done = clean(rename("A.txt"), Answer::Stop);
        assert!(
            fs::read_dir(&place.0)
                .unwrap()
                .flatten()
                .any(|one| one.file_name() == "A.txt")
        );
        clean(Job::Undo(done), Answer::Stop);
        assert!(
            fs::read_dir(&place.0)
                .unwrap()
                .flatten()
                .any(|one| one.file_name() == "a.txt")
        );
        let made = clean(Job::NewFolder(place.0.join("New")), Answer::Stop);
        assert_eq!(
            go(Job::NewFile(place.0.join("New")), Answer::Stop).left[0].1,
            Why::Taken
        );
        clean(Job::Undo(made), Answer::Stop);
        assert_eq!(tree(&place.0).len(), 2);
    }
}

/// Another program makes the same names as fast as it can.
#[test]
fn a_race_for_a_name_overwrites_nothing() {
    let (from, to) = (
        Place::new(&std::env::temp_dir(), "race-a"),
        Place::new(&std::env::temp_dir(), "race-b"),
    );
    let all: Vec<_> = (0..300)
        .map(|n| from.file(&format!("{n}"), "ours"))
        .collect();
    let done = std::thread::scope(|scope| {
        let theirs = scope.spawn(|| {
            let make = |n: &u32| {
                let made = fs::File::create_new(to.0.join(format!("{n}"))).is_ok();
                made && fs::write(to.0.join(format!("{n}")), "theirs").is_ok()
            };
            (0..300).filter(make).count()
        });
        clean(
            Job::Copy {
                what: all,
                to: to.0.clone(),
            },
            Answer::KeepBoth,
        );
        theirs.join().unwrap()
    });
    let now = tree(&to.0);
    assert_eq!(now.values().filter(|text| *text == "ours").count(), 300);
    assert_eq!(now.values().filter(|text| *text == "theirs").count(), done);
}

/// For a pulled plug: `EDEL_TEST_DISKS=/a:/b` with `EDEL_TEST_CUT=start`
/// moves files between two disks until the machine is cut off, and with
/// `check`, after the next start, looks that every file is still whole on
/// one of them.
#[test]
#[ignore = "runs until it is killed"]
fn a_cut_off_move_loses_nothing() {
    let disks: Vec<_> = disks().into_iter().map(|disk| disk.join("cut")).collect();
    let text = |n: usize| format!("{n} ").repeat(1 + n * 997);
    let whole = |at: &Path, n: usize| {
        fs::read_to_string(at.join(n.to_string())).is_ok_and(|now| now == text(n))
    };
    if std::env::var("EDEL_TEST_CUT").as_deref() == Ok("check") {
        for n in 0..60 {
            let at: Vec<_> = disks.iter().map(|disk| disk.join("Files")).collect();
            assert!(
                at.iter().any(|at| whole(at, n)) || disks.iter().any(|at| stray(at, n, &whole)),
                "{n} is lost"
            );
            for at in at.iter().filter(|at| at.join(n.to_string()).exists()) {
                assert!(whole(at, n), "{n} is broken in {}", at.display());
            }
        }
        return;
    }
    for disk in &disks {
        fs::create_dir_all(disk).unwrap();
    }
    fs::create_dir_all(disks[0].join("Files")).unwrap();
    (0..60).for_each(|n| fs::write(disks[0].join(format!("Files/{n}")), text(n)).unwrap());
    Dir::open(&disks[0]).unwrap().sync().unwrap();
    println!("cut now");
    for (from, to) in [(0, 1), (1, 0)].into_iter().cycle() {
        clean(
            Job::Move {
                what: vec![disks[from].join("Files")],
                to: disks[to].clone(),
            },
            Answer::Stop,
        );
        println!("moved");
    }
}

/// The jobs `ci/power-cut.py` cuts the power under, each told to the file
/// `EDEL_TEST_CUT` once it is done. Every file has words of its own.
#[test]
#[ignore = "ci/power-cut.py runs it"]
fn jobs_for_a_power_cut() {
    let [a, b] = &disks()[..] else {
        panic!("two disks")
    };
    let mark = |text: &str| {
        fs::write(std::env::var_os("EDEL_TEST_CUT").unwrap(), text).unwrap();
    };
    let make = |top: &Path, folder: &str, sizes: &[usize]| {
        fs::create_dir_all(top.join(folder)).unwrap();
        for (n, size) in sizes.iter().enumerate() {
            let at = top.join(folder).join(format!("{n}.txt"));
            let words = format!("{} ", at.display());
            fs::write(&at, words.repeat(1 + size / words.len())).unwrap();
        }
    };
    let sizes = [0, 10, 5_000, 70_000, 300_000, 1_500_000];
    for folder in [
        "Photos",
        "Photos/Deep",
        "Letters",
        "Letters/Old",
        "Here",
        "New",
    ] {
        make(a, folder, &sizes);
    }
    make(b, "Stick", &sizes[..4]);
    make(b, "Home", &sizes);
    for folder in ["Copied", "Moved"] {
        fs::create_dir(b.join(folder)).unwrap();
    }
    for folder in ["Again", "There"] {
        fs::create_dir(a.join(folder)).unwrap();
    }
    for disk in [a, b] {
        Dir::open(disk).unwrap().sync().unwrap();
    }
    mark("start");
    let all = |top: &Path, folder: &str| -> Vec<PathBuf> {
        let mut all: Vec<_> = fs::read_dir(top.join(folder))
            .unwrap()
            .map(|one| one.unwrap().path())
            .collect();
        all.sort();
        all
    };
    let play = |job: Job, text: &str| {
        let changes = clean(job, Answer::Replace);
        mark(text);
        changes
    };
    let copy = |what, to: PathBuf| Job::Copy { what, to };
    let to_move = |what, to: PathBuf| Job::Move { what, to };
    play(
        copy(vec![a.join("Photos")], b.join("Copied")),
        "done to Copied",
    );
    play(to_move(all(a, "Letters"), b.join("Moved")), "done to Moved");
    play(copy(all(a, "Here"), a.join("Again")), "done again");
    // Over files of the same names, which go to the Trash.
    play(
        copy(all(a, "New")[..4].to_vec(), b.join("Stick")),
        "done to Stick",
    );
    play(
        to_move(all(a, "Here"), a.join("There")),
        "moved on one disk",
    );
    let back = play(Job::Trash(all(a, "There")), "in the Trash");
    play(Job::Undo(back), "out of the Trash");
    play(to_move(all(b, "Home"), a.join("There")), "moved back");
}

/// Whole in a copy that has no name yet; never needed so far.
fn stray(at: &Path, n: usize, whole: &impl Fn(&Path, usize) -> bool) -> bool {
    let all = fs::read_dir(at).into_iter().flatten().flatten();
    all.map(|one| one.path())
        .any(|one| one.file_name() != Some("Files".as_ref()) && whole(&one, n))
}

/// `EDEL_TEST_SMALL` is a disk with room for a few hundred files only, such
/// as `mount -t tmpfs -o size=8m,nr_inodes=300`.
#[test]
#[ignore = "needs a disk that gets full"]
fn a_full_disk_stops_a_job_and_nothing_half_stays() {
    let small = PathBuf::from(std::env::var_os("EDEL_TEST_SMALL").unwrap());
    let from = Place::new(&std::env::temp_dir(), "full");
    let big = from.0.join("big");
    fs::write(&big, vec![7; 9 << 20]).unwrap();
    (0..500).for_each(|n| drop(from.file(&format!("Many/{n}"), "x")));
    let (before, there) = (tree(&from.0), tree(&small));
    for what in [big, from.0.join("Many")] {
        for moving in [false, true] {
            let (what, to) = (vec![what.clone()], small.clone());
            let report = go(
                if moving {
                    Job::Move { what, to }
                } else {
                    Job::Copy { what, to }
                },
                Answer::Stop,
            );
            assert_eq!((report.left[0].1, report.changes), (Why::NoRoom, vec![]));
            assert_eq!(
                (tree(&from.0), tree(&small)),
                (before.clone(), there.clone())
            );
        }
    }
}

/// Runs one job, to lay its result beside that of another files app:
/// `EDEL_TEST_JOB="copy /from /to"`.
#[test]
#[ignore = "runs the job it is told"]
fn one_job() {
    let job = std::env::var("EDEL_TEST_JOB").unwrap();
    let [how, from, to] = job.split(' ').collect::<Vec<_>>()[..] else {
        panic!("{job}")
    };
    let (what, to) = (vec![from.into()], to.into());
    let report = go(
        if how == "move" {
            Job::Move { what, to }
        } else {
            Job::Copy { what, to }
        },
        Answer::Replace,
    );
    println!("left: {:?}", report.left);
}

#[test]
fn a_young_unfinished_copy_is_left_alone() {
    // An old one cannot be made up: no program can set when a file's facts
    // last changed.
    let at = Place::new(&std::env::temp_dir(), "young");
    let one = at.file("One.txt", "one");
    let names = [
        format!("{UNFINISHED}{:x}-1-1", u32::MAX),
        format!("{UNFINISHED}mine"),
        "In/a.txt".into(),
    ];
    for name in &names {
        at.file(name, "x");
    }
    let report = go(
        Job::Copy {
            what: vec![one],
            to: at.0.clone(),
        },
        Answer::Stop,
    );
    assert!(report.left.is_empty());
    assert!(names.iter().all(|name| at.0.join(name).exists()));
}

#[test]
fn many_names_change_all_or_none() {
    for disk in disks() {
        let place = Place::new(&disk, "names");
        for name in ["1", "2", "3", "4", "5", "a"] {
            place.file(name, name);
        }
        let before = tree(&place.0);
        let names = |all: &[(&str, &str)]| {
            let one = |(old, new): &(&str, &str)| (place.0.join(old), (*new).into());
            Job::RenameAll(all.iter().map(one).collect())
        };
        // A line that moves up, a ring, another spelling and one that stays.
        let all = [
            ("1", "2"),
            ("2", "3"),
            ("3", "6"),
            ("4", "5"),
            ("5", "4"),
            ("a", "A"),
        ];
        let done = clean(names(&all), Answer::Stop);
        let now = tree(&place.0);
        for (old, new) in all {
            assert_eq!(now[new], old);
        }
        assert_eq!(now.len(), 6);
        clean(Job::Undo(done), Answer::Stop);
        assert_eq!(tree(&place.0), before);

        // The last is taken by a file nobody asked about.
        place.file("7", "7");
        let before = tree(&place.0);
        let all = [("1", "2"), ("2", "1"), ("3", "x"), ("a", "7")];
        let report = go(names(&all), Answer::Stop);
        assert_eq!(report.left, [(place.0.join("a"), Why::Taken)]);
        assert!(report.changes.is_empty());
        assert_eq!(tree(&place.0), before);
        let stopped = Progress::default();
        stopped.stop.store(true, Relaxed);
        let report = run(names(&all), &stopped, &mut |_| Answer::Stop);
        assert!(report.stopped && report.left.is_empty());
        assert_eq!(tree(&place.0), before);
    }
}

/// Whether the tools a test needs are here; CI has them.
fn has(tools: &[&str]) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let there = |tool: &&str| std::env::split_paths(&path).any(|at| at.join(tool).is_file());
    let has = tools.iter().all(there);
    if !has {
        eprintln!("not here: {tools:?}");
    }
    has
}

fn unpack(what: &Path, password: Option<&str>) -> Job {
    Job::Unpack {
        what: what.into(),
        password: password.map(Into::into),
    }
}

#[test]
fn a_zip_gives_back_what_went_in() {
    if !has(&["bsdtar", "setsid"]) {
        return;
    }
    for disk in disks() {
        let place = Place::new(&disk, "zip");
        let names = [
            "Photos/a.txt",
            "Photos/In/b.txt",
            "@c",
            "-d",
            "Lac d’été.txt",
        ];
        for name in names {
            place.file(name, name);
        }
        let there = tree(&place.0);
        let what = ["Photos", "@c", "-d", "Lac d’été.txt"].map(|name| place.0.join(name));
        let job = Job::Pack {
            what: what.to_vec(),
            to: place.0.clone(),
        };
        let made = clean(job, Answer::Stop);
        let Change::Made(zip, _) = &made[0] else {
            panic!("{made:?}")
        };
        let folder = place.0.file_name().unwrap().to_string_lossy();
        assert_eq!(
            zip.file_name().unwrap().to_string_lossy(),
            format!("{folder}.zip")
        );
        let out = clean(unpack(zip, None), Answer::Stop);
        let Change::Made(new, _) = &out[0] else {
            panic!("{out:?}")
        };
        assert_eq!(tree(new), there);
        // One folder comes out as itself, with a number beside the first.
        let job = Job::Pack {
            what: vec![place.0.join("Photos")],
            to: place.0.clone(),
        };
        clean(job, Answer::Stop);
        clean(unpack(&place.0.join("Photos.zip"), None), Answer::Stop);
        assert_eq!(
            tree(&place.0.join("Photos (2)")),
            tree(&place.0.join("Photos"))
        );
        undone(out);
        assert_eq!(
            tree(&place.0)
                .keys()
                .filter(|name| name.starts_with('.'))
                .count(),
            0
        );
    }
}

#[test]
fn a_locked_zip_opens_with_its_password_only() {
    if !has(&["bsdtar", "setsid", "zip"]) {
        return;
    }
    let place = Place::new(&std::env::temp_dir(), "locked");
    place.file("a.txt", "a");
    let mut zip = std::process::Command::new("zip");
    zip.args(["-q", "-P", "right", "locked.zip", "a.txt"]);
    assert!(zip.current_dir(&place.0).status().unwrap().success());
    let zip = place.0.join("locked.zip");
    let before = tree(&place.0);
    for word in [None, Some("wrong"), Some("")] {
        let report = go(unpack(&zip, word), Answer::Stop);
        assert_eq!(report.left, [(zip.clone(), Why::Locked)]);
        assert_eq!(tree(&place.0), before);
    }
    clean(unpack(&zip, Some("right")), Answer::Stop);
    assert_eq!(tree(&place.0)["a (2).txt"], "a");
}

#[test]
fn a_bad_archive_leaves_nothing_and_writes_nothing_outside() {
    if !has(&["bsdtar", "setsid", "python3"]) {
        return;
    }
    let place = Place::new(&std::env::temp_dir(), "bad");
    let make = "
import io, sys, tarfile
def tar(name, *all):
    with tarfile.open(name, 'w') as out:
        for path, link in all:
            one = tarfile.TarInfo(path)
            if link:
                one.type, one.linkname = tarfile.SYMTYPE, link
                out.addfile(one)
            else:
                one.size = 4
                out.addfile(one, io.BytesIO(b'evil'))
top = sys.argv[1]
tar('up.tar', ('../evil', None))
tar('root.tar', (top + '/evil', None))
tar('link.tar', ('way', top), ('way/evil', None))
";
    let mut python = std::process::Command::new("python3");
    python
        .args(["-I", "-c", make])
        .arg(&place.0)
        .current_dir(&place.0);
    assert!(python.status().unwrap().success());
    place.file("half.zip", "PK\u{3}\u{4} and then nothing");
    let half = b"\x1f\x8b\x08\0\0\0\0\0\0\x03half";
    fs::write(place.0.join("Letter.txt.gz"), half).unwrap();
    for name in [
        "up.tar",
        "root.tar",
        "link.tar",
        "half.zip",
        "Letter.txt.gz",
    ] {
        let report = go(unpack(&place.0.join(name), None), Answer::Stop);
        assert!(!place.0.join("evil").exists(), "{name}: {report:?}");
        let hidden = |name: &String| name.starts_with('.');
        assert!(!tree(&place.0).keys().any(hidden), "{name}: {report:?}");
        if !name.ends_with("tar") {
            assert!(
                report.left.iter().any(|(_, why)| *why == Why::Broken),
                "{name}: {report:?}"
            );
        }
    }
}

/// A photo of this size, red above and blue below.
fn photo(at: &Path, (w, h): (u16, u16)) {
    let half = usize::from(w) * usize::from(h) / 2 * 3;
    let red = [200, 0, 0].into_iter().cycle().take(half);
    let blue = [0, 0, 200].into_iter().cycle().take(half);
    let pixels: Vec<u8> = red.chain(blue).collect();
    let encoder = jpeg_encoder::Encoder::new_file(at, 90).unwrap();
    let kind = jpeg_encoder::ColorType::Rgb;
    encoder.encode(&pixels, w, h, kind).unwrap();
}

/// Its size, and whether its left edge is red.
fn seen(at: &Path) -> ((u32, u32), bool) {
    let size = edel::pictures::size(&fs::read(at).unwrap()).unwrap();
    let small = edel::pictures::fit(at, (64, 64)).unwrap();
    let left = small.pixel(1, small.height() - 2).unwrap();
    (size, left.red() > left.blue())
}

#[test]
fn a_photo_turns_in_its_place_and_back() {
    for disk in disks() {
        let place = Place::new(&disk, "turn");
        let at = place.0.join("Lake.jpg");
        photo(&at, (320, 200));
        assert_eq!(seen(&at), ((320, 200), false));
        fs::set_permissions(&at, fs::Permissions::from_mode(0o600)).unwrap();
        let mode = fs::metadata(&at).unwrap().mode();
        let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        fs::File::options()
            .write(true)
            .open(&at)
            .unwrap()
            .set_modified(long_ago)
            .unwrap();
        let link = place.0.join("Way");
        let linked = symlink("Lake.jpg", &link).is_ok();
        let what = vec![if linked { link.clone() } else { at.clone() }];
        let done = clean(Job::Turn { what, right: false }, Answer::Stop);
        // To the left, what was above comes to the left.
        assert_eq!(seen(&at), ((200, 320), true));
        let now = fs::metadata(&at).unwrap();
        assert_eq!(now.mode(), mode);
        assert!(now.modified().unwrap() > long_ago);
        assert!(!linked || link.is_symlink());
        let back = clean(Job::Undo(done.clone()), Answer::Stop);
        assert_eq!(seen(&at), ((320, 200), false));
        clean(Job::Redo(back), Answer::Stop);
        assert_eq!(seen(&at), ((200, 320), true));
        // The first change is no longer what is there.
        let report = go(Job::Undo(done), Answer::Stop);
        assert_eq!(report.left, [(at.canonicalize().unwrap(), Why::Changed)]);
        assert_eq!(tree(&place.0).len(), 1 + usize::from(linked));
    }
}

#[test]
fn what_cannot_be_turned_stays_as_it_is() {
    let place = Place::new(&std::env::temp_dir(), "unturned");
    let what = vec![
        place.file("a.jpg", "no photo"),
        place.file("b.png", "\u{89}PNG"),
    ];
    let before = tree(&place.0);
    let turn = |what: &[PathBuf]| {
        go(
            Job::Turn {
                what: what.to_vec(),
                right: true,
            },
            Answer::Stop,
        )
    };
    let report = turn(&what);
    let why: Vec<_> = report.left.iter().map(|(_, why)| *why).collect();
    assert_eq!(why, [Why::NoPicture; 2]);
    assert!(report.changes.is_empty());
    assert_eq!(tree(&place.0), before);
    // A file nobody may write; root may all the same.
    let shut = place.0.join("shut.jpg");
    photo(&shut, (32, 32));
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o400)).unwrap();
    if !rustix::process::geteuid().is_root() {
        let report = turn(std::slice::from_ref(&shut));
        assert_eq!(report.left, [(shut, Why::System(Errno::ACCESS))]);
    }
}

#[test]
fn smaller_copies_stand_beside_the_picture() {
    for disk in disks() {
        let place = Place::new(&disk, "small");
        let at = place.0.join("Lake.JPG");
        photo(&at, (3000, 1500));
        let turned = clean(
            Job::Turn {
                what: vec![at.clone()],
                right: true,
            },
            Answer::Stop,
        );
        assert_eq!(turned.len(), 1);
        let old = fs::read(&at).unwrap();
        let shrink = |side| Job::Shrink {
            what: vec![at.clone()],
            side,
        };
        let done = clean(shrink(800), Answer::Stop);
        let small = place.0.join("Lake 800.JPG");
        // It stands as the turned one does, without a word of its own.
        assert_eq!(seen(&small), ((400, 800), seen(&at).1));
        assert_eq!(
            edel::pictures::orientation::read(&fs::read(&small).unwrap()),
            1
        );
        clean(shrink(800), Answer::Stop);
        assert!(place.0.join("Lake 800 (2).JPG").is_file());
        let report = go(shrink(4000), Answer::Stop);
        assert_eq!(report.left, [(at.clone(), Why::SmallAlready)]);
        assert_eq!(fs::read(&at).unwrap(), old);
        undone(done);
        assert!(!small.exists());
        assert_eq!(fs::read_dir(&place.0).unwrap().count(), 2);
    }
}

#[test]
fn pdfs_are_joined_in_their_order() {
    if !has(&["qpdf", "setsid"]) {
        return;
    }
    let place = Place::new(&std::env::temp_dir(), "pdf");
    // A page as wide as its number says, with a small error for qpdf to mend.
    let pdf = |name: &str, wide: u32| {
        let text = format!(
            "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n\
             2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n\
             3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 {wide} 9]>>endobj\n\
             trailer<</Root 1 0 R>>\n%%EOF\n"
        );
        place.file(name, &text)
    };
    let what = vec![pdf("-b.pdf", 77), pdf("a.pdf", 55)];
    let to = place.0.join("All.pdf");
    let done = clean(
        Job::Join {
            what: what.clone(),
            to: to.clone(),
        },
        Answer::Stop,
    );
    let shown = std::process::Command::new("qpdf")
        .args(["--qdf", "--object-streams=disable"])
        .arg(&to)
        .arg("-")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&shown.stdout).into_owned();
    let (first, second) = (text.find("77"), text.find("55"));
    assert!(first.is_some() && first < second, "{text}");
    undone(done);
    let bad = place.file("bad.pdf", "nothing");
    let report = go(
        Job::Join {
            what: vec![what[0].clone(), bad],
            to: to.clone(),
        },
        Answer::Stop,
    );
    assert_eq!(report.left, [(to, Why::Broken)]);
    assert_eq!(fs::read_dir(&place.0).unwrap().count(), 3);
}

//! What takes a moment, away from the window: small pictures, how much is in
//! a folder, and the preview. Only what is in view now waits in line, so a
//! fast scroll through ten thousand photos draws the last screen first.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};

use crate::folder::Wake;

/// One thing to find out.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Ask {
    /// The picture at most this many pixels wide and high.
    Small(PathBuf, u32, u32),
    /// How many things a folder holds.
    Count(PathBuf),
    /// The start of a text.
    Text(PathBuf),
    /// The size of all that is in a folder.
    Weigh(PathBuf),
    /// The room on the disk or the server a folder is on.
    Room(PathBuf),
}

impl Ask {
    pub fn path(&self) -> &Path {
        match self {
            Ask::Small(path, ..)
            | Ask::Count(path)
            | Ask::Text(path)
            | Ask::Weigh(path)
            | Ask::Room(path) => path,
        }
    }
}

pub enum Answer {
    /// Its width, its height and its pixels.
    Picture(u32, u32, Vec<u8>),
    Count(usize),
    Text(String),
    /// The bytes, and whether some could not be read.
    Weight(u64, bool),
    /// The free and the whole room.
    Room(u64, u64),
    /// It could not be found out, and is not asked again.
    Nothing,
}

/// What waits, and what is being found out now.
type Line = Arc<(Mutex<(VecDeque<Ask>, Vec<Ask>)>, Condvar)>;

pub struct Workers {
    line: Line,
    folders: Folders,
}

/// The folders to weigh, the first of them now.
type Folders = Arc<(Mutex<VecDeque<PathBuf>>, Condvar)>;

/// Threads that draw small pictures.
const MANY: usize = 2;
/// How much of a text a preview shows.
const TEXT: u64 = 4096;
/// No small picture is drawn of a bigger file, as it is read whole.
const BIG: u64 = 100 << 20;

impl Workers {
    pub fn start(out: Sender<(Ask, Answer)>, wake: Wake) -> Workers {
        let line = Line::default();
        for _ in 0..MANY {
            let (line, out, wake) = (line.clone(), out.clone(), wake.clone());
            std::thread::spawn(move || {
                loop {
                    let ask = {
                        let mut asks = line.0.lock().unwrap_or_else(|e| e.into_inner());
                        loop {
                            match asks.0.pop_front() {
                                Some(ask) => {
                                    asks.1.push(ask.clone());
                                    break ask;
                                }
                                None => asks = line.1.wait(asks).unwrap_or_else(|e| e.into_inner()),
                            }
                        }
                    };
                    // A broken picture that trips its reader costs only itself.
                    let answer = std::panic::catch_unwind(|| find_out(&ask));
                    let answer = answer.ok().flatten().unwrap_or(Answer::Nothing);
                    let sent = out.send((ask.clone(), answer));
                    let mut asks = line.0.lock().unwrap_or_else(|e| e.into_inner());
                    asks.1.retain(|one| *one != ask);
                    drop(asks);
                    if sent.is_err() {
                        return;
                    }
                    wake();
                }
            });
        }
        let folders = Folders::default();
        let ours = folders.clone();
        std::thread::spawn(move || weigh_all(&ours, &out, &wake));
        Workers { line, folders }
    }

    /// These wait in line, and what waited before does not any more.
    pub fn want(&self, asks: Vec<Ask>) {
        let is_folder = |ask: &Ask| matches!(ask, Ask::Weigh(_));
        let (weigh, mut asks): (Vec<Ask>, Vec<Ask>) = asks.into_iter().partition(is_folder);
        let mut folders = self.folders.0.lock().unwrap_or_else(|e| e.into_inner());
        // The one that is weighed now goes on, if it is still wanted.
        let now = folders.front().cloned();
        *folders = weigh.iter().map(|ask| ask.path().to_owned()).collect();
        if let Some(at) = folders.iter().position(|one| Some(one) == now.as_ref()) {
            folders.swap(0, at);
        }
        if !folders.is_empty() {
            self.folders.1.notify_all();
        }
        drop(folders);
        let mut line = self.line.0.lock().unwrap_or_else(|e| e.into_inner());
        asks.retain(|ask| !line.1.contains(ask));
        line.0 = asks.into();
        if !line.0.is_empty() {
            self.line.1.notify_all();
        }
    }
}

/// One folder after the other on a thread of its own, as a big one takes
/// long; one that is not in view any more is left at once.
fn weigh_all(folders: &Folders, out: &Sender<(Ask, Answer)>, wake: &Wake) {
    let lock = || folders.0.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let mut line = lock();
        let folder = loop {
            match line.front() {
                Some(folder) => break folder.clone(),
                None => line = folders.1.wait(line).unwrap_or_else(|e| e.into_inner()),
            }
        };
        drop(line);
        let weight = crate::details::weigh(&folder, || lock().front() == Some(&folder));
        let Some((bytes, shut)) = weight else {
            continue;
        };
        // Told first, so that no frame asks for it once more.
        let told = (Ask::Weigh(folder.clone()), Answer::Weight(bytes, shut));
        if out.send(told).is_err() {
            return;
        }
        lock().retain(|one| *one != folder);
        wake();
    }
}

fn find_out(ask: &Ask) -> Option<Answer> {
    use std::io::Read;
    // Never a pipe or a device, whose reading might not end.
    let file = |path: &PathBuf| std::fs::metadata(path).is_ok_and(|of| of.is_file());
    Some(match ask {
        Ask::Small(path, w, h) => {
            if !file(path) || std::fs::metadata(path).ok()?.len() > BIG {
                return None;
            }
            let picture = edel::pictures::fit(path, (*w, *h)).ok()?;
            let size = (picture.width(), picture.height());
            let rgba = picture.pixels().iter().flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            });
            Answer::Picture(size.0, size.1, rgba.collect())
        }
        Ask::Count(path) => {
            let names = std::fs::read_dir(path).ok()?.flatten();
            Answer::Count(
                names
                    .filter(|one| !one.file_name().to_string_lossy().starts_with('.'))
                    .count(),
            )
        }
        Ask::Room(path) => {
            let (free, whole) = crate::places::room(path)?;
            Answer::Room(free, whole)
        }
        // On a thread of its own: `weigh_all`.
        Ask::Weigh(_) => return None,
        Ask::Text(path) => {
            let mut start = Vec::new();
            if !file(path) {
                return None;
            }
            if crate::seek::is_packed(path) {
                if !crate::pack::there() {
                    return None;
                }
                let text = crate::seek::start_of(path, TEXT)?;
                return Some(Answer::Text(text));
            }
            std::fs::File::open(path)
                .ok()?
                .take(TEXT)
                .read_to_end(&mut start)
                .ok()?;
            if start.contains(&0) {
                return None;
            }
            Answer::Text(
                String::from_utf8_lossy(&start)
                    .trim_end_matches('\u{fffd}')
                    .replace('\t', "    "),
            )
        }
    })
}

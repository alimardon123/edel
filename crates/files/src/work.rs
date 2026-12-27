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
}

impl Ask {
    pub fn path(&self) -> &Path {
        match self {
            Ask::Small(path, ..) | Ask::Count(path) | Ask::Text(path) => path,
        }
    }
}

pub enum Answer {
    /// Its width, its height and its pixels.
    Picture(u32, u32, Vec<u8>),
    Count(usize),
    Text(String),
    /// It could not be found out, and is not asked again.
    Nothing,
}

/// What waits, and what is being found out now.
type Line = Arc<(Mutex<(VecDeque<Ask>, Vec<Ask>)>, Condvar)>;

pub struct Workers(Line);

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
        Workers(line)
    }

    /// These wait in line, and what waited before does not any more.
    pub fn want(&self, mut asks: Vec<Ask>) {
        let mut line = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
        asks.retain(|ask| !line.1.contains(ask));
        line.0 = asks.into();
        if !line.0.is_empty() {
            self.0.1.notify_all();
        }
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
        Ask::Text(path) => {
            let mut start = Vec::new();
            if !file(path) {
                return None;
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

//! Small pictures for the Appearance page:
//! a theme's and a wallpaper's pictures are 3840 by 2400 JPEGs, and decoding
//! them on the main loop took 365 ms for the Appearance page and 96 ms for
//! Workspaces, while every other page took under 6 ms. So a picture is read
//! and scaled on GIO's thread, two at a time, and kept in a cache: a page
//! built again gets its pictures at once, and the same file is read once.
//! A read that fails is kept too, so a broken file is not tried again and
//! again. A picture changes its key when the file's modified time does, and
//! the old entry is dropped, so the cache does not grow.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gtk::gdk_pixbuf::{Colorspace, Pixbuf};
use gtk::{gio, glib};

/// How many pictures are read at once. Each read holds a whole decoded
/// picture in memory, so two keeps a page of cards from loading them all
/// together on an old machine.
const AT_ONCE: usize = 2;

/// What names a picture in the cache: the file, the size it is scaled to,
/// whether its shape is kept, and the modified time the picture was read at.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    path: PathBuf,
    width: i32,
    height: i32,
    keep_shape: bool,
    modified: Option<SystemTime>,
}

impl Key {
    fn of(path: &Path, width: i32, height: i32, keep_shape: bool) -> Key {
        let modified = fs::metadata(path).and_then(|m| m.modified()).ok();
        Key {
            path: path.to_path_buf(),
            width,
            height,
            keep_shape,
            modified,
        }
    }

    /// The same picture as `other` at another modified time.
    fn is_older_of(&self, other: &Key) -> bool {
        self.path == other.path
            && self.width == other.width
            && self.height == other.height
            && self.keep_shape == other.keep_shape
            && self.modified != other.modified
    }
}

/// Something that wants a picture once it is known.
type Waiter = Box<dyn FnOnce(Option<&Pixbuf>)>;

/// What asking for a key found: the picture at once (None when it could
/// not be read), or a read that the caller must start.
enum Join {
    Cached(Option<Pixbuf>),
    Waiting,
}

/// The cache and the queue, with no GTK calls of their own, so the rules can
/// be tested without a main loop. `reading` holds every key read or queued,
/// with the waiters that want it.
#[derive(Default)]
struct State {
    cache: HashMap<Key, Option<Pixbuf>>,
    reading: HashMap<Key, Vec<Waiter>>,
    waiting: VecDeque<Key>,
    running: usize,
}

impl State {
    /// Returns the cached picture of `key`, or takes `ready` as a waiter of
    /// it. A key already read or queued gets no second read: its waiter
    /// waits for the first. `ready` is taken only when it is queued.
    fn join(&mut self, key: &Key, ready: &mut Option<Waiter>) -> Join {
        if let Some(found) = self.cache.get(key) {
            return Join::Cached(found.clone());
        }
        if let Some(waiters) = self.reading.get_mut(key) {
            waiters.extend(ready.take());
            return Join::Waiting;
        }
        self.reading
            .insert(key.clone(), ready.take().into_iter().collect());
        self.waiting.push_back(key.clone());
        Join::Waiting
    }

    /// The next key to read, in the order they were asked for, while fewer
    /// than `AT_ONCE` run.
    fn next_job(&mut self) -> Option<Key> {
        if self.running >= AT_ONCE {
            return None;
        }
        let key = self.waiting.pop_front()?;
        self.running += 1;
        Some(key)
    }

    /// Keeps the picture read for `key` (None when it failed), drops the
    /// entries of the same file at other times, and gives back the waiters
    /// to call with it.
    fn finish(&mut self, key: Key, picture: Option<Pixbuf>) -> Vec<Waiter> {
        self.running = self.running.saturating_sub(1);
        let waiters = self.reading.remove(&key).unwrap_or_default();
        self.cache.retain(|old, _| !old.is_older_of(&key));
        self.cache.insert(key, picture);
        waiters
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// A decoded picture as plain bytes, which can cross from GIO's thread to
/// the main loop (`Pixbuf` cannot be sent).
struct Loaded {
    bytes: glib::Bytes,
    has_alpha: bool,
    width: i32,
    height: i32,
    rowstride: i32,
}

impl Loaded {
    fn of(pixbuf: &Pixbuf) -> Loaded {
        Loaded {
            bytes: pixbuf.read_pixel_bytes(),
            has_alpha: pixbuf.has_alpha(),
            width: pixbuf.width(),
            height: pixbuf.height(),
            rowstride: pixbuf.rowstride(),
        }
    }

    fn into_pixbuf(self) -> Pixbuf {
        Pixbuf::from_bytes(
            &self.bytes,
            Colorspace::Rgb,
            self.has_alpha,
            8,
            self.width,
            self.height,
            self.rowstride,
        )
    }

    /// Reads and scales the picture of `key`; None when it will not load.
    fn read(key: &Key) -> Option<Loaded> {
        Pixbuf::from_file_at_scale(&key.path, key.width, key.height, key.keep_shape)
            .ok()
            .map(|pixbuf| Loaded::of(&pixbuf))
    }
}

/// Calls `ready` with the picture of `path` scaled to `width` by `height`
/// (its shape kept when `keep_shape`), once it is known. A picture already
/// cached calls `ready` at once, before this returns; otherwise it is read
/// in the background and `ready` is called on the main loop. `ready` gets
/// None when the file will not load.
pub fn want(
    path: &Path,
    width: i32,
    height: i32,
    keep_shape: bool,
    ready: impl FnOnce(Option<&Pixbuf>) + 'static,
) {
    let key = Key::of(path, width, height, keep_shape);
    let mut ready: Option<Waiter> = Some(Box::new(ready));
    match STATE.with(|s| s.borrow_mut().join(&key, &mut ready)) {
        Join::Cached(found) => {
            // The borrow is gone: `ready` may ask for another picture.
            if let Some(ready) = ready {
                ready(found.as_ref());
            }
        }
        Join::Waiting => start(),
    }
}

/// Starts reads while the queue allows. Each read runs on GIO's thread; when
/// it ends, its picture is cached and every waiter is called with it.
fn start() {
    loop {
        let Some(key) = STATE.with(|s| s.borrow_mut().next_job()) else {
            return;
        };
        glib::spawn_future_local(async move {
            let read = key.clone();
            let loaded = gio::spawn_blocking(move || Loaded::read(&read)).await;
            let picture = loaded.ok().flatten().map(Loaded::into_pixbuf);
            let waiters = STATE.with(|s| s.borrow_mut().finish(key, picture.clone()));
            // No borrow is held here: a waiter may call `want` again.
            for waiter in waiters {
                waiter(picture.as_ref());
            }
            start();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Duration;

    fn key(path: &str, modified: u64) -> Key {
        Key {
            path: PathBuf::from(path),
            width: 320,
            height: 220,
            keep_shape: true,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(modified)),
        }
    }

    fn waiter() -> Option<Waiter> {
        Some(Box::new(|_: Option<&Pixbuf>| {}))
    }

    #[test]
    fn a_key_is_read_once_and_waits_for_its_read() {
        let mut state = State::default();
        let a = key("/w/a.jpg", 1);
        assert!(matches!(state.join(&a, &mut waiter()), Join::Waiting));
        assert!(matches!(state.join(&a, &mut waiter()), Join::Waiting));
        assert_eq!(state.waiting.len(), 1, "one read for two asks");
        assert_eq!(state.reading[&a].len(), 2, "both asks wait");
        assert_eq!(state.next_job(), Some(a.clone()));
        assert_eq!(state.next_job(), None, "nothing else is queued");
    }

    #[test]
    fn at_most_two_reads_run_and_they_start_in_order() {
        let mut state = State::default();
        let (a, b, c) = (key("/w/a.jpg", 1), key("/w/b.jpg", 1), key("/w/c.jpg", 1));
        for k in [&a, &b, &c] {
            state.join(k, &mut waiter());
        }
        assert_eq!(state.next_job(), Some(a.clone()));
        assert_eq!(state.next_job(), Some(b.clone()));
        assert_eq!(state.next_job(), None, "a third waits for a slot");
        let waiters = state.finish(a, None);
        assert_eq!(waiters.len(), 1);
        assert_eq!(state.next_job(), Some(c), "the freed slot starts the next");
    }

    #[test]
    fn a_cached_picture_answers_at_once_and_a_failure_is_cached_too() {
        let mut state = State::default();
        let a = key("/w/a.jpg", 1);
        state.join(&a, &mut waiter());
        state.next_job();
        state.finish(a.clone(), None);
        match state.join(&a, &mut waiter()) {
            Join::Cached(found) => assert!(found.is_none(), "a failed read is kept as None"),
            Join::Waiting => panic!("a cached key must not be read again"),
        }
        assert!(state.waiting.is_empty());
    }

    #[test]
    fn a_changed_file_replaces_its_old_entry() {
        let mut state = State::default();
        let old = key("/w/a.jpg", 1);
        let new = key("/w/a.jpg", 2);
        let other = key("/w/b.jpg", 1);
        for k in [&old, &other] {
            state.join(k, &mut waiter());
            state.next_job();
            state.finish(k.clone(), None);
        }
        state.join(&new, &mut waiter());
        state.next_job();
        state.finish(new.clone(), None);
        assert_eq!(state.cache.len(), 2, "the old time of a.jpg is gone");
        assert!(state.cache.contains_key(&new));
        assert!(state.cache.contains_key(&other), "other files stay");
    }

    #[test]
    fn a_waiter_gets_the_picture_it_asked_for() {
        let mut state = State::default();
        let a = key("/w/a.jpg", 1);
        let seen = Rc::new(Cell::new(false));
        let flag = seen.clone();
        let mut ready: Option<Waiter> = Some(Box::new(move |p: Option<&Pixbuf>| {
            flag.set(p.is_some());
        }));
        state.join(&a, &mut ready);
        assert!(ready.is_none(), "the waiter is taken by the queue");
        state.next_job();
        let picture = Pixbuf::new(Colorspace::Rgb, false, 8, 2, 2);
        assert!(picture.is_some(), "a small pixbuf");
        for waiter in state.finish(a, picture.clone()) {
            waiter(picture.as_ref());
        }
        assert!(seen.get(), "the waiter gets the picture that was read");
    }

    #[test]
    fn a_loaded_picture_keeps_its_pixels() {
        let pixbuf = Pixbuf::new(Colorspace::Rgb, true, 8, 3, 2).expect("a small pixbuf");
        pixbuf.fill(0x1122_3344);
        let back = Loaded::of(&pixbuf).into_pixbuf();
        assert_eq!((back.width(), back.height()), (3, 2));
        assert!(back.has_alpha());
        assert_eq!(back.rowstride(), pixbuf.rowstride());
        assert_eq!(
            back.read_pixel_bytes().as_ref(),
            pixbuf.read_pixel_bytes().as_ref()
        );
    }
}

//! One tab: a folder, a search in it or the files opened last, what is
//! chosen there, and the way back.

use std::collections::{BTreeSet, HashMap};
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use edel::i18n::tr;

use crate::folder::{self, By, Entry, News, Wake};
use crate::places;
use crate::seek::{self, Reach, Want};
use crate::views::{Shown, View, Views};

#[derive(Debug, Clone, PartialEq)]
pub enum Where {
    /// The page to start from: what was used last, the folders, the disks.
    Home,
    Folder(PathBuf),
    /// The files used last.
    Recent,
}

impl Where {
    /// What the names of its files hang off.
    pub fn base(&self) -> PathBuf {
        match self {
            Where::Folder(path) => path.clone(),
            Where::Home | Where::Recent => PathBuf::new(),
        }
    }

    pub fn name(&self) -> String {
        match self {
            Where::Home => tr("Home").into(),
            Where::Recent => tr("Recent").into(),
            Where::Folder(path) if *path == places::home() => tr("Home folder").into(),
            Where::Folder(path) if *path == places::trash() => tr("Trash").into(),
            Where::Folder(path) => match path.file_name() {
                Some(name) => name.to_string_lossy().into_owned(),
                None => tr("This computer").into(),
            },
        }
    }
}

/// What is searched for, and whether it goes on.
#[derive(Debug, Default)]
pub struct Find {
    pub want: Want,
    pub going: bool,
    began: Option<Instant>,
    /// How long it took.
    pub took: Duration,
    /// How its finds are shown, where a person changed that; it is never
    /// kept for the folder.
    pub shown: Option<Shown>,
    stop: Arc<AtomicBool>,
    /// Just opened, so it wants the keyboard.
    pub fresh: bool,
}

pub struct Tab {
    /// How the folder is shown.
    pub shown_as: Shown,
    pub at: Where,
    back: Vec<Where>,
    forward: Vec<Where>,
    pub all: Vec<Entry>,
    /// The places in `all` shown, in order.
    pub shown: Vec<u32>,
    /// The places in `all` that are chosen.
    pub chosen: BTreeSet<u32>,
    /// The place in `shown` the keyboard is at, and where a range began.
    pub cursor: Option<usize>,
    pub anchor: usize,
    /// The number of the reading waited for.
    pub number: u64,
    pub loading: bool,
    pub failed: Option<ErrorKind>,
    pub find: Option<Find>,
    /// How much is in the folders that were weighed, by their names.
    pub weights: HashMap<OsString, u64>,
    /// To choose once the folder is read, by name.
    keep: Vec<std::ffi::OsString>,
    /// To scroll the cursor into view, or a new folder to its top.
    pub reveal: bool,
    pub top: bool,
    /// The other half, where two folders stand side by side. The tab itself
    /// is always the half with the keyboard, on the right where `right`.
    pub beside: Option<Box<Tab>>,
    pub right: bool,
    /// Folders are shown in columns until a person chooses another view, and
    /// these are the ones beside the open folder.
    pub columns: bool,
    pub sides: Vec<Tab>,
}

/// What a reading needs from the window.
pub struct Reader {
    pub views: Views,
    pub out: Sender<News>,
    pub wake: Wake,
    pub next: u64,
}

impl Tab {
    pub fn new(at: Where) -> Tab {
        Tab {
            shown_as: Shown::default(),
            at,
            back: Vec::new(),
            forward: Vec::new(),
            all: Vec::new(),
            shown: Vec::new(),
            chosen: BTreeSet::new(),
            cursor: None,
            anchor: 0,
            number: 0,
            loading: false,
            failed: None,
            find: None,
            weights: HashMap::new(),
            keep: Vec::new(),
            reveal: false,
            top: false,
            beside: None,
            right: false,
            columns: false,
            sides: Vec::new(),
        }
    }

    /// Does `what` to both halves, or to the one there is, and to the
    /// folders in their columns.
    pub fn each(&mut self, what: &mut dyn FnMut(&mut Tab)) {
        what(self);
        self.sides.iter_mut().for_each(&mut *what);
        if let Some(other) = &mut self.beside {
            other.each(what);
        }
    }

    /// The half or the column that waits for the reading of this number.
    pub fn half(&mut self, number: u64) -> Option<&mut Tab> {
        if self.number == number {
            return Some(self);
        }
        let side = self.sides.iter_mut().find(|side| side.number == number);
        side.or_else(|| self.beside.as_mut()?.half(number))
    }

    /// Gives the keyboard to the right half, or to the left one.
    pub fn turn(&mut self, right: bool) {
        if self.right != right
            && let Some(mut other) = self.beside.take()
        {
            std::mem::swap(self, &mut *other);
            (self.beside, self.right) = (Some(other), right);
        }
    }

    pub fn can_go(&self, forward: bool) -> bool {
        !if forward { &self.forward } else { &self.back }.is_empty()
    }

    pub fn go(&mut self, to: Where) {
        if to != self.at {
            let left = std::mem::replace(&mut self.at, to);
            self.back.push(left.clone());
            self.forward.clear();
            self.leave(left);
        }
    }

    pub fn step(&mut self, forward: bool) -> bool {
        let (from, to) = match forward {
            true => (&mut self.forward, &mut self.back),
            false => (&mut self.back, &mut self.forward),
        };
        let Some(next) = from.pop() else { return false };
        let left = std::mem::replace(&mut self.at, next);
        to.push(left.clone());
        self.leave(left.clone());
        // The folder one comes out of is chosen, so the eye finds it.
        if let Where::Folder(path) = left {
            self.keep = path.file_name().map(Into::into).into_iter().collect();
            self.choose_kept();
        }
        true
    }

    /// To the folder this one is in.
    pub fn up(&mut self) -> bool {
        let Where::Folder(path) = &self.at else {
            return false;
        };
        let Some(parent) = path.parent() else {
            return false;
        };
        let (parent, name) = (parent.to_path_buf(), path.file_name().map(Into::into));
        self.go(Where::Folder(parent));
        self.keep = name.into_iter().collect();
        self.choose_kept();
        true
    }

    /// The folder `left` is no longer the open one. In columns both stay in
    /// view, so they change their places and nothing blinks.
    fn leave(&mut self, left: Where) {
        if !self.columns || self.seeking().is_some() {
            return self.clear();
        }
        let mut side = Tab::new(left);
        self.trade(&mut side);
        self.clear();
        let is_open = |one: &Tab| one.at == self.at;
        if let Some(at) = self.sides.iter().position(is_open) {
            let mut open = self.sides.swap_remove(at);
            self.trade(&mut open);
            self.top = false;
        }
        self.sides.push(side);
    }

    /// Gives what was read of its folder for what was read of another's.
    fn trade(&mut self, other: &mut Tab) {
        use std::mem::swap;
        swap(&mut self.all, &mut other.all);
        swap(&mut self.shown, &mut other.shown);
        swap(&mut self.weights, &mut other.weights);
        swap(&mut self.shown_as, &mut other.shown_as);
        swap(&mut self.number, &mut other.number);
        swap(&mut self.loading, &mut other.loading);
        swap(&mut self.failed, &mut other.failed);
    }

    fn clear(&mut self) {
        self.stop();
        self.all.clear();
        self.shown.clear();
        self.chosen.clear();
        self.cursor = None;
        self.keep.clear();
        self.weights.clear();
        self.top = true;
    }

    /// Ends a search.
    pub fn stop(&mut self) {
        if let Some(find) = self.find.take() {
            find.stop.store(true, Ordering::Relaxed);
        }
    }

    /// Reads the folder, and keeps what is chosen where it is still there.
    pub fn read(&mut self, reader: &mut Reader, hidden: bool) {
        reader.next += 1;
        self.shown_as = self.view(&reader.views);
        self.columns |= self.shown_as.view == View::Columns;
        self.number = reader.next;
        self.loading = true;
        if !self.chosen.is_empty() {
            let names = self
                .chosen
                .iter()
                .filter_map(|at| self.all.get(*at as usize));
            self.keep = names.map(|one| one.name.clone()).collect();
        }
        let (out, wake) = (reader.out.clone(), reader.wake.clone());
        if let Some(find) = &mut self.find {
            find.stop.store(true, Ordering::Relaxed);
            find.stop = Arc::default();
            if find.want.any() {
                find.going = true;
                find.began = Some(Instant::now());
                self.all.clear();
                self.shown.clear();
                self.chosen.clear();
                self.cursor = None;
                let mut want = find.want.clone();
                if matches!(self.at, Where::Home | Where::Recent) {
                    want.reach = Reach::Home;
                }
                return seek::search(
                    self.number,
                    self.at.base(),
                    want,
                    hidden,
                    find.stop.clone(),
                    out,
                    wake,
                );
            }
            find.going = false;
        }
        match &self.at {
            Where::Folder(path) => folder::read(self.number, path.clone(), out, wake),
            Where::Home => folder::read_recent(self.number, true, out, wake),
            Where::Recent => folder::read_recent(self.number, false, out, wake),
        }
    }

    /// Takes what a reading says.
    pub fn hear(&mut self, news: News, hidden: bool) {
        match news {
            News::Names(_, names) => {
                self.failed = None;
                // The sizes known already stay until the new ones come.
                let known: std::collections::HashMap<_, _> = match self.all.len() {
                    0 => Default::default(),
                    _ => self
                        .all
                        .drain(..)
                        .map(|one| (one.name, one.facts))
                        .collect(),
                };
                self.all = names;
                for one in &mut self.all {
                    one.facts = known.get(&one.name).copied().flatten();
                }
                self.loading = false;
                self.arrange(hidden);
            }
            News::Facts(_, facts) => {
                for (one, facts) in self.all.iter_mut().zip(facts) {
                    one.facts = facts;
                }
                if matches!(self.shown_as.sort, By::Size | By::Changed) {
                    self.arrange(hidden);
                }
            }
            News::Found(_, more, last) => {
                self.failed = None;
                if self.find.is_none() {
                    self.all.clear();
                }
                self.all.extend(more);
                if self.twice() {
                    // Set by set, as they were found.
                    self.keep.extend(self.names());
                } else if !matches!(self.at, Where::Home | Where::Recent)
                    || self.seeking().is_some()
                {
                    self.keep.extend(self.names());
                    folder::settle(&mut self.all);
                }
                self.loading = !last;
                if let Some(find) = &mut self.find {
                    find.going = !last;
                    find.took = find.began.map_or(Duration::ZERO, |at| at.elapsed());
                }
                self.arrange(hidden);
            }
            News::Failed(_, why) => {
                self.clear();
                self.loading = false;
                self.failed = Some(why);
            }
        }
    }

    /// The search under way, once anything is looked for.
    pub fn seeking(&self) -> Option<&Find> {
        self.find.as_ref().filter(|find| find.want.any())
    }

    /// Whether the home page is what is to be seen.
    pub fn on_page(&self) -> bool {
        self.at == Where::Home && self.seeking().is_none()
    }

    /// How it is to be shown: a search as a list, where each find has room
    /// for the folder it lies in.
    pub fn view(&self, views: &Views) -> Shown {
        match self.seeking() {
            Some(find) => find.shown.unwrap_or(Shown {
                view: View::List,
                row: 32,
                ..Shown::default()
            }),
            None => {
                let own = views.of(&self.at.base());
                match self.columns {
                    true => Shown {
                        view: View::Columns,
                        ..own
                    },
                    false => own,
                }
            }
        }
    }

    /// Whether files that are there twice are looked for.
    pub fn twice(&self) -> bool {
        self.seeking().is_some_and(|find| find.want.twice)
    }

    /// The places in `all` of what is there once more than needed: all but
    /// the first of each set.
    pub fn extra(&self) -> impl Iterator<Item = u32> {
        let sets = self.all.windows(2).zip(1..);
        sets.filter_map(|(two, at)| (two[0].set == two[1].set && two[1].set > 0).then_some(at))
    }

    /// Takes out of what was found what is there no more, and with it what
    /// is now there only once.
    pub fn drop_gone(&mut self, gone: &[PathBuf], hidden: bool) {
        self.keep = self.names();
        let base = self.at.base();
        self.all.retain(|one| {
            let path = base.join(&one.name);
            !gone.contains(&path) || path.symlink_metadata().is_ok()
        });
        if self.twice() {
            let mut many = HashMap::new();
            for one in &self.all {
                *many.entry(one.set).or_insert(0) += 1;
            }
            self.all.retain(|one| many[&one.set] > 1);
        }
        self.arrange(hidden);
    }

    fn names(&self) -> Vec<std::ffi::OsString> {
        let all = self
            .chosen
            .iter()
            .filter_map(|at| self.all.get(*at as usize));
        all.map(|one| one.name.clone()).collect()
    }

    /// Orders what is shown, and chooses again by name.
    pub fn arrange(&mut self, hidden: bool) {
        if self.keep.is_empty() {
            self.keep = self.names();
        }
        let newest = self.at == Where::Recent && self.find.is_none() || self.twice();
        self.shown = match newest {
            // The page shows them in its own way, so none of them is chosen.
            _ if self.on_page() => Vec::new(),
            true => (0..self.all.len() as u32).collect(),
            false => folder::order(
                &self.all,
                self.shown_as.sort,
                self.shown_as.down,
                hidden,
                &self.weights,
            ),
        };
        self.choose_kept();
    }

    /// Chooses what is kept by its name, where the folder is read already.
    fn choose_kept(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        let keep: std::collections::HashSet<_> =
            std::mem::take(&mut self.keep).into_iter().collect();
        self.chosen.clear();
        self.cursor = None;
        if keep.is_empty() {
            return;
        }
        for (at, one) in self.shown.iter().enumerate() {
            if keep.contains(&self.all[*one as usize].name) {
                self.chosen.insert(*one);
                self.cursor.get_or_insert(at);
            }
        }
        self.anchor = self.cursor.unwrap_or(0);
    }

    pub fn path(&self, one: u32) -> PathBuf {
        let name = self.all.get(one as usize).map(|one| Path::new(&one.name));
        self.at.base().join(name.unwrap_or(Path::new("")))
    }

    /// Chooses these, now or once the folder is read again.
    pub fn choose(&mut self, names: Vec<std::ffi::OsString>) {
        self.chosen.clear();
        self.keep = names;
        self.reveal = true;
    }

    /// A press on what is at `at` in the order shown.
    pub fn press(&mut self, at: usize, more: bool, range: bool) {
        let Some(one) = self.shown.get(at).copied() else {
            return;
        };
        if range {
            let (a, b) = (self.anchor.min(at), self.anchor.max(at));
            if !more {
                self.chosen.clear();
            }
            self.chosen.extend(self.shown.iter().take(b + 1).skip(a));
        } else {
            if !more {
                self.chosen.clear();
                self.chosen.insert(one);
            } else if !self.chosen.remove(&one) {
                self.chosen.insert(one);
            }
            self.anchor = at;
        }
        self.cursor = Some(at);
    }

    /// The keyboard goes `by` places on.
    pub fn walk(&mut self, by: isize, range: bool) {
        let last = self.shown.len().saturating_sub(1);
        let to = match self.cursor {
            None => 0,
            Some(at) => at.saturating_add_signed(by).min(last),
        };
        self.press(to, false, range);
        self.reveal = true;
    }

    /// To the first name after the cursor that begins with `typed`; a longer
    /// word may stay where it is.
    pub fn jump(&mut self, typed: &str) {
        let typed = typed.to_lowercase();
        let many = self.shown.len();
        let from = self
            .cursor
            .map_or(0, |at| at + usize::from(typed.chars().count() == 1));
        let starts = |at: &usize| {
            let one = &self.all[self.shown[*at] as usize];
            one.shown().to_lowercase().starts_with(&typed)
        };
        if let Some(at) = (0..many).map(|n| (from + n) % many).find(starts) {
            self.press(at, false, false);
            self.reveal = true;
        }
    }
}

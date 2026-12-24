//! Reads the computer once a second on a thread of its own, turns counters
//! into rates and hands the newest picture to the window, so reading never
//! holds a frame. Processes and connections cost most, so they are read
//! every other second. While the window cannot be seen (minimized, or on
//! another workspace) nothing is read but the list of windows, and when it
//! closes the thread ends: the Task Manager must not be what keeps a
//! computer busy. Quitting an app and switching to it happen here too,
//! since the windows are this thread's.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::apps::{self, Known};
use crate::connections::{self, share_rest};
use crate::ending::{self, How};
use crate::graphics;
use crate::machine::{self, Reading};
use crate::model::{
    Card, Counters, Group, Identity, Machine, Process, ProcessId, Sample, Section, Usage,
};
use crate::processes;
use crate::story::{Story, Teller};
use crate::windows::{Window, Windows};

/// Between two readings of the whole computer.
const TICK: Duration = Duration::from_secs(1);
/// Readings of the computer for each reading of the processes.
const TICKS_PER_ROUND: u32 = 2;
/// Until the second reading, so the first speeds show at once, and until the
/// processes are read again after one was asked to end.
const SOON: Duration = Duration::from_millis(400);
/// How long an app may take to quit before the window says it has not.
const PATIENCE: Duration = Duration::from_secs(5);

/// What the window asks for: an app by its group's key, or one process.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    SwitchTo(String),
    End(Target, How),
}

/// What to end: every process of a group, or one of them.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Target {
    Group(String),
    Process(ProcessId),
}

/// What the thread has found since the window last looked.
#[derive(Default)]
pub struct News {
    /// The newest picture and its sentence.
    pub sample: Option<(Sample, Story)>,
    /// The groups that were asked to quit and have not.
    pub stuck: Vec<String>,
    /// Why something asked for could not be done.
    pub problem: Option<String>,
    /// The settings files changed, so the look may have too.
    pub look: bool,
}

/// The thread, as the window sees it. Dropping it ends the thread.
pub struct Sampler {
    news: Arc<Mutex<News>>,
    asks: Sender<Ask>,
}

impl Sampler {
    /// Starts reading; `wake` tells the window that there is news. `app_id`
    /// is the window's own, to know when nobody can see it.
    pub fn start(app_id: &'static str, wake: impl Fn() + Send + 'static) -> Sampler {
        let news = Arc::new(Mutex::new(News::default()));
        let (asks, asked) = channel();
        let shared = Arc::clone(&news);
        // Without the thread the window stays empty, which its first line
        // says; there is nothing better to do for a computer out of threads.
        let _ = std::thread::Builder::new()
            .name("sampler".into())
            .stack_size(256 * 1024)
            .spawn(move || Worker::new(app_id, shared).run(&asked, &wake));
        Sampler { news, asks }
    }

    /// A sampler that reads nothing, and what it is asked, for the tests.
    #[cfg(test)]
    pub fn still(news: News) -> (Sampler, Receiver<Ask>) {
        let (asks, asked) = channel();
        let news = Arc::new(Mutex::new(news));
        (Sampler { news, asks }, asked)
    }

    /// Takes the news.
    pub fn news(&self) -> News {
        let mut news = self.news.lock().unwrap_or_else(PoisonError::into_inner);
        let stuck = news.stuck.clone();
        News {
            stuck,
            ..std::mem::take(&mut *news)
        }
    }

    /// Hands news to the window, for the tests.
    #[cfg(test)]
    pub fn tell(&self, news: News) {
        *self.news.lock().unwrap_or_else(PoisonError::into_inner) = news;
    }

    /// What tells the window, from any thread, that something could not be
    /// done; the settings are read again, as what was chosen may not stand.
    pub fn problem(&self) -> impl Fn(String) + Send + 'static {
        let news = Arc::clone(&self.news);
        move |problem| {
            let mut news = news.lock().unwrap_or_else(PoisonError::into_inner);
            (news.problem, news.look) = (Some(problem), true);
        }
    }

    pub fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

/// Something asked to quit, watched until it has.
struct Waiting {
    key: String,
    /// Its processes when it had no window; empty when its windows count.
    processes: Vec<ProcessId>,
    since: Instant,
}

struct Worker {
    app_id: &'static str,
    news: Arc<Mutex<News>>,
    me: u32,
    windows: Option<Windows>,
    known: Known,
    /// Windows' app ids the apps were read again for, each once.
    looked_for: HashSet<String>,
    processes: processes::Reader,
    connections: connections::Reader,
    graphics: graphics::Reader,
    rates: Rates,
    /// The last reading of the computer, and the one of the last round.
    tick: Option<(Instant, Reading)>,
    round: Option<(Instant, Reading)>,
    totals: (u64, u64),
    rest: ((u64, u64), Vec<String>),
    apps_unknown: bool,
    cards: Vec<Card>,
    groups: Vec<Group>,
    teller: Teller,
    waiting: Vec<Waiting>,
    look: Vec<Option<SystemTime>>,
}

impl Worker {
    fn new(app_id: &'static str, news: Arc<Mutex<News>>) -> Worker {
        // SAFETY: getuid has no arguments and cannot fail.
        let me = unsafe { libc::getuid() };
        let root = Path::new("/");
        Worker {
            app_id,
            news,
            me,
            windows: Windows::connect(),
            known: Known::read(),
            looked_for: HashSet::new(),
            processes: processes::Reader::new(root, me),
            connections: connections::Reader::new(root, me),
            graphics: graphics::Reader::new(root),
            rates: Rates::default(),
            tick: None,
            round: None,
            totals: (0, 0),
            rest: Default::default(),
            apps_unknown: false,
            cards: Vec::new(),
            groups: Vec::new(),
            teller: Teller::default(),
            waiting: Vec::new(),
            look: look_files(),
        }
    }

    fn run(mut self, asked: &Receiver<Ask>, wake: &dyn Fn()) {
        let mut ticks = 0;
        let mut next = Instant::now();
        loop {
            match asked.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(ask) => {
                    if self.answer(&ask) {
                        // Show what became of it soon, not at the next round.
                        (ticks, next) = (0, Instant::now() + SOON);
                    }
                    wake();
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            next = Instant::now() + TICK;
            let windows = self.windows.as_mut().map(Windows::list).unwrap_or_default();
            if !seen(&windows, self.app_id) {
                // Rates over the time away would say nothing about now.
                (self.tick, self.round, ticks) = (None, None, 0);
                continue;
            }
            let first = self.tick.is_none();
            let reading = machine::read(Path::new("/"));
            if ticks == 0 {
                self.round(&windows, &reading);
            }
            ticks = (ticks + 1) % TICKS_PER_ROUND;
            if first {
                (ticks, next) = (0, Instant::now() + SOON);
            }
            let machine = self.machine(reading);
            self.publish(machine);
            wake();
        }
    }

    /// The whole computer since the last tick.
    fn machine(&mut self, reading: Reading) -> Machine {
        let now = Instant::now();
        let mut machine = match &self.tick {
            Some((at, before)) => {
                let seconds = now.duration_since(*at).as_secs_f32();
                let machine = machine::rates(before, &reading, seconds);
                self.totals.0 += (machine.received as f32 * seconds) as u64;
                self.totals.1 += (machine.sent as f32 * seconds) as u64;
                machine
            }
            None => machine::rates(&reading, &reading, 0.0),
        };
        (machine.received_total, machine.sent_total) = self.totals;
        (machine.rest, machine.rest_from) = self.rest.clone();
        machine.apps_unknown = self.apps_unknown;
        machine.cards = self.cards.clone();
        self.tick = Some((now, reading));
        machine
    }

    /// Every process and connection since the last round.
    fn round(&mut self, windows: &[Window], reading: &Reading) {
        let now = Instant::now();
        let (seconds, ticks, whole) = match &self.round {
            Some((at, before)) => {
                let seconds = now.duration_since(*at).as_secs_f32();
                let machine = machine::rates(before, reading, seconds);
                let ticks = reading.all.1.saturating_sub(before.all.1);
                (seconds, ticks, (machine.received, machine.sent))
            }
            None => {
                self.rates = Rates::default();
                (0.0, 0, (0, 0))
            }
        };
        let read = self.processes.read(reading.swap_total > reading.swap_free);
        let mine: Vec<i32> = read
            .iter()
            .filter(|(_, identity, _)| identity.uid == self.me && !identity.kernel)
            .map(|(id, ..)| id.pid)
            .collect();
        let traffic = self.connections.read(&mine);
        let graphics = self.graphics.read(&mine, seconds);
        let mut processes = self.rates.turn(&read, ticks, seconds, &traffic.moved);
        if graphics.told {
            for process in &mut processes {
                let used = graphics.by_process.get(&process.id.pid);
                process.usage.graphics = Some(used.copied().unwrap_or(0.0));
            }
        }
        self.cards = graphics.cards;

        let ids: Vec<String> = windows.iter().map(|w| w.app_id.clone()).collect();
        if self.known.lacks(&ids) {
            let new = ids.iter().filter(|id| !self.looked_for.contains(*id));
            let new: Vec<String> = new.cloned().collect();
            if self.known.lacks(&new) {
                self.known = Known::read();
            }
            self.looked_for.extend(new);
        }
        self.groups = apps::group(processes, &ids, &self.known, self.me);
        let counted = (
            per_second(traffic.counted.0, seconds),
            per_second(traffic.counted.1, seconds),
        );
        self.rest = give_rest(&mut self.groups, share_rest(whole, counted), &traffic.udp);
        self.apps_unknown = traffic.unknown;
        self.round = Some((now, reading.clone()));

        let known = &self.known;
        let alive: HashSet<ProcessId> = read.iter().map(|(id, ..)| *id).collect();
        self.waiting.retain(|w| match w.processes.is_empty() {
            true => ids.iter().any(|id| known.shows(id, &w.key)),
            false => w.processes.iter().any(|id| alive.contains(id)),
        });
    }

    fn publish(&mut self, machine: Machine) {
        let sample = Sample {
            machine,
            groups: self.groups.clone(),
        };
        let story = self.teller.tell(&sample);
        let look = look_files();
        let mut news = self.news.lock().unwrap_or_else(PoisonError::into_inner);
        news.sample = Some((sample, story));
        news.stuck = (self.waiting.iter())
            .filter(|w| w.since.elapsed() >= PATIENCE)
            .map(|w| w.key.clone())
            .collect();
        news.look |= look != self.look;
        self.look = look;
    }

    /// Does what was asked; whether processes may have ended for it.
    fn answer(&mut self, ask: &Ask) -> bool {
        match ask {
            Ask::SwitchTo(key) => {
                let window = self.windows_of(key).into_iter().next();
                if let (Some(window), Some(windows)) = (window, self.windows.as_mut()) {
                    windows.activate(window.id);
                }
                false
            }
            Ask::End(target, how) => {
                self.end(target, *how);
                true
            }
        }
    }

    /// The windows of a group, those that can be seen first.
    fn windows_of(&mut self, key: &str) -> Vec<Window> {
        let mut windows = self.windows.as_mut().map(Windows::list).unwrap_or_default();
        windows.retain(|w| self.known.shows(&w.app_id, key));
        windows.sort_by_key(|w| !w.on_screen);
        windows
    }

    /// Ends a group or a process. An app asked to quit has its windows
    /// closed, as by their own buttons, so it can ask about unsaved work;
    /// one without a window gets the signal programs clean up on.
    fn end(&mut self, target: &Target, how: How) {
        let Some((key, processes)) = ends(&self.groups, target) else {
            return;
        };
        let whole = matches!(target, Target::Group(_));
        let windows = match whole && how == How::Ask {
            true => self.windows_of(&key),
            false => Vec::new(),
        };
        if whole {
            self.waiting.retain(|w| w.key != key);
        }
        let since = Instant::now();
        if let (false, Some(connection)) = (windows.is_empty(), self.windows.as_mut()) {
            for window in &windows {
                connection.close(window.id);
            }
            self.waiting.push(Waiting {
                key,
                processes: Vec::new(),
                since,
            });
            return;
        }
        if let Err(problem) = ending::end(Path::new("/"), &processes, how) {
            let mut news = self.news.lock().unwrap_or_else(PoisonError::into_inner);
            news.problem = Some(problem);
        } else if how == How::Ask {
            self.waiting.push(Waiting {
                key,
                processes,
                since,
            });
        }
    }
}

/// The group's key and the processes a target means, unless it is part of
/// the system: that is never ended from here, whatever the window asks.
fn ends(groups: &[Group], target: &Target) -> Option<(String, Vec<ProcessId>)> {
    let own = groups.iter().filter(|g| g.section != Section::System);
    match target {
        Target::Group(key) => own
            .into_iter()
            .find(|g| &g.key == key)
            .map(|g| (g.key.clone(), g.processes.iter().map(|p| p.id).collect())),
        Target::Process(id) => own
            .into_iter()
            .find(|g| g.processes.iter().any(|p| p.id == *id))
            .map(|g| (g.key.clone(), vec![*id])),
    }
}

/// Whether the window with this app id may be on a screen: it is when no
/// window of ours is known, as where the compositor does not tell.
fn seen(windows: &[Window], app_id: &str) -> bool {
    let mut own = windows.iter().filter(|w| w.app_id == app_id).peekable();
    own.peek().is_none() || own.any(|w| w.on_screen)
}

/// When the files the look is read from last changed.
fn look_files() -> Vec<Option<SystemTime>> {
    let files = [
        Some(edel::places::machine_settings()),
        edel::places::person_settings(),
    ];
    let changed = |path: std::path::PathBuf| std::fs::metadata(path).ok()?.modified().ok();
    files.map(|path| path.and_then(changed)).to_vec()
}

fn per_second(bytes: u64, seconds: f32) -> u64 {
    match seconds > 0.0 {
        true => (bytes as f64 / f64::from(seconds)) as u64,
        false => 0,
    }
}

/// Gives the traffic no connection explains to the one app that can have
/// made it, marked as worked out. With several such apps nobody can tell
/// which it was: it stays with the computer, with their names.
fn give_rest(
    groups: &mut [Group],
    rest: (u64, u64),
    holders: &HashSet<i32>,
) -> ((u64, u64), Vec<String>) {
    if rest == (0, 0) {
        return Default::default();
    }
    let mut able: Vec<&mut Group> = (groups.iter_mut())
        .filter(|g| g.section != Section::System)
        .filter(|g| g.processes.iter().any(|p| holders.contains(&p.id.pid)))
        .collect();
    if let [group] = able.as_mut_slice() {
        let process = (group.processes.iter_mut()).find(|p| holders.contains(&p.id.pid));
        for usage in [Some(&mut group.usage), process.map(|p| &mut p.usage)]
            .into_iter()
            .flatten()
        {
            usage.received = usage.received.saturating_add(rest.0);
            usage.sent = usage.sent.saturating_add(rest.1);
            usage.about = true;
        }
        return Default::default();
    }
    (rest, able.iter().map(|g| g.name.clone()).collect())
}

/// Each process's counters of the last round, to tell what it used since.
#[derive(Default)]
struct Rates {
    last: Option<HashMap<ProcessId, Counters>>,
}

impl Rates {
    /// What each process uses now. `ticks` is the processor time of the
    /// whole computer since the last round, busy or not, on every core, so
    /// the shares add up to the computer's own. A process new since then
    /// did all it has done in that time. The first round has no rates.
    fn turn(
        &mut self,
        read: &[(ProcessId, Arc<Identity>, Counters)],
        ticks: u64,
        seconds: f32,
        moved: &HashMap<i32, (u64, u64)>,
    ) -> Vec<Process> {
        let ended = self.ended(read);
        let zero = Counters {
            disk: Some((0, 0)),
            ..Counters::default()
        };
        let processes = (read.iter())
            .map(|(id, identity, now)| {
                let before = match &self.last {
                    Some(last) => last.get(id).copied().unwrap_or(zero),
                    None => *now,
                };
                let busy = now.ticks.saturating_sub(before.ticks);
                let processor = match ticks {
                    0 => 0.0,
                    all => (busy as f64 / all as f64 * 100.0).min(100.0) as f32,
                };
                // Only where the process's disk use may be read at all.
                let disk = now.disk.map(|(read, written)| {
                    let (r, w) = before.disk.unwrap_or((read, written));
                    let (er, ew) = ended.get(id).copied().unwrap_or((0, 0));
                    let read = read.saturating_sub(r).saturating_sub(er);
                    let written = written.saturating_sub(w).saturating_sub(ew);
                    per_second(read.saturating_add(written), seconds)
                });
                let (received, sent) = moved.get(&id.pid).copied().unwrap_or((0, 0));
                Process {
                    id: *id,
                    parent: now.parent,
                    identity: Arc::clone(identity),
                    threads: now.threads,
                    usage: Usage {
                        processor,
                        memory: now.memory,
                        disk,
                        received: per_second(received, seconds),
                        sent: per_second(sent, seconds),
                        about: false,
                        graphics: None,
                    },
                }
            })
            .collect();
        self.last = Some(read.iter().map(|(id, _, now)| (*id, *now)).collect());
        processes
    }

    /// The disk counters of processes that ended since the last round, by
    /// the living process above them. The kernel adds an ended child's whole
    /// life to its parent's counters; what the child had done by the last
    /// round was shown then, so it is taken off the parent's growth.
    fn ended(
        &self,
        read: &[(ProcessId, Arc<Identity>, Counters)],
    ) -> HashMap<ProcessId, (u64, u64)> {
        let mut ended: HashMap<ProcessId, (u64, u64)> = HashMap::new();
        let Some(last) = &self.last else {
            return ended;
        };
        let living: HashSet<ProcessId> = read.iter().map(|(id, ..)| *id).collect();
        let by_pid: HashMap<i32, ProcessId> = last.keys().map(|id| (id.pid, *id)).collect();
        for (id, counters) in last.iter().filter(|(id, _)| !living.contains(id)) {
            let Some(disk) = counters.disk else {
                continue;
            };
            // At most as many steps as there are processes, whatever the
            // parents say.
            let mut above = *counters;
            for _ in 0..last.len() {
                let Some(parent) = by_pid.get(&above.parent).filter(|p| *p != id) else {
                    break;
                };
                if living.contains(parent) {
                    let sum = ended.entry(*parent).or_default();
                    *sum = (sum.0.saturating_add(disk.0), sum.1.saturating_add(disk.1));
                    break;
                }
                above = last[parent];
            }
        }
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Read = (ProcessId, Arc<Identity>, Counters);

    fn one(pid: i32, parent: i32, ticks: u64, disk: Option<(u64, u64)>) -> Read {
        let id = ProcessId { pid, started: 7 };
        let counters = Counters {
            parent,
            ticks,
            memory: 100,
            threads: 1,
            disk,
        };
        (id, Arc::default(), counters)
    }

    fn still() -> HashMap<i32, (u64, u64)> {
        HashMap::new()
    }

    #[test]
    fn the_first_round_has_memory_and_no_rates() {
        let read = [one(5, 1, 900, Some((10, 10)))];
        let now = Rates::default().turn(&read, 0, 0.0, &still());
        assert_eq!(now[0].usage.processor, 0.0);
        assert_eq!(now[0].usage.memory, 100);
        assert_eq!(now[0].usage.disk, Some(0));
    }

    #[test]
    fn rates_are_shares_of_the_computer_and_bytes_a_second() {
        let mut rates = Rates::default();
        rates.turn(&[one(5, 1, 900, Some((10, 10)))], 0, 0.0, &still());
        let read = [
            one(5, 1, 950, Some((1010, 2010))),
            one(6, 5, 20, Some((400, 0))),
            one(7, 1, 0, None),
        ];
        let moved = HashMap::from([(5, (8000, 200))]);
        let now = rates.turn(&read, 400, 2.0, &moved);
        assert_eq!(now[0].usage.processor, 12.5);
        assert_eq!(now[0].usage.disk, Some(1500));
        assert_eq!((now[0].usage.received, now[0].usage.sent), (4000, 100));
        // New since the last round: all it did was done in this one.
        assert_eq!(now[1].usage.processor, 5.0);
        assert_eq!(now[1].usage.disk, Some(200));
        assert_eq!(now[2].usage.disk, None);
    }

    #[test]
    fn a_child_that_ended_is_not_counted_again_in_its_parent() {
        let mut rates = Rates::default();
        let before = [
            one(5, 1, 0, Some((100, 0))),
            one(6, 5, 0, Some((1000, 0))),
            one(7, 6, 0, Some((5000, 0))),
        ];
        rates.turn(&before, 0, 0.0, &still());
        // Both ended: the kernel put their lives on 5, with 300 done since.
        let now = rates.turn(&[one(5, 1, 0, Some((6400, 0)))], 100, 1.0, &still());
        assert_eq!(now[0].usage.disk, Some(300));
    }

    fn group(key: &str, section: Section, pid: i32) -> Group {
        let (id, identity, _) = one(pid, 1, 0, None);
        Group {
            key: key.into(),
            name: key.to_uppercase(),
            note: String::new(),
            icon: None,
            section,
            usage: Usage::default(),
            processes: vec![Process {
                id,
                parent: 1,
                identity,
                threads: 1,
                usage: Usage::default(),
            }],
        }
    }

    #[test]
    fn traffic_nobody_counted_goes_to_the_only_app_that_can_have_made_it() {
        let mut groups = [
            group("call", Section::Apps, 5),
            group("game", Section::Apps, 6),
            group("system:sound", Section::System, 7),
        ];
        let rest = give_rest(&mut groups, (900, 80), &HashSet::from([5, 7]));
        assert_eq!(rest, ((0, 0), Vec::new()));
        assert_eq!(groups[0].usage.received, 900);
        assert_eq!(groups[0].processes[0].usage.sent, 80);
        assert!(groups[0].usage.about);
        assert_eq!(groups[2].usage.received, 0);

        let rest = give_rest(&mut groups, (900, 80), &HashSet::from([5, 6]));
        assert_eq!(rest.0, (900, 80));
        assert_eq!(rest.1, ["CALL", "GAME"]);
        assert_eq!(groups[1].usage.received, 0);
    }

    #[test]
    fn the_system_is_never_ended() {
        let groups = [
            group("game", Section::Apps, 6),
            group("system:sound", Section::System, 7),
        ];
        let id = |pid| ProcessId { pid, started: 7 };
        let game = Some(("game".to_string(), vec![id(6)]));
        assert_eq!(ends(&groups, &Target::Group("game".into())), game);
        assert_eq!(ends(&groups, &Target::Process(id(6))), game);
        assert_eq!(ends(&groups, &Target::Group("system:sound".into())), None);
        assert_eq!(ends(&groups, &Target::Process(id(7))), None);
    }

    #[test]
    fn nothing_is_read_while_the_window_cannot_be_seen() {
        let window = |app_id: &str, on_screen| Window {
            app_id: app_id.into(),
            on_screen,
            ..Window::default()
        };
        assert!(seen(&[], "me"));
        assert!(seen(&[window("other", false)], "me"));
        assert!(seen(&[window("me", true)], "me"));
        assert!(!seen(&[window("me", false), window("other", true)], "me"));
    }
}

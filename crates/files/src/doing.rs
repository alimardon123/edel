//! The jobs under way, each on a thread of its own. Long ones wait for each
//! other, as two copies at once only make a disk slower. All run to their
//! end, also when the window closes.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::disk::{Progress, Why};
use crate::folder::Wake;
use crate::jobs::{self, Answer, Job, Question, Report};

/// How far back the speed is looked at.
const LOOK_BACK: Duration = Duration::from_secs(8);

enum Said {
    Question(Question),
    Done(Report),
}

type Task = Box<dyn FnOnce() + Send>;

pub struct Running {
    pub job: Job,
    pub progress: Arc<Progress>,
    /// What it waits for the person to answer.
    pub question: Option<Question>,
    pub since: Instant,
    said: Receiver<Said>,
    /// The answer, and whether it is for all the others too.
    say: Sender<(Answer, bool)>,
    past: VecDeque<(Instant, u64)>,
}

impl Running {
    pub fn answer(&mut self, answer: Answer, all: bool) {
        self.question = None;
        let _ = self.say.send((answer, all));
    }

    pub fn paused(&self) -> bool {
        self.progress.pause.load(Relaxed)
    }

    pub fn pause(&self) {
        self.progress.pause.fetch_xor(true, Relaxed);
    }

    pub fn stop(&mut self) {
        self.progress.stop.store(true, Relaxed);
        if self.question.is_some() {
            self.answer(Answer::Stop, true);
        }
    }

    /// The bytes or files done, and all of them; 0 while they are counted.
    pub fn far(&self) -> (u64, u64) {
        let (done, total) = (
            self.progress.done.load(Relaxed),
            self.progress.total.load(Relaxed),
        );
        (done.min(total), total)
    }

    /// About how long it still takes, once there is a speed to tell by.
    pub fn left(&mut self, now: Instant) -> Option<Duration> {
        let (done, total) = self.far();
        if self
            .past
            .back()
            .is_none_or(|(at, _)| now - *at > Duration::from_millis(400))
        {
            self.past.push_back((now, done));
        }
        while self.past.len() > 2 && now - self.past[0].0 > LOOK_BACK {
            self.past.pop_front();
        }
        let (at, was) = *self.past.front()?;
        let took = (now - at).as_secs_f64();
        if took < 1.5 || done <= was {
            return None;
        }
        let speed = (done - was) as f64 / took;
        Some(Duration::from_secs_f64((total - done) as f64 / speed))
    }
}

pub struct Doing {
    pub all: Vec<Running>,
    long: Option<Sender<Task>>,
    threads: Vec<JoinHandle<()>>,
    wake: Wake,
}

impl Doing {
    pub fn new(wake: Wake) -> Doing {
        Doing {
            all: Vec::new(),
            long: None,
            threads: Vec::new(),
            wake,
        }
    }

    pub fn start(&mut self, job: Job) {
        let (to_window, said) = channel();
        let (say, answers) = channel::<(Answer, bool)>();
        let progress = Arc::new(Progress::default());
        let long = is_long(&job);
        let task = {
            let (job, progress, wake) = (job.clone(), progress.clone(), self.wake.clone());
            move || {
                // One for files and one for folders, once it is for all.
                let mut settled = [None; 2];
                let mut ask = |question: &Question| {
                    let kind = usize::from(question.folders);
                    if let Some(answer) = settled[kind] {
                        return answer;
                    }
                    let _ = to_window.send(Said::Question(question.clone()));
                    wake();
                    // Nobody is there to ask any more: nothing is replaced.
                    let (answer, all) = answers.recv().unwrap_or((Answer::Skip, true));
                    if all {
                        settled[kind] = Some(answer);
                    }
                    answer
                };
                let report = jobs::run(job, &progress, &mut ask);
                let _ = to_window.send(Said::Done(report));
                wake();
            }
        };
        self.all.push(Running {
            job,
            progress,
            question: None,
            since: Instant::now(),
            said,
            say,
            past: VecDeque::new(),
        });
        self.threads.retain(|thread| !thread.is_finished());
        if !long {
            self.threads.push(std::thread::spawn(task));
            return;
        }
        let line = self.long.get_or_insert_with(|| {
            let (line, tasks) = channel::<Task>();
            self.threads.push(std::thread::spawn(move || {
                tasks.into_iter().for_each(|task| task())
            }));
            line
        });
        let _ = line.send(Box::new(task));
    }

    /// Takes in what the jobs say; gives back those that ended.
    pub fn hear(&mut self) -> Vec<(Job, Report)> {
        let mut ended = Vec::new();
        self.all.retain_mut(|one| {
            loop {
                match one.said.try_recv() {
                    Ok(Said::Question(question)) => one.question = Some(question),
                    Ok(Said::Done(report)) => {
                        ended.push((one.job.clone(), report));
                        return false;
                    }
                    Err(TryRecvError::Empty) => return true,
                    // It fell over, which is a mistake of ours.
                    Err(TryRecvError::Disconnected) => {
                        let report = Report {
                            stopped: true,
                            ..Report::default()
                        };
                        ended.push((one.job.clone(), report));
                        return false;
                    }
                }
            }
        });
        ended
    }
}

impl Drop for Doing {
    fn drop(&mut self) {
        // Those that ask hear that nobody is there; one that waits goes on.
        for one in &self.all {
            one.progress.pause.store(false, Relaxed);
        }
        self.all.clear();
        self.long = None;
        lock(&GOING_ON).append(&mut self.threads);
    }
}

/// The jobs whose window is gone.
static GOING_ON: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Waits until what was begun is whole. Only once the toolkit has ended: a
/// closed window stays on the screen until then.
pub fn finish() {
    let threads = std::mem::take(&mut *lock(&GOING_ON));
    for thread in threads {
        let _ = thread.join();
    }
}

/// Whether bytes are to be copied, or a lot deleted.
fn is_long(job: &Job) -> bool {
    match job {
        Job::Copy { .. } | Job::Delete(_) => true,
        Job::Move { what, to } => what.iter().any(|one| !one_disk(one, to)),
        _ => false,
    }
}

/// Whether both are on one disk, so that a move is only a new name.
pub fn one_disk(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let disk = |path: &Path| Some(path.symlink_metadata().ok()?.dev());
    disk(a).is_some() && disk(a) == disk(b)
}

/// What the person hears about a job that could not do everything.
pub fn troubles(report: &Report) -> Vec<(PathBuf, Why)> {
    let told = report.left.iter().filter(|(_, why)| *why != Why::Stopped);
    told.cloned().collect()
}

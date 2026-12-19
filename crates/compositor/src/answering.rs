//! Whether apps answer (M8.53b): when the person clicks a window or
//! types into it, or asks it to close, the compositor pings its app over
//! xdg-shell, at most once a second, and an app that has not answered
//! after [`WAIT`] is not responding. Its title bar says so, shell-ui is
//! told (`edel_shell_v1.not_responding`) so the app's own menu offers
//! Force quit, and the first answer takes it all back. Nothing is pinged
//! while nobody uses a window, so an idle desktop stays asleep.
//!
//! Force quit (`edel_shell_v1.force_quit`) ends only the process behind
//! a window found not responding: TERM, then KILL after [`GRACE`] if it is
//! still there. Never a process group: an app started by shell-ui shares
//! shell-ui's group, and ending that would end the shell (Reliable).

use std::time::{Duration, Instant};

use edel::i18n::tr;
use rustix::process::{Pid, Signal, kill_process};
use smithay::desktop::Window;
use smithay::reexports::calloop::timer::{TimeoutAction, Timer};
use smithay::reexports::wayland_server::{Client, Resource};
use smithay::utils::SERIAL_COUNTER;
use smithay::wayland::shell::xdg::ShellClient;

use crate::state::Edel;

/// How long an app has to answer a ping.
pub const WAIT: Duration = Duration::from_secs(5);
/// How long a forced app has to end after TERM before KILL.
pub const GRACE: Duration = Duration::from_secs(3);
/// The least time between two pings of one app.
const EVERY: Duration = Duration::from_secs(1);

/// One app asked whether it answers: its shell client, its windows' app
/// id, when it was last pinged, whether that ping waits for its answer
/// and whether it is not responding.
pub struct Asked {
    client: ShellClient,
    /// Its Wayland client, whose process a force quit ends.
    wl: Option<Client>,
    app_id: String,
    sent: Instant,
    waiting: bool,
    stuck: bool,
}

/// The apps asked, kept while they live.
#[derive(Default)]
pub struct Answering(Vec<Asked>);

impl Answering {
    /// Whether the app behind `client` does not respond.
    pub fn stuck(&self, client: &ShellClient) -> bool {
        self.0.iter().any(|a| a.stuck && a.client == *client)
    }
}

/// The words a title bar shows for a window whose app does not respond.
pub fn stuck_title(title: &str) -> String {
    let words = tr("Not responding");
    if title.is_empty() {
        words.to_string()
    } else {
        format!("{title} ({words})")
    }
}

impl Edel {
    /// The person used `window` (a click, a key, a close): its app is
    /// pinged, unless it was pinged less than a second ago or a ping waits.
    pub fn ping(&mut self, window: &Window) {
        let Some(toplevel) = window.toplevel() else {
            return;
        };
        let client = toplevel.client();
        let wl = toplevel.wl_surface().client();
        let app_id = crate::decoration::app_id(window);
        let now = Instant::now();
        self.answering.0.retain(|a| a.client.alive());
        if let Some(asked) = self.answering.0.iter().find(|a| a.client == client) {
            if asked.waiting || now.duration_since(asked.sent) < EVERY {
                return;
            }
        }
        // An app waiting for a frame callback cannot answer (M8.72).
        self.frame_unseen(window, std::time::Duration::ZERO);
        if client.send_ping(SERIAL_COUNTER.next_serial()).is_err() {
            return;
        }
        match self.answering.0.iter_mut().find(|a| a.client == client) {
            Some(asked) => {
                asked.sent = now;
                asked.waiting = true;
            }
            None => self.answering.0.push(Asked {
                client,
                wl,
                app_id,
                sent: now,
                waiting: true,
                stuck: false,
            }),
        }
        if let Some(handle) = &self.handle {
            let _ = handle.insert_source(Timer::from_duration(WAIT), |_, _, state: &mut Edel| {
                state.answer_due();
                TimeoutAction::Drop
            });
        }
    }

    /// `client` answered: a waiting ping ends, and an app that did not
    /// respond does again.
    pub fn ponged(&mut self, client: &ShellClient) {
        let Some(asked) = self.answering.0.iter_mut().find(|a| a.client == *client) else {
            return;
        };
        asked.waiting = false;
        if asked.stuck {
            asked.stuck = false;
            let app_id = asked.app_id.clone();
            eprintln!("edel-compositor: {app_id} answers again");
            self.tell_not_responding(&app_id, false);
            self.dirty = true;
        }
    }

    /// The pings sent [`WAIT`] ago or more and still waiting: their apps
    /// do not respond.
    fn answer_due(&mut self) {
        let now = Instant::now();
        let mut found = Vec::new();
        for asked in &mut self.answering.0 {
            if asked.waiting && !asked.stuck && now.duration_since(asked.sent) >= WAIT {
                asked.stuck = true;
                found.push(asked.app_id.clone());
            }
        }
        for app_id in found {
            eprintln!("edel-compositor: {app_id} not responding");
            self.tell_not_responding(&app_id, true);
            self.dirty = true;
        }
    }

    /// Ends the processes behind the windows with app id `app_id` found
    /// not responding: TERM now, KILL after [`GRACE`] if they are still
    /// there. A window that answers, or a process that is the compositor
    /// itself, is left alone.
    pub fn force_quit(&mut self, app_id: &str) {
        let own = rustix::process::getpid();
        let mut pids: Vec<Pid> = Vec::new();
        for asked in self
            .answering
            .0
            .iter()
            .filter(|a| a.stuck && a.app_id == app_id)
        {
            let Some(client) = &asked.wl else {
                continue;
            };
            let Ok(credentials) = client.get_credentials(&self.display) else {
                continue;
            };
            let Some(pid) = Pid::from_raw(credentials.pid) else {
                continue;
            };
            if pid != own && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        if pids.is_empty() {
            eprintln!("edel-compositor: force quit {app_id} refused, it answers");
            return;
        }
        for &pid in &pids {
            eprintln!(
                "edel-compositor: force quit {app_id}, pid {}",
                pid.as_raw_nonzero()
            );
            let _ = kill_process(pid, Signal::TERM);
        }
        if let Some(handle) = &self.handle {
            let _ = handle.insert_source(Timer::from_duration(GRACE), move |_, _, _: &mut Edel| {
                for &pid in &pids {
                    // Gone already: nothing to end.
                    if kill_process(pid, Signal::KILL).is_ok() {
                        eprintln!(
                            "edel-compositor: force quit killed pid {}",
                            pid.as_raw_nonzero()
                        );
                    }
                }
                TimeoutAction::Drop
            });
        }
    }

    /// The title bar's words for `window`: its title, or with
    /// "(Not responding)" after it while its app does not answer.
    pub fn bar_title(&self, window: &Window) -> String {
        let title = crate::decoration::title(window);
        match window.toplevel() {
            Some(toplevel) if self.answering.stuck(&toplevel.client()) => stuck_title(&title),
            _ => title,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stuck_window_s_title_says_so() {
        assert_eq!(stuck_title("Files"), "Files (Not responding)");
        assert_eq!(stuck_title(""), "Not responding");
    }
}

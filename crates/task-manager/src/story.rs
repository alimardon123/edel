//! The line at the top of the window: one sentence about what matters most
//! now, such as which app keeps the processor busy, so a person does not
//! have to read the numbers to know. The rules are tried in order and the
//! first that fits is said; a problem must last three samples in a row
//! before it is named, so a short spike does not alarm anyone. Names of
//! apps come before names of the system's parts: a system part is named
//! only when no app uses a quarter of what the machine uses.

use edel::i18n::{tr, trf};

use crate::model::{Group, Machine, Sample, Section};
use crate::words;

/// What the window shows at the top: a title, one line under it, and
/// whether everything is fine (`calm`), which the window draws quieter.
#[derive(Debug, Clone, PartialEq)]
pub struct Story {
    pub title: String,
    pub line: String,
    pub calm: bool,
}

/// Samples in a row a problem must last before it is named.
const SAMPLES: u8 = 3;
/// Percent of the processor, from which it counts as busy.
const BUSY_PROCESSOR: f32 = 85.0;
/// Percent of the time a disk has work, from which it counts as busy.
const BUSY_DISK: f32 = 90.0;
/// Bytes a second from which an app counts as downloading or uploading,
/// and the network as busy with no app known.
const TRAFFIC: u64 = 500_000;
/// Memory that is free below this share of the total is nearly full.
const FULL_MEMORY: f64 = 0.08;
/// The share of the machine's use one app needs to be named before the
/// system's parts are.
const SHARE_TO_NAME: f64 = 0.25;

/// Tells the story from one sample to the next: it remembers how many
/// samples in a row the processor and the disk have been busy.
#[derive(Default)]
pub struct Teller {
    busy_processor: u8,
    busy_disk: u8,
}

impl Teller {
    /// What to say about `sample`. Both counters are moved first, whichever
    /// rule then fits, so each one counts every sample it has seen.
    pub fn tell(&mut self, sample: &Sample) -> Story {
        let m = &sample.machine;
        self.busy_processor = count(self.busy_processor, m.processor >= BUSY_PROCESSOR);
        self.busy_disk = count(self.busy_disk, m.disk_busy >= BUSY_DISK);
        let groups = &sample.groups;

        let free = m.memory_total.saturating_sub(m.memory_used);
        if m.memory_total > 0
            && (free as f64) < m.memory_total as f64 * FULL_MEMORY
            && let Some(g) = top(groups, &|g| g.usage.memory as f64, m.memory_used as f64)
        {
            return Story {
                title: tr("Memory is nearly full").to_string(),
                line: trf(
                    "{name} holds the most, {size} of {total}. Quitting it frees memory at once.",
                    &[
                        ("name", &g.name),
                        ("size", &words::size(g.usage.memory)),
                        ("total", &words::size(m.memory_total)),
                    ],
                ),
                calm: false,
            };
        }

        if self.busy_processor >= SAMPLES
            && let Some(g) = top(
                groups,
                &|g| f64::from(g.usage.processor),
                f64::from(m.processor),
            )
        {
            return Story {
                title: trf("{name} is keeping the processor busy", &[("name", &g.name)]),
                line: trf(
                    "It uses {n} percent of it.",
                    &[("n", &format!("{:.0}", g.usage.processor))],
                ),
                calm: false,
            };
        }

        if self.busy_disk >= SAMPLES {
            let moved = m.read.saturating_add(m.written);
            let line = match top(groups, &|g| g.usage.disk.unwrap_or(0) as f64, moved as f64) {
                Some(g) => trf(
                    "{name} reads and writes the most, {rate}.",
                    &[
                        ("name", &g.name),
                        ("rate", &words::rate(g.usage.disk.unwrap_or(0))),
                    ],
                ),
                None => tr("The system is reading and writing.").to_string(),
            };
            return Story {
                title: tr("The disk is busy").to_string(),
                line,
                calm: false,
            };
        }

        let apps = || groups.iter().filter(|g| g.section != Section::System);
        if let Some(g) = apps()
            .filter(|g| g.usage.received >= TRAFFIC)
            .max_by_key(|g| g.usage.received)
        {
            return Story {
                title: trf("{name} is downloading", &[("name", &g.name)]),
                line: with_room(words::rate(g.usage.received), m),
                calm: false,
            };
        }
        if let Some(g) = apps()
            .filter(|g| g.usage.sent >= TRAFFIC && g.usage.sent > g.usage.received)
            .max_by_key(|g| g.usage.sent)
        {
            return Story {
                title: trf("{name} is uploading", &[("name", &g.name)]),
                line: with_room(words::rate(g.usage.sent), m),
                calm: false,
            };
        }

        let no_app_moves = apps().all(|g| g.usage.received == 0 && g.usage.sent == 0);
        if m.received.saturating_add(m.sent) >= TRAFFIC && no_app_moves {
            return Story {
                title: tr("Something is using the network").to_string(),
                line: trf(
                    "{down} down, {up} up.",
                    &[
                        ("down", &words::rate(m.received)),
                        ("up", &words::rate(m.sent)),
                    ],
                ),
                calm: false,
            };
        }

        Story {
            title: tr("Everything is running smoothly").to_string(),
            line: trf(
                "The processor is at {n} percent and {free} of memory is free.",
                &[
                    ("n", &format!("{:.0}", m.processor)),
                    ("free", &words::size(free)),
                ],
            ),
            calm: true,
        }
    }
}

/// A speed, and that the computer has room for more where it does: under
/// half its processor and three quarters of its memory in use.
fn with_room(rate: String, m: &Machine) -> String {
    let memory = m.memory_used as f64 <= m.memory_total as f64 * 0.75;
    if m.processor < 50.0 && memory && m.memory_total > 0 {
        return trf(
            "{rate}. This computer has plenty of room for more.",
            &[("rate", &rate)],
        );
    }
    rate
}

/// The counter after one sample: one more while the limit holds, none once
/// a sample is under it.
fn count(counter: u8, over: bool) -> u8 {
    if over { counter.saturating_add(1) } else { 0 }
}

/// The group that uses most, as `value` measures it, of `whole`. An app
/// is named when it uses a quarter of `whole` or more; a system part only
/// when no app does. A group that uses nothing is never named.
fn top<'a>(groups: &'a [Group], value: &dyn Fn(&Group) -> f64, whole: f64) -> Option<&'a Group> {
    let most = |apps_only: bool| {
        groups
            .iter()
            .filter(|g| !apps_only || g.section != Section::System)
            .filter(|g| value(g) > 0.0)
            .fold(None::<&Group>, |best, g| match best {
                Some(b) if value(b) >= value(g) => Some(b),
                _ => Some(g),
            })
    };
    match most(true) {
        Some(app) if value(app) >= whole * SHARE_TO_NAME => Some(app),
        _ => most(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Usage;

    fn group(name: &str, section: Section, processor: f32, memory: u64) -> Group {
        Group {
            key: name.to_lowercase(),
            name: name.to_string(),
            note: String::new(),
            icon: None,
            section,
            usage: Usage {
                processor,
                memory,
                ..Usage::default()
            },
            processes: Vec::new(),
        }
    }

    fn sample(machine: Machine, groups: Vec<Group>) -> Sample {
        Sample { machine, groups }
    }

    fn calm_machine() -> Machine {
        Machine {
            processor: 10.0,
            memory_used: 4 << 30,
            memory_total: 16 << 30,
            ..Machine::default()
        }
    }

    #[test]
    fn a_quiet_machine_is_said_to_run_smoothly() {
        let story = Teller::default().tell(&sample(calm_machine(), Vec::new()));
        assert_eq!(story.title, "Everything is running smoothly");
        assert_eq!(
            story.line,
            "The processor is at 10 percent and 12 GB of memory is free."
        );
        assert!(story.calm);
    }

    #[test]
    fn nearly_full_memory_names_the_app_holding_most() {
        let machine = Machine {
            memory_used: 15 << 30,
            ..calm_machine()
        };
        let groups = vec![
            group("Browser", Section::Apps, 1.0, 9 << 30),
            group("Desktop", Section::System, 1.0, 2 << 30),
        ];
        let story = Teller::default().tell(&sample(machine, groups));
        assert_eq!(story.title, "Memory is nearly full");
        assert_eq!(
            story.line,
            "Browser holds the most, 9.0 GB of 16 GB. Quitting it frees memory at once."
        );
        assert!(!story.calm);
    }

    #[test]
    fn a_system_part_is_named_only_when_no_app_uses_a_quarter() {
        let busy = Machine {
            processor: 90.0,
            ..calm_machine()
        };
        let mut teller = Teller::default();
        let quarter = |a: f32, s: f32| {
            vec![
                group("Editor", Section::Apps, a, 0),
                group("Desktop", Section::System, s, 0),
            ]
        };
        // Nothing for two samples; on the third the busy process is named.
        let groups = quarter(10.0, 80.0);
        for _ in 0..2 {
            assert!(teller.tell(&sample(busy.clone(), groups.clone())).calm);
        }
        let story = teller.tell(&sample(busy.clone(), groups));
        assert_eq!(story.title, "Desktop is keeping the processor busy");
        assert_eq!(story.line, "It uses 80 percent of it.");

        // An app above a quarter is named instead of the system.
        let mut teller = Teller::default();
        let groups = quarter(60.0, 30.0);
        let mut story = None;
        for _ in 0..3 {
            story = Some(teller.tell(&sample(busy.clone(), groups.clone())));
        }
        assert_eq!(story.unwrap().title, "Editor is keeping the processor busy");
    }

    #[test]
    fn a_busy_spell_is_named_on_the_third_sample_and_a_break_starts_again() {
        let busy = Machine {
            processor: 86.0,
            ..calm_machine()
        };
        let groups = vec![group("Editor", Section::Apps, 86.0, 0)];
        let mut teller = Teller::default();
        assert!(teller.tell(&sample(busy.clone(), groups.clone())).calm);
        assert!(teller.tell(&sample(busy.clone(), groups.clone())).calm);
        let calm = Machine {
            processor: 20.0,
            ..calm_machine()
        };
        assert!(teller.tell(&sample(calm, groups.clone())).calm);
        assert!(teller.tell(&sample(busy.clone(), groups.clone())).calm);
        assert!(teller.tell(&sample(busy.clone(), groups.clone())).calm);
        assert_eq!(
            teller.tell(&sample(busy, groups)).title,
            "Editor is keeping the processor busy"
        );
    }

    #[test]
    fn a_busy_disk_names_the_app_or_says_the_system_is() {
        let disk = Machine {
            disk_busy: 95.0,
            read: 40_000_000,
            written: 2_000_000,
            ..calm_machine()
        };
        let mut teller = Teller::default();
        let mut story = None;
        let groups = vec![group("Backup", Section::Apps, 1.0, 0)];
        let mut with_rate = groups.clone();
        with_rate[0].usage.disk = Some(42_000_000);
        for _ in 0..3 {
            story = Some(teller.tell(&sample(disk.clone(), with_rate.clone())));
        }
        let story = story.unwrap();
        assert_eq!(story.title, "The disk is busy");
        assert_eq!(story.line, "Backup reads and writes the most, 42.0 MB/s.");

        let mut teller = Teller::default();
        let mut story = None;
        for _ in 0..3 {
            story = Some(teller.tell(&sample(disk.clone(), groups.clone())));
        }
        assert_eq!(story.unwrap().line, "The system is reading and writing.");
    }

    #[test]
    fn traffic_names_the_app_downloading_or_uploading() {
        let mut down = group("Video", Section::Apps, 1.0, 0);
        down.usage.received = 2_000_000;
        let story = Teller::default().tell(&sample(calm_machine(), vec![down]));
        assert_eq!(story.title, "Video is downloading");
        assert_eq!(
            story.line,
            "2.0 MB/s. This computer has plenty of room for more."
        );

        let busy = Machine {
            processor: 70.0,
            ..calm_machine()
        };
        let mut up = group("Backup", Section::Apps, 1.0, 0);
        up.usage.sent = 600_000;
        up.usage.received = 100_000;
        let story = Teller::default().tell(&sample(busy, vec![up.clone()]));
        assert_eq!(story.title, "Backup is uploading");
        assert_eq!(story.line, "600 KB/s");

        // Receiving at least as much is downloading, which is named first.
        up.usage.received = 700_000;
        let story = Teller::default().tell(&sample(calm_machine(), vec![up]));
        assert_eq!(story.title, "Backup is downloading");
    }

    #[test]
    fn network_traffic_with_no_known_app_is_something_else() {
        let machine = Machine {
            received: 800_000,
            sent: 100_000,
            ..calm_machine()
        };
        let story = Teller::default().tell(&sample(machine.clone(), Vec::new()));
        assert_eq!(story.title, "Something is using the network");
        assert_eq!(story.line, "800 KB/s down, 100 KB/s up.");

        // An app that moves traffic is the one to name, so nothing is said
        // about an unknown user of the network.
        let app = {
            let mut g = group("Mail", Section::Apps, 1.0, 0);
            g.usage.received = 1000;
            g
        };
        assert!(Teller::default().tell(&sample(machine, vec![app])).calm);
    }

    #[test]
    fn the_counters_count_only_samples_over_their_limit() {
        assert_eq!(count(2, true), 3);
        assert_eq!(count(255, true), 255);
        assert_eq!(count(2, false), 0);
    }
}

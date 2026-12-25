//! The one moving line of an install or an update of apps (roadmap M10.24):
//! a bar, the percent, the speed and the time left. On a terminal Flatpak's
//! own output is read and drawn as that line, which goes away when the work
//! is done; anywhere else Flatpak runs as it does for scripts, with one
//! plain line for each thing it does.
//!
//! Only numbers are read from what Flatpak prints, never its words, as
//! those are in the person's language.

use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use edel::i18n::{tr, trf};

use crate::update::run;

/// How many characters wide the bar is, and the most a label takes, so the
/// line fits a terminal of 80 columns.
const BAR: usize = 24;
const LABEL: usize = 20;

/// Whether a moving line can be drawn.
fn moves() -> bool {
    io::stdout().is_terminal() && std::env::var("TERM").is_ok_and(|t| t != "dumb")
}

/// Runs the Flatpak command `flatpak`, an install or an update with no
/// `--noninteractive`, showing how far it is after `label`. Not on a
/// terminal it prints Flatpak's own lines, or with `quiet` none.
pub(crate) fn show(flatpak: &mut Command, label: &str, quiet: bool) -> Result<()> {
    if !moves() {
        if quiet {
            flatpak.stdout(Stdio::null());
        }
        return run(flatpak.arg("--noninteractive"));
    }
    let mut child = flatpak
        .arg("-y")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("could not start flatpak")?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    // What went wrong waits, so that it does not land in the moving line.
    let said = thread::spawn(move || {
        let mut text = Vec::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_end(&mut text);
        }
        text
    });
    let mut progress = Progress::default();
    let started = Instant::now();
    draw(&line(label, 0.0, "", None));
    let mut stdout = stdout.map(BufReader::new);
    let mut bytes = Vec::new();
    while let Some(stdout) = &mut stdout {
        bytes.clear();
        // Bytes, as an app's name may be no UTF-8.
        if !stdout.read_until(b'\n', &mut bytes).is_ok_and(|n| n > 0) {
            break;
        }
        if progress.read(&String::from_utf8_lossy(&bytes)) {
            let left = left(started.elapsed(), progress.whole);
            draw(&line(label, progress.whole, &progress.speed, left));
        }
    }
    let status = child.wait().context("could not wait for flatpak")?;
    draw("");
    io::stderr().write_all(&said.join().unwrap_or_default())?;
    if !status.success() {
        bail!(
            "{}",
            trf(
                "{program} stopped with code {code}",
                &[
                    ("program", "flatpak"),
                    (
                        "code",
                        &status.code().map_or("none".into(), |c| c.to_string())
                    ),
                ]
            )
        );
    }
    Ok(())
}

/// Runs `wait`, which takes a while, under a moving line that says `label`
/// and how long it has taken, on a terminal; elsewhere it only runs `wait`.
pub(crate) fn waiting<T>(label: &str, wait: impl FnOnce() -> T) -> T {
    if !moves() {
        return wait();
    }
    let done = AtomicBool::new(false);
    let started = Instant::now();
    let out = thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                draw(&format!("{label}  {}", time(started.elapsed())));
                thread::sleep(Duration::from_millis(100));
            }
        });
        let out = wait();
        done.store(true, Ordering::Relaxed);
        out
    });
    draw("");
    out
}

/// Puts `text` in place of the line the cursor is on.
pub(crate) fn draw(text: &str) {
    print!("\r\x1b[K{text}");
    let _ = io::stdout().flush();
}

/// How far a Flatpak command is, from what it prints: first a table of what
/// it does, each thing with the most it downloads, then a line such as
/// `Installing 1/2… ███▌  45%  2.0 MB/s` each time that changes.
#[derive(Debug, Default)]
struct Progress {
    /// The bytes each thing downloads at most, in the table's order
    sizes: Vec<f64>,
    /// How much of everything is done, from 0 to 1; it never goes back
    whole: f64,
    /// Flatpak's own words for the speed, such as `2.0 MB/s`
    speed: String,
}

impl Progress {
    /// Takes in one line; true when it says how far Flatpak is.
    fn read(&mut self, line: &str) -> bool {
        if let Some(size) = row(line) {
            self.sizes.push(size);
            return false;
        }
        let Some((at, of)) = line.split_whitespace().find_map(step) else {
            return false;
        };
        let (part, speed) = percent(line).unwrap_or_default();
        // A small app beside its large libraries is a small part of the
        // work. Without the sizes each thing counts the same.
        let weight = |n: usize| match self.sizes.get(n) {
            Some(size) if self.sizes.len() == of => size.max(1.0),
            _ => 1.0,
        };
        let before: f64 = (0..at - 1).map(weight).sum();
        let all: f64 = (0..of).map(weight).sum();
        let now = (before + weight(at - 1) * part) / all;
        self.whole = self.whole.max(now.min(1.0));
        self.speed = speed;
        true
    }
}

/// The bytes at the end of a row of the table, such as
/// ` 1.\t   \torg.gnome.Calculator\tstable\ti\tedel\t< 173.7 kB`; none for
/// any other line, and 0 for a row whose size does not read.
fn row(line: &str) -> Option<f64> {
    let (number, rest) = line.trim_start().split_once('\t')?;
    number.trim().strip_suffix('.')?.parse::<usize>().ok()?;
    let size = rest.rsplit('\t').next()?;
    let mut parts = size
        .trim_start_matches(|c: char| !c.is_ascii_digit())
        .split_whitespace();
    let number = parts
        .next()
        .and_then(|n| n.replace(',', ".").parse::<f64>().ok())
        .unwrap_or_default();
    let unit = match parts.next().and_then(|u| u.chars().next()) {
        Some('k' | 'K') => 1e3,
        Some('M') => 1e6,
        Some('G') => 1e9,
        _ => 1.0,
    };
    Some(number * unit)
}

/// `1/2…` as the first of two things.
fn step(word: &str) -> Option<(usize, usize)> {
    let (at, of) = word
        .trim_end_matches(|c: char| !c.is_ascii_digit())
        .split_once('/')?;
    let (at, of) = (at.parse().ok()?, of.parse().ok()?);
    (1..=of).contains(&at).then_some((at, of))
}

/// The percent in a line, from 0 to 1, and the speed after it. Some
/// languages write the sign first.
fn percent(line: &str) -> Option<(f64, String)> {
    let digit = |c: char| c.is_ascii_digit();
    let (before, after) = line.split_once('%')?;
    let before = before.trim_end();
    let digits = &before[before.trim_end_matches(digit).len()..];
    let (digits, speed) = if digits.is_empty() {
        let rest = after.trim_start_matches(digit);
        (&after[..after.len() - rest.len()], rest)
    } else {
        (digits, after)
    };
    let part = digits.parse::<f64>().ok()? / 100.0;
    // The first moment has a speed of nothing, which says nothing.
    let speed = speed.trim();
    let speed = match speed.starts_with("0 ") {
        true => String::new(),
        false => speed.replace('\u{a0}', " "),
    };
    Some((part.min(1.0), speed))
}

/// How long the rest takes at the pace so far, in whole seconds; none while
/// it is too early to say, or less than a second.
fn left(elapsed: Duration, whole: f64) -> Option<Duration> {
    if elapsed < Duration::from_secs(1) || whole < 0.05 {
        return None;
    }
    let seconds = elapsed.mul_f64((1.0 - whole) / whole).as_secs();
    (seconds > 0).then(|| Duration::from_secs(seconds))
}

/// The whole line: `Calculator  ██████▌────  45%  2.0 MB/s  12 s left`.
pub(crate) fn line(label: &str, whole: f64, speed: &str, left: Option<Duration>) -> String {
    let mut name: String = label.chars().take(LABEL).collect();
    if name.len() < label.len() {
        name.pop();
        name.push('…');
    }
    let full = (whole * BAR as f64).floor() as usize;
    let bar = "█".repeat(full) + &"░".repeat(BAR - full);
    let percent = (whole * 100.0).floor();
    let mut line = format!("{name}  {bar}  {percent:>3}%");
    if !speed.is_empty() {
        line += &format!("  {speed}");
    }
    if let Some(left) = left {
        line += &format!("  {}", trf("{time} left", &[("time", &time(left))]));
    }
    line
}

/// A time as people say it: `2.8 s`, `45 s` or `3 min`.
pub(crate) fn time(time: Duration) -> String {
    let seconds = time.as_secs_f64();
    let (count, unit) = match seconds {
        // Whole seconds as they are, `9 s`.
        s if s < 9.95 && s.fract() > 0.0 => (format!("{s:.1}"), tr("s")),
        s if s < 90.0 => (format!("{s:.0}"), tr("s")),
        s => (format!("{:.0}", s / 60.0), tr("min")),
    };
    format!("{count} {unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Flatpak 1.18.6 printed for an install, less the empty lines.
    const SAID: &str = "Looking for matches…
Required runtime for org.gnome.Calculator/x86_64/stable (runtime/org.gnome.Calculator.Libs/x86_64/3.25) found in remote edel
org.gnome.Calculator permissions:
    ipc\tnetwork\twayland\tdri
 1.\t   \torg.gnome.Calculator.Libs\t3.25\ti\tedel\t< 198.6\u{a0}MB
 2.\t   \torg.gnome.Calculator\tstable\ti\tedel\t< 173.7\u{a0}kB
Installing 1/2…
Installing 1/2…                        0%  0 bytes/s
Installing 1/2… █████████             45%  2.0\u{a0}MB/s
Installing 1/2… ███████▊              38%  2.2\u{a0}MB/s
Installing 1/2… ████████████████████ 100%  1.3\u{a0}MB/s
Installing 2/2…
Installing 2/2… ████████████████████ 100%
Installation complete.";

    #[test]
    fn the_whole_moves_by_size_and_never_back() {
        let mut progress = Progress::default();
        let mut seen = Vec::new();
        for line in SAID.lines() {
            if progress.read(line) {
                seen.push((
                    (progress.whole * 100.0).round() as u32,
                    progress.speed.clone(),
                ));
            }
        }
        let speeds = ["", "", "2.0 MB/s", "2.2 MB/s", "1.3 MB/s", "", ""];
        let wholes = [0, 0, 45, 45, 100, 100, 100];
        let wanted: Vec<(u32, String)> = wholes.into_iter().zip(speeds.map(String::from)).collect();
        assert_eq!(seen, wanted);
        assert_eq!(progress.sizes, [198.6e6, 173.7e3]);
    }

    #[test]
    fn without_sizes_each_thing_counts_the_same() {
        let mut progress = Progress::default();
        assert!(progress.read("Wird installiert 2/4… ██ 50%  1,0 MB/s"));
        assert_eq!(progress.whole, 0.375);
        // A language that writes the sign first, and lines that are none.
        assert!(progress.read("Kuruluyor 3/4… %50  1,0 MB/s"));
        assert_eq!(
            (progress.whole, progress.speed.as_str()),
            (0.625, "1,0 MB/s")
        );
        assert!(!progress.read("org.a.App/x86_64/stable 5/4 is 100% there"));
    }

    #[test]
    fn the_line_is_never_wider_than_a_terminal() {
        let short = line("Calculator", 0.5, "2.0 MB/s", Some(Duration::from_secs(12)));
        assert_eq!(
            short,
            "Calculator  ████████████░░░░░░░░░░░░   50%  2.0 MB/s  12 s left"
        );
        let long = line(
            "A photo editor with a very long name",
            0.999,
            "999.9 MB/s",
            Some(Duration::from_secs(3000)),
        );
        assert!(long.starts_with("A photo editor with…  "), "{long}");
        assert!(long.contains(" 99%"), "{long}");
        assert!(long.chars().count() < 80, "{long}");
    }

    #[test]
    fn the_time_left_is_said_only_when_it_can_be_known() {
        let seconds = Duration::from_secs;
        assert_eq!(left(seconds(10), 0.25), Some(seconds(30)));
        assert_eq!(left(seconds(10), 0.01), None);
        assert_eq!(left(Duration::from_millis(200), 0.5), None);
        assert_eq!(left(seconds(10), 0.99), None);
        assert_eq!(left(seconds(10), 1.0), None);
        assert_eq!(time(Duration::from_millis(2840)), "2.8 s");
        assert_eq!(time(Duration::from_millis(9970)), "10 s");
        assert_eq!(time(seconds(200)), "3 min");
    }
}

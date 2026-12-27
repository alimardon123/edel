//! The shell's marks (OSC 133) found in what it prints, and the list
//! of commands they make. Pure: no toolkit and no pty; the callers say what
//! time it is, but for the clock's own time of a command's start.

use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime};

use edel::i18n::trf;

const ESC: u8 = 0x1b;
const BEL: u8 = 0x07;
const CAN: u8 = 0x18;
const SUB: u8 = 0x1a;
/// The first bytes of an OSC's text that are kept; the rest is passed over.
const KEPT: usize = 32;

/// One mark a shell prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// `A`: the prompt starts.
    Prompt,
    /// `B`: the prompt ends and the person's text starts.
    Input,
    /// `C`: the command starts.
    Run,
    /// `D`: the command ended, with its exit code when the shell gave one.
    Done(Option<i32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    /// An ESC outside an OSC: the next byte says what it starts.
    Esc,
    /// Inside an OSC, its text being kept.
    Osc,
    /// Inside an OSC, after an ESC: a backslash ends it.
    OscEsc,
}

/// Finds marks in a stream of bytes. It keeps its place between calls, so a
/// sequence cut anywhere is still found.
#[derive(Debug, Clone, Default)]
pub struct Scanner {
    state: State,
    text: Vec<u8>,
}

impl Scanner {
    /// Reads the next bytes and returns each mark with the index just after
    /// its last byte, in order.
    pub fn scan(&mut self, bytes: &[u8]) -> Vec<(usize, Mark)> {
        let mut found = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            match self.state {
                // Jump straight to the next ESC: most output has none.
                State::Idle => match bytes[i..].iter().position(|&b| b == ESC) {
                    Some(at) => {
                        self.state = State::Esc;
                        i += at + 1;
                    }
                    None => break,
                },
                State::Esc => {
                    let b = bytes[i];
                    i += 1;
                    match b {
                        b']' => {
                            self.text.clear();
                            self.state = State::Osc;
                        }
                        ESC => {}
                        _ => self.state = State::Idle,
                    }
                }
                State::Osc => {
                    let b = bytes[i];
                    i += 1;
                    match b {
                        BEL => self.close(i, &mut found),
                        ESC => self.state = State::OscEsc,
                        // A cancel ends the OSC with nothing.
                        CAN | SUB => {
                            self.text.clear();
                            self.state = State::Idle;
                        }
                        _ => {
                            if self.text.len() < KEPT {
                                self.text.push(b);
                            }
                        }
                    }
                }
                State::OscEsc => {
                    let b = bytes[i];
                    if b == b'\\' {
                        i += 1;
                        self.close(i, &mut found);
                    } else {
                        // The ESC ended the OSC and starts a new sequence;
                        // this byte is read as its second byte, not skipped.
                        self.state = State::Esc;
                    }
                }
            }
        }
        found
    }

    /// Ends the OSC at `at`, keeping its mark if it is one of ours.
    fn close(&mut self, at: usize, found: &mut Vec<(usize, Mark)>) {
        if let Some(mark) = read(&self.text) {
            found.push((at, mark));
        }
        self.text.clear();
        self.state = State::Idle;
    }
}

/// The mark in an OSC's text, `133;X[;params]`, or None for anything else.
fn read(text: &[u8]) -> Option<Mark> {
    let rest = text.strip_prefix(b"133;")?;
    let (&kind, after) = rest.split_first()?;
    // The letter must end there or be followed by parameters.
    if !matches!(after.first(), None | Some(b';')) {
        return None;
    }
    match kind {
        b'A' => Some(Mark::Prompt),
        b'B' => Some(Mark::Input),
        b'C' => Some(Mark::Run),
        b'D' => {
            let params = after.strip_prefix(b";").unwrap_or(b"");
            let first = params.split(|&b| b == b';').next().unwrap_or(&[]);
            let code = std::str::from_utf8(first)
                .ok()
                .and_then(|s| s.parse::<i32>().ok());
            Some(Mark::Done(code))
        }
        _ => None,
    }
}

/// One command: the prompt it ran at, where its output starts, when it
/// started and when and how it ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Command<P> {
    /// Where the prompt was drawn.
    pub prompt: P,
    /// Where it was drawn first, when it was drawn again under a list of
    /// what Tab found: what lies between is no other command's.
    pub first: Option<P>,
    /// Where the person's text starts, when the shell gave a `B` mark.
    pub input: Option<P>,
    /// Where the output starts; None when the shell gave no `C` mark.
    pub output: Option<P>,
    /// When the person sent the line, or the command ran if that is unknown.
    pub started: Instant,
    /// The same by the clock, which goes on while the computer sleeps.
    pub clock: SystemTime,
    /// When it ended and its exit code, once it has ended.
    pub ended: Option<(Instant, Option<i32>)>,
}

impl<P> Command<P> {
    /// How long it ran, up to `now` while it still runs.
    pub fn took(&self, now: Instant) -> Duration {
        let end = self.ended.map_or(now, |(at, _)| at);
        end.saturating_duration_since(self.started)
    }

    /// Whether it ended with an exit code other than 0.
    pub fn failed(&self) -> bool {
        matches!(self.ended, Some((_, Some(code))) if code != 0)
    }
}

/// The commands of one shell, with the prompt that waits for the next.
#[derive(Debug, Clone)]
pub struct Commands<P> {
    /// How many ended commands are kept.
    most: usize,
    /// Oldest first; only the last can still be running.
    list: VecDeque<Command<P>>,
    /// The prompt waiting for a command now, and where it was drawn first.
    prompt: Option<P>,
    first: Option<P>,
    /// Where the text typed at it starts.
    input: Option<P>,
    /// When the person sent a line at the waiting prompt.
    entered: Option<Instant>,
}

impl<P> Commands<P> {
    /// An empty list that keeps `most` ended commands.
    pub fn new(most: usize) -> Self {
        Self {
            most,
            list: VecDeque::new(),
            prompt: None,
            first: None,
            input: None,
            entered: None,
        }
    }

    /// Takes one mark that the shell printed at `at`, at time `now`.
    pub fn mark(&mut self, mark: Mark, at: P, now: Instant) {
        match mark {
            Mark::Prompt => {
                // A command still running lost its end mark; it ends here.
                self.end_running(now, None);
                let before = self.prompt.replace(at);
                self.first = self.first.take().or(before);
                self.input = None;
                self.entered = None;
            }
            Mark::Input => self.input = Some(at),
            Mark::Run => {
                if let Some(prompt) = self.prompt.take() {
                    let started = self.entered.take().unwrap_or(now);
                    self.list.push_back(Command {
                        prompt,
                        first: self.first.take(),
                        input: self.input.take(),
                        output: Some(at),
                        started,
                        clock: SystemTime::now(),
                        ended: None,
                    });
                }
            }
            Mark::Done(code) => {
                if self.running().is_some() {
                    self.end_running(now, code);
                } else if let Some(started) = self.entered.take() {
                    // No `C` came (bash prints none for a comment or a
                    // syntax error): the line was a command all the same.
                    if let Some(prompt) = self.prompt.take() {
                        self.list.push_back(Command {
                            prompt,
                            first: self.first.take(),
                            input: self.input.take(),
                            output: None,
                            started,
                            clock: SystemTime::now(),
                            ended: Some((now, code)),
                        });
                    }
                }
            }
        }
        self.trim();
    }

    /// The person sent a line at the waiting prompt, at `now`. A later
    /// line's time replaces an earlier one's.
    pub fn enter(&mut self, now: Instant) {
        if self.prompt.is_some() {
            self.entered = Some(now);
        }
    }

    /// The commands that started, oldest first.
    pub fn list(&self) -> impl DoubleEndedIterator<Item = &Command<P>> {
        self.list.iter()
    }

    /// The prompt waiting for a command now.
    pub fn prompt(&self) -> Option<&P> {
        self.prompt.as_ref()
    }

    /// Where that prompt was drawn first, when it was drawn again.
    pub fn first(&self) -> Option<&P> {
        self.first.as_ref()
    }

    /// Where what is typed at that prompt starts.
    pub fn input(&self) -> Option<&P> {
        self.input.as_ref()
    }

    /// The command that started and has not ended.
    pub fn running(&self) -> Option<&Command<P>> {
        self.list.back().filter(|c| c.ended.is_none())
    }

    /// The most recent command that ended.
    pub fn last_ended(&self) -> Option<&Command<P>> {
        self.list.iter().rev().find(|c| c.ended.is_some())
    }

    /// Forgets the ended commands that `keep` says no to: what a cleared
    /// screen no longer shows. The waiting prompt and a running command stay.
    pub fn retain(&mut self, keep: impl Fn(&P) -> bool) {
        self.list.retain(|c| c.ended.is_none() || keep(&c.prompt));
    }

    /// Ends the running command, if there is one.
    fn end_running(&mut self, now: Instant, code: Option<i32>) {
        if let Some(c) = self.list.back_mut().filter(|c| c.ended.is_none()) {
            c.ended = Some((now, code));
        }
    }

    /// Drops the oldest ended commands beyond `most`.
    fn trim(&mut self) {
        let mut ended = self.list.iter().filter(|c| c.ended.is_some()).count();
        while ended > self.most {
            match self.list.iter().position(|c| c.ended.is_some()) {
                Some(at) => {
                    self.list.remove(at);
                    ended -= 1;
                }
                None => break,
            }
        }
    }
}

/// A duration as people read it: `0.01 s`, `1.2 s`, `12 s`, `3 min 5 s`,
/// `2 h 4 min`. Rounded first, so it never prints `60 s` or `60 min`.
pub fn took_text(took: Duration) -> String {
    let secs = took.as_secs_f64();
    if secs < 0.095 {
        let hundredths = (secs * 100.0).round().max(1.0);
        return trf("{n} s", &[("n", &format!("{:.2}", hundredths / 100.0))]);
    }
    let tenths = (secs * 10.0).round();
    if tenths < 100.0 {
        return trf("{n} s", &[("n", &format!("{:.1}", tenths / 10.0))]);
    }
    let whole = secs.round() as u64;
    if whole < 60 {
        return trf("{n} s", &[("n", &whole.to_string())]);
    }
    if whole < 3600 {
        let (m, s) = (whole / 60, whole % 60);
        return if s == 0 {
            trf("{m} min", &[("m", &m.to_string())])
        } else {
            trf(
                "{m} min {s} s",
                &[("m", &m.to_string()), ("s", &s.to_string())],
            )
        };
    }
    let minutes = (secs / 60.0).round() as u64;
    let (h, m) = (minutes / 60, minutes % 60);
    if m == 0 {
        trf("{h} h", &[("h", &h.to_string())])
    } else {
        trf(
            "{h} h {m} min",
            &[("h", &h.to_string()), ("m", &m.to_string())],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(bytes: &[u8]) -> Vec<(usize, Mark)> {
        Scanner::default().scan(bytes)
    }

    fn osc(body: &str) -> Vec<u8> {
        format!("\x1b]{body}\x07").into_bytes()
    }

    #[test]
    fn bel_and_st_both_end_a_mark() {
        assert_eq!(one(b"\x1b]133;A\x07"), vec![(8, Mark::Prompt)]);
        assert_eq!(one(b"\x1b]133;C\x1b\\"), vec![(9, Mark::Run)]);
    }

    #[test]
    fn each_letter_maps_to_its_mark() {
        assert_eq!(one(&osc("133;A")), vec![(8, Mark::Prompt)]);
        assert_eq!(one(&osc("133;B")), vec![(8, Mark::Input)]);
        assert_eq!(one(&osc("133;C")), vec![(8, Mark::Run)]);
        assert_eq!(one(&osc("133;D")), vec![(8, Mark::Done(None))]);
    }

    #[test]
    fn done_reads_its_code() {
        let code = |body: &str| one(&osc(body))[0].1;
        assert_eq!(code("133;D;0"), Mark::Done(Some(0)));
        assert_eq!(code("133;D;7"), Mark::Done(Some(7)));
        assert_eq!(code("133;D;-3"), Mark::Done(Some(-3)));
        assert_eq!(code("133;D;7;aid=1"), Mark::Done(Some(7)));
        assert_eq!(code("133;D;"), Mark::Done(None));
        assert_eq!(code("133;D;abc"), Mark::Done(None));
        assert_eq!(code("133;D"), Mark::Done(None));
    }

    #[test]
    fn other_osc_and_letters_are_ignored() {
        assert!(one(&osc("133;P")).is_empty());
        assert!(one(&osc("133;N")).is_empty());
        assert!(one(&osc("133;Z")).is_empty());
        assert!(one(&osc("133;Ax")).is_empty());
        assert!(one(&osc("133;Dx")).is_empty());
        assert!(one(&osc("0;title")).is_empty());
        assert!(one(&osc("13;A")).is_empty());
        assert!(one(b"\x1b]133\x07").is_empty());
    }

    #[test]
    fn can_and_sub_end_an_osc_with_nothing() {
        assert!(one(b"\x1b]133;A\x18").is_empty());
        assert!(one(b"\x1b]133;A\x1a").is_empty());
        let mut s = Scanner::default();
        assert!(s.scan(b"\x1b]133;A\x18").is_empty());
        assert_eq!(s.scan(b"\x1b]133;B\x07"), vec![(8, Mark::Input)]);
    }

    #[test]
    fn esc_inside_an_osc_starts_a_new_sequence() {
        assert_eq!(one(b"\x1b]1\x1b]133;A\x07"), vec![(11, Mark::Prompt)]);
        assert_eq!(one(b"\x1b]1\x1b\x1b]133;A\x07"), vec![(12, Mark::Prompt)]);
    }

    #[test]
    fn a_cut_between_esc_and_backslash_is_found() {
        let mut s = Scanner::default();
        assert!(s.scan(b"\x1b]133;C\x1b").is_empty());
        assert_eq!(s.scan(b"\\"), vec![(1, Mark::Run)]);
    }

    #[test]
    fn a_cut_between_esc_and_bracket_is_found() {
        let mut s = Scanner::default();
        assert!(s.scan(b"\x1b").is_empty());
        assert_eq!(s.scan(b"]133;A\x07"), vec![(7, Mark::Prompt)]);
    }

    #[test]
    fn eight_bit_c1_is_not_recognised() {
        // 0x9d is a UTF-8 continuation byte in other text.
        assert!(one(b"\x9d133;A\x07").is_empty());
    }

    #[test]
    fn a_long_parameter_is_passed_over() {
        let mut long = b"\x1b]133;C;".to_vec();
        long.extend(std::iter::repeat_n(b'x', 1000));
        long.push(BEL);
        assert_eq!(one(&long), vec![(long.len(), Mark::Run)]);

        let mut done = b"\x1b]133;D;0;".to_vec();
        done.extend(std::iter::repeat_n(b'9', 1000));
        done.push(BEL);
        assert_eq!(one(&done), vec![(done.len(), Mark::Done(Some(0)))]);
    }

    #[test]
    fn several_marks_come_in_order_with_their_ends() {
        let s = b"a\x1b]133;A\x07b\x1b]133;C\x1b\\c\x1b]133;D;2\x07";
        assert_eq!(
            one(s),
            vec![
                (9, Mark::Prompt),
                (19, Mark::Run),
                (s.len(), Mark::Done(Some(2))),
            ]
        );
    }

    fn three() -> Vec<u8> {
        b"\x1b]133;A\x07ls\x1b]133;C\x1b\\out\x1b]133;D;2\x07".to_vec()
    }

    #[test]
    fn every_cut_gives_the_same_marks_as_whole() {
        let s = three();
        let whole = one(&s);
        assert_eq!(whole.len(), 3);
        for cut in 0..=s.len() {
            let mut sc = Scanner::default();
            let mut got = sc.scan(&s[..cut]);
            got.extend(sc.scan(&s[cut..]).into_iter().map(|(at, m)| (at + cut, m)));
            assert_eq!(got, whole, "cut at {cut}");
        }
    }

    #[test]
    fn every_byte_on_its_own_gives_the_same_marks_as_whole() {
        let s = three();
        let mut sc = Scanner::default();
        let mut got = Vec::new();
        for (i, b) in s.iter().enumerate() {
            got.extend(sc.scan(&[*b]).into_iter().map(|(at, m)| (at + i, m)));
        }
        assert_eq!(got, one(&s));
    }

    #[test]
    fn random_bytes_never_panic() {
        // xorshift64 with a fixed seed.
        let mut x: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut sc = Scanner::default();
        for _ in 0..2000 {
            let len = (next() % 300) as usize;
            let chunk: Vec<u8> = (0..len)
                .map(|_| {
                    // Favour the bytes that matter.
                    match next() % 8 {
                        0 => ESC,
                        1 => b']',
                        2 => b'\\',
                        3 => BEL,
                        4 => b';',
                        _ => next() as u8,
                    }
                })
                .collect();
            let _ = sc.scan(&chunk);
        }
    }

    #[test]
    fn plain_text_finds_nothing_and_allocates_nothing() {
        let text = vec![b'a'; 1 << 20];
        let mut sc = Scanner::default();
        let found = sc.scan(&text);
        assert!(found.is_empty());
        assert_eq!(found.capacity(), 0);
    }

    fn base() -> Instant {
        Instant::now()
    }

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn prompt_enter_run_done_makes_one_command() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        assert_eq!(c.prompt(), Some(&1));
        c.enter(at(b, 100));
        assert_eq!(c.entered, Some(at(b, 100)));
        c.mark(Mark::Run, 2, at(b, 150));
        assert_eq!(c.prompt(), None);
        assert_eq!(c.entered, None);
        let running = c.running().expect("running");
        assert_eq!(running.prompt, 1);
        assert_eq!(running.output, Some(2));
        assert_eq!(running.started, at(b, 100));
        c.mark(Mark::Done(Some(0)), 3, at(b, 1100));
        assert!(c.running().is_none());
        let last = c.last_ended().expect("ended");
        assert_eq!(last.ended, Some((at(b, 1100), Some(0))));
        assert!(!last.failed());
        assert_eq!(c.list().count(), 1);
    }

    #[test]
    fn run_without_enter_starts_at_run() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.mark(Mark::Run, 2, at(b, 500));
        assert_eq!(c.running().map(|r| r.started), Some(at(b, 500)));
    }

    #[test]
    fn run_without_a_waiting_prompt_is_ignored() {
        let b = base();
        let mut c: Commands<u32> = Commands::new(10);
        c.mark(Mark::Run, 2, at(b, 0));
        assert!(c.running().is_none());
        assert_eq!(c.list().count(), 0);
    }

    #[test]
    fn a_second_prompt_moves_the_waiting_prompt() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.mark(Mark::Prompt, 5, at(b, 10));
        assert_eq!(c.prompt(), Some(&5));
    }

    #[test]
    fn enter_without_a_prompt_is_not_noted() {
        let b = base();
        let mut c: Commands<u32> = Commands::new(10);
        c.enter(at(b, 0));
        assert_eq!(c.entered, None);
    }

    #[test]
    fn a_second_enter_replaces_the_time() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.enter(at(b, 100));
        c.enter(at(b, 200));
        c.mark(Mark::Run, 2, at(b, 250));
        assert_eq!(c.running().map(|r| r.started), Some(at(b, 200)));
    }

    #[test]
    fn a_prompt_forgets_a_noted_enter() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.enter(at(b, 100));
        c.mark(Mark::Prompt, 2, at(b, 200));
        assert_eq!(c.entered, None);
        c.mark(Mark::Run, 3, at(b, 300));
        assert_eq!(c.running().map(|r| r.started), Some(at(b, 300)));
    }

    #[test]
    fn done_after_enter_without_run_is_kept_as_a_command() {
        // bash: a comment or a syntax error prints D with no C.
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.enter(at(b, 100));
        c.mark(Mark::Done(Some(2)), 4, at(b, 130));
        assert!(c.prompt().is_none());
        assert_eq!(c.entered, None);
        let only = c.list().next().expect("kept");
        assert_eq!(only.prompt, 1);
        assert_eq!(only.output, None);
        assert_eq!(only.started, at(b, 100));
        assert_eq!(only.ended, Some((at(b, 130), Some(2))));
        assert!(only.failed());
    }

    #[test]
    fn done_without_enter_or_running_is_ignored() {
        // bash: an empty line prints D again with no C.
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.mark(Mark::Done(Some(0)), 2, at(b, 10));
        assert_eq!(c.list().count(), 0);
        assert_eq!(c.prompt(), Some(&1));
    }

    #[test]
    fn done_before_any_prompt_is_ignored() {
        let b = base();
        let mut c: Commands<u32> = Commands::new(10);
        c.mark(Mark::Done(None), 0, at(b, 0));
        assert_eq!(c.list().count(), 0);
    }

    #[test]
    fn a_prompt_ends_a_command_that_lost_its_done() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.mark(Mark::Run, 2, at(b, 10));
        c.mark(Mark::Prompt, 3, at(b, 500));
        assert!(c.running().is_none());
        let last = c.last_ended().expect("ended");
        assert_eq!(last.ended, Some((at(b, 500), None)));
        assert!(!last.failed());
        assert_eq!(c.prompt(), Some(&3));
    }

    #[test]
    fn failed_only_for_a_non_zero_code() {
        let b = base();
        let mut c = Commands::new(10);
        for (code, want) in [(Some(0), false), (Some(1), true), (None, false)] {
            c.mark(Mark::Prompt, 0, at(b, 0));
            c.enter(at(b, 1));
            c.mark(Mark::Run, 1, at(b, 2));
            c.mark(Mark::Done(code), 2, at(b, 3));
            assert_eq!(c.last_ended().map(|x| x.failed()), Some(want));
        }
    }

    #[test]
    fn entered_is_set_until_run_or_done() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.enter(at(b, 5));
        assert_eq!(c.entered, Some(at(b, 5)));
        c.mark(Mark::Run, 2, at(b, 6));
        assert_eq!(c.entered, None);
    }

    #[test]
    fn most_keeps_the_newest_ended_and_the_running_one() {
        let b = base();
        let mut c = Commands::new(2);
        for n in 0..3u32 {
            c.mark(Mark::Prompt, n, at(b, u64::from(n) * 10));
            c.enter(at(b, u64::from(n) * 10 + 1));
            c.mark(Mark::Run, n, at(b, u64::from(n) * 10 + 2));
            c.mark(Mark::Done(Some(0)), n, at(b, u64::from(n) * 10 + 3));
        }
        let kept: Vec<u32> = c.list().map(|x| x.prompt).collect();
        assert_eq!(kept, vec![1, 2]);

        // The running command is not counted, so both ended ones stay...
        c.mark(Mark::Prompt, 9, at(b, 100));
        c.mark(Mark::Run, 9, at(b, 101));
        let kept: Vec<u32> = c.list().map(|x| x.prompt).collect();
        assert_eq!(kept, vec![1, 2, 9]);
        assert!(c.running().is_some());
        // ...until it ends and the oldest goes.
        c.mark(Mark::Done(Some(0)), 9, at(b, 102));
        let kept: Vec<u32> = c.list().map(|x| x.prompt).collect();
        assert_eq!(kept, vec![2, 9]);
    }

    #[test]
    fn list_is_oldest_first_and_double_ended() {
        let b = base();
        let mut c = Commands::new(10);
        for n in 0..3u32 {
            c.mark(Mark::Prompt, n, at(b, 0));
            c.mark(Mark::Run, n, at(b, 1));
            c.mark(Mark::Done(None), n, at(b, 2));
        }
        let back: Vec<u32> = c.list().rev().map(|x| x.prompt).collect();
        assert_eq!(back, vec![2, 1, 0]);
    }

    #[test]
    fn clear_forgets_ended_only() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.mark(Mark::Run, 1, at(b, 1));
        c.mark(Mark::Done(None), 1, at(b, 2));
        c.mark(Mark::Prompt, 2, at(b, 3));
        c.enter(at(b, 7));
        c.retain(|_| false);
        assert_eq!(c.list().count(), 0);
        assert_eq!(c.prompt(), Some(&2));
        assert_eq!(c.entered, Some(at(b, 7)));

        // A running command stays too.
        c.mark(Mark::Run, 2, at(b, 8));
        c.retain(|_| false);
        assert_eq!(c.list().count(), 1);
        assert!(c.running().is_some());
        assert!(c.last_ended().is_none());
    }

    #[test]
    fn took_counts_to_now_while_running_and_to_the_end_after() {
        let b = base();
        let mut c = Commands::new(10);
        c.mark(Mark::Prompt, 1, at(b, 0));
        c.enter(at(b, 100));
        c.mark(Mark::Run, 2, at(b, 110));
        let run = c.running().expect("running");
        assert_eq!(run.took(at(b, 1100)), Duration::from_millis(1000));
        // A clock that reads before the start saturates at zero.
        assert_eq!(run.took(at(b, 50)), Duration::ZERO);
        c.mark(Mark::Done(None), 3, at(b, 600));
        let done = c.last_ended().expect("ended");
        assert_eq!(done.took(at(b, 9000)), Duration::from_millis(500));
        assert!(!done.failed());
    }

    #[test]
    fn took_text_small_values_have_two_decimals() {
        assert_eq!(took_text(Duration::ZERO), "0.01 s");
        assert_eq!(took_text(Duration::from_millis(4)), "0.01 s");
        assert_eq!(took_text(Duration::from_millis(94)), "0.09 s");
        assert_eq!(took_text(Duration::from_millis(95)), "0.1 s");
    }

    #[test]
    fn took_text_below_ten_has_one_decimal() {
        assert_eq!(took_text(Duration::from_millis(1200)), "1.2 s");
        assert_eq!(took_text(Duration::from_millis(9940)), "9.9 s");
    }

    #[test]
    fn took_text_rounds_before_it_picks_the_form() {
        assert_eq!(took_text(Duration::from_millis(9960)), "10 s");
        assert_eq!(took_text(Duration::from_millis(12_400)), "12 s");
        assert_eq!(took_text(Duration::from_millis(59_400)), "59 s");
        assert_eq!(took_text(Duration::from_millis(59_600)), "1 min");
    }

    #[test]
    fn took_text_minutes_and_hours() {
        assert_eq!(took_text(Duration::from_secs(65)), "1 min 5 s");
        assert_eq!(took_text(Duration::from_secs(185)), "3 min 5 s");
        assert_eq!(took_text(Duration::from_secs(180)), "3 min");
        assert_eq!(took_text(Duration::from_millis(3_599_400)), "59 min 59 s");
        assert_eq!(took_text(Duration::from_millis(3_599_600)), "1 h");
        assert_eq!(took_text(Duration::from_secs(3600)), "1 h");
        assert_eq!(took_text(Duration::from_secs(3660)), "1 h 1 min");
        assert_eq!(took_text(Duration::from_secs(7440)), "2 h 4 min");
        assert_eq!(took_text(Duration::from_secs(7200)), "2 h");
        assert_eq!(took_text(Duration::from_millis(7_199_600)), "2 h");
    }
}

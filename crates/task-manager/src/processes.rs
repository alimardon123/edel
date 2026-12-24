//! Every process's counters, read from `/proc` once a round. Each round
//! reads only what changes (`stat` and `statm`) for every process, and
//! what costs more (the command line, the owner, the sandbox) only for a
//! process new since last time or one whose program was replaced. Buffers
//! are reused over the whole round so a round of some 250 processes on an
//! old machine does not allocate for each file.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::model::{Counters, Identity, ProcessId};

/// The kernel's flag for a thread that is not a program (PF_KTHREAD).
const PF_KTHREAD: u64 = 0x0020_0000;
/// Longest command line read, and the most words kept from it.
const CMDLINE_BYTES: u64 = 4096;
const CMDLINE_WORDS: usize = 64;
/// Longest sandbox description read.
const FLATPAK_BYTES: u64 = 8192;
/// Longest `stat`, `statm`, `status` or `io` read: they are a few hundred bytes.
const SMALL_BYTES: u64 = 65536;

/// Keeps what each process was at the last round, so a process is looked up
/// once while it lives.
pub struct Reader {
    root: PathBuf,
    /// The user whose processes are the person's own: the rest are other
    /// people's or the system's.
    me: u32,
    known: HashMap<ProcessId, Arc<Identity>>,
    page: u64,
}

impl Reader {
    /// A reader of `root`'s `/proc` for the user `me`.
    pub fn new(root: &Path, me: u32) -> Reader {
        // SAFETY: sysconf only reads a system setting and has no pointers.
        let sysconf = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
        let page = u64::try_from(sysconf)
            .ok()
            .filter(|page| *page > 0)
            .unwrap_or(4096);
        Reader {
            root: root.to_path_buf(),
            me,
            known: HashMap::new(),
            page,
        }
    }

    /// One reading of every process, sorted by pid. A process that ends
    /// while it is read is left out. Memory counts the process's own pages:
    /// resident minus shared, so memory it shares with others is missed,
    /// which is accepted (`statm` does not tell which pages are shared
    /// with whom). Swap comes from `status`, read only for the person's own
    /// processes and only when the machine has swap in use.
    pub fn read(&mut self, swapping: bool) -> Vec<(ProcessId, Arc<Identity>, Counters)> {
        let mut out = Vec::new();
        let mut next: HashMap<ProcessId, Arc<Identity>> = HashMap::new();
        let mut buf: Vec<u8> = Vec::with_capacity(4096);
        let mut dir = self.root.join("proc");
        for pid in list_pids(&dir) {
            dir.push(pid.to_string());
            if let Some((id, identity, counters)) = self.one(&mut dir, &mut buf, pid, swapping) {
                next.insert(id, Arc::clone(&identity));
                out.push((id, identity, counters));
            }
            dir.pop();
        }
        self.known = next;
        out.sort_by_key(|(id, _, _)| *id);
        out
    }

    /// The counters of one process, or `None` when it has gone.
    fn one(
        &self,
        dir: &mut PathBuf,
        buf: &mut Vec<u8>,
        pid: i32,
        swapping: bool,
    ) -> Option<(ProcessId, Arc<Identity>, Counters)> {
        if !slurp_in(dir, "stat", buf, SMALL_BYTES) {
            return None;
        }
        let stat = parse_stat(std::str::from_utf8(buf).ok()?)?;
        let id = ProcessId {
            pid,
            started: stat.started,
        };
        if !slurp_in(dir, "statm", buf, SMALL_BYTES) {
            return None;
        }
        let (resident, shared) = parse_statm(std::str::from_utf8(buf).ok()?)?;
        let identity = match self.known.get(&id) {
            // The same start time with the same name is the same program;
            // a changed name means the program was replaced in place.
            Some(known) if known.comm == stat.comm => Arc::clone(known),
            _ => Arc::new(self.identity(dir, buf, &stat)?),
        };
        let mine = identity.uid == self.me && !identity.kernel;
        let mut memory = resident.saturating_sub(shared).saturating_mul(self.page);
        if swapping && mine && slurp_in(dir, "status", buf, SMALL_BYTES) {
            let swap = std::str::from_utf8(buf).ok().map_or(0, parse_vmswap);
            memory = memory.saturating_add(swap);
        }
        let disk = if mine && slurp_in(dir, "io", buf, SMALL_BYTES) {
            std::str::from_utf8(buf).ok().and_then(parse_io)
        } else {
            None
        };
        let counters = Counters {
            parent: stat.parent,
            ticks: stat.user.saturating_add(stat.system),
            memory,
            threads: stat.threads,
            disk,
        };
        Some((id, identity, counters))
    }

    /// What never changes while the process lives: its name, command line,
    /// owner and, for the person's own processes, its sandbox.
    fn identity(&self, dir: &mut PathBuf, buf: &mut Vec<u8>, stat: &Stat) -> Option<Identity> {
        // The owner of the folder is the process's owner; a process gone in
        // the meantime has no folder to ask.
        let uid = fs::metadata(&*dir).ok()?.uid();
        let argv = if stat.kernel {
            Vec::new()
        } else if slurp_in(dir, "cmdline", buf, CMDLINE_BYTES) {
            split_cmdline(buf)
        } else {
            Vec::new()
        };
        // `root` is one folder down; it is pushed and popped by itself so
        // the process's folder is back in place for the next file.
        let flatpak = if uid == self.me && !stat.kernel {
            dir.push("root");
            let read = slurp_in(dir, ".flatpak-info", buf, FLATPAK_BYTES);
            dir.pop();
            if read {
                std::str::from_utf8(buf).ok().and_then(parse_flatpak)
            } else {
                None
            }
        } else {
            None
        };
        Some(Identity {
            comm: stat.comm.clone(),
            argv,
            uid,
            flatpak,
            kernel: stat.kernel,
        })
    }
}

/// The start time of a process from the text of its `stat` file (field
/// 22), which tells a process apart from a later one with the same number.
pub fn started(stat: &str) -> Option<u64> {
    parse_stat(stat).map(|stat| stat.started)
}

/// The numbers of a `stat` file that the reader uses.
#[derive(Debug, PartialEq)]
struct Stat {
    comm: String,
    parent: i32,
    kernel: bool,
    user: u64,
    system: u64,
    threads: u32,
    started: u64,
}

/// Parses one `stat` line. The name sits between the first `(` and the last
/// `)`, since a program's name may hold spaces and brackets of its own.
/// Fields after it are counted from 1 with the state as field 3.
fn parse_stat(text: &str) -> Option<Stat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    if close < open {
        return None;
    }
    let comm = text.get(open + 1..close)?.to_string();
    let fields: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // Field n (counted from 1) is fields[n - 3].
    let field = |n: usize| fields.get(n - 3).copied();
    let parent = field(4)?.parse().ok()?;
    let flags: u64 = field(9)?.parse().ok()?;
    let user = field(14)?.parse().ok()?;
    let system = field(15)?.parse().ok()?;
    let threads = field(20)?.parse().ok()?;
    let started = field(22)?.parse().ok()?;
    Some(Stat {
        comm,
        parent,
        kernel: flags & PF_KTHREAD != 0,
        user,
        system,
        threads,
        started,
    })
}

/// The resident and shared pages of a `statm` line.
fn parse_statm(text: &str) -> Option<(u64, u64)> {
    let mut words = text.split_whitespace();
    let _size = words.next()?;
    let resident = words.next()?.parse().ok()?;
    let shared = words.next()?.parse().ok()?;
    Some((resident, shared))
}

/// `VmSwap` from `status`, in bytes; 0 when the line is not there.
fn parse_vmswap(text: &str) -> u64 {
    text.lines()
        .find_map(|line| line.strip_prefix("VmSwap:"))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|kib| kib.parse::<u64>().ok())
        .map_or(0, |kib| kib.saturating_mul(1024))
}

/// Bytes read and written from `io`; `None` unless both lines are there.
fn parse_io(text: &str) -> Option<(u64, u64)> {
    let mut read = None;
    let mut written = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("read_bytes:") {
            read = value.trim().parse().ok();
        } else if let Some(value) = line.strip_prefix("write_bytes:") {
            written = value.trim().parse().ok();
        }
    }
    Some((read?, written?))
}

/// The app id under `[Application]` in a Flatpak's `.flatpak-info`. A
/// runtime's file has `[Runtime]` instead, so it gives `None`.
fn parse_flatpak(text: &str) -> Option<String> {
    let mut in_application = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_application = line == "[Application]";
        } else if let (true, Some(name)) = (in_application, line.strip_prefix("name=")) {
            return Some(name.trim().to_string());
        }
    }
    None
}

/// Words of a command line: NUL-separated, the final NUL dropped, at most
/// `CMDLINE_WORDS` words. Bytes that are not UTF-8 are shown with
/// replacement characters rather than dropped.
fn split_cmdline(bytes: &[u8]) -> Vec<String> {
    let bytes = bytes.strip_suffix(&[0u8]).unwrap_or(bytes);
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes
        .split(|byte| *byte == 0)
        .take(CMDLINE_WORDS)
        .map(|word| String::from_utf8_lossy(word).into_owned())
        .collect()
}

/// `slurp` for a file in the process's folder: the folder path is pushed
/// and popped again, so the one path buffer serves the whole round.
fn slurp_in(dir: &mut PathBuf, file: &str, buf: &mut Vec<u8>, limit: u64) -> bool {
    dir.push(file);
    let read = slurp(dir, buf, limit);
    dir.pop();
    read
}

/// Reads a file's first `limit` bytes into `buf`, replacing what was there.
/// `false` when the file is gone or cannot be read.
fn slurp(path: &Path, buf: &mut Vec<u8>, limit: u64) -> bool {
    buf.clear();
    let Ok(file) = File::open(path) else {
        return false;
    };
    file.take(limit).read_to_end(buf).is_ok()
}

/// The pids of the numbered folders in `proc`, in no particular order.
fn list_pids(proc_dir: &Path) -> Vec<i32> {
    let Ok(entries) = fs::read_dir(proc_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name = name.to_str()?;
            if name.is_empty() || !name.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            name.parse::<i32>().ok().filter(|pid| *pid > 0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("edel-tm-processes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("proc")).unwrap();
        dir
    }

    /// A `stat` line with the given name, parent, flags, times, threads and start.
    fn stat_line(name: &str, ppid: i32, flags: u64, start: u64) -> String {
        // Fields 3 to 22: state ppid pgrp session tty tpgid flags minflt
        // cminflt majflt cmajflt utime stime cutime cstime priority nice
        // threads itrealvalue starttime.
        format!("1 ({name}) S {ppid} 1 1 0 -1 {flags} 0 0 0 0 7 3 0 0 20 0 2 0 {start} 0 0\n")
    }

    fn write_process(root: &Path, pid: i32, stat: &str, statm: &str) {
        let dir = root.join("proc").join(pid.to_string());
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("stat"), stat).unwrap();
        fs::write(dir.join("statm"), statm).unwrap();
    }

    fn owner(root: &Path) -> u32 {
        fs::metadata(root.join("proc")).unwrap().uid()
    }

    #[test]
    fn the_name_is_between_the_first_open_and_the_last_close() {
        let stat = parse_stat(&stat_line("a (b) c", 7, 0x400000, 123)).unwrap();
        assert_eq!(stat.comm, "a (b) c");
        assert_eq!(stat.parent, 7);
        assert_eq!(stat.started, 123);
        assert_eq!((stat.user, stat.system, stat.threads), (7, 3, 2));
        assert!(!stat.kernel);
        assert_eq!(started(&stat_line("x", 1, 0, 9)), Some(9));
    }

    #[test]
    fn a_kernel_thread_is_told_by_its_flag() {
        let stat = parse_stat(&stat_line("kworker/0:1", 2, PF_KTHREAD | 0x4000, 55)).unwrap();
        assert!(stat.kernel);
        assert_eq!(stat.comm, "kworker/0:1");
    }

    #[test]
    fn a_cut_short_or_broken_stat_is_no_process() {
        assert!(parse_stat("").is_none());
        assert!(parse_stat("12 (x) S 1 2").is_none());
        assert!(parse_stat("12 x) S 1").is_none());
        assert!(parse_stat("12 )x( S").is_none());
    }

    #[test]
    fn statm_gives_resident_and_shared_pages_and_status_gives_swap() {
        assert_eq!(parse_statm("100 40 10 1 0 5 0\n"), Some((40, 10)));
        assert_eq!(parse_statm("100 40"), None);
        assert_eq!(parse_vmswap("Name:\tx\nVmSwap:\t   12 kB\n"), 12 * 1024);
        assert_eq!(parse_vmswap("Name:\tx\n"), 0);
    }

    #[test]
    fn io_needs_both_lines() {
        assert_eq!(
            parse_io("rchar: 1\nread_bytes: 4096\nwrite_bytes: 8192\n"),
            Some((4096, 8192))
        );
        assert_eq!(parse_io("read_bytes: 4096\n"), None);
    }

    #[test]
    fn flatpak_info_needs_the_application_section() {
        let app = "[Application]\nname=org.example.App\nruntime=x\n";
        assert_eq!(parse_flatpak(app), Some("org.example.App".to_string()));
        let runtime = "[Runtime]\nname=org.freedesktop.Platform\n";
        assert_eq!(parse_flatpak(runtime), None);
    }

    #[test]
    fn cmdline_splits_at_nul_and_keeps_bad_bytes_visible() {
        assert_eq!(
            split_cmdline(b"sh\0-c\0echo hi\0"),
            vec!["sh", "-c", "echo hi"]
        );
        assert_eq!(split_cmdline(b""), Vec::<String>::new());
        assert_eq!(
            split_cmdline(b"a\0\xff\0"),
            vec!["a".to_string(), "\u{fffd}".to_string()]
        );
        let many = [b'x', 0].repeat(100);
        assert_eq!(split_cmdline(&many).len(), CMDLINE_WORDS);
    }

    #[test]
    fn a_folder_tree_gives_its_processes_and_leaves_out_one_that_ended() {
        let root = scratch("tree");
        let me = owner(&root);
        write_process(
            &root,
            100,
            &stat_line("init", 0, 0, 10),
            "1000 50 10 0 0 0 0\n",
        );
        write_process(
            &root,
            200,
            &stat_line("bash", 100, 0, 20),
            "1000 2 1 0 0 0 0\n",
        );
        // Ended in between: its folder has no stat.
        fs::create_dir_all(root.join("proc/300")).unwrap();
        // A folder that is not a number is no process.
        fs::create_dir_all(root.join("proc/self")).unwrap();

        let mut reader = Reader::new(&root, me);
        let rows = reader.read(false);
        let pids: Vec<i32> = rows.iter().map(|(id, _, _)| id.pid).collect();
        assert_eq!(pids, vec![100, 200]);
        let page = reader.page;
        let (_, identity, counters) = &rows[1];
        assert_eq!(identity.comm, "bash");
        assert_eq!(identity.uid, me);
        assert_eq!(counters.parent, 100);
        assert_eq!(counters.ticks, 10);
        assert_eq!(counters.memory, page);
        assert_eq!(counters.threads, 2);
        assert_eq!(counters.disk, None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_kernel_thread_has_no_argv_and_other_people_are_marked() {
        let root = scratch("kernel");
        write_process(
            &root,
            2,
            &stat_line("kthreadd", 0, PF_KTHREAD, 1),
            "0 0 0\n",
        );
        let me = owner(&root);
        let mut reader = Reader::new(&root, me);
        let rows = reader.read(false);
        assert!(rows[0].1.kernel);
        assert!(rows[0].1.argv.is_empty());
    }

    #[test]
    fn the_same_pid_with_another_start_time_gets_a_new_identity() {
        let root = scratch("restart");
        let me = owner(&root);
        write_process(&root, 50, &stat_line("tool", 1, 0, 100), "1 1 1\n");
        let mut reader = Reader::new(&root, me);
        let first = reader.read(false);
        write_process(&root, 50, &stat_line("tool", 1, 0, 300), "1 1 1\n");
        let second = reader.read(false);
        assert_ne!(first[0].0, second[0].0);
        assert!(!Arc::ptr_eq(&first[0].1, &second[0].1));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_changed_name_is_read_again_with_the_same_start_time() {
        let root = scratch("exec");
        let me = owner(&root);
        let dir = root.join("proc/60");
        write_process(&root, 60, &stat_line("sh", 1, 0, 400), "1 1 1\n");
        fs::write(dir.join("cmdline"), b"sh\0").unwrap();
        let mut reader = Reader::new(&root, me);
        let first = reader.read(false);
        assert_eq!(first[0].1.comm, "sh");

        write_process(&root, 60, &stat_line("gedit", 1, 0, 400), "1 1 1\n");
        fs::write(dir.join("cmdline"), b"gedit\0file\0").unwrap();
        let second = reader.read(false);
        assert_eq!(second[0].0, first[0].0);
        assert_eq!(second[0].1.comm, "gedit");
        assert_eq!(second[0].1.argv, vec!["gedit", "file"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn known_forgets_what_was_not_seen_this_round() {
        let root = scratch("forget");
        let me = owner(&root);
        write_process(&root, 70, &stat_line("a", 1, 0, 1), "1 1 1\n");
        write_process(&root, 71, &stat_line("b", 1, 0, 2), "1 1 1\n");
        let mut reader = Reader::new(&root, me);
        assert_eq!(reader.read(false).len(), 2);
        assert_eq!(reader.known.len(), 2);
        fs::remove_dir_all(root.join("proc/71")).unwrap();
        assert_eq!(reader.read(false).len(), 1);
        assert_eq!(reader.known.len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_persons_own_process_has_its_io_and_its_swap_when_swapping() {
        let root = scratch("own");
        let me = owner(&root);
        write_process(&root, 80, &stat_line("app", 1, 0, 5), "1 1 0\n");
        let dir = root.join("proc/80");
        fs::write(dir.join("io"), "read_bytes: 10\nwrite_bytes: 20\n").unwrap();
        fs::write(dir.join("status"), "VmSwap:\t4 kB\n").unwrap();
        let mut reader = Reader::new(&root, me);
        let page = reader.page;
        let quiet = reader.read(false);
        assert_eq!(quiet[0].2.disk, Some((10, 20)));
        assert_eq!(quiet[0].2.memory, page);
        let swapping = reader.read(true);
        assert_eq!(swapping[0].2.memory, page + 4 * 1024);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn this_machines_own_processes_are_plausible() {
        let me = fs::metadata("/proc/self").map(|m| m.uid()).unwrap_or(0);
        let mut reader = Reader::new(Path::new("/"), me);
        let rows = reader.read(false);
        assert!(!rows.is_empty(), "this test runs as a process");
        assert!(
            rows.iter()
                .any(|(id, _, _)| id.pid == std::process::id() as i32)
        );
        assert!(rows.iter().all(|(id, _, c)| id.pid > 0 && c.threads >= 1));
    }
}

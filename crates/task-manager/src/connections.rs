//! Which app the network's bytes belong to, with no right beyond a person's
//! own. The kernel tells any account every connection of the machine over
//! netlink's `sock_diag`, and with `INET_DIAG_INFO` it tells how many bytes
//! each TCP connection has moved. A person may read `/proc/PID/fd` of their
//! own processes, which names the sockets each one holds, so the bytes of a
//! connection are matched to its process through its socket's inode. UDP
//! has no such counter: the whole network's traffic that no TCP connection
//! explains is shared out by `share_rest` instead.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::mem::size_of;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};

/// One TCP connection of the machine: its socket's inode, its owner's uid
/// and the bytes it has received and sent since it was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tcp {
    pub inode: u32,
    pub uid: u32,
    pub received: u64,
    pub sent: u64,
}

/// What one reading found: the bytes each process of ours moved since the
/// last reading, the bytes all TCP connections of the machine moved (so
/// `share_rest` can tell what no connection explains), and the processes
/// that hold a UDP socket which leaves the machine.
#[derive(Debug, Default, PartialEq)]
pub struct Traffic {
    /// Received and sent bytes, per process of ours that owns a connection.
    pub moved: HashMap<i32, (u64, u64)>,
    /// Received and sent bytes over every TCP connection, loopback left out.
    pub counted: (u64, u64),
    pub udp: HashSet<i32>,
    /// The kernel did not answer twice in a row, so which app uses the
    /// network is unknown, which is not the same as none does.
    pub unknown: bool,
}

/// Reads the connections of the machine and the processes they belong to.
/// The first reading only learns the counters, so the first `Traffic` moves
/// nothing; every later one says what changed since the one before.
pub struct Reader {
    /// The folder `/proc` is read from: `/` in life.
    root: PathBuf,
    /// The uid of the person the Task Manager runs for.
    me: u32,
    /// The netlink socket, opened once and kept; `None` when it is not open.
    sock: Option<OwnedFd>,
    /// Sequence number of the last request, to skip a late answer to an
    /// earlier one.
    seq: u32,
    /// Where the kernel's replies land; kept so it is not allocated each round.
    buf: Vec<u8>,
    /// Whether a reading has been taken, so the next one can count moved bytes.
    learned: bool,
    /// The counters last read, by inode, for every uid.
    last: HashMap<u32, (u64, u64)>,
    /// The process holding each of our sockets' inodes.
    owners: HashMap<u32, i32>,
    /// How many scans found no owner for an inode of ours.
    misses: HashMap<u32, u8>,
    /// Readings in a row the kernel did not answer.
    failed: u8,
    /// Test-only switch: keeps loopback connections, so a test can use them.
    loopback: bool,
}

impl Reader {
    /// A reader for the connections of the uid `me`, reading `/proc` under
    /// `root`. Nothing is opened until the first `read`.
    pub fn new(root: &Path, me: u32) -> Reader {
        Reader {
            root: root.to_path_buf(),
            me,
            sock: None,
            seq: 0,
            buf: vec![0u8; RECV_BYTES],
            learned: false,
            last: HashMap::new(),
            owners: HashMap::new(),
            misses: HashMap::new(),
            failed: 0,
            loopback: false,
        }
    }

    /// One reading. `mine` are the processes of the person, the only ones
    /// whose sockets are looked up. Any failure of the netlink socket gives
    /// an empty `Traffic` and starts over: the next good reading only learns.
    pub fn read(&mut self, mine: &[i32]) -> Traffic {
        if self.sock.is_none() {
            self.sock = open();
        }
        let loopback = self.loopback;
        let me = self.me;

        let mut tcp = Vec::new();
        let tcp_ok = self.sock.is_some()
            && [IPV4, IPV6].into_iter().all(|family| {
                self.dump(family, TCP, INFO_EXT, TCP_STATES, |block| {
                    parse_keep(block, &mut tcp, loopback)
                })
                .is_ok()
            });
        if !tcp_ok {
            self.lose();
            self.failed = self.failed.saturating_add(1);
            return Traffic {
                unknown: self.failed > 1,
                ..Traffic::default()
            };
        }

        self.failed = 0;

        // A failed UDP dump leaves UDP out and keeps the TCP reading; the
        // socket is opened again, so nothing of the failed dump is left over.
        let mut udp_inodes = Vec::new();
        let udp_ok = [IPV4, IPV6].into_iter().all(|family| {
            self.dump(family, UDP, 0, u32::MAX, |block| {
                udp_keep(block, me, &mut udp_inodes)
            })
            .is_ok()
        });
        if !udp_ok {
            udp_inodes.clear();
            self.sock = None;
        }

        // Only a connection of ours needs its owner; a scan is made once a
        // round, and an inode it still misses is tried again up to three times.
        let mut wanted = Vec::new();
        for inode in tcp
            .iter()
            .filter(|t| t.uid == me)
            .map(|t| t.inode)
            .chain(udp_inodes.iter().copied())
        {
            let missed = self.misses.get(&inode).copied().unwrap_or(0);
            if !self.owners.contains_key(&inode) && missed < MISSES_LIMIT {
                wanted.push(inode);
            }
        }
        if !wanted.is_empty() {
            look_up(&self.root, mine, &mut self.owners);
            for inode in wanted {
                if !self.owners.contains_key(&inode) {
                    *self.misses.entry(inode).or_insert(0) += 1;
                }
            }
        }

        // Both TCP dumps ended cleanly, so what is missing from them is gone.
        let live: HashSet<u32> = tcp
            .iter()
            .map(|t| t.inode)
            .chain(udp_inodes.iter().copied())
            .collect();
        self.owners
            .retain(|inode, pid| live.contains(inode) && mine.contains(pid));
        self.misses.retain(|inode, _| live.contains(inode));

        // The first good reading only learns: nothing moved yet.
        let mut moved: HashMap<i32, (u64, u64)> = HashMap::new();
        let mut counted = (0u64, 0u64);
        let mut next = HashMap::with_capacity(tcp.len());
        for t in &tcp {
            let now = (t.received, t.sent);
            if self.learned {
                let (rx, tx) = delta(self.last.get(&t.inode).copied(), now);
                counted = (counted.0.saturating_add(rx), counted.1.saturating_add(tx));
                if let Some(&pid) = self.owners.get(&t.inode).filter(|_| t.uid == me) {
                    let got = moved.entry(pid).or_insert((0, 0));
                    *got = (got.0.saturating_add(rx), got.1.saturating_add(tx));
                }
            }
            next.insert(t.inode, now);
        }
        self.last = next;
        self.learned = true;

        let udp = udp_inodes
            .iter()
            .filter_map(|inode| self.owners.get(inode).copied())
            .collect();
        Traffic {
            moved,
            counted,
            udp,
            unknown: false,
        }
    }

    /// A failed reading: the socket is closed and the counters forgotten, so
    /// the next good reading only learns.
    fn lose(&mut self) {
        self.sock = None;
        self.learned = false;
        self.last.clear();
    }

    /// Sends one dump request and hands each reply block to `each` until the
    /// kernel says it is done. Any failure, a timeout included, is `Err`.
    fn dump(
        &mut self,
        family: u8,
        protocol: u8,
        ext: u8,
        states: u32,
        mut each: impl FnMut(&[u8]) -> Result<bool, i32>,
    ) -> Result<(), ()> {
        let Some(fd) = self.sock.as_ref().map(|s| s.as_raw_fd()) else {
            return Err(());
        };
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        let req = request(family, protocol, ext, states, seq);
        // SAFETY: `fd` is the netlink socket this reader owns and `req` is a
        // live buffer of exactly `req.len()` bytes.
        let sent = unsafe { libc::send(fd, req.as_ptr().cast(), req.len(), 0) };
        if sent != req.len() as isize {
            return Err(());
        }

        let mut buf = std::mem::take(&mut self.buf);
        let result = loop {
            // SAFETY: `buf` is a live buffer of `buf.len()` bytes; the kernel
            // writes at most that many.
            let got = unsafe { libc::recv(fd, buf.as_mut_ptr().cast(), buf.len(), 0) };
            let Ok(got) = usize::try_from(got) else {
                break Err(());
            };
            if got == 0 {
                break Err(());
            }
            let block = &buf[..got];
            if u32_at(block, 8) != Some(seq) {
                continue;
            }
            match each(block) {
                Ok(true) => break Ok(()),
                Ok(false) => {}
                Err(_) => break Err(()),
            }
        };
        self.buf = buf;
        result
    }
}

/// The bytes moved by one connection since it was last read: a connection
/// read for the first time, or whose counters went down (its number was
/// used by a new one), counts whole.
fn delta(before: Option<(u64, u64)>, now: (u64, u64)) -> (u64, u64) {
    match before {
        Some(b) if now.0 >= b.0 && now.1 >= b.1 => (now.0 - b.0, now.1 - b.1),
        _ => now,
    }
}

/// The traffic no TCP connection of ours explains, given to the one app that
/// can have made it. `whole`: bytes a second over the network devices;
/// `counted`: bytes a second over every TCP connection. Returns (received,
/// sent) that no connection explains, `0` under 20 000 bytes a second.
///
/// Packets carry some 3 to 6 percent of headers, so a connection's bytes
/// are a little under the device's (106 percent covers them). What comes in
/// one way is acknowledged the other way with up to 3 percent more, so that
/// is taken out of the other direction too.
pub fn share_rest(whole: (u64, u64), counted: (u64, u64)) -> (u64, u64) {
    let received = whole
        .0
        .saturating_sub(percent(counted.0, 106))
        .saturating_sub(percent(counted.1, 3));
    let sent = whole
        .1
        .saturating_sub(percent(counted.1, 106))
        .saturating_sub(percent(counted.0, 3));
    let floor = |v: u64| if v < REST_FLOOR { 0 } else { v };
    (floor(received), floor(sent))
}

fn percent(bytes: u64, of_hundred: u64) -> u64 {
    bytes.saturating_mul(of_hundred) / 100
}

/// Parses one block the kernel sent as reply to a dump: the TCP connections
/// it holds go into `out`. Returns `true` at the end of the dump and `Err`
/// with the errno when the kernel refused. A block cut short ends its
/// reading early, so it is `Ok(false)` and nothing after it is read.
/// Inode 0 (a socket that is closing) is left out, and so are loopback
/// connections unless `loopback` keeps them.
fn parse_keep(block: &[u8], out: &mut Vec<Tcp>, loopback: bool) -> Result<bool, i32> {
    walk(block, |s| {
        if s.inode == 0 || (!loopback && (is_loop(s.family, s.src) || is_loop(s.family, s.dst))) {
            return;
        }
        let (received, sent) = counters(s.info);
        out.push(Tcp {
            inode: s.inode,
            uid: s.uid,
            received,
            sent,
        });
    })
}

/// The inodes of the UDP sockets of `me` that leave the machine. The DHCP,
/// DNS-discovery and multicast-DNS ports are left out: they are the
/// system's own, not an app's.
fn udp_keep(block: &[u8], me: u32, out: &mut Vec<u32>) -> Result<bool, i32> {
    walk(block, |s| {
        let quiet_port = QUIET_UDP_PORTS.contains(&s.sport);
        let loopback = is_loop(s.family, s.src) || is_loop(s.family, s.dst);
        if s.uid == me && s.inode != 0 && !quiet_port && !loopback {
            out.push(s.inode);
        }
    })
}

/// One inet_diag message, read out of its block.
struct Sock<'a> {
    family: u8,
    /// The socket's own port, from the network's byte order.
    sport: u16,
    src: &'a [u8],
    dst: &'a [u8],
    uid: u32,
    inode: u32,
    /// The `tcp_info` attribute, when the kernel sent it.
    info: Option<&'a [u8]>,
}

/// Calls `each` for every inet_diag message of `block` and says whether the
/// block ends the dump. Each length is checked before any byte is read.
fn walk<'a>(block: &'a [u8], mut each: impl FnMut(Sock<'a>)) -> Result<bool, i32> {
    let mut at = 0;
    loop {
        let Some(len) = u32_at(block, at).map(|l| l as usize) else {
            return Ok(false);
        };
        let Some(ty) = u16_at(block, at + 4) else {
            return Ok(false);
        };
        if len < NLMSG_HDR || at + len > block.len() {
            return Ok(false);
        }
        let msg = &block[at..at + len];
        match ty {
            NLMSG_DONE => return Ok(true),
            NLMSG_ERROR => {
                let Some(code) = u32_at(msg, NLMSG_HDR) else {
                    return Ok(false);
                };
                return Err((code as i32).saturating_neg());
            }
            SOCK_DIAG_BY_FAMILY => {
                if let Some(sock) = sock(msg) {
                    each(sock);
                }
            }
            _ => {}
        }
        at += align4(len);
    }
}

/// The message's fixed part and its attributes; `None` when it is too short.
fn sock(msg: &[u8]) -> Option<Sock<'_>> {
    let body = msg.get(NLMSG_HDR..NLMSG_HDR + INET_DIAG_MSG)?;
    let mut info = None;
    let mut at = NLMSG_HDR + INET_DIAG_MSG;
    while let Some(alen) = u16_at(msg, at).map(usize::from) {
        let Some(ty) = u16_at(msg, at + 2) else {
            break;
        };
        if alen < 4 || at + alen > msg.len() {
            break;
        }
        if ty == INET_DIAG_INFO {
            info = msg.get(at + 4..at + alen);
        }
        at += align4(alen);
    }
    Some(Sock {
        family: *body.first()?,
        sport: be16_at(body, 4)?,
        src: body.get(8..24)?,
        dst: body.get(24..40)?,
        uid: u32_at(body, 64)?,
        inode: u32_at(body, 68)?,
        info,
    })
}

/// The bytes received and sent by a connection, from its `tcp_info`. An
/// older kernel sends a shorter one, which gives zeros.
fn counters(info: Option<&[u8]>) -> (u64, u64) {
    match info {
        Some(info) if info.len() >= TCP_INFO_MIN => (
            u64_at(info, TCP_RECEIVED).unwrap_or(0),
            u64_at(info, TCP_ACKED).unwrap_or(0),
        ),
        _ => (0, 0),
    }
}

/// Whether an address is the loopback: 127.0.0.0/8, `::1` or an
/// IPv4-mapped 127.x. `addr` is the 16 bytes the message holds.
fn is_loop(family: u8, addr: &[u8]) -> bool {
    match family {
        IPV4 => addr.first() == Some(&127),
        IPV6 => {
            let Ok(a) = <[u8; 16]>::try_from(addr) else {
                return false;
            };
            a == LOOP_V6
                || (a[..10].iter().all(|&b| b == 0)
                    && a[10] == 0xff
                    && a[11] == 0xff
                    && a[12] == 127)
        }
        _ => false,
    }
}

/// Finds the process holding each socket of `mine` that is still unknown,
/// the smallest pid first: a socket several processes hold goes to the first.
fn look_up(root: &Path, mine: &[i32], owners: &mut HashMap<u32, i32>) {
    let mut pids = mine.to_vec();
    pids.sort_unstable();
    pids.dedup();
    for pid in pids {
        let Ok(entries) = fs::read_dir(root.join("proc").join(pid.to_string()).join("fd")) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(target) = fs::read_link(entry.path()) else {
                continue;
            };
            if let Some(inode) = target.to_str().and_then(socket_inode) {
                owners.entry(inode).or_insert(pid);
            }
        }
    }
}

/// The inode in a link target such as `socket:[1234]`.
fn socket_inode(link: &str) -> Option<u32> {
    link.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// The request for one dump: a netlink header and an `inet_diag_req_v2`
/// asking for every socket of `family` and `protocol`, with no id filter.
fn request(family: u8, protocol: u8, ext: u8, states: u32, seq: u32) -> [u8; REQUEST_BYTES] {
    let mut r = [0u8; REQUEST_BYTES];
    r[0..4].copy_from_slice(&(REQUEST_BYTES as u32).to_ne_bytes());
    r[4..6].copy_from_slice(&SOCK_DIAG_BY_FAMILY.to_ne_bytes());
    r[6..8].copy_from_slice(&NLM_F_REQUEST_DUMP.to_ne_bytes());
    r[8..12].copy_from_slice(&seq.to_ne_bytes());
    r[16] = family;
    r[17] = protocol;
    r[18] = ext;
    r[20..24].copy_from_slice(&states.to_ne_bytes());
    r
}

/// Opens the netlink socket for the kernel's diagnostics, with a receive
/// timeout so a dump that never ends cannot hold the Task Manager.
fn open() -> Option<OwnedFd> {
    // SAFETY: a plain call with constant arguments.
    let fd = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC,
            libc::NETLINK_SOCK_DIAG,
        )
    };
    if fd < 0 {
        return None;
    }
    // SAFETY: `fd` was just made and nothing else holds it, so this is its
    // only owner and it closes when dropped.
    let sock = unsafe { OwnedFd::from_raw_fd(fd) };
    let timeout = libc::timeval {
        tv_sec: 0,
        tv_usec: RECV_TIMEOUT_US.into(),
    };
    // SAFETY: the option is a `timeval` that lives across the call, given
    // with its exact size.
    let set = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_RCVTIMEO,
            (&timeout as *const libc::timeval).cast(),
            size_of::<libc::timeval>() as libc::socklen_t,
        )
    };
    if set < 0 {
        return None;
    }
    // Connected to the kernel (pid 0), so requests need no address each time.
    // SAFETY: an all-zero sockaddr_nl is valid: it is the kernel's address
    // (pid 0, no groups) once its family is set below.
    let mut kernel: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    kernel.nl_family = libc::AF_NETLINK as libc::sa_family_t;
    // SAFETY: the address is a `sockaddr_nl` that lives across the call,
    // given with its exact size.
    let connected = unsafe {
        libc::connect(
            fd,
            (&kernel as *const libc::sockaddr_nl).cast(),
            size_of::<libc::sockaddr_nl>() as libc::socklen_t,
        )
    };
    if connected < 0 {
        return None;
    }
    Some(sock)
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_ne_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn be16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn u64_at(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_ne_bytes(b.get(at..at + 8)?.try_into().ok()?))
}

const NLMSG_HDR: usize = 16;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
/// The kernel's sock_diag message type.
const SOCK_DIAG_BY_FAMILY: u16 = 20;
/// NLM_F_REQUEST | NLM_F_DUMP.
const NLM_F_REQUEST_DUMP: u16 = 0x301;
/// The request: a header and an `inet_diag_req_v2`.
const REQUEST_BYTES: usize = 72;
/// The fixed part of an `inet_diag_msg`, before its attributes.
const INET_DIAG_MSG: usize = 72;
/// Attribute number of `tcp_info`, asked for with bit `1 << (2 - 1)`.
const INET_DIAG_INFO: u16 = 2;
const INFO_EXT: u8 = 1 << (INET_DIAG_INFO - 1);
/// `tcp_info` from this size on has the byte counters.
const TCP_INFO_MIN: usize = 136;
/// Offsets in `tcp_info` of the bytes acknowledged and received.
const TCP_ACKED: usize = 120;
const TCP_RECEIVED: usize = 128;
/// A bit for each TCP state number: all but SYN_RECV, TIME_WAIT,
/// LISTEN and NEW_SYN_RECV (the states without bytes of their own, or
/// ones an app does not hold).
const TCP_STATES: u32 = 0xBB6;
const IPV4: u8 = 2;
const IPV6: u8 = 10;
const TCP: u8 = 6;
const UDP: u8 = 17;
const LOOP_V6: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
/// Source ports of the system's own UDP: multicast DNS, DHCP and DHCPv6.
const QUIET_UDP_PORTS: [u16; 5] = [5353, 67, 68, 546, 547];
/// Scans that find no owner for an inode before it is remembered as unowned.
const MISSES_LIMIT: u8 = 3;
/// Packet headers add some 3 to 6 percent; below this a second is noise.
const REST_FLOOR: u64 = 20_000;
/// The receive timeout of the netlink socket, in microseconds.
const RECV_TIMEOUT_US: i32 = 200_000;
/// Room for the kernel's replies to one recv.
const RECV_BYTES: usize = 64 * 1024;

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(block: &[u8], out: &mut Vec<Tcp>) -> Result<bool, i32> {
        parse_keep(block, out, false)
    }
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};

    /// A message with its header; `body` is its payload, a multiple of 4.
    fn message(ty: u16, body: &[u8]) -> Vec<u8> {
        let mut m = Vec::new();
        m.extend(((NLMSG_HDR + body.len()) as u32).to_ne_bytes());
        m.extend(ty.to_ne_bytes());
        m.extend(0u16.to_ne_bytes());
        m.extend(0u32.to_ne_bytes());
        m.extend(0u32.to_ne_bytes());
        m.extend(body);
        m
    }

    /// An attribute, padded to 4 bytes.
    fn attr(ty: u16, data: &[u8]) -> Vec<u8> {
        let mut a = Vec::new();
        a.extend(((4 + data.len()) as u16).to_ne_bytes());
        a.extend(ty.to_ne_bytes());
        a.extend(data);
        while a.len() % 4 != 0 {
            a.push(0);
        }
        a
    }

    /// A `tcp_info` of the length of a current kernel's, with the counters set.
    fn info(received: u64, sent: u64) -> Vec<u8> {
        let mut info = vec![0u8; TCP_INFO_MIN];
        info[TCP_ACKED..TCP_ACKED + 8].copy_from_slice(&sent.to_ne_bytes());
        info[TCP_RECEIVED..TCP_RECEIVED + 8].copy_from_slice(&received.to_ne_bytes());
        info
    }

    /// A socket message: `src` and `dst` are 4 or 16 bytes, `attrs` follow the fixed part.
    fn sock_msg(
        family: u8,
        src: &[u8],
        dst: &[u8],
        sport: u16,
        uid: u32,
        inode: u32,
        attrs: &[u8],
    ) -> Vec<u8> {
        let mut body = vec![0u8; INET_DIAG_MSG];
        body[0] = family;
        body[4..6].copy_from_slice(&sport.to_be_bytes());
        body[8..8 + src.len()].copy_from_slice(src);
        body[24..24 + dst.len()].copy_from_slice(dst);
        body[64..68].copy_from_slice(&uid.to_ne_bytes());
        body[68..72].copy_from_slice(&inode.to_ne_bytes());
        body.extend(attrs);
        message(SOCK_DIAG_BY_FAMILY, &body)
    }

    fn done() -> Vec<u8> {
        message(NLMSG_DONE, &0i32.to_ne_bytes())
    }

    const REMOTE: [u8; 4] = [93, 184, 216, 34];
    const LOCAL: [u8; 4] = [10, 0, 0, 5];
    const LOOP: [u8; 4] = [127, 0, 0, 1];

    #[test]
    fn parse_reads_the_counters_of_a_tcp_connection() {
        let mut block = sock_msg(
            IPV4,
            &LOCAL,
            &REMOTE,
            40_000,
            1000,
            77,
            &attr(INET_DIAG_INFO, &info(900, 300)),
        );
        block.extend(done());
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Ok(true));
        assert_eq!(
            out,
            vec![Tcp {
                inode: 77,
                uid: 1000,
                received: 900,
                sent: 300
            }]
        );
    }

    #[test]
    fn parse_gives_zeros_for_a_short_tcp_info() {
        let block = sock_msg(
            IPV4,
            &LOCAL,
            &REMOTE,
            40_000,
            1000,
            78,
            &attr(INET_DIAG_INFO, &[1u8; 100]),
        );
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Ok(false));
        assert_eq!(
            out,
            vec![Tcp {
                inode: 78,
                uid: 1000,
                received: 0,
                sent: 0
            }]
        );
    }

    #[test]
    fn parse_ends_at_a_truncated_attribute_without_reading_past_it() {
        // The attribute claims 500 bytes; only 8 follow inside the message.
        let mut broken = Vec::new();
        broken.extend(500u16.to_ne_bytes());
        broken.extend(INET_DIAG_INFO.to_ne_bytes());
        broken.extend([0u8; 4]);
        let block = sock_msg(IPV4, &LOCAL, &REMOTE, 40_000, 1000, 79, &broken);
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Ok(false));
        assert_eq!(
            out,
            vec![Tcp {
                inode: 79,
                uid: 1000,
                received: 0,
                sent: 0
            }]
        );
    }

    #[test]
    fn parse_stops_at_a_message_longer_than_the_block() {
        let mut block = sock_msg(IPV4, &LOCAL, &REMOTE, 40_000, 1000, 80, &[]);
        block.truncate(block.len() - 4);
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Ok(false));
        assert!(out.is_empty());
    }

    #[test]
    fn parse_ends_on_an_empty_or_tiny_block() {
        let mut out = Vec::new();
        assert_eq!(parse(&[], &mut out), Ok(false));
        assert_eq!(parse(&[1, 2, 3], &mut out), Ok(false));
        assert!(out.is_empty());
    }

    #[test]
    fn parse_reports_an_error_message_with_its_errno() {
        let block = message(NLMSG_ERROR, &(-13i32).to_ne_bytes());
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Err(13));
        assert!(out.is_empty());
    }

    #[test]
    fn parse_reads_several_messages_in_one_block() {
        let mut block = sock_msg(IPV4, &LOCAL, &REMOTE, 1, 1000, 10, &[]);
        block.extend(sock_msg(IPV4, &LOCAL, &REMOTE, 2, 1001, 11, &[]));
        block.extend(done());
        let mut out = Vec::new();
        assert_eq!(parse(&block, &mut out), Ok(true));
        let inodes: Vec<u32> = out.iter().map(|t| t.inode).collect();
        assert_eq!(inodes, vec![10, 11]);
    }

    #[test]
    fn parse_leaves_out_loopback_and_inode_zero() {
        let mut block = sock_msg(IPV4, &LOOP, &REMOTE, 1, 1000, 20, &[]);
        block.extend(sock_msg(IPV4, &LOCAL, &LOOP, 1, 1000, 21, &[]));
        block.extend(sock_msg(IPV4, &LOCAL, &REMOTE, 1, 1000, 0, &[]));
        block.extend(sock_msg(IPV4, &LOCAL, &REMOTE, 1, 1000, 22, &[]));
        block.extend(done());
        let mut out = Vec::new();
        parse(&block, &mut out).ok();
        let inodes: Vec<u32> = out.iter().map(|t| t.inode).collect();
        assert_eq!(inodes, vec![22]);
    }

    #[test]
    fn loopback_addresses_of_both_families() {
        let mut v6 = [0u8; 16];
        v6[15] = 1;
        let mut mapped = [0u8; 16];
        mapped[10] = 0xff;
        mapped[11] = 0xff;
        mapped[12] = 127;
        let mut other = [0u8; 16];
        other[0] = 2;
        assert!(is_loop(IPV6, &v6));
        assert!(is_loop(IPV6, &mapped));
        assert!(!is_loop(IPV6, &other));
        assert!(is_loop(
            IPV4,
            &[127, 1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        ));
        assert!(!is_loop(
            IPV4,
            &[10, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
        ));
    }

    #[test]
    fn udp_keeps_only_the_sockets_that_leave_the_machine() {
        let mut block = sock_msg(IPV4, &LOCAL, &REMOTE, 40_000, 0, 30, &[]); // ours, leaves
        block.extend(sock_msg(IPV4, &LOCAL, &REMOTE, 5353, 0, 31, &[])); // mDNS: left out
        block.extend(sock_msg(IPV4, &LOCAL, &LOOP, 40_000, 0, 32, &[])); // peer loopback
        block.extend(sock_msg(IPV4, &LOOP, &REMOTE, 40_000, 0, 33, &[])); // bound loopback
        block.extend(sock_msg(IPV4, &LOCAL, &REMOTE, 40_000, 5, 34, &[])); // someone else's
        block.extend(done());
        let mut out = Vec::new();
        assert_eq!(walk_udp(&block, 0, &mut out), Ok(true));
        assert_eq!(out, vec![30]);
    }

    fn walk_udp(block: &[u8], me: u32, out: &mut Vec<u32>) -> Result<bool, i32> {
        udp_keep(block, me, out)
    }

    #[test]
    fn an_error_message_leaves_the_udp_list_empty_and_is_reported() {
        let block = message(NLMSG_ERROR, &(-22i32).to_ne_bytes());
        let mut out = Vec::new();
        assert_eq!(udp_keep(&block, 0, &mut out), Err(22));
        assert!(out.is_empty());
    }

    #[test]
    fn request_asks_for_every_family_of_the_protocol() {
        let r = request(IPV6, TCP, INFO_EXT, TCP_STATES, 9);
        assert_eq!(u32::from_ne_bytes(r[0..4].try_into().unwrap_or([0; 4])), 72);
        assert_eq!(u16::from_ne_bytes([r[4], r[5]]), SOCK_DIAG_BY_FAMILY);
        assert_eq!(u16::from_ne_bytes([r[6], r[7]]), 0x301);
        assert_eq!(u32::from_ne_bytes([r[8], r[9], r[10], r[11]]), 9);
        assert_eq!((r[16], r[17], r[18]), (IPV6, TCP, 2));
        assert_eq!(u32::from_ne_bytes([r[20], r[21], r[22], r[23]]), TCP_STATES);
    }

    #[test]
    fn a_first_reading_only_learns_and_a_later_one_counts_the_difference() {
        assert_eq!(delta(None, (500, 700)), (500, 700));
        assert_eq!(delta(Some((100, 200)), (150, 260)), (50, 60));
        // A number used again by a new connection: its counters went down.
        assert_eq!(delta(Some((900, 900)), (10, 20)), (10, 20));
    }

    #[test]
    fn share_rest_takes_the_headers_and_the_acknowledgements_out() {
        // Whole 1 000 000 received; connections counted 900 000 received.
        // 900 000 * 106 / 100 = 954 000, leaving 46 000 for the rest.
        assert_eq!(share_rest((1_000_000, 0), (900_000, 0)), (46_000, 0));
        // Sent by connections acknowledges received bytes too: 3 percent.
        assert_eq!(
            share_rest((0, 1_000_000), (900_000, 0)),
            (0, 1_000_000 - 27_000)
        );
    }

    #[test]
    fn share_rest_is_zero_under_20_000_bytes_a_second() {
        assert_eq!(share_rest((100_000, 0), (90_000, 0)), (0, 0));
        assert_eq!(share_rest((0, 0), (5_000_000, 5_000_000)), (0, 0));
        assert_eq!(share_rest((10, 10), (u64::MAX, u64::MAX)), (0, 0));
    }

    #[test]
    fn socket_links_give_their_inode() {
        assert_eq!(socket_inode("socket:[1234]"), Some(1234));
        assert_eq!(socket_inode("pipe:[1234]"), None);
        assert_eq!(socket_inode("socket:[x]"), None);
        assert_eq!(socket_inode("/dev/null"), None);
    }

    fn pair() -> (TcpStream, TcpStream) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback listener in a test");
        let addr = listener
            .local_addr()
            .expect("the listener's address in a test");
        let client = TcpStream::connect(addr).expect("a loopback connection in a test");
        let (server, _) = listener
            .accept()
            .expect("the accepted connection in a test");
        (client, server)
    }

    fn send_and_drain(client: &mut TcpStream, server: &mut TcpStream, n: usize) {
        client
            .write_all(&vec![7u8; n])
            .expect("the bytes are sent in a test");
        let mut got = vec![0u8; n];
        server
            .read_exact(&mut got)
            .expect("the bytes arrive in a test");
    }

    /// The live test needs the kernel's netlink socket; without it there is
    /// nothing to test and the test passes.
    fn netlink_here() -> bool {
        open().is_some()
    }

    #[test]
    fn live_loopback_is_left_out_of_the_readings() {
        if !netlink_here() {
            return;
        }
        // SAFETY: getuid takes no arguments and cannot fail.
        let me = unsafe { libc::getuid() };
        let pid = std::process::id() as i32;
        let mut reader = Reader::new(Path::new("/"), me);
        let (mut client, mut server) = pair();
        reader.read(&[pid]);
        send_and_drain(&mut client, &mut server, 5000);
        for _ in 0..5 {
            let t = reader.read(&[pid]);
            assert!(
                !t.moved.contains_key(&pid),
                "loopback bytes must be left out: {t:?}"
            );
        }
    }

    #[test]
    fn live_bytes_sent_over_loopback_are_found_for_this_process_when_asked() {
        if !netlink_here() {
            return;
        }
        // SAFETY: getuid takes no arguments and cannot fail.
        let me = unsafe { libc::getuid() };
        let pid = std::process::id() as i32;
        let mut reader = Reader::new(Path::new("/"), me);
        reader.loopback = true;
        let (mut client, mut server) = pair();
        reader.read(&[pid]);
        send_and_drain(&mut client, &mut server, 5000);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut sent = 0;
        while sent < 5000 && Instant::now() < deadline {
            let t = reader.read(&[pid]);
            sent = t.moved.get(&pid).map_or(0, |m| m.1);
            if sent < 5000 {
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(sent >= 5000, "the 5000 bytes sent were not found: {sent}");
    }
}

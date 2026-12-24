//! What the parts of the Task Manager hand to each other: plain data, no
//! system calls and no toolkit. `machine.rs`, `processes.rs` and
//! `connections.rs` read the system into it, `sampler.rs` turns two
//! readings into rates, `apps.rs` groups processes into the rows people
//! know, `story.rs` says it in a sentence, and `ui/` draws it.

/// A process, told apart from a later one with the same number by when it
/// started (clock ticks after boot, field 22 of `/proc/PID/stat`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessId {
    pub pid: i32,
    pub started: u64,
}

/// What never changes while a process lives, read once.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Identity {
    /// The kernel's short name, at most 15 characters.
    pub comm: String,
    /// The command line; empty for a kernel thread.
    pub argv: Vec<String>,
    pub uid: u32,
    /// The Flatpak app it runs in, from its own sandbox's `/.flatpak-info`.
    pub flatpak: Option<String>,
    /// A thread of the kernel's own, not a program.
    pub kernel: bool,
}

/// One reading of one process: counters since it started, not rates.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Counters {
    pub parent: i32,
    /// Clock ticks of processor time, its own and the kernel's for it.
    pub ticks: u64,
    /// Bytes of its own, those swapped out too where they can be read, never the
    /// files it shares with others.
    pub memory: u64,
    pub threads: u32,
    /// Bytes read from and written to disks; `None` where only root may ask.
    pub disk: Option<(u64, u64)>,
}

/// What something uses now. Rates are for the time between two readings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Usage {
    /// Percent of the whole computer, every core together: 0 to 100.
    pub processor: f32,
    /// Bytes.
    pub memory: u64,
    /// Bytes a second, read and written together; `None` where not known.
    pub disk: Option<u64>,
    /// Bytes a second.
    pub received: u64,
    pub sent: u64,
    /// Whether part of the network's figure is worked out rather than
    /// counted (`connections::share_rest`): shown with "about".
    pub about: bool,
    /// Percent of the busiest part of the graphics card it uses most;
    /// `None` where no driver tells.
    pub graphics: Option<f32>,
}

/// One process now.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pub id: ProcessId,
    pub parent: i32,
    pub identity: std::sync::Arc<Identity>,
    pub threads: u32,
    pub usage: Usage,
}

/// Which part of the list a row is in, in the order people see them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// Has a window.
    Apps,
    /// A person's app or program without a window.
    Background,
    /// The desktop and the system: shown, never ended from here.
    System,
}

/// An app, or one of the system's parts, with its processes.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// The same from one reading to the next: a desktop file's id, or
    /// `program:NAME`, or `system:NAME`.
    pub key: String,
    pub name: String,
    /// What it is, for the system's parts; empty otherwise.
    pub note: String,
    /// The desktop file's icon, a name or a path.
    pub icon: Option<String>,
    pub section: Section,
    pub usage: Usage,
    /// Most processor first.
    pub processes: Vec<Process>,
}

/// One disk now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Disk {
    /// The maker's own name, else the kernel's, `sda`.
    pub name: String,
    pub usb: bool,
    /// Bytes a second.
    pub read: u64,
    pub written: u64,
    /// Percent of the time it had work.
    pub busy: f32,
}

/// One network device now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Link {
    /// The kernel's name, `eth0`.
    pub name: String,
    pub wifi: bool,
    /// Bytes a second.
    pub received: u64,
    pub sent: u64,
}

/// Where a graphics card is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    /// In the processor, sharing the computer's memory.
    BuiltIn,
    /// A card of its own, with memory of its own.
    Dedicated,
    #[default]
    Unknown,
}

/// One graphics card now. What its driver does not tell is `None`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Card {
    /// The kernel's name, `card0`: the same from one reading to the next.
    pub id: String,
    /// As it is sold, `NVIDIA GeForce GTX 650`.
    pub name: String,
    pub place: Place,
    /// Switched off to save power: nothing of it is read, as that would
    /// wake it.
    pub asleep: bool,
    /// Percent of its busiest part.
    pub busy: Option<f32>,
    /// Bytes of its memory in use, and all it has of its own.
    pub memory_used: Option<u64>,
    pub memory_total: Option<u64>,
    /// Degrees Celsius.
    pub temperature: Option<f32>,
}

/// The whole machine now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Machine {
    /// Percent of every core together.
    pub processor: f32,
    /// Each core's own percent, in order.
    pub cores: Vec<f32>,
    /// Degrees Celsius of the hottest part of the processor.
    pub temperature: Option<f32>,
    /// The fastest core's speed now, in MHz.
    pub speed: Option<u32>,
    pub memory_used: u64,
    pub memory_total: u64,
    pub swap_used: u64,
    pub swap_total: u64,
    /// Bytes a second to and from the disks.
    pub read: u64,
    pub written: u64,
    /// The share of the time the busiest disk had work, 0 to 100.
    pub disk_busy: f32,
    /// Each disk, network device and graphics card, in the kernel's order.
    pub disks: Vec<Disk>,
    pub links: Vec<Link>,
    pub cards: Vec<Card>,
    /// Bytes a second over the cables and radios.
    pub received: u64,
    pub sent: u64,
    /// Bytes since the Task Manager opened.
    pub received_total: u64,
    pub sent_total: u64,
    /// Network traffic of no known app: bytes a second, received and sent.
    pub rest: (u64, u64),
    /// The apps that could have made it: they hold a connection of the kind
    /// the kernel does not count (calls, some downloads).
    pub rest_from: Vec<String>,
    /// The kernel does not tell which app uses the network.
    pub apps_unknown: bool,
    /// How long the computer has been on, in seconds.
    pub uptime: u64,
}

/// One round of reading, ready to draw.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sample {
    pub machine: Machine,
    pub groups: Vec<Group>,
}

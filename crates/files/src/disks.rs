//! USB disks and memory cards, through udisks2, which every files app on
//! Linux speaks to: it mounts them for the person, opens locked ones and
//! writes everything out before one is taken away.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::Duration;

use edel::i18n::{tr, trf};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use crate::folder::Wake;
use crate::kinds;

const BUS: &str = "org.freedesktop.UDisks2";
const TOP: &str = "/org/freedesktop/UDisks2";
const BLOCK: &str = "org.freedesktop.UDisks2.Block";
const FILES: &str = "org.freedesktop.UDisks2.Filesystem";
const LOCKED: &str = "org.freedesktop.UDisks2.Encrypted";
const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
/// One plug makes many messages; the list is read once they are through.
const SETTLE: Duration = Duration::from_millis(150);

type Facts = HashMap<String, OwnedValue>;
type Objects = HashMap<OwnedObjectPath, HashMap<String, Facts>>;

#[derive(Debug, Clone, PartialEq)]
pub struct Disk {
    /// What udisks2 calls it.
    pub id: String,
    pub name: String,
    /// Where its files are, once it is open.
    pub at: Option<PathBuf>,
    /// It wants a password first.
    pub locked: bool,
    drive: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trouble {
    /// A program still has a file on it open.
    Busy,
    Password,
    /// Nothing here reads such a disk, or it is damaged.
    Unreadable,
    Failed,
}

pub enum News {
    All(Vec<Disk>),
    /// The disk asked for, by its first name: a locked one gets another.
    Opened(String, Result<PathBuf, Trouble>),
    /// Every part of the disk of this name is out, or not.
    Out(String, Result<(), Trouble>),
}

pub struct Disks {
    pub all: Vec<Disk>,
    /// Those something is done with.
    pub busy: Vec<String>,
    news: Receiver<News>,
    say: Sender<News>,
    wake: Wake,
    bus: Option<Connection>,
    connected: Receiver<Connection>,
}

impl Disks {
    pub fn start(wake: Wake) -> Disks {
        let (say, news) = channel();
        let (give, connected) = channel();
        let (tell, wakes) = (say.clone(), wake.clone());
        // The bus starts udisks2, which takes a moment nobody waits for.
        thread::spawn(move || {
            if let Ok(bus) = Connection::system() {
                let _ = give.send(bus.clone());
                let _ = watch(&bus, &tell, &wakes);
            }
        });
        Disks {
            all: Vec::new(),
            busy: Vec::new(),
            news,
            say,
            wake,
            bus: None,
            connected,
        }
    }

    /// Without a bus: each disk's name, where it is, and whether it is locked.
    #[cfg(test)]
    pub fn made_up(all: &[(&str, Option<&Path>, bool)]) -> Disks {
        let one = |(name, at, locked): &(&str, Option<&Path>, bool)| Disk {
            id: name.to_string(),
            name: name.to_string(),
            at: at.map(Into::into),
            locked: *locked,
            drive: String::new(),
        };
        let ((say, news), (_, connected)) = (channel(), channel());
        Disks {
            all: all.iter().map(one).collect(),
            busy: Vec::new(),
            news,
            say,
            wake: std::sync::Arc::new(|| ()),
            bus: None,
            connected,
        }
    }

    #[cfg(test)]
    pub fn tell(&self, news: News) {
        let _ = self.say.send(news);
    }

    pub fn hear(&mut self) -> Vec<News> {
        let mut out = Vec::new();
        for news in self.news.try_iter() {
            match &news {
                News::All(all) => {
                    self.all.clone_from(all);
                    continue;
                }
                News::Opened(id, _) | News::Out(id, _) => self.busy.retain(|one| one != id),
            }
            out.push(news);
        }
        out
    }

    /// Makes its files reachable, with the password of a locked one.
    pub fn open(&mut self, disk: &Disk, password: Option<String>) {
        let one = disk.clone();
        self.ask(disk, move |bus| {
            News::Opened(one.id.clone(), open(bus, &one, password.as_deref()))
        });
    }

    /// Writes everything out and lets go of the whole disk.
    pub fn eject(&mut self, disk: &Disk) {
        let (id, drive) = (disk.id.clone(), disk.drive.clone());
        self.ask(disk, move |bus| News::Out(id, eject(bus, &drive)));
    }

    fn ask(&mut self, disk: &Disk, what: impl FnOnce(&Connection) -> News + Send + 'static) {
        if self.busy.contains(&disk.id) {
            return;
        }
        if let Ok(bus) = self.connected.try_recv() {
            self.bus = Some(bus);
        }
        let Some(bus) = self.bus.clone() else { return };
        self.busy.push(disk.id.clone());
        let (say, wake) = (self.say.clone(), self.wake.clone());
        thread::spawn(move || {
            let _ = say.send(what(&bus));
            wake();
        });
    }
}

fn watch(bus: &Connection, say: &Sender<News>, wake: &Wake) -> zbus::Result<()> {
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .sender(BUS)?
        .path_namespace(TOP)?
        .build();
    let changes = MessageIterator::for_match_rule(rule, bus, Some(64))?;
    let (tell, told) = channel();
    thread::spawn(move || {
        // Ends with the bus, or when nobody listens.
        for _ in changes {
            if tell.send(()).is_err() {
                return;
            }
        }
    });
    let mut last = None;
    loop {
        let all = listed(&objects(bus)?);
        if last.as_ref() != Some(&all) {
            last = Some(all.clone());
            if say.send(News::All(all)).is_err() {
                return Ok(());
            }
            wake();
        }
        if told.recv().is_err() {
            return Ok(());
        }
        thread::sleep(SETTLE);
        while told.try_recv().is_ok() {}
    }
}

fn objects(bus: &Connection) -> zbus::Result<Objects> {
    let manager = Some("org.freedesktop.DBus.ObjectManager");
    let answer = bus.call_method(Some(BUS), TOP, manager, "GetManagedObjects", &())?;
    answer.body().deserialize()
}

fn text(facts: &Facts, key: &str) -> String {
    let value = facts.get(key).map(|value| &**value);
    match value {
        Some(Value::Str(text)) => text.to_string(),
        Some(Value::ObjectPath(path)) => path.to_string(),
        _ => String::new(),
    }
}

fn is(facts: &Facts, key: &str) -> bool {
    matches!(
        facts.get(key).map(|value| &**value),
        Some(Value::Bool(true))
    )
}

fn size(facts: &Facts) -> u64 {
    match facts.get("Size").map(|value| &**value) {
        Some(Value::U64(size)) => *size,
        _ => 0,
    }
}

/// The first place a disk's files are at; udisks2 ends each with a 0.
fn place(files: &Facts) -> Option<PathBuf> {
    let all = files.get("MountPoints")?.try_clone().ok()?;
    let all: Vec<Vec<u8>> = all.try_into().ok()?;
    let first = all.first()?;
    let end = first.iter().position(|b| *b == 0).unwrap_or(first.len());
    Some(Path::new(OsStr::from_bytes(&first[..end])).to_path_buf())
}

/// The disks a person can take out, in the order they were plugged in.
fn listed(all: &Objects) -> Vec<Disk> {
    let facts = |id: &str, kind: &str| {
        let id = ObjectPath::try_from(id).ok()?;
        all.get(&OwnedObjectPath::from(id))?.get(kind)
    };
    let mut out = Vec::new();
    for (id, kinds) in all {
        let Some(block) = kinds.get(BLOCK) else {
            continue;
        };
        // What an unlocked disk holds is a disk of its own, in the first one.
        let within = text(block, "CryptoBackingDevice");
        let outer = facts(&within, BLOCK).unwrap_or(block);
        let drive = text(outer, "Drive");
        let Some(driven) = facts(&drive, DRIVE) else {
            continue;
        };
        let out_of = is(driven, "Removable")
            || is(driven, "MediaRemovable")
            || text(driven, "ConnectionBus") == "usb";
        if !out_of || is(outer, "HintIgnore") || is(outer, "HintSystem") {
            continue;
        }
        let open = kinds.get(LOCKED).is_some_and(|locked| {
            let inside = text(locked, "CleartextDevice");
            facts(&inside, BLOCK).is_some()
        });
        let locked = kinds.contains_key(LOCKED) && !open;
        let files = kinds.get(FILES);
        if files.is_none() && !locked {
            continue;
        }
        let names = [text(block, "HintName"), text(block, "IdLabel")];
        let name = names.into_iter().find(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| match size(block) {
            0 => tr("Disk").into(),
            size => trf("{size} disk", &[("size", &kinds::size(size))]),
        });
        // An unlocked one stays in the place of the locked one.
        let place_of = match within.is_empty() || within == "/" {
            true => id.to_string(),
            false => within,
        };
        let disk = Disk {
            id: id.to_string(),
            name,
            at: files.and_then(place),
            locked,
            drive,
        };
        out.push((place_of, disk));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|(_, disk)| disk).collect()
}

type Hints = HashMap<&'static str, Value<'static>>;

fn call<B>(
    bus: &Connection,
    id: &str,
    kind: &str,
    what: &str,
    body: &B,
) -> Result<zbus::Message, Trouble>
where
    B: serde::ser::Serialize + zbus::zvariant::DynamicType,
{
    bus.call_method(Some(BUS), id, Some(kind), what, body)
        .map_err(|error| match &error {
            zbus::Error::MethodError(name, words, _) => {
                let words = words.as_deref().unwrap_or_default();
                trouble(name.as_str(), words)
            }
            _ => Trouble::Failed,
        })
}

fn trouble(name: &str, words: &str) -> Trouble {
    if name.ends_with(".DeviceBusy") || words.contains("target is busy") {
        Trouble::Busy
    } else if words.contains("Failed to activate device") || words.contains("passphrase") {
        Trouble::Password
    } else if words.contains("wrong fs type") || words.contains("unknown filesystem") {
        Trouble::Unreadable
    } else {
        eprintln!("edel-files: udisks2: {name}: {words}");
        Trouble::Failed
    }
}

fn open(bus: &Connection, disk: &Disk, password: Option<&str>) -> Result<PathBuf, Trouble> {
    let mut id = disk.id.clone();
    if disk.locked {
        let word = password.ok_or(Trouble::Password)?;
        let inside = call(bus, &id, LOCKED, "Unlock", &(word, Hints::new()))?;
        let inside: OwnedObjectPath = inside.body().deserialize().map_err(|_| Trouble::Failed)?;
        id = inside.to_string();
    }
    match call(bus, &id, FILES, "Mount", &(Hints::new(),)) {
        Ok(at) => {
            let at: String = at.body().deserialize().map_err(|_| Trouble::Failed)?;
            Ok(at.into())
        }
        // Somebody else was quicker.
        Err(why) => {
            let all = listed(&objects(bus).map_err(|_| Trouble::Failed)?);
            let there = all.into_iter().find(|one| one.id == id);
            there.and_then(|one| one.at).ok_or(why)
        }
    }
}

fn eject(bus: &Connection, drive: &str) -> Result<(), Trouble> {
    let all = objects(bus).map_err(|_| Trouble::Failed)?;
    let parts = listed(&all).into_iter().filter(|one| one.drive == drive);
    for one in parts.filter(|one| one.at.is_some()) {
        call(bus, &one.id, FILES, "Unmount", &(Hints::new(),))?;
    }
    for (id, kinds) in &all {
        let (Some(block), Some(locked)) = (kinds.get(BLOCK), kinds.get(LOCKED)) else {
            continue;
        };
        if text(block, "Drive") == drive && text(locked, "CleartextDevice").len() > 1 {
            call(bus, id, LOCKED, "Lock", &(Hints::new(),))?;
        }
    }
    let id = ObjectPath::try_from(drive).map_err(|_| Trouble::Failed)?;
    let driven = all.get(&OwnedObjectPath::from(id));
    let Some(driven) = driven.and_then(|kinds| kinds.get(DRIVE)) else {
        return Ok(());
    };
    // Everything is written out by now. A disk that stays on, as a card's
    // reader does, is as safe to take.
    let what = match (is(driven, "CanPowerOff"), is(driven, "Ejectable")) {
        (_, true) if is(driven, "MediaRemovable") && !is(driven, "CanPowerOff") => "Eject",
        (true, _) => "PowerOff",
        (_, true) => "Eject",
        _ => return Ok(()),
    };
    if let Err(why) = call(bus, drive, DRIVE, what, &(Hints::new(),)) {
        eprintln!("edel-files: {what} of {drive}: {why:?}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn owned(value: Value<'_>) -> OwnedValue {
        value.try_to_owned().unwrap()
    }

    fn path(id: &str) -> Value<'_> {
        Value::ObjectPath(ObjectPath::try_from(id).unwrap())
    }

    fn add(all: &mut Objects, id: &str, kind: &str, facts: &[(&str, Value<'_>)]) {
        let id = OwnedObjectPath::try_from(id).unwrap();
        let facts = facts.iter();
        let facts = facts.map(|(key, value)| (key.to_string(), owned(value.try_clone().unwrap())));
        all.entry(id)
            .or_default()
            .insert(kind.into(), facts.collect());
    }

    #[test]
    fn only_disks_a_person_can_take_out_are_listed() {
        let mut all = Objects::new();
        let usb = [("Removable", true.into()), ("ConnectionBus", "usb".into())];
        add(&mut all, "/d/stick", DRIVE, &usb);
        add(&mut all, "/d/own", DRIVE, &[("Removable", false.into())]);
        let block = |drive: &'static str, name: &'static str| {
            [
                ("Drive", path(drive)),
                ("IdLabel", name.into()),
                ("Size", 16_000_000_000u64.into()),
            ]
        };
        add(&mut all, "/b/a", BLOCK, &block("/d/stick", ""));
        add(&mut all, "/b/a1", BLOCK, &block("/d/stick", "PHOTOS"));
        let at = vec![b"/run/media/ann/PHOTOS\0".to_vec()];
        add(&mut all, "/b/a1", FILES, &[("MountPoints", at.into())]);
        add(&mut all, "/b/a2", BLOCK, &block("/d/stick", ""));
        add(
            &mut all,
            "/b/a2",
            FILES,
            &[("MountPoints", Vec::<Vec<u8>>::new().into())],
        );
        add(&mut all, "/b/a3", BLOCK, &block("/d/stick", "SAFE"));
        add(&mut all, "/b/a3", LOCKED, &[("CleartextDevice", path("/"))]);
        add(&mut all, "/b/own1", BLOCK, &block("/d/own", "root"));
        add(&mut all, "/b/own1", FILES, &[]);
        let shown = |all: &Objects| {
            let one = |one: Disk| (one.name, one.at.is_some(), one.locked);
            listed(all).into_iter().map(one).collect::<Vec<_>>()
        };
        let want = [
            ("PHOTOS", true, false),
            ("16.0 GB disk", false, false),
            ("SAFE", false, true),
        ];
        assert_eq!(
            shown(&all),
            want.map(|(name, at, locked)| (name.into(), at, locked))
        );

        // Unlocked, what is in it takes its place.
        add(
            &mut all,
            "/b/a3",
            LOCKED,
            &[("CleartextDevice", path("/b/dm"))],
        );
        let inside = [
            ("CryptoBackingDevice", path("/b/a3")),
            ("IdLabel", "Letters".into()),
        ];
        add(&mut all, "/b/dm", BLOCK, &inside);
        add(&mut all, "/b/dm", FILES, &[]);
        let names: Vec<_> = shown(&all).into_iter().map(|one| one.0).collect();
        assert_eq!(names, ["PHOTOS", "16.0 GB disk", "Letters"]);
    }
}

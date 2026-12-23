//! Networks as NetworkManager reports them (roadmap M5.8a), through
//! `nmcli -t`: whether the machine is online, its wired and wireless
//! devices, the Wi-Fi networks in range with their signal and whether they
//! ask for a password, the connections it remembers, and the commands that
//! join, leave and forget. Settings' Network page reads and acts here, and
//! the panel's quick settings will (M5.9), so the reading is written once.
//!
//! Wi-Fi networks and their passwords are NetworkManager's own state, kept
//! in `/etc/NetworkManager/system-connections/` (root only), so no key of
//! the settings file holds them and the file never carries a secret
//! (ADR-006). `nmcli` is the one command line to this; a machine without it
//! (no `network` feature) says so. The list is generic on purpose
//! (ADR-011): a device is whatever NetworkManager lists, and nothing here
//! assumes it is local or that there is only one. Std only.

use std::path::Path;
use std::time::Duration;

use anyhow::{Result, bail};

use crate::i18n::trf;
use crate::tool;

/// The program every call goes through, found on the `PATH`.
pub const NMCLI: &str = "nmcli";

/// How long a read may take before the page gives up on it.
const READ_TIME: Duration = Duration::from_secs(15);

/// How long joining a network may take: `nmcli` waits up to 90 s itself.
const JOIN_TIME: Duration = Duration::from_secs(100);

/// The columns of a line of `nmcli -t`, which separates them with `:` and
/// escapes a `:` or `\` in a value with a `\`: `a:b\:c` is `a` and `b:c`.
pub fn fields(line: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let c = match c {
            ':' => {
                fields.push(String::new());
                continue;
            }
            '\\' => chars.next().unwrap_or('\\'),
            c => c,
        };
        if let Some(last) = fields.last_mut() {
            last.push(c);
        }
    }
    fields
}

/// How online the machine is, the first column of `nmcli general status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Connected to a network
    Connected,
    /// Connected, but only to this network or to nothing beyond it
    Limited,
    /// Joining a network, or leaving one
    Connecting,
    /// Not connected
    Disconnected,
    /// Networking is switched off, as in flight mode
    Asleep,
}

/// The text of `nmcli -t general status`, one line such as
/// `connected:full:enabled:enabled:enabled:enabled`: the state, the
/// connectivity, then the hardware and software switches of Wi-Fi and of
/// mobile broadband. Gives the state and whether Wi-Fi is switched on; none
/// when the text is not that.
pub fn parse_status(text: &str) -> Option<(State, bool)> {
    let f = fields(text.lines().find(|l| !l.trim().is_empty())?);
    let state = match f.first()?.as_str() {
        "connected" => State::Connected,
        "connected (site only)" | "connected (local only)" => State::Limited,
        "connecting" | "disconnecting" => State::Connecting,
        "disconnected" => State::Disconnected,
        "asleep" => State::Asleep,
        _ => return None,
    };
    let on = |at: usize| f.get(at).is_some_and(|s| s == "enabled");
    Some((state, on(2) && on(3)))
}

/// What kind of interface a device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ethernet,
    Wifi,
    /// Loopback, bridges, tunnels and the rest
    Other,
}

impl Kind {
    fn of_device(name: &str) -> Kind {
        match name {
            "ethernet" => Kind::Ethernet,
            "wifi" => Kind::Wifi,
            _ => Kind::Other,
        }
    }

    fn of_connection(name: &str) -> Kind {
        match name {
            "802-3-ethernet" => Kind::Ethernet,
            "802-11-wireless" => Kind::Wifi,
            _ => Kind::Other,
        }
    }
}

/// How far a device is from being connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Connected,
    Connecting,
    /// Ready, with nothing connected
    Disconnected,
    /// No cable, an adapter switched off, or something else in the way
    Unavailable,
    /// NetworkManager leaves it alone
    Unmanaged,
}

/// One interface, a line of `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION
/// device status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub kind: Kind,
    pub link: Link,
    /// The connection it uses, such as `Wired connection 1` or a Wi-Fi's name
    pub connection: Option<String>,
}

/// The devices in the text of `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION
/// device status`, lines such as `eth0:ethernet:connected:Wired connection 1`.
pub fn parse_devices(text: &str) -> Vec<Device> {
    text.lines()
        .filter_map(|line| {
            let [name, kind, state, connection] = <[String; 4]>::try_from(fields(line)).ok()?;
            if name.is_empty() {
                return None;
            }
            let link = match state.as_str() {
                s if s.starts_with("connected") && s.contains("externally") => Link::Unmanaged,
                s if s.starts_with("connected") => Link::Connected,
                s if s.starts_with("connecting") || s == "deactivating" => Link::Connecting,
                "disconnected" => Link::Disconnected,
                "unmanaged" => Link::Unmanaged,
                _ => Link::Unavailable,
            };
            Some(Device {
                name,
                kind: Kind::of_device(&kind),
                link,
                connection: Some(connection).filter(|c| !c.is_empty() && c != "--"),
            })
        })
        .collect()
}

/// A connection NetworkManager remembers, a line of `nmcli -t -f
/// NAME,TYPE,DEVICE connection show`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// What `nmcli connection up id NAME` takes; a Wi-Fi's is its name
    pub name: String,
    pub kind: Kind,
    /// The device it is active on, none when it is not
    pub device: Option<String>,
}

/// The connections in the text of `nmcli -t -f NAME,TYPE,DEVICE connection
/// show`, lines such as `Home:802-11-wireless:wlan0`.
pub fn parse_connections(text: &str) -> Vec<Saved> {
    text.lines()
        .filter_map(|line| {
            let [name, kind, device] = <[String; 3]>::try_from(fields(line)).ok()?;
            if name.is_empty() {
                return None;
            }
            Some(Saved {
                name,
                kind: Kind::of_connection(&kind),
                device: Some(device).filter(|d| !d.is_empty() && d != "--"),
            })
        })
        .collect()
}

/// A Wi-Fi network in range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wifi {
    pub ssid: String,
    /// 0 to 100
    pub signal: u8,
    /// Whether it asks for a password
    pub secured: bool,
    /// How it is protected, as `nmcli` names it, such as `WPA2 WPA3`;
    /// empty for an open network
    pub security: String,
    /// Its frequency in MHz, such as 5180
    pub frequency: Option<u32>,
    pub channel: Option<u32>,
    /// The most the access point offers, in Mbit/s
    pub rate: Option<u32>,
    /// Whether this machine is connected to it
    pub in_use: bool,
    /// Whether the machine remembers it, so joining it asks for nothing
    pub saved: bool,
}

impl Wifi {
    /// The signal as one to four bars.
    pub fn bars(&self) -> u8 {
        match self.signal {
            0..=24 => 1,
            25..=49 => 2,
            50..=74 => 3,
            _ => 4,
        }
    }

    /// The band its frequency lies in, as people and routers name it.
    pub fn band(&self) -> Option<&'static str> {
        match self.frequency? {
            2400..=2500 => Some("2.4 GHz"),
            4900..=5924 => Some("5 GHz"),
            5925..=7125 => Some("6 GHz"),
            _ => None,
        }
    }
}

/// What a page of one network needs of each access point, the fields
/// [`parse_wifi`] reads.
const WIFI_FIELDS: &str = "IN-USE,SSID,SIGNAL,SECURITY,FREQ,CHAN,RATE";

/// The networks in the text of `nmcli -t -f` [`WIFI_FIELDS`] `device wifi
/// list`, lines such as `*:Home:78:WPA2:5180 MHz:36:540 Mbit/s`, the last
/// three left out where a line has none: one for each name (a
/// network with several access points shows the one in use, else the
/// strongest), the one in use first, then the strongest first. A hidden
/// network has no name and is left out. `saved` is false: this text does
/// not say, [`Snapshot`] fills it in.
pub fn parse_wifi(text: &str) -> Vec<Wifi> {
    let mut found: Vec<Wifi> = Vec::new();
    for line in text.lines() {
        let line = fields(line);
        let [in_use, ssid, signal, security, rest @ ..] = line.as_slice() else {
            continue;
        };
        if ssid.is_empty() {
            continue;
        }
        // `5180 MHz`, `36` and `540 Mbit/s`: the number each starts with.
        let number = |at: usize| rest.get(at)?.split_whitespace().next()?.parse().ok();
        let security = if security == "--" { "" } else { security };
        let network = Wifi {
            signal: signal.trim().parse().unwrap_or(0).min(100),
            secured: !security.is_empty(),
            security: security.to_string(),
            frequency: number(0),
            channel: number(1),
            rate: number(2),
            in_use: in_use.trim() == "*",
            saved: false,
            ssid: ssid.clone(),
        };
        match found.iter_mut().find(|w| w.ssid == network.ssid) {
            Some(same) if (network.in_use, network.signal) > (same.in_use, same.signal) => {
                *same = network;
            }
            Some(_) => {}
            None => found.push(network),
        }
    }
    found.sort_by_key(|w| std::cmp::Reverse((w.in_use, w.signal)));
    found
}

/// How the machine is connected, for the card at the head of the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Summary {
    /// Through a cable
    Wired { limited: bool },
    /// Through the Wi-Fi network of this name
    Wireless { ssid: String, limited: bool },
    /// Joining a network
    Connecting,
    /// Switched off, as in flight mode
    Asleep,
    /// Connected to nothing
    Offline,
}

/// Everything the Network page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub state: State,
    /// Whether Wi-Fi is switched on (and its adapter's switch is not off)
    pub wifi_on: bool,
    pub devices: Vec<Device>,
    /// The Wi-Fi networks in range; empty with Wi-Fi off or no adapter
    pub networks: Vec<Wifi>,
    pub saved: Vec<Saved>,
}

impl Snapshot {
    /// Whether the machine has a Wi-Fi adapter NetworkManager manages.
    pub fn has_wifi(&self) -> bool {
        self.devices.iter().any(|d| d.kind == Kind::Wifi)
    }

    /// The first wired device, which the page shows as the wired connection.
    pub fn wired(&self) -> Option<&Device> {
        self.devices.iter().find(|d| d.kind == Kind::Ethernet)
    }

    /// The Wi-Fi networks the machine remembers that are not in range.
    pub fn away(&self) -> Vec<&Saved> {
        self.saved
            .iter()
            .filter(|s| s.kind == Kind::Wifi && !self.networks.iter().any(|w| w.ssid == s.name))
            .collect()
    }

    /// The Wi-Fi device connected to the network `ssid`, none when it is
    /// not the one in use.
    pub fn device_on(&self, ssid: &str) -> Option<&Device> {
        self.devices.iter().find(|d| {
            d.kind == Kind::Wifi
                && d.link == Link::Connected
                && (d.connection.as_deref() == Some(ssid)
                    || self.networks.iter().any(|w| w.in_use && w.ssid == ssid))
        })
    }

    /// How the machine is connected: a cable wins over Wi-Fi, as it does
    /// for the route NetworkManager prefers.
    pub fn summary(&self) -> Summary {
        let limited = self.state == State::Limited;
        let on = |kind| {
            self.devices
                .iter()
                .find(|d| d.kind == kind && d.link == Link::Connected)
        };
        if self.state == State::Asleep {
            Summary::Asleep
        } else if on(Kind::Ethernet).is_some() {
            Summary::Wired { limited }
        } else if let Some(device) = on(Kind::Wifi) {
            let ssid = self
                .networks
                .iter()
                .find(|w| w.in_use)
                .map(|w| w.ssid.clone())
                .or_else(|| device.connection.clone())
                .unwrap_or_default();
            Summary::Wireless { ssid, limited }
        } else if self.state == State::Connecting
            || self.devices.iter().any(|d| d.link == Link::Connecting)
        {
            Summary::Connecting
        } else {
            Summary::Offline
        }
    }
}

/// The address facts of one device, `nmcli -t device show`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Detail {
    pub device: String,
    pub hardware: Option<String>,
    pub addresses: Vec<String>,
    pub gateway: Option<String>,
    pub dns: Vec<String>,
    /// Whether NetworkManager takes its connection for one with limited
    /// data, set by a person or guessed from the network
    pub metered: bool,
}

/// The devices in the text of `nmcli -t -f GENERAL.DEVICE,GENERAL.HWADDR,
/// GENERAL.METERED,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS device show`, lines such as
/// `IP4.ADDRESS[1]:10.0.2.15/24`; a new device starts at its
/// `GENERAL.DEVICE`. Empty values are left out.
pub fn parse_details(text: &str) -> Vec<Detail> {
    let mut details: Vec<Detail> = Vec::new();
    for line in text.lines() {
        let f = fields(line);
        let (Some(key), value) = (f.first(), f.get(1..).unwrap_or_default().join(":")) else {
            continue;
        };
        // `IP4.ADDRESS[1]` and `IP4.ADDRESS[2]` are the same key.
        let key = key.split('[').next().unwrap_or_default();
        if key == "GENERAL.DEVICE" {
            details.push(Detail {
                device: value,
                ..Detail::default()
            });
            continue;
        }
        let (Some(current), false) = (details.last_mut(), value.is_empty() || value == "--") else {
            continue;
        };
        match key {
            "GENERAL.HWADDR" => current.hardware = Some(value),
            "GENERAL.METERED" => current.metered = parse_metered(&value),
            "IP4.ADDRESS" => current.addresses.push(value),
            "IP4.GATEWAY" => current.gateway = Some(value),
            "IP4.DNS" => current.dns.push(value),
            _ => {}
        }
    }
    details
}

/// Whether the text of `nmcli -g GENERAL.METERED device show`, one line
/// per device (`yes`, `yes (guessed)`, `no`, `no (guessed)` or `unknown`),
/// says a device the machine uses is metered, such as a phone's hotspot or
/// a mobile plan: any `yes` counts, so downloads that can wait do.
pub fn parse_metered(text: &str) -> bool {
    text.lines().any(|line| line.trim().starts_with("yes"))
}

/// Whether the machine is online through a metered connection, as
/// [`parse_metered`] reads NetworkManager; false without NetworkManager.
pub fn metered() -> bool {
    nmcli(
        &words(&["-g", "GENERAL.METERED", "device", "show"]),
        READ_TIME,
    )
    .is_ok_and(|text| parse_metered(&text))
}

/// `nmcli` with `args`, giving what it printed, or why it could not.
fn nmcli(args: &[String], time: Duration) -> Result<String> {
    nmcli_with(args, None, time)
}

/// [`nmcli`] with `input` on its standard input: how a password reaches
/// NetworkManager without showing in an argument list, which every
/// process on the machine can read in `/proc` while `nmcli` runs.
fn nmcli_with(args: &[String], input: Option<&str>, time: Duration) -> Result<String> {
    let line = tool::command_line(NMCLI, &hidden(args));
    let done = match tool::run_with(NMCLI, args, input, time) {
        Ok(done) => done,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => bail!(
            "{}",
            trf(
                "this machine has no {program}, so it has no network manager; the network feature brings NetworkManager",
                &[("program", NMCLI)]
            )
        ),
        Err(e) => bail!(
            "{}",
            trf(
                "could not run {program}: {error}",
                &[("program", NMCLI), ("error", &e.to_string())]
            )
        ),
    };
    if done.timed_out {
        bail!(
            "{}",
            trf(
                "{command} did not answer within {seconds} s; NetworkManager may be busy, so try again in a moment",
                &[("command", &line), ("seconds", &time.as_secs().to_string())]
            )
        );
    }
    if !done.ok() {
        bail!("{}", explain(&line, &done.err, &done.out));
    }
    Ok(done.out)
}

/// `args` with a Wi-Fi password replaced by the word `PASSWORD`, as
/// Settings' Copy as command shows it, so no message ever repeats one.
fn hidden(args: &[String]) -> Vec<String> {
    let after_password = std::iter::once(false).chain(args.iter().map(|a| a == "password"));
    args.iter()
        .zip(after_password)
        .map(|(word, hide)| if hide { "PASSWORD" } else { word }.to_string())
        .collect()
}

/// What a failed `nmcli` said, in words that tell what to do.
fn explain(line: &str, err: &str, out: &str) -> String {
    let said = if err.trim().is_empty() { out } else { err };
    let said = said.trim().trim_start_matches("Error: ");
    if said.contains("NetworkManager is not running") {
        return crate::i18n::tr(
            "NetworkManager is not running, so there is no network to show; it starts with the machine, so restart the computer if it stays off",
        )
        .to_string();
    }
    if said.contains("Not authorized") || said.contains("not authorized") {
        return crate::i18n::tr(
            "NetworkManager refused, because only the people at this machine (group seat) may change the network",
        )
        .to_string();
    }
    trf(
        "{command} failed: {said}",
        &[("command", line), ("said", said)],
    )
}

/// `nmcli` with `args` as a line to type, what Copy as command shows.
pub fn command_line(args: &[String]) -> String {
    tool::command_line(NMCLI, args)
}

fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

/// The arguments that switch Wi-Fi on or off.
pub fn radio_args(on: bool) -> Vec<String> {
    words(&["radio", "wifi", if on { "on" } else { "off" }])
}

/// The arguments that switch every radio NetworkManager looks after, Wi-Fi
/// and mobile broadband, on or off: flight mode, with Bluetooth's own
/// switch (the panel's Airplane mode tile, M5.9a).
pub fn radios_args(on: bool) -> Vec<String> {
    words(&["radio", "all", if on { "on" } else { "off" }])
}

/// The arguments that join the Wi-Fi network `ssid`, with `password` when
/// it is a new one that asks for it: the one line a person types, which
/// Copy as command shows. [`join`] itself never puts a password in an
/// argument list (see [`add_args`] and [`password_input`]).
pub fn join_args(ssid: &str, password: Option<&str>) -> Vec<String> {
    let mut args = words(&["device", "wifi", "connect", ssid]);
    if let Some(password) = password {
        args.extend(words(&["password", password]));
    }
    args
}

/// The `key-mgmt` NetworkManager needs for a network whose security, as
/// `nmcli device wifi list` shows it, is `security`: `wpa-psk` for WPA1 or
/// WPA2, with or without WPA3 beside them, `sae` for WPA3 alone, and none
/// for WEP, a company sign-in (802.1X) or anything else a password alone
/// cannot join.
pub fn key_mgmt(security: &str) -> Option<&'static str> {
    let has = |word: &str| security.split_whitespace().any(|w| w == word);
    if has("802.1X") {
        None
    } else if has("WPA1") || has("WPA2") {
        Some("wpa-psk")
    } else if has("WPA3") {
        Some("sae")
    } else {
        None
    }
}

/// The arguments that make a new Wi-Fi connection `ssid` with `key_mgmt`
/// and no password yet, not joined by itself until [`join`] has joined it
/// once.
pub fn add_args(ssid: &str, key_mgmt: &str) -> Vec<String> {
    words(&[
        "connection",
        "add",
        "type",
        "wifi",
        "con-name",
        ssid,
        "ssid",
        ssid,
        "connection.autoconnect",
        "no",
        "802-11-wireless-security.key-mgmt",
        key_mgmt,
    ])
}

/// The arguments that open the connection `name` in `nmcli`'s editor,
/// which reads [`password_input`] on its standard input.
pub fn edit_args(name: &str) -> Vec<String> {
    words(&["connection", "edit", "id", name])
}

/// What `nmcli connection edit` reads to keep `password` in the
/// connection, or none when it is not one a WPA network takes: 8 to 63
/// characters a keyboard types, or 64 hexadecimal digits, on one line.
pub fn password_input(password: &str) -> Option<String> {
    let typed = (8..=63).contains(&password.chars().count())
        && password.chars().all(|c| c == ' ' || c.is_ascii_graphic());
    let hex = password.len() == 64 && password.chars().all(|c| c.is_ascii_hexdigit());
    // The editor trims a value, so a space at either end would be lost.
    let trimmed = password.trim() == password;
    ((typed || hex) && trimmed)
        .then(|| format!("set 802-11-wireless-security.psk {password}\nsave persistent\nquit\n"))
}

/// The arguments that set `property` of the connection `name`.
fn modify_args(name: &str, property: &str, on: bool) -> Vec<String> {
    let value = if on { "yes" } else { "no" };
    words(&["connection", "modify", "id", name, property, value])
}

/// The arguments that let NetworkManager join `name` by itself from now
/// on, or stop it.
pub fn autoconnect_args(name: &str, on: bool) -> Vec<String> {
    modify_args(name, "connection.autoconnect", on)
}

/// The arguments that say whether the network `name` has limited data, in
/// place of what NetworkManager guesses.
pub fn metered_args(name: &str, on: bool) -> Vec<String> {
    modify_args(name, "connection.metered", on)
}

/// The arguments that print the password of the connection `name`, as it
/// is, with no escapes.
pub fn password_args(name: &str) -> Vec<String> {
    words(&[
        "--show-secrets",
        "--escape",
        "no",
        "--get-values",
        "802-11-wireless-security.psk",
        "connection",
        "show",
        "id",
        name,
    ])
}

/// What a remembered Wi-Fi network is set to, for its own page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Profile {
    /// Whether NetworkManager joins it by itself
    pub autoconnect: bool,
    /// Whether a person said it has limited data; none leaves it to
    /// NetworkManager's guess
    pub metered: Option<bool>,
    /// How it signs in, such as `wpa-psk` or `sae`; none for an open one
    pub key_mgmt: Option<String>,
}

impl Profile {
    /// Whether it holds a password that other devices can join with, as a
    /// company sign-in and an open network do not.
    pub fn has_password(&self) -> bool {
        matches!(self.key_mgmt.as_deref(), Some("wpa-psk" | "sae"))
    }

    /// How it is protected in `nmcli device wifi list`'s words, for a
    /// network that is not in range.
    pub fn security(&self) -> &'static str {
        match self.key_mgmt.as_deref() {
            None => "",
            Some("wpa-psk") => "WPA2",
            Some("sae") => "WPA3",
            Some("wpa-eap" | "wpa-eap-suite-b-192") => "802.1X",
            Some(_) => "WEP",
        }
    }
}

/// The fields [`parse_profile`] reads.
const PROFILE_FIELDS: &str =
    "connection.autoconnect,connection.metered,802-11-wireless-security.key-mgmt";

/// The profile in the text of `nmcli -t -f` [`PROFILE_FIELDS`] `connection
/// show id NAME`, lines such as `connection.autoconnect:yes`.
pub fn parse_profile(text: &str) -> Profile {
    let mut profile = Profile::default();
    for line in text.lines() {
        let f = fields(line);
        let [key, value] = f.as_slice() else {
            continue;
        };
        match (key.as_str(), value.as_str()) {
            ("connection.autoconnect", value) => profile.autoconnect = value == "yes",
            ("connection.metered", "yes") => profile.metered = Some(true),
            ("connection.metered", "no") => profile.metered = Some(false),
            ("802-11-wireless-security.key-mgmt", value) if !value.is_empty() && value != "--" => {
                profile.key_mgmt = Some(value.to_string());
            }
            _ => {}
        }
    }
    profile
}

/// The text of the QR code that lets a phone join `ssid`, the `WIFI:` form
/// Android and iOS cameras read, `password` none for an open network. WPA
/// stands for every WPA version there, WPA3 too.
pub fn share_text(ssid: &str, password: Option<&str>) -> String {
    let escaped = |text: &str| {
        let mut out = String::new();
        for c in text.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    match password {
        Some(password) => format!("WIFI:T:WPA;S:{};P:{};;", escaped(ssid), escaped(password)),
        None => format!("WIFI:T:nopass;S:{};;", escaped(ssid)),
    }
}

/// The arguments that join a connection the machine remembers.
pub fn up_args(name: &str) -> Vec<String> {
    words(&["connection", "up", "id", name])
}

/// The arguments that make the machine forget a connection and its
/// password.
pub fn forget_args(name: &str) -> Vec<String> {
    words(&["connection", "delete", "id", name])
}

/// The arguments that disconnect a device.
pub fn leave_args(device: &str) -> Vec<String> {
    words(&["device", "disconnect", device])
}

/// What the page shows now: the state, the devices, and the networks in
/// range with the ones the machine remembers marked.
pub fn read() -> Result<Snapshot> {
    let run = |args: &[&str]| nmcli(&words(args), READ_TIME);
    let status = run(&["-t", "general", "status"])?;
    let Some((state, wifi_on)) = parse_status(&status) else {
        bail!(
            "{}",
            trf(
                "could not read the state of the network from nmcli, which printed {text:?}",
                &[("text", status.trim())]
            )
        );
    };
    let devices = parse_devices(&run(&[
        "-t",
        "-f",
        "DEVICE,TYPE,STATE,CONNECTION",
        "device",
        "status",
    ])?);
    let saved = parse_connections(&run(&[
        "-t",
        "-f",
        "NAME,TYPE,DEVICE",
        "connection",
        "show",
    ])?);
    let mut networks = Vec::new();
    if wifi_on && devices.iter().any(|d| d.kind == Kind::Wifi) {
        // A list that cannot be read is an empty one: the rest still shows.
        let list = run(&["-t", "-f", WIFI_FIELDS, "device", "wifi", "list"]).unwrap_or_default();
        networks = parse_wifi(&list);
        for network in &mut networks {
            network.saved = saved
                .iter()
                .any(|s| s.kind == Kind::Wifi && s.name == network.ssid);
        }
    }
    Ok(Snapshot {
        state,
        wifi_on,
        devices,
        networks,
        saved,
    })
}

/// The addresses of each device, for the page's details.
pub fn details() -> Result<Vec<Detail>> {
    let text = nmcli(
        &words(&[
            "-t",
            "-f",
            "GENERAL.DEVICE,GENERAL.HWADDR,GENERAL.METERED,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS",
            "device",
            "show",
        ]),
        READ_TIME,
    )?;
    Ok(parse_details(&text))
}

/// Asks the Wi-Fi adapters to look again. A scan too soon after the last
/// one is refused and does no harm, so the answer is ignored.
pub fn rescan() {
    let _ = nmcli(&words(&["device", "wifi", "rescan"]), READ_TIME);
}

/// Switches Wi-Fi on or off.
pub fn set_wifi(on: bool) -> Result<()> {
    nmcli(&radio_args(on), READ_TIME).map(drop)
}

/// Switches every radio NetworkManager looks after on or off.
pub fn set_radios(on: bool) -> Result<()> {
    nmcli(&radios_args(on), READ_TIME).map(drop)
}

/// Joins the Wi-Fi network `ssid`: a remembered one by its name, a new one
/// with `password` when it asks for one. A new network that could not be
/// joined is not kept, so a wrong password leaves nothing behind.
/// The password goes to `nmcli connection edit` on its standard input,
/// never in an argument list: `nmcli device wifi connect` takes it only
/// as an argument, and `nmcli --ask` waits 90 s on a wrong one for a
/// second answer nobody gives.
pub fn join(ssid: &str, saved: bool, password: Option<&str>) -> Result<()> {
    if saved {
        return nmcli(&up_args(ssid), JOIN_TIME)
            .map(drop)
            .map_err(|e| said_plainly(ssid, e));
    }
    let Some(password) = password else {
        return nmcli(&join_args(ssid, None), JOIN_TIME)
            .map(drop)
            .map_err(|e| {
                let _ = forget(ssid);
                said_plainly(ssid, e)
            });
    };
    let list = nmcli(
        &words(&["-t", "-f", "SSID,SECURITY", "device", "wifi", "list"]),
        READ_TIME,
    )?;
    let Some(security) = list.lines().find_map(|line| match fields(line).as_slice() {
        [name, security] if name == ssid => Some(security.clone()),
        _ => None,
    }) else {
        bail!(
            "{}",
            trf(
                "{ssid} is not in range now; move closer and try again",
                &[("ssid", ssid)]
            )
        );
    };
    let Some(key_mgmt) = key_mgmt(&security) else {
        bail!(
            "{}",
            trf(
                "{ssid} asks for a sign-in other than a WPA password ({security}), which Edel OS cannot join yet",
                &[("ssid", ssid), ("security", &security)]
            )
        );
    };
    let Some(input) = password_input(password) else {
        bail!(
            "{}",
            trf(
                "the password for {ssid} should be 8 to 63 letters, digits or signs, with no space at either end; try again with the right one",
                &[("ssid", ssid)]
            )
        );
    };
    nmcli(&add_args(ssid, key_mgmt), READ_TIME)?;
    let joined = nmcli_with(&edit_args(ssid), Some(&input), READ_TIME)
        .and_then(|_| nmcli(&up_args(ssid), JOIN_TIME))
        .and_then(|_| nmcli(&autoconnect_args(ssid, true), READ_TIME));
    joined.map(drop).map_err(|e| {
        let _ = forget(ssid);
        said_plainly(ssid, e)
    })
}

/// A failed join in the words that tell what to do.
fn said_plainly(ssid: &str, e: anyhow::Error) -> anyhow::Error {
    let text = format!("{e:#}");
    if text.contains("Secrets were required") || text.contains("secrets were required") {
        return anyhow::anyhow!(
            "{}",
            trf(
                "the password for {ssid} was missing or wrong; try again with the right one",
                &[("ssid", ssid)]
            )
        );
    }
    if text.contains("No network with SSID") {
        return anyhow::anyhow!(
            "{}",
            trf(
                "{ssid} is not in range now; move closer and try again",
                &[("ssid", ssid)]
            )
        );
    }
    e
}

/// Makes the machine forget a connection and its password.
pub fn forget(name: &str) -> Result<()> {
    nmcli(&forget_args(name), READ_TIME).map(drop)
}

/// What the remembered network `name` is set to.
pub fn profile(name: &str) -> Result<Profile> {
    let text = nmcli(
        &words(&["-t", "-f", PROFILE_FIELDS, "connection", "show", "id", name]),
        READ_TIME,
    )?;
    Ok(parse_profile(&text))
}

/// The password of the remembered network `name`, none when it keeps none.
pub fn password(name: &str) -> Result<Option<String>> {
    let text = nmcli(&password_args(name), READ_TIME)?;
    let password = text.strip_suffix('\n').unwrap_or(&text);
    Ok((!password.is_empty()).then(|| password.to_string()))
}

/// Lets NetworkManager join `name` by itself, or stops it.
pub fn set_autoconnect(name: &str, on: bool) -> Result<()> {
    nmcli(&autoconnect_args(name, on), READ_TIME).map(drop)
}

/// Says whether the network `name` has limited data; NetworkManager uses
/// it at once, also while connected.
pub fn set_metered(name: &str, on: bool) -> Result<()> {
    nmcli(&metered_args(name, on), READ_TIME).map(drop)
}

/// Disconnects a device.
pub fn leave(device: &str) -> Result<()> {
    nmcli(&leave_args(device), READ_TIME).map(drop)
}

/// Whether the machine has a Wi-Fi adapter, as the kernel shows it under
/// `sys` (`/sys`): a network device with a `wireless` folder. Read from the
/// kernel, not `nmcli`, so a page that asks only when there is Wi-Fi to
/// join (the Welcome, M6.12) waits on no program.
pub fn has_wifi_in(sys: &Path) -> bool {
    std::fs::read_dir(sys.join("class/net")).is_ok_and(|devices| {
        devices
            .flatten()
            .any(|device| device.path().join("wireless").is_dir())
    })
}

/// The kernel's flags of a route: in use, and one that refuses what it
/// matches (`RTF_UP`, `RTF_REJECT`, the same for IPv4 and IPv6).
const ROUTE_UP: u32 = 0x1;
const ROUTE_REJECT: u32 = 0x200;
/// An IPv6 address not to be used: found twice on the network, or still
/// being checked (`IFA_F_DADFAILED`, `IFA_F_TENTATIVE`).
const ADDRESS_UNUSABLE: u32 = 0x08 | 0x40;
/// The type of an interface with no link layer (`ARPHRD_NONE`), as
/// WireGuard's: its route stands with nothing behind it.
const NO_LINK_LAYER: &str = "65534";

/// The interfaces with a default route in `/proc/net/route`'s text (`v4`),
/// or in `/proc/net/ipv6_route`'s (`v6`) and a global address in
/// `/proc/net/if_inet6`'s (`addresses`). The kernel takes an IPv4 route
/// only once an address reaches its gateway, so IPv4 asks for no more.
fn default_routes(v4: &str, v6: &str, addresses: &str) -> Vec<String> {
    let hex = |word: &str| u32::from_str_radix(word, 16).ok();
    let usable =
        |flags: &str| hex(flags).is_some_and(|f| f & ROUTE_UP != 0 && f & ROUTE_REJECT == 0);
    let columns =
        |line: &str| -> Vec<String> { line.split_whitespace().map(str::to_string).collect() };
    let mut found = Vec::new();
    for c in v4.lines().skip(1).map(columns) {
        if c.len() >= 8 && hex(&c[1]) == Some(0) && hex(&c[7]) == Some(0) && usable(&c[3]) {
            found.push(c[0].clone());
        }
    }
    let global: Vec<String> = addresses
        .lines()
        .map(columns)
        .filter(|c| {
            c.len() == 6
                && hex(&c[3]) == Some(0)
                && hex(&c[4]).is_some_and(|f| f & ADDRESS_UNUSABLE == 0)
        })
        .map(|c| c[5].clone())
        .collect();
    for c in v6.lines().map(columns) {
        if c.len() == 10
            && c[0].bytes().all(|b| b == b'0')
            && hex(&c[1]) == Some(0)
            && usable(&c[8])
            && global.contains(&c[9])
        {
            found.push(c[9].clone());
        }
    }
    found
}

/// Whether the machine has a network: an address and a default route on a
/// link that is up, as the kernel shows them under `proc` (`/proc`) and
/// `sys` (`/sys`). No program is asked and nobody on the network, so it
/// holds for whatever manages the links (the guard, M8.96). A tunnel does
/// not count, as it says nothing of the link beneath it.
pub fn has_route_in(proc: &Path, sys: &Path) -> bool {
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap_or_default();
    default_routes(
        &read(proc.join("net/route")),
        &read(proc.join("net/ipv6_route")),
        &read(proc.join("net/if_inet6")),
    )
    .iter()
    .filter(|name| *name != "lo")
    .any(|name| {
        let link = sys.join("class/net").join(name);
        // Reading the carrier of a link that is down fails: no network.
        read(link.join("carrier")).trim() == "1" && read(link.join("type")).trim() != NO_LINK_LAYER
    })
}

/// Whether this machine has a network now ([`has_route_in`]).
pub fn has_route() -> bool {
    has_route_in(Path::new("/proc"), Path::new("/sys"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_says_its_security_band_and_speed_where_nmcli_does() {
        let list = parse_wifi(
            "*:Home:78:WPA2 WPA3:5180 MHz:36:540 Mbit/s\n :Cafe:40:--:2412 MHz:1:54 Mbit/s\n :Old:30:WPA1\n",
        );
        let home = &list[0];
        assert_eq!(home.security, "WPA2 WPA3");
        assert_eq!(
            (home.frequency, home.channel, home.rate, home.band()),
            (Some(5180), Some(36), Some(540), Some("5 GHz"))
        );
        assert!(!list[1].secured && list[1].security.is_empty());
        assert_eq!(list[1].band(), Some("2.4 GHz"));
        assert_eq!((list[2].rate, list[2].band()), (None, None));
    }

    #[test]
    fn a_remembered_networks_settings_are_read_and_a_guess_is_not_a_choice() {
        let profile = parse_profile(
            "connection.autoconnect:yes\nconnection.metered:unknown\n802-11-wireless-security.key-mgmt:wpa-psk\n",
        );
        assert!(profile.autoconnect && profile.has_password());
        assert_eq!((profile.metered, profile.security()), (None, "WPA2"));
        let open = parse_profile("connection.autoconnect:no\nconnection.metered:yes\n");
        assert!(!open.autoconnect && !open.has_password());
        assert_eq!((open.metered, open.security()), (Some(true), ""));
    }

    #[test]
    fn a_networks_qr_text_escapes_what_the_format_uses() {
        assert_eq!(
            share_text("Home", Some("a;b:c\\d,\"e\"")),
            "WIFI:T:WPA;S:Home;P:a\\;b\\:c\\\\d\\,\\\"e\\\";;"
        );
        assert_eq!(share_text("Cafe", None), "WIFI:T:nopass;S:Cafe;;");
    }

    #[test]
    fn a_remembered_network_out_of_range_is_away_and_the_one_in_use_has_its_device() {
        let snapshot = Snapshot {
            state: State::Connected,
            wifi_on: true,
            devices: parse_devices("wlan0:wifi:connected:Home\n"),
            networks: parse_wifi("*:Home:78:WPA2\n :Cafe:40:WPA2\n"),
            saved: parse_connections(
                "Home:802-11-wireless:wlan0\nWork:802-11-wireless:\nWired:802-3-ethernet:\n",
            ),
        };
        let away: Vec<&str> = snapshot.away().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(away, ["Work"]);
        assert_eq!(
            snapshot.device_on("Home").map(|d| d.name.as_str()),
            Some("wlan0")
        );
        assert!(snapshot.device_on("Cafe").is_none());
    }

    #[test]
    fn a_metered_device_is_any_that_says_yes() {
        assert!(parse_metered("no (guessed)\nyes (guessed)\nunknown\n"));
        assert!(parse_metered("yes\n"));
        assert!(!parse_metered("no\nunknown\nno (guessed)\n"));
        assert!(!parse_metered(""));
    }

    const WIFI: &str = "\
 :Cafe Guest:34:--
*:Home:78:WPA2
 :Home:52:WPA2
 :Neighbour\\: 5G:90:WPA2 WPA3
 ::40:WPA2
 :Open Air:61:
 :Weak Open:12:--
";

    #[test]
    fn a_colon_or_backslash_in_a_value_is_escaped_by_nmcli() {
        assert_eq!(fields("a:b"), ["a", "b"]);
        assert_eq!(fields(r"a:b\:c:d"), ["a", "b:c", "d"]);
        assert_eq!(fields(r"back\\slash:x"), [r"back\slash", "x"]);
        assert_eq!(fields(""), [""]);
        assert_eq!(fields("::"), ["", "", ""]);
        // A lone backslash at the end is kept.
        assert_eq!(fields(r"a\"), [r"a\"]);
    }

    #[test]
    fn the_state_and_the_wifi_switch_come_from_general_status() {
        assert_eq!(
            parse_status("connected:full:enabled:enabled:enabled:enabled\n"),
            Some((State::Connected, true))
        );
        assert_eq!(
            parse_status("disconnected:none:enabled:disabled:missing:enabled"),
            Some((State::Disconnected, false))
        );
        // The hardware switch off means off, whatever the software says.
        assert_eq!(
            parse_status("connected (site only):limited:disabled:enabled:enabled:enabled"),
            Some((State::Limited, false))
        );
        assert_eq!(
            parse_status("connecting:none:enabled:enabled:enabled:enabled").map(|s| s.0),
            Some(State::Connecting)
        );
        assert_eq!(
            parse_status("asleep:unknown:enabled:enabled:enabled:enabled").map(|s| s.0),
            Some(State::Asleep)
        );
        assert_eq!(parse_status(""), None);
        assert_eq!(parse_status("Error: NetworkManager is not running."), None);
    }

    #[test]
    fn devices_are_read_with_their_kind_link_and_connection() {
        let devices = parse_devices(
            "eth0:ethernet:connected:Wired connection 1\n\
             wlan0:wifi:disconnected:\n\
             wlan1:wifi:connecting (getting IP configuration):Home\n\
             enp3s0:ethernet:unavailable:\n\
             lo:loopback:connected (externally):lo\n\
             br0:bridge:unmanaged:--\n",
        );
        assert_eq!(devices.len(), 6);
        assert_eq!(
            devices[0],
            Device {
                name: "eth0".into(),
                kind: Kind::Ethernet,
                link: Link::Connected,
                connection: Some("Wired connection 1".into()),
            }
        );
        assert_eq!(
            (devices[1].kind, devices[1].link, &devices[1].connection),
            (Kind::Wifi, Link::Disconnected, &None)
        );
        assert_eq!(devices[2].link, Link::Connecting);
        assert_eq!(devices[3].link, Link::Unavailable);
        assert_eq!(
            (devices[4].kind, devices[4].link),
            (Kind::Other, Link::Unmanaged)
        );
        assert_eq!(devices[5].connection, None);
    }

    #[test]
    fn connections_are_read_with_their_device_if_active() {
        let saved = parse_connections(
            "Wired connection 1:802-3-ethernet:eth0\nHome:802-11-wireless:wlan0\n\
             Old\\: flat:802-11-wireless:--\nlo:loopback:lo\n",
        );
        assert_eq!(saved.len(), 4);
        assert_eq!(saved[0].kind, Kind::Ethernet);
        assert_eq!(saved[1].device.as_deref(), Some("wlan0"));
        assert_eq!(saved[2].name, "Old: flat");
        assert_eq!(saved[2].device, None);
        assert_eq!(saved[3].kind, Kind::Other);
    }

    #[test]
    fn wifi_networks_are_listed_once_each_in_use_first_then_strongest() {
        let list = parse_wifi(WIFI);
        let names: Vec<&str> = list.iter().map(|w| w.ssid.as_str()).collect();
        // Home is in use; a name with a colon is whole; the hidden network
        // (no name) is left out; Home's second access point is not a
        // second entry.
        assert_eq!(
            names,
            [
                "Home",
                "Neighbour: 5G",
                "Open Air",
                "Cafe Guest",
                "Weak Open"
            ]
        );
        let home = &list[0];
        assert!(home.in_use && home.secured);
        assert_eq!(home.signal, 78);
        assert_eq!(home.bars(), 4);
        let open = &list[2];
        assert!(!open.secured, "an empty security column is an open network");
        assert!(!list[3].secured, "-- is an open network too");
        assert_eq!((list[4].signal, list[4].bars()), (12, 1));
        assert!(list.iter().all(|w| !w.saved));
    }

    #[test]
    fn the_strongest_access_point_of_a_network_is_the_one_shown() {
        let list = parse_wifi(" :Mesh:30:WPA2\n :Mesh:80:WPA2\n :Mesh:55:WPA2\n");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].signal, 80);
        // The access point in use wins over a stronger one.
        let list = parse_wifi(" :Mesh:90:WPA2\n*:Mesh:40:WPA2\n");
        assert_eq!((list[0].signal, list[0].in_use), (40, true));
    }

    #[test]
    fn nothing_in_range_is_an_empty_list() {
        assert!(parse_wifi("").is_empty());
        assert!(parse_wifi("not nmcli at all").is_empty());
        assert!(parse_wifi("Error: Wi-Fi is disabled").is_empty());
    }

    fn snapshot(state: State, devices: &str) -> Snapshot {
        Snapshot {
            state,
            wifi_on: true,
            devices: parse_devices(devices),
            networks: parse_wifi("*:Home:78:WPA2\n"),
            saved: Vec::new(),
        }
    }

    #[test]
    fn the_summary_says_how_the_machine_is_connected() {
        let wired = snapshot(
            State::Connected,
            "eth0:ethernet:connected:Wired connection 1\nwlan0:wifi:connected:Home\n",
        );
        assert_eq!(wired.summary(), Summary::Wired { limited: false });
        let wireless = snapshot(
            State::Connected,
            "eth0:ethernet:unavailable:\nwlan0:wifi:connected:Home\n",
        );
        assert_eq!(
            wireless.summary(),
            Summary::Wireless {
                ssid: "Home".into(),
                limited: false
            }
        );
        let limited = snapshot(State::Limited, "wlan0:wifi:connected:Home\n");
        assert_eq!(
            limited.summary(),
            Summary::Wireless {
                ssid: "Home".into(),
                limited: true
            }
        );
        assert_eq!(
            snapshot(State::Connecting, "wlan0:wifi:connecting (prepare):Home\n").summary(),
            Summary::Connecting
        );
        assert_eq!(
            snapshot(
                State::Disconnected,
                "eth0:ethernet:unavailable:\nlo:loopback:unmanaged:\n"
            )
            .summary(),
            Summary::Offline
        );
        assert_eq!(
            snapshot(State::Asleep, "eth0:ethernet:unavailable:\n").summary(),
            Summary::Asleep
        );
        // The loopback device alone is not a connection.
        assert_eq!(
            snapshot(
                State::Disconnected,
                "lo:loopback:connected (externally):lo\n"
            )
            .summary(),
            Summary::Offline
        );
    }

    #[test]
    fn the_wired_device_and_the_wifi_adapter_are_found() {
        let s = snapshot(
            State::Disconnected,
            "lo:loopback:unmanaged:\neth0:ethernet:connected:x\n",
        );
        assert_eq!(s.wired().map(|d| d.name.as_str()), Some("eth0"));
        assert!(!s.has_wifi());
        assert!(snapshot(State::Disconnected, "wlan0:wifi:disconnected:\n").has_wifi());
    }

    #[test]
    fn the_addresses_of_each_device_are_read() {
        let details = parse_details(
            "GENERAL.DEVICE:eth0\n\
             GENERAL.HWADDR:52\\:54\\:00\\:12\\:34\\:56\n\
             IP4.ADDRESS[1]:10.0.2.15/24\n\
             IP4.GATEWAY:10.0.2.2\n\
             IP4.DNS[1]:10.0.2.3\n\
             IP4.DNS[2]:1.1.1.1\n\
             GENERAL.DEVICE:wlan0\n\
             GENERAL.HWADDR:aa\\:bb\\:cc\\:dd\\:ee\\:ff\n\
             IP4.ADDRESS[1]:\n\
             IP4.GATEWAY:\n",
        );
        assert_eq!(details.len(), 2);
        assert_eq!(details[0].device, "eth0");
        assert_eq!(details[0].hardware.as_deref(), Some("52:54:00:12:34:56"));
        assert_eq!(details[0].addresses, ["10.0.2.15/24"]);
        assert_eq!(details[0].gateway.as_deref(), Some("10.0.2.2"));
        assert_eq!(details[0].dns, ["10.0.2.3", "1.1.1.1"]);
        assert!(details[1].addresses.is_empty() && details[1].gateway.is_none());
        assert!(parse_details("IP4.ADDRESS[1]:1.2.3.4/8\n").is_empty());
    }

    #[test]
    fn a_new_network_is_added_with_its_key_management() {
        assert_eq!(key_mgmt("WPA2"), Some("wpa-psk"));
        assert_eq!(key_mgmt("WPA1 WPA2"), Some("wpa-psk"));
        assert_eq!(key_mgmt("WPA2 WPA3"), Some("wpa-psk"));
        assert_eq!(key_mgmt("WPA3"), Some("sae"));
        assert_eq!(key_mgmt("WPA2 802.1X"), None);
        assert_eq!(key_mgmt("WEP"), None);
        assert_eq!(key_mgmt(""), None);
        assert_eq!(
            command_line(&add_args("Cafe Guest", "sae")),
            "nmcli connection add type wifi con-name 'Cafe Guest' ssid 'Cafe Guest' connection.autoconnect no 802-11-wireless-security.key-mgmt sae"
        );
        assert_eq!(
            command_line(&edit_args("Cafe Guest")),
            "nmcli connection edit id 'Cafe Guest'"
        );
        assert_eq!(
            command_line(&autoconnect_args("Home", true)),
            "nmcli connection modify id Home connection.autoconnect yes"
        );
    }

    #[test]
    fn a_password_goes_on_the_editors_input_only_when_wpa_takes_it() {
        assert_eq!(
            password_input("secret one").as_deref(),
            Some("set 802-11-wireless-security.psk secret one\nsave persistent\nquit\n")
        );
        assert!(password_input(&"a".repeat(63)).is_some());
        assert!(password_input(&"0f".repeat(32)).is_some());
        // Too short, too long, a second line, or a space the editor trims.
        for wrong in [
            "seven77",
            &"z".repeat(64),
            "two\nlines here",
            " spaced out",
            "tab\there!",
        ] {
            assert!(password_input(wrong).is_none(), "{wrong:?}");
        }
    }

    #[test]
    fn the_commands_are_nmclis() {
        assert_eq!(radio_args(false), ["radio", "wifi", "off"]);
        assert_eq!(radios_args(false), ["radio", "all", "off"]);
        assert_eq!(radios_args(true), ["radio", "all", "on"]);
        assert_eq!(
            command_line(&join_args("Cafe Guest", Some("secret one"))),
            "nmcli device wifi connect 'Cafe Guest' password 'secret one'"
        );
        assert_eq!(
            command_line(&hidden(&join_args("Cafe Guest", Some("secret one")))),
            "nmcli device wifi connect 'Cafe Guest' password PASSWORD"
        );
        assert_eq!(
            join_args("Open Air", None),
            ["device", "wifi", "connect", "Open Air"]
        );
        assert_eq!(
            command_line(&up_args("Home")),
            "nmcli connection up id Home"
        );
        assert_eq!(
            command_line(&forget_args("Old: flat")),
            "nmcli connection delete id 'Old: flat'"
        );
        assert_eq!(
            command_line(&leave_args("wlan0")),
            "nmcli device disconnect wlan0"
        );
    }

    #[test]
    fn a_failure_says_what_to_do() {
        assert!(
            explain(
                "nmcli -t general status",
                "Error: NetworkManager is not running.\n",
                ""
            )
            .contains("restart the computer")
        );
        assert!(
            explain(
                "nmcli radio wifi on",
                "Error: Not authorized to control networking.",
                ""
            )
            .contains("group seat")
        );
        assert_eq!(
            explain("nmcli device wifi rescan", "Error: Wi-Fi is disabled.", ""),
            "nmcli device wifi rescan failed: Wi-Fi is disabled."
        );
        // What it said on standard output, when it said nothing on error.
        assert!(explain("nmcli x", "", "oops").ends_with("failed: oops"));
    }

    #[test]
    fn a_machine_without_nmcli_says_so() {
        // Only when this machine has none, as CI's runners do not.
        if tool::run(NMCLI, &[], Duration::from_secs(1)).is_err() {
            let message = format!("{:#}", read().unwrap_err());
            assert!(message.contains("has no nmcli"), "{message}");
            assert!(message.contains("the network feature"), "{message}");
        }
    }

    #[test]
    fn wifi_is_a_network_device_with_a_wireless_folder() {
        let sys = std::env::temp_dir().join(format!("edel-has-wifi-{}", std::process::id()));
        let net = sys.join("class/net");
        std::fs::create_dir_all(net.join("eth0")).unwrap();
        std::fs::create_dir_all(net.join("lo")).unwrap();
        assert!(!has_wifi_in(&sys), "a cable and the loopback are no Wi-Fi");
        std::fs::create_dir_all(net.join("wlan0/wireless")).unwrap();
        assert!(has_wifi_in(&sys));
        std::fs::remove_dir_all(&sys).unwrap();
        assert!(!has_wifi_in(&sys), "no sysfs, no Wi-Fi");
    }

    const V4: &str = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT\neth0\t00000000\t0202000A\t0003\t0\t0\t100\t00000000\t0\t0\t0\neth0\t0002000A\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
    const V6: &str = "00000000000000000000000000000000 00 00000000000000000000000000000000 00 fe800000000000000000000000000002 00000064 00000001 00000000 00000003 eth0\n00000000000000000000000000000000 00 00000000000000000000000000000000 00 00000000000000000000000000000000 ffffffff 00000001 00000000 00200200       lo\n";
    const ADDRESS: &str = "20010db800000000505400fffe123456 02 40 00 00     eth0\nfe80000000000000505400fffe123456 02 40 20 80     eth0\n";

    #[test]
    fn a_default_route_needs_an_address_and_a_route_that_works() {
        assert_eq!(default_routes(V4, "", ""), ["eth0"]);
        // Only the machine's own network, and a route that refuses.
        assert!(default_routes(&V4.replace("eth0\t00000000", "eth0\t0000A8C0"), "", "").is_empty());
        assert!(default_routes(&V4.replace("\t0003\t", "\t0201\t"), "", "").is_empty());
        assert_eq!(default_routes("", V6, ADDRESS), ["eth0"]);
        // A link's own address, one still checked, and the kernel's own
        // refusing route on lo.
        let link_only = ADDRESS.lines().nth(1).unwrap();
        assert!(default_routes("", V6, link_only).is_empty());
        assert!(default_routes("", V6, &ADDRESS.replace(" 00 00 ", " 00 40 ")).is_empty());
        let lo = V6.lines().nth(1).unwrap();
        assert!(default_routes("", lo, &ADDRESS.replace("eth0", "lo")).is_empty());
        assert!(default_routes("odd", "odd", "odd").is_empty());
    }

    #[test]
    fn a_network_is_a_route_on_a_link_that_is_up() {
        let dir = std::env::temp_dir().join(format!("edel-has-route-{}", std::process::id()));
        let (net, link) = (dir.join("net"), dir.join("class/net/eth0"));
        std::fs::create_dir_all(&net).unwrap();
        std::fs::create_dir_all(&link).unwrap();
        let has = || has_route_in(&dir, &dir);
        assert!(!has());
        std::fs::write(net.join("route"), V4).unwrap();
        assert!(!has(), "a link whose carrier cannot be read is down");
        std::fs::write(link.join("carrier"), "0\n").unwrap();
        assert!(!has());
        std::fs::write(link.join("carrier"), "1\n").unwrap();
        std::fs::write(link.join("type"), "1\n").unwrap();
        assert!(has());
        std::fs::write(link.join("type"), "65534\n").unwrap();
        assert!(!has(), "a tunnel says nothing of the link beneath it");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

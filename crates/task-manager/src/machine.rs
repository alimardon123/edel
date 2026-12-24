//! The whole computer's counters, read from `/proc` and `/sys` and turned
//! into rates between two readings. Each parser is a pure function on
//! text, so a test can give it literal lines; `read` only finds the files.
//! Counters are read as plain numbers and differenced here, so the process
//! that draws the window never waits on a device and needs no extra right.

use std::fs;
use std::path::Path;

use crate::model::{Disk, Link, Machine};

/// Hwmon sensors whose hottest reading is the processor's temperature.
const CPU_SENSORS: &[&str] = &["coretemp", "k10temp", "zenpower", "cpu_thermal"];

/// Counters of one reading; `rates` turns two into a `Machine`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Reading {
    /// Busy and all clock ticks: the whole machine first, then each core as `cpuN` lines come.
    pub all: (u64, u64),
    pub cores: Vec<(u64, u64)>,
    /// Bytes.
    pub memory_total: u64,
    pub memory_available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
    /// One entry per disk: name, bytes read, bytes written, milliseconds it had work.
    pub disks: Vec<(String, u64, u64, u64)>,
    /// One entry per real network device: name, bytes received, bytes sent.
    pub nets: Vec<(String, u64, u64)>,
    /// What each disk is called and whether it is on USB, and which network
    /// devices are radios, in the order of `disks` and `nets`.
    pub disk_names: Vec<(String, bool)>,
    pub wifi: Vec<bool>,
    /// Degrees Celsius of the hottest processor sensor.
    pub temperature: Option<f32>,
    /// The fastest core's speed, in MHz.
    pub speed: Option<u32>,
    /// Whole seconds since boot.
    pub uptime: u64,
}

/// Reads the counters under `root` (`/` in life). A file that is gone,
/// empty, cut short or not UTF-8 gives zeros or no entries, never a panic.
pub fn read(root: &Path) -> Reading {
    let mut reading = Reading::default();
    if let Some(text) = text(&root.join("proc/stat")) {
        (reading.all, reading.cores) = parse_stat(&text);
    }
    if let Some(text) = text(&root.join("proc/meminfo")) {
        (
            reading.memory_total,
            reading.memory_available,
            reading.swap_total,
            reading.swap_free,
        ) = parse_meminfo(&text);
    }
    if let Some(text) = text(&root.join("proc/diskstats")) {
        // Only a real disk: a partition, a loop, zram or a device mapper
        // would count the same bytes again.
        reading.disks = parse_diskstats(&text)
            .into_iter()
            .filter(|(name, _, _, _)| {
                safe_name(name) && root.join("sys/block").join(name).join("device").exists()
            })
            .collect();
        let disks = reading.disks.iter();
        reading.disk_names = disks.map(|disk| disk_name(root, &disk.0)).collect();
    }
    if let Some(text) = text(&root.join("proc/net/dev")) {
        let nets = parse_net_dev(&text);
        // A VPN or a bridge repeats the bytes of the device under it, so
        // only devices with hardware count. A container has none of those
        // (its veth has no device folder): then every device but `lo`.
        let hardware = |name: &str| {
            safe_name(name)
                && root
                    .join("sys/class/net")
                    .join(name)
                    .join("device")
                    .exists()
        };
        let any_hardware = nets.iter().any(|(name, _, _)| hardware(name));
        reading.nets = nets
            .into_iter()
            .filter(|(name, _, _)| {
                if any_hardware {
                    hardware(name)
                } else {
                    name != "lo"
                }
            })
            .collect();
        let radio = |name: &str| root.join("sys/class/net").join(name).join("wireless");
        let nets = reading.nets.iter();
        reading.wifi = nets
            .map(|net| safe_name(&net.0) && radio(&net.0).exists())
            .collect();
    }
    reading.temperature = read_temperature(root);
    reading.speed = read_speed(root);
    reading.uptime = text(&root.join("proc/uptime"))
        .and_then(|text| parse_uptime(&text))
        .unwrap_or(0);
    reading
}

/// Turns two readings taken `seconds` apart into what the window shows.
/// A disk or network device missing from `before` counts 0 this time, so
/// a newly plugged device does not show its whole past as one spike. With
/// no time between the readings every rate is 0.
/// `received_total`, `sent_total` and `rest` stay 0: the sampler fills them.
pub fn rates(before: &Reading, now: &Reading, seconds: f32) -> Machine {
    let moving = seconds > 0.0;
    let mut machine = Machine {
        processor: share(before.all, now.all),
        cores: if before.cores.len() == now.cores.len() {
            before
                .cores
                .iter()
                .zip(&now.cores)
                .map(|(old, new)| share(*old, *new))
                .collect()
        } else {
            vec![0.0; now.cores.len()]
        },
        temperature: now.temperature,
        speed: now.speed,
        memory_used: now.memory_total.saturating_sub(now.memory_available),
        memory_total: now.memory_total,
        swap_used: now.swap_total.saturating_sub(now.swap_free),
        swap_total: now.swap_total,
        uptime: now.uptime,
        ..Machine::default()
    };
    for (i, (name, read, written, busy)) in now.disks.iter().enumerate() {
        let (called, usb) = now.disk_names.get(i).cloned().unwrap_or_default();
        let mut disk = Disk {
            name: if called.is_empty() {
                name.clone()
            } else {
                called
            },
            usb,
            ..Disk::default()
        };
        let old = before.disks.iter().find(|disk| &disk.0 == name);
        if let (true, Some((_, old_read, old_written, old_busy))) = (moving, old) {
            disk.read = per_second(read.saturating_sub(*old_read), seconds);
            disk.written = per_second(written.saturating_sub(*old_written), seconds);
            let percent = busy.saturating_sub(*old_busy) as f64 / (seconds as f64 * 1000.0) * 100.0;
            disk.busy = percent.clamp(0.0, 100.0) as f32;
        }
        machine.read += disk.read;
        machine.written += disk.written;
        machine.disk_busy = machine.disk_busy.max(disk.busy);
        machine.disks.push(disk);
    }
    for (i, (name, received, sent)) in now.nets.iter().enumerate() {
        let mut link = Link {
            name: name.clone(),
            wifi: now.wifi.get(i).copied().unwrap_or(false),
            ..Link::default()
        };
        let old = before.nets.iter().find(|net| &net.0 == name);
        if let (true, Some((_, old_received, old_sent))) = (moving, old) {
            link.received = per_second(received.saturating_sub(*old_received), seconds);
            link.sent = per_second(sent.saturating_sub(*old_sent), seconds);
        }
        machine.received += link.received;
        machine.sent += link.sent;
        machine.links.push(link);
    }
    machine
}

/// What a disk's maker calls it, empty where nobody says, and whether it is
/// on USB: its folder in `/sys` lies under the USB port's then.
fn disk_name(root: &Path, name: &str) -> (String, bool) {
    let folder = root.join("sys/block").join(name);
    let model = text(&folder.join("device/model")).unwrap_or_default();
    let place = fs::canonicalize(&folder).unwrap_or_default();
    let usb = place.to_string_lossy().contains("/usb");
    (model.trim().to_string(), usb)
}

/// The share of the time that was busy between two readings, 0 to 100.
fn share(before: (u64, u64), now: (u64, u64)) -> f32 {
    let busy = now.0.saturating_sub(before.0) as f64;
    let all = now.1.saturating_sub(before.1) as f64;
    if all <= 0.0 {
        return 0.0;
    }
    (busy / all * 100.0).clamp(0.0, 100.0) as f32
}

/// A difference of a counter turned into a number a second.
fn per_second(delta: u64, seconds: f32) -> u64 {
    if seconds > 0.0 {
        (delta as f64 / seconds as f64) as u64
    } else {
        0
    }
}

/// Only names the kernel gives us, never a path that climbs out of `/sys`.
fn safe_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains('/')
}

/// The file's text, or `None` when it is gone or not UTF-8.
fn text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// The eight fields of a CPU line after its name, or `None` when a field
/// is missing or not a number.
fn cpu_fields(words: std::str::SplitWhitespace<'_>) -> Option<[u64; 8]> {
    let mut fields = [0u64; 8];
    let mut count = 0;
    for (slot, word) in fields.iter_mut().zip(words) {
        *slot = word.parse().ok()?;
        count += 1;
    }
    (count == 8).then_some(fields)
}

/// Parses `/proc/stat`'s `cpu` and `cpuN` lines into (busy, all) for the
/// whole machine and for each core. Guest time is already inside user and
/// nice, so the eight fields are the whole of it.
fn parse_stat(text: &str) -> ((u64, u64), Vec<(u64, u64)>) {
    let mut all = (0, 0);
    let mut cores = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let Some(name) = words.next() else {
            continue;
        };
        let is_core = name.len() > 3
            && name.starts_with("cpu")
            && name[3..].bytes().all(|b| b.is_ascii_digit());
        if name != "cpu" && !is_core {
            continue;
        }
        let Some(fields) = cpu_fields(words) else {
            continue;
        };
        let total = fields
            .iter()
            .fold(0u64, |sum, value| sum.saturating_add(*value));
        // Fields: user nice system idle iowait irq softirq steal.
        let busy = total.saturating_sub(fields[3]).saturating_sub(fields[4]);
        if name == "cpu" {
            all = (busy, total);
        } else {
            cores.push((busy, total));
        }
    }
    (all, cores)
}

/// Parses `/proc/meminfo` into total and available memory, then total and
/// free swap, in bytes. Values there are kB.
fn parse_meminfo(text: &str) -> (u64, u64, u64, u64) {
    let (mut total, mut available, mut swap_total, mut swap_free) = (0, 0, 0, 0);
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(key), Some(value)) = (words.next(), words.next()) else {
            continue;
        };
        let Ok(kib) = value.parse::<u64>() else {
            continue;
        };
        let bytes = kib.saturating_mul(1024);
        match key {
            "MemTotal:" => total = bytes,
            "MemAvailable:" => available = bytes,
            "SwapTotal:" => swap_total = bytes,
            "SwapFree:" => swap_free = bytes,
            _ => {}
        }
    }
    (total, available, swap_total, swap_free)
}

/// Parses `/proc/diskstats`: name, bytes read, bytes written, and the
/// milliseconds the disk had work. Sectors are always 512 bytes here.
fn parse_diskstats(text: &str) -> Vec<(String, u64, u64, u64)> {
    let mut disks = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        // major, minor, name, then the fields: the 3rd, 7th and 10th of
        // those are sectors read, sectors written and milliseconds busy.
        if words.len() < 13 {
            continue;
        }
        let (Ok(read), Ok(written), Ok(busy)) = (
            words[5].parse::<u64>(),
            words[9].parse::<u64>(),
            words[12].parse::<u64>(),
        ) else {
            continue;
        };
        disks.push((
            words[2].to_string(),
            read.saturating_mul(512),
            written.saturating_mul(512),
            busy,
        ));
    }
    disks
}

/// Parses `/proc/net/dev`: name, bytes received (the first number after
/// the colon) and bytes sent (the ninth). The two header lines have no
/// colon, so they are skipped on their own.
fn parse_net_dev(text: &str) -> Vec<(String, u64, u64)> {
    let mut nets = Vec::new();
    for line in text.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let numbers: Option<Vec<u64>> = rest
            .split_whitespace()
            .map(|word| word.parse().ok())
            .collect();
        let Some(numbers) = numbers else {
            continue;
        };
        if name.is_empty() || numbers.len() < 9 {
            continue;
        }
        nets.push((name.to_string(), numbers[0], numbers[8]));
    }
    nets
}

/// Parses the first number of `/proc/uptime`, in whole seconds.
fn parse_uptime(text: &str) -> Option<u64> {
    let first = text.split_whitespace().next()?;
    let seconds: f64 = first.parse().ok()?;
    Some(seconds.max(0.0) as u64)
}

/// The hottest reading of the processor's sensors, in degrees Celsius. A
/// reading outside 1 to 150 is a broken sensor and is left out.
fn read_temperature(root: &Path) -> Option<f32> {
    let hwmons = fs::read_dir(root.join("sys/class/hwmon")).ok()?;
    let mut hottest: Option<f32> = None;
    for entry in hwmons.flatten() {
        let folder = entry.path();
        let is_hwmon = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with("hwmon"));
        if !is_hwmon {
            continue;
        }
        let sensor = text(&folder.join("name")).unwrap_or_default();
        if !CPU_SENSORS.contains(&sensor.trim()) {
            continue;
        }
        let Ok(files) = fs::read_dir(&folder) else {
            continue;
        };
        for file in files.flatten() {
            let file_name = file.file_name();
            let Some(file_name) = file_name.to_str() else {
                continue;
            };
            if !(file_name.starts_with("temp") && file_name.ends_with("_input")) {
                continue;
            }
            let milli = text(&file.path()).and_then(|value| value.trim().parse::<i64>().ok());
            let Some(degrees) = milli.map(|value| value as f32 / 1000.0) else {
                continue;
            };
            if (1.0..=150.0).contains(&degrees) {
                hottest = Some(hottest.map_or(degrees, |old| old.max(degrees)));
            }
        }
    }
    hottest
}

/// The fastest core's current speed in MHz, from `cpufreq`. `None` when no
/// core reports one (a virtual machine, or a kernel without cpufreq).
fn read_speed(root: &Path) -> Option<u32> {
    let cpus = fs::read_dir(root.join("sys/devices/system/cpu")).ok()?;
    let mut fastest: Option<u32> = None;
    for entry in cpus.flatten() {
        let name = entry.file_name();
        let Some(number) = name.to_str().and_then(|name| name.strip_prefix("cpu")) else {
            continue;
        };
        if number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let khz = text(&entry.path().join("cpufreq/scaling_cur_freq"))
            .and_then(|value| value.trim().parse::<u64>().ok());
        let Some(mhz) = khz.map(|khz| khz / 1000) else {
            continue;
        };
        let mhz = u32::try_from(mhz).unwrap_or(u32::MAX);
        fastest = Some(fastest.map_or(mhz, |old| old.max(mhz)));
    }
    fastest
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAT: &str = "cpu  100 0 50 800 20 5 5 0 0 0\n\
cpu0 50 0 25 400 10 2 2 0 0 0\n\
cpu1 50 0 25 400 10 3 3 0 0 0\n\
intr 1 2 3\n";

    const DISKS: &str = "   8       0 sda 1 2 100 3 4 5 200 6 0 50 7\n\
   7       0 loop0 1 0 8 0 0 0 0 0 0 0 0\n";

    const NET: &str = "Inter-|   Receive                                                |  Transmit\n\
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed\n\
  eth0: 1000 1 0 0 0 0 0 0 2000 2 0 0 0 0 0 0\n\
    lo: 5 5 0 0 0 0 0 0 5 5 0 0 0 0 0 0\n";

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("edel-tm-machine-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put(root: &Path, file: &str, content: &str) {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    #[test]
    fn stat_gives_busy_and_all_without_idle_or_iowait() {
        let (all, cores) = parse_stat(STAT);
        // Total 980 ticks, idle 800 and iowait 20 are not busy.
        assert_eq!(all, (160, 980));
        assert_eq!(cores, vec![(79, 489), (81, 491)]);
    }

    #[test]
    fn stat_skips_a_cut_short_line_and_non_cpu_lines() {
        let (all, cores) = parse_stat("cpu  1 2 3\ncpu0 1 2 3 4 5 6 7 8\ncpux 1 2 3 4 5 6 7 8\n");
        assert_eq!(all, (0, 0));
        assert_eq!(cores, vec![(27, 36)]);
    }

    #[test]
    fn meminfo_is_in_bytes() {
        let text = "MemTotal:       16000 kB\nMemFree: 1 kB\nMemAvailable:    8000 kB\n\
SwapTotal: 2000 kB\nSwapFree: 1000 kB\nBogus line\n";
        assert_eq!(
            parse_meminfo(text),
            (16000 * 1024, 8000 * 1024, 2000 * 1024, 1000 * 1024)
        );
        assert_eq!(parse_meminfo(""), (0, 0, 0, 0));
    }

    #[test]
    fn diskstats_takes_sectors_and_busy_milliseconds() {
        assert_eq!(
            parse_diskstats(DISKS),
            vec![
                ("sda".to_string(), 100 * 512, 200 * 512, 50),
                ("loop0".to_string(), 8 * 512, 0, 0),
            ]
        );
        assert!(parse_diskstats("8 0 sda 1 2\n").is_empty());
    }

    #[test]
    fn net_dev_takes_received_and_sent_and_skips_headers() {
        assert_eq!(
            parse_net_dev(NET),
            vec![("eth0".to_string(), 1000, 2000), ("lo".to_string(), 5, 5),]
        );
    }

    #[test]
    fn uptime_is_whole_seconds() {
        assert_eq!(parse_uptime("12345.67 999.0\n"), Some(12345));
        assert_eq!(parse_uptime(""), None);
        assert_eq!(parse_uptime("x 1"), None);
    }

    #[test]
    fn rates_turn_two_readings_into_percent_and_bytes_a_second() {
        let before = Reading {
            all: (100, 1000),
            cores: vec![(10, 100), (90, 900)],
            memory_total: 1000,
            memory_available: 400,
            disks: vec![("sda".into(), 0, 0, 0)],
            nets: vec![("eth0".into(), 0, 0)],
            uptime: 5,
            ..Reading::default()
        };
        let now = Reading {
            all: (300, 1400),
            cores: vec![(60, 200), (90, 1000)],
            memory_total: 1000,
            memory_available: 250,
            swap_total: 100,
            swap_free: 40,
            disks: vec![("sda".into(), 4000, 2000, 500)],
            nets: vec![("eth0".into(), 3000, 8000)],
            temperature: Some(51.5),
            speed: Some(2400),
            uptime: 7,
            ..Reading::default()
        };
        let machine = rates(&before, &now, 2.0);
        assert_eq!(machine.processor, 50.0);
        assert_eq!(machine.cores, vec![50.0, 0.0]);
        assert_eq!(machine.memory_used, 750);
        assert_eq!(machine.memory_total, 1000);
        assert_eq!(machine.swap_used, 60);
        assert_eq!(machine.swap_total, 100);
        assert_eq!(machine.read, 2000);
        assert_eq!(machine.written, 1000);
        // 500 ms of work over 2 s: 25 percent.
        assert_eq!(machine.disk_busy, 25.0);
        assert_eq!(machine.received, 1500);
        assert_eq!(machine.sent, 4000);
        assert_eq!((machine.received_total, machine.sent_total), (0, 0));
        assert_eq!(machine.rest, (0, 0));
        assert_eq!(machine.temperature, Some(51.5));
        assert_eq!(machine.speed, Some(2400));
        assert_eq!(machine.uptime, 7);
    }

    #[test]
    fn rates_with_no_time_or_a_new_device_are_zero() {
        let before = Reading {
            disks: vec![("sda".into(), 0, 0, 0)],
            ..Reading::default()
        };
        let now = Reading {
            all: (10, 100),
            disks: vec![("sda".into(), 4000, 2000, 500), ("sdb".into(), 9, 9, 9)],
            nets: vec![("eth0".into(), 3000, 8000)],
            cores: vec![(1, 2)],
            ..Reading::default()
        };
        let none = rates(&before, &now, 0.0);
        assert_eq!((none.read, none.written, none.disk_busy), (0, 0, 0.0));
        assert_eq!((none.received, none.sent), (0, 0));

        // sdb and eth0 are new this time: they count 0, not their whole past.
        let moved = rates(&before, &now, 1.0);
        assert_eq!((moved.read, moved.written), (4000, 2000));
        assert_eq!((moved.received, moved.sent), (0, 0));
        // The core list changed length: every core is 0.
        assert_eq!(moved.cores, vec![0.0]);
    }

    #[test]
    fn rates_never_go_negative_and_busy_is_clamped() {
        let before = Reading {
            all: (500, 500),
            disks: vec![("sda".into(), 10, 10, 10_000)],
            ..Reading::default()
        };
        let now = Reading {
            all: (100, 100),
            disks: vec![("sda".into(), 5, 5, 0)],
            ..Reading::default()
        };
        let machine = rates(&before, &now, 1.0);
        assert_eq!((machine.read, machine.written), (0, 0));
        assert_eq!(machine.disk_busy, 0.0);
        assert_eq!(machine.processor, 0.0);
    }

    #[test]
    fn read_finds_the_real_devices_and_sensors_under_a_root() {
        let root = scratch("read");
        put(&root, "proc/stat", STAT);
        put(
            &root,
            "proc/meminfo",
            "MemTotal: 2000 kB\nMemAvailable: 500 kB\nSwapTotal: 0 kB\nSwapFree: 0 kB\n",
        );
        put(&root, "proc/diskstats", DISKS);
        put(&root, "sys/block/sda/device/model", "x");
        put(&root, "proc/net/dev", NET);
        put(&root, "sys/class/net/eth0/device/uevent", "x");
        put(&root, "sys/class/hwmon/hwmon0/name", "coretemp\n");
        put(&root, "sys/class/hwmon/hwmon0/temp1_input", "45000\n");
        put(&root, "sys/class/hwmon/hwmon0/temp2_input", "160000\n");
        put(&root, "sys/class/hwmon/hwmon1/name", "nvme\n");
        put(&root, "sys/class/hwmon/hwmon1/temp1_input", "90000\n");
        put(
            &root,
            "sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq",
            "1200000\n",
        );
        put(
            &root,
            "sys/devices/system/cpu/cpu1/cpufreq/scaling_cur_freq",
            "2400500\n",
        );
        put(&root, "sys/devices/system/cpu/cpufreq/x", "1");
        put(&root, "proc/uptime", "99.9 1.0\n");

        let reading = read(&root);
        assert_eq!(reading.all, (160, 980));
        assert_eq!(reading.cores.len(), 2);
        assert_eq!(
            (reading.memory_total, reading.memory_available),
            (2000 * 1024, 500 * 1024)
        );
        assert_eq!((reading.swap_total, reading.swap_free), (0, 0));
        // loop0 is no real disk: no sys/block/loop0/device.
        assert_eq!(
            reading.disks,
            vec![("sda".to_string(), 100 * 512, 200 * 512, 50)]
        );
        // eth0 has hardware, lo does not, so only eth0 is kept.
        assert_eq!(reading.nets, vec![("eth0".to_string(), 1000, 2000)]);
        // The 160 degree reading is out of range; nvme is not a CPU sensor.
        assert_eq!(reading.temperature, Some(45.0));
        assert_eq!(reading.speed, Some(2400));
        assert_eq!(reading.uptime, 99);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_without_hardware_keeps_every_network_device_but_loopback() {
        let root = scratch("container");
        put(&root, "proc/net/dev", NET);
        let reading = read(&root);
        assert_eq!(reading.nets, vec![("eth0".to_string(), 1000, 2000)]);
        assert_eq!(reading.temperature, None);
        assert_eq!(reading.speed, None);
        assert_eq!(reading.uptime, 0);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn read_gives_zeros_for_a_file_that_is_not_utf8() {
        let root = scratch("binary");
        let path = root.join("proc/stat");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, [0xff, 0xfe, 0x00, 0x80]).unwrap();
        let reading = read(&root);
        assert_eq!(reading.all, (0, 0));
        assert!(reading.cores.is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn this_machines_own_counters_are_plausible() {
        let first = read(Path::new("/"));
        let second = read(Path::new("/"));
        assert!(first.all.1 > 0, "the kernel counts processor ticks");
        assert!(first.all.0 <= first.all.1);
        assert!(first.memory_total > 0);
        assert!(first.memory_available <= first.memory_total);
        assert!(first.swap_free <= first.swap_total);
        assert!(first.uptime > 0);
        let machine = rates(&first, &second, 0.5);
        assert!((0.0..=100.0).contains(&machine.processor));
        assert!(
            machine
                .cores
                .iter()
                .all(|core| (0.0..=100.0).contains(core))
        );
        assert!((0.0..=100.0).contains(&machine.disk_busy));
        assert!(machine.memory_used <= machine.memory_total);
    }
}

//! The numbers people read: sizes, speeds, percents and durations, written
//! the way the rest of Edel OS writes them, so the Task Manager never says
//! `1073741824` or `0.123`. Memory sizes use powers of 1024, as About's
//! Memory row does; speeds and the bytes moved in total use powers of 1000,
//! as Settings' storage does. Every word goes through `edel::i18n`, with the
//! numbers as named values, so a translator can move them.

use edel::i18n::{tr, trf};

/// Kilobytes, megabytes and gigabytes of memory, in bytes.
const K: f64 = 1024.0;
const M: f64 = K * 1024.0;
const G: f64 = M * 1024.0;

/// The same units in powers of 1000, for speeds and totals.
const K_DEC: f64 = 1000.0;
const M_DEC: f64 = K_DEC * 1000.0;
const G_DEC: f64 = M_DEC * 1000.0;

/// A memory size, `18 MB`, `1.5 GB`, `16 GB`. Kilobytes and megabytes are
/// whole numbers, gigabytes one decimal under 10. Zero is `0 KB`.
pub fn size(bytes: u64) -> String {
    if bytes == 0 {
        return trf("{n} KB", &[("n", "0")]);
    }
    let b = bytes as f64;
    let kb = (b / K).round().max(1.0);
    if kb < 1024.0 {
        return trf("{n} KB", &[("n", &format!("{kb:.0}"))]);
    }
    let mb = (b / M).round();
    if mb < 1024.0 {
        return trf("{n} MB", &[("n", &format!("{mb:.0}"))]);
    }
    let gb = b / G;
    if gb < 10.0 {
        trf("{n} GB", &[("n", &format!("{gb:.1}"))])
    } else {
        trf("{n} GB", &[("n", &format!("{gb:.0}"))])
    }
}

/// Bytes in total, powers of 1000 with the rounding of [`size`]: `512 MB`,
/// `4.5 GB`. Used for what the Task Manager has moved since it opened.
pub fn moved(bytes: u64) -> String {
    if bytes == 0 {
        return trf("{n} KB", &[("n", "0")]);
    }
    let b = bytes as f64;
    let kb = (b / K_DEC).round().max(1.0);
    if kb < 1000.0 {
        return trf("{n} KB", &[("n", &format!("{kb:.0}"))]);
    }
    let mb = (b / M_DEC).round();
    if mb < 1000.0 {
        return trf("{n} MB", &[("n", &format!("{mb:.0}"))]);
    }
    let gb = b / G_DEC;
    if gb < 10.0 {
        trf("{n} GB", &[("n", &format!("{gb:.1}"))])
    } else {
        trf("{n} GB", &[("n", &format!("{gb:.0}"))])
    }
}

/// A speed, `210 KB/s`, `8.1 MB/s`, `0 KB/s`: powers of 1000, one decimal
/// from megabytes up while under 100, whole numbers from 100 up.
pub fn rate(per_second: u64) -> String {
    let b = per_second as f64;
    let kb = (b / K_DEC).round();
    if kb < 1000.0 {
        return trf("{n} KB/s", &[("n", &format!("{kb:.0}"))]);
    }
    let mb = b / M_DEC;
    if mb < 1000.0 {
        return if mb < 100.0 {
            trf("{n} MB/s", &[("n", &format!("{mb:.1}"))])
        } else {
            trf("{n} MB/s", &[("n", &format!("{mb:.0}"))])
        };
    }
    let gb = b / G_DEC;
    if gb < 100.0 {
        trf("{n} GB/s", &[("n", &format!("{gb:.1}"))])
    } else {
        trf("{n} GB/s", &[("n", &format!("{gb:.0}"))])
    }
}

/// A share of something, `12%`, `3.4%`, `0%`. One decimal under 10, whole
/// numbers from 10 up, and zero under 0.05 (negative and not-a-number
/// values count as zero), written the way the shell writes the battery.
pub fn percent(value: f32) -> String {
    let text = if !value.is_finite() || value < 0.05 {
        "0".to_string()
    } else if value < 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.0}")
    };
    trf("{percent}%", &[("percent", &text)])
}

/// A length of time, `less than a minute`, `5 min`, `2 h 10 min`, `2 h`,
/// `3 days 4 h`, `1 day`: the two largest units that matter, the smaller
/// one left out when it is zero.
pub fn duration(seconds: u64) -> String {
    if seconds < 60 {
        return tr("less than a minute").to_string();
    }
    let minutes = seconds / 60;
    if seconds < 3600 {
        return trf("{n} min", &[("n", &minutes.to_string())]);
    }
    let hours = seconds / 3600;
    let rest_minutes = minutes % 60;
    if seconds < 86_400 {
        return if rest_minutes == 0 {
            trf("{h} h", &[("h", &hours.to_string())])
        } else {
            trf(
                "{h} h {m} min",
                &[("h", &hours.to_string()), ("m", &rest_minutes.to_string())],
            )
        };
    }
    let days = seconds / 86_400;
    let rest_hours = hours % 24;
    match (days, rest_hours) {
        (1, 0) => trf("{d} day", &[("d", "1")]),
        (1, h) => trf("{d} day {h} h", &[("d", "1"), ("h", &h.to_string())]),
        (d, 0) => trf("{d} days", &[("d", &d.to_string())]),
        (d, h) => trf(
            "{d} days {h} h",
            &[("d", &d.to_string()), ("h", &h.to_string())],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_sizes_use_powers_of_1024_and_their_borders() {
        assert_eq!(size(0), "0 KB");
        assert_eq!(size(1), "1 KB");
        assert_eq!(size(1023), "1 KB");
        assert_eq!(size(512 * 1024), "512 KB");
        assert_eq!(size(1024 * 1024 - 1), "1 MB");
        assert_eq!(size(18 * 1024 * 1024), "18 MB");
        assert_eq!(size(1023 * 1024 * 1024), "1023 MB");
        assert_eq!(size(1024 * 1024 * 1024), "1.0 GB");
        assert_eq!(size(1536 * 1024 * 1024), "1.5 GB");
        assert_eq!(size(9 * 1024 * 1024 * 1024), "9.0 GB");
        assert_eq!(size(10 * 1024 * 1024 * 1024), "10 GB");
        assert_eq!(size(16_u64 * 1024 * 1024 * 1024), "16 GB");
    }

    #[test]
    fn a_size_that_rounds_up_to_the_next_unit_moves_to_it() {
        // 1023.6 KB is 1024 KB once rounded: it is shown as 1 MB.
        assert_eq!(size(1_048_218), "1 MB");
        // 1023.6 MB is 1024 MB once rounded: it is shown as 1.0 GB.
        assert_eq!(size(1_073_300_000), "1.0 GB");
    }

    #[test]
    fn totals_moved_use_powers_of_1000() {
        assert_eq!(moved(0), "0 KB");
        assert_eq!(moved(999), "1 KB");
        assert_eq!(moved(999_000), "999 KB");
        assert_eq!(moved(512_000_000), "512 MB");
        assert_eq!(moved(4_500_000_000), "4.5 GB");
        assert_eq!(moved(12_000_000_000), "12 GB");
    }

    #[test]
    fn speeds_are_one_decimal_from_megabytes_under_100() {
        assert_eq!(rate(0), "0 KB/s");
        assert_eq!(rate(210_000), "210 KB/s");
        assert_eq!(rate(499_999), "500 KB/s");
        assert_eq!(rate(999_000), "999 KB/s");
        assert_eq!(rate(8_100_000), "8.1 MB/s");
        assert_eq!(rate(99_900_000), "99.9 MB/s");
        assert_eq!(rate(210_000_000), "210 MB/s");
        assert_eq!(rate(1_200_000_000), "1.2 GB/s");
        assert_eq!(rate(150_000_000_000), "150 GB/s");
    }

    #[test]
    fn percents_are_one_decimal_under_10_and_zero_below_a_twentieth() {
        assert_eq!(percent(0.0), "0%");
        assert_eq!(percent(0.04), "0%");
        assert_eq!(percent(-3.0), "0%");
        assert_eq!(percent(f32::NAN), "0%");
        assert_eq!(percent(0.05), "0.1%");
        assert_eq!(percent(3.44), "3.4%");
        assert_eq!(percent(9.9), "9.9%");
        assert_eq!(percent(12.4), "12%");
        assert_eq!(percent(100.0), "100%");
    }

    #[test]
    fn durations_show_two_units_and_drop_zeros() {
        assert_eq!(duration(0), "less than a minute");
        assert_eq!(duration(59), "less than a minute");
        assert_eq!(duration(60), "1 min");
        assert_eq!(duration(300), "5 min");
        assert_eq!(duration(3599), "59 min");
        assert_eq!(duration(3600), "1 h");
        assert_eq!(duration(7800), "2 h 10 min");
        assert_eq!(duration(86_399), "23 h 59 min");
        assert_eq!(duration(86_400), "1 day");
        assert_eq!(duration(90_000), "1 day 1 h");
        assert_eq!(duration(3 * 86_400 + 4 * 3600), "3 days 4 h");
        assert_eq!(duration(3 * 86_400), "3 days");
    }
}

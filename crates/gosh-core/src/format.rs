//! Display formatting that must match the original applications.

use time::{OffsetDateTime, format_description::well_known::Rfc3339};

/// Replicates Godot 4.x `String.humanize_size` exactly, including its
/// truncation (not rounding) and suffix thresholds.
///
/// Reference: godot/core/string/ustring.cpp `humanize_size`,
/// `_humanize_digits`, `num(double)`, `pad_decimals`.
pub fn humanize_size(size: u64) -> String {
    let mut magnitude = 0u32;
    let mut div: u64 = 1;
    // Magnitude check first: at magnitude 6, div * 1024 would
    // overflow u64 (div is already 1024^6).
    while magnitude < 6 && size > div * 1024 {
        div *= 1024;
        magnitude += 1;
    }
    if magnitude == 0 {
        return format!("{size} B");
    }
    let suffix = ["", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"][magnitude as usize];
    let whole = size / div;
    let digits = if whole < 100 {
        2
    } else if whole < 1024 {
        1
    } else {
        0
    };
    let value = size as f64 / div as f64;
    // Godot String::num: fixed-point with 14 decimals (adjusted for
    // magnitude), trailing zeros trimmed; then pad_decimals truncates.
    let num = format!("{value:.14}");
    let num = num.trim_end_matches('0').trim_end_matches('.');
    format!("{} {}", pad_decimals(num, digits), suffix)
}

fn pad_decimals(s: &str, digits: usize) -> String {
    match s.find('.') {
        None => {
            if digits == 0 {
                s.to_string()
            } else {
                format!("{}.{}", s, "0".repeat(digits))
            }
        }
        Some(dot) => {
            if digits == 0 {
                return s[..dot].to_string();
            }
            let decimals = s.len() - (dot + 1);
            if decimals > digits {
                s[..dot + digits + 1].to_string()
            } else {
                format!("{}{}", s, "0".repeat(digits - decimals))
            }
        }
    }
}

/// The Godot `String.is_absolute_path` check used to validate backup
/// destinations: starts with `/` or `\`, or contains `:/` or `:\`.
pub fn is_absolute_path(path: &str) -> bool {
    if path.len() > 1 {
        path.starts_with('/')
            || path.starts_with('\\')
            || path.contains(":/")
            || path.contains(":\\")
    } else if path.len() == 1 {
        path == "/" || path == "\\"
    } else {
        false
    }
}

/// Parses an ISO 8601 date/time to Unix seconds (UTC). Accepts full
/// RFC 3339 timestamps, naive `YYYY-MM-DDTHH:MM:SS`, and date-only
/// `YYYY-MM-DD` (midnight UTC) — the forms GitHub and the test fixture
/// produce, and which Godot's `get_unix_time_from_datetime_string`
/// accepts.
pub fn parse_iso_unix(text: &str) -> Option<i64> {
    if let Ok(dt) = OffsetDateTime::parse(text, &Rfc3339) {
        return Some(dt.unix_timestamp());
    }
    parse_naive_unix(text)
}

/// Days since 1970-01-01 for a proleptic Gregorian date
/// (Howard Hinnant's days-from-civil algorithm).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn parse_naive_unix(text: &str) -> Option<i64> {
    let (date, time) = match text.split_once('T') {
        Some((d, t)) => (d, Some(t)),
        None => (text, None),
    };
    let mut date_parts = date.split('-');
    let year: i64 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=days_in_month).contains(&day) {
        return None;
    }
    let mut secs = days_from_civil(year, month, day).checked_mul(86_400)?;
    if let Some(time) = time {
        // Strip a trailing 'Z' (RFC 3339 parse above normally takes
        // those, this is only for second-less forms).
        let time = time.strip_suffix('Z').unwrap_or(time);
        let mut parts = time.split(':');
        let hour: i64 = parts.next()?.parse().ok()?;
        let minute: i64 = parts.next()?.parse().ok()?;
        let second: i64 = match parts.next() {
            Some(s) => s.parse().ok()?,
            None => 0,
        };
        if parts.next().is_some()
            || !(0..24).contains(&hour)
            || !(0..60).contains(&minute)
            || !(0..=60).contains(&second)
        {
            return None;
        }
        secs = secs.checked_add(hour * 3600 + minute * 60 + second)?;
    }
    Some(secs)
}

/// `YYYY-MM-DD` part of an ISO timestamp (text before `T`).
pub fn date_part(iso: &str) -> &str {
    iso.split('T').next().unwrap_or(iso)
}

/// Estimated remaining seconds, matching the original Progress tab:
/// only while some work is done but not all of it.
pub fn eta_seconds(elapsed_secs: i64, done: i64, total: i64) -> Option<i64> {
    if done > 0 && done < total {
        Some((elapsed_secs as f64 * (total - done) as f64 / done as f64) as i64)
    } else {
        None
    }
}

/// `Expires in m:ss` countdown for the OAuth device code (minutes are
/// total minutes, seconds zero-padded; remaining time rounds up).
pub fn expiry_text(remaining_millis: i64) -> String {
    let seconds = ((remaining_millis.max(0) as f64) / 1000.0).ceil() as i64;
    format!("Expires in {}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn humanize_matches_godot() {
        assert_eq!(humanize_size(0), "0 B");
        assert_eq!(humanize_size(512), "512 B");
        assert_eq!(humanize_size(1024), "1024 B"); // Godot threshold is strict >
        assert_eq!(humanize_size(1025), "1.00 KiB");
        assert_eq!(humanize_size(1536), "1.50 KiB");
        assert_eq!(humanize_size(4096), "4.00 KiB");
        assert_eq!(humanize_size(100 * 1024), "100.0 KiB");
        assert_eq!(humanize_size(1024 * 1024), "1024 KiB"); // digits == 0 quirk
        assert_eq!(humanize_size(2 * 1024 * 1024), "2.00 MiB");
        assert_eq!(humanize_size(5 * 1024 * 1024 * 1024), "5.00 GiB");
        // Truncation, not rounding: 1.999 KiB -> 1.99
        assert_eq!(humanize_size(2047), "1.99 KiB");
    }

    #[test]
    fn absolute_path_godot_semantics() {
        assert!(is_absolute_path("/home/user/backups"));
        assert!(is_absolute_path("C:/Backups"));
        assert!(is_absolute_path("C:\\Backups"));
        assert!(is_absolute_path("/"));
        assert!(!is_absolute_path(""));
        assert!(!is_absolute_path("relative/path"));
        assert!(!is_absolute_path("C:Backuups")); // no slash after colon
        assert!(!is_absolute_path("~/backups"));
    }

    #[test]
    fn iso_parsing() {
        assert_eq!(parse_iso_unix("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_iso_unix("1970-01-01"), Some(0));
        assert_eq!(parse_iso_unix("1970-01-02T00:00:00+00:00"), Some(86_400));
        assert_eq!(parse_iso_unix("not a date"), None);
        assert_eq!(parse_iso_unix(""), None);
        // GitHub form
        assert!(parse_iso_unix("2026-01-01T12:34:56Z").is_some());
    }

    #[test]
    fn extreme_and_invalid_dates_are_rejected_not_wrapped() {
        // Years far outside i64-seconds range must not overflow.
        assert_eq!(parse_iso_unix("999999999999-01-01"), None);
        assert_eq!(parse_iso_unix("-999999999999-01-01"), None);
        // Negative time components are not valid clock times.
        assert_eq!(parse_iso_unix("2026-01-01T10:-5:00"), None);
        assert_eq!(parse_iso_unix("2026-01-01T10:00:-1"), None);
        // Day-of-month is validated (2026 is not a leap year).
        assert_eq!(parse_iso_unix("2026-02-29"), None);
        assert_eq!(parse_iso_unix("2026-04-31"), None);
        assert!(parse_iso_unix("2024-02-29").is_some(), "leap day is valid");
        // Largest sizes still format without overflowing the divisor.
        assert_eq!(humanize_size(u64::MAX), "16.00 EiB");
    }

    #[test]
    fn eta_and_expiry() {
        assert_eq!(eta_seconds(10, 1, 3), Some(20));
        assert_eq!(eta_seconds(10, 0, 3), None);
        assert_eq!(eta_seconds(10, 3, 3), None);
        assert_eq!(expiry_text(90_000), "Expires in 1:30");
        assert_eq!(expiry_text(90_001), "Expires in 1:31"); // rounds up
        assert_eq!(expiry_text(0), "Expires in 0:00");
        assert_eq!(expiry_text(-5), "Expires in 0:00");
        assert_eq!(expiry_text(3_900_000), "Expires in 65:00"); // total minutes
    }
}

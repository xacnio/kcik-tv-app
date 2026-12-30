//! Display helpers: numbers, durations, Kick's date formats and image URLs. No locale: durations
//! use compact English units (`2d 5h 30m`); UIs that localize can use the `*_parts` functions.

use std::time::{SystemTime, UNIX_EPOCH};

/// `950`, `1.2K`, `12K`, `1.5M` (one decimal rounded half up like Java's `%.1f`, dropped when
/// it is `.0`). Inside RTL text, prefix U+200E so the count reads left to right.
pub fn format_viewer_count(count: i64) -> String {
    fn scaled(c: i64, unit_size: i64, unit: char) -> String {
        let tenths = (c * 10 + unit_size / 2) / unit_size;
        match tenths % 10 {
            0 => format!("{}{unit}", tenths / 10),
            d => format!("{}.{d}{unit}", tenths / 10),
        }
    }
    let c = count.max(0);
    if c >= 1_000_000 {
        scaled(c, 1_000_000, 'M')
    } else if c >= 1_000 {
        scaled(c, 1_000, 'K')
    } else {
        c.to_string()
    }
}

/// `2,074,395`.
pub fn format_number_grouped(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3 + 1);
    if n < 0 {
        out.push('-');
    }
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// `1.5 GB`, `12.0 MB`, `3.2 KB`, `512 B`.
pub fn format_file_size(bytes: i64) -> String {
    let b = bytes as f64;
    if bytes >= 1_073_741_824 {
        format!("{:.1} GB", b / 1_073_741_824.0)
    } else if bytes >= 1_048_576 {
        format!("{:.1} MB", b / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KB", b / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

/// Uptime as `HH:MM:SS` (hours grow past 99).
pub fn format_stream_time(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// `MM:SS` (clips).
pub fn format_duration_short(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// `HH:MM:SS`.
pub fn format_duration_long(seconds: i64) -> String {
    format_stream_time(seconds)
}

/// From milliseconds: `HH:MM:SS` from an hour up, else `MM:SS` (VOD lengths).
pub fn format_duration_ms(millis: i64) -> String {
    let s = millis / 1000;
    if s >= 3600 { format_duration_long(s) } else { format_duration_short(s) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DurationParts {
    pub days: i64,
    pub hours: i64,
    pub minutes: i64,
    pub seconds: i64,
}

impl DurationParts {
    pub fn from_seconds(total: i64) -> Self {
        let t = total.max(0);
        DurationParts { days: t / 86_400, hours: (t % 86_400) / 3600, minutes: (t % 3600) / 60, seconds: t % 60 }
    }
    /// The non-zero parts as `2d 5h 30m 15s`; `0s` when all are zero and `zero_as_seconds`.
    fn compact(&self, zero_as_seconds: bool) -> String {
        let mut parts = Vec::new();
        if self.days > 0 {
            parts.push(format!("{}d", self.days));
        }
        if self.hours > 0 {
            parts.push(format!("{}h", self.hours));
        }
        if self.minutes > 0 {
            parts.push(format!("{}m", self.minutes));
        }
        if self.seconds > 0 || (parts.is_empty() && zero_as_seconds) {
            parts.push(format!("{}s", self.seconds));
        }
        parts.join(" ")
    }
}

/// A timeout length given in minutes: `2d 5h 30m`; empty for 0.
pub fn format_duration_minutes(total_minutes: i64) -> String {
    if total_minutes <= 0 {
        return String::new();
    }
    DurationParts::from_seconds(total_minutes * 60).compact(false)
}

/// A slow-mode interval in seconds: `1m 30s`, `30s`; empty for 0.
pub fn format_slow_mode(total_seconds: i64) -> String {
    if total_seconds <= 0 {
        return String::new();
    }
    // Slow mode never shows days or hours as such; fold them into minutes.
    let m = total_seconds / 60;
    let s = total_seconds % 60;
    let mut parts = Vec::new();
    if m > 0 {
        parts.push(format!("{m}m"));
    }
    if s > 0 {
        parts.push(format!("{s}s"));
    }
    parts.join(" ")
}

/// Time left in milliseconds: `1d 2h 30m 15s`, at least `0s`; empty when already past.
pub fn format_remaining(remaining_ms: i64) -> String {
    if remaining_ms <= 0 {
        return String::new();
    }
    DurationParts::from_seconds(remaining_ms / 1000).compact(true)
}

/// How long ago something was, in the coarsest unit that is at least 1 (months are 30
/// days, years 365).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelativeTime {
    JustNow,
    Minutes(i64),
    Hours(i64),
    Days(i64),
    Months(i64),
    Years(i64),
}

pub fn relative_time(now_ms: i64, then_ms: i64) -> RelativeTime {
    let seconds = (now_ms - then_ms) / 1000;
    let minutes = seconds / 60;
    let hours = minutes / 60;
    let days = hours / 24;
    let (months, years) = (days / 30, days / 365);
    if years > 0 {
        RelativeTime::Years(years)
    } else if months > 0 {
        RelativeTime::Months(months)
    } else if days > 0 {
        RelativeTime::Days(days)
    } else if hours > 0 {
        RelativeTime::Hours(hours)
    } else if minutes > 0 {
        RelativeTime::Minutes(minutes)
    } else {
        RelativeTime::JustNow
    }
}

impl std::fmt::Display for RelativeTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (n, unit) = match *self {
            RelativeTime::JustNow => return f.write_str("just now"),
            RelativeTime::Minutes(n) => (n, "minute"),
            RelativeTime::Hours(n) => (n, "hour"),
            RelativeTime::Days(n) => (n, "day"),
            RelativeTime::Months(n) => (n, "month"),
            RelativeTime::Years(n) => (n, "year"),
        };
        write!(f, "{n} {unit}{} ago", if n == 1 { "" } else { "s" })
    }
}

/// [`relative_time`] from an ISO date, against now; none when it doesn't parse.
pub fn relative_time_since(iso: &str) -> Option<RelativeTime> {
    Some(relative_time(now_ms(), parse_iso_millis(iso)?))
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Milliseconds since the epoch for the date formats Kick uses:
/// `2026-12-24T21:04:57Z`, `2026-12-24T21:04:58.000000Z`, `2026-12-24 20:11:40` (UTC),
/// `...+00:00` / `...+0300` offsets. Fractions are kept to the millisecond. Kick's "unset"
/// `0001-01-01...` and anything unparseable are none.
pub fn parse_iso_millis(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 19 || s.starts_with("0001") || !s.is_ascii() {
        return None;
    }
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| -> Option<i64> { s.get(r)?.parse::<i64>().ok() };
    if b[4] != b'-' || b[7] != b'-' || !matches!(b[10], b'T' | b't' | b' ') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let (y, mo, d, h, mi, sec) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let mut rest = &s[19..];
    let mut ms = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits = frac.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        let first3 = &frac[..digits.min(3)];
        ms = first3.parse::<i64>().ok()? * 10i64.pow(3 - first3.len() as u32);
        rest = &frac[digits..];
    }
    let offset_s = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes()[0] {
                b'+' => 1,
                b'-' => -1,
                _ => return None,
            };
            let hm = rest[1..].replace(':', "");
            if hm.len() != 4 {
                return None;
            }
            sign * (hm[..2].parse::<i64>().ok()? * 3600 + hm[2..].parse::<i64>().ok()? * 60)
        }
    };
    let days = days_from_civil(y, mo, d);
    Some((days * 86_400 + h * 3600 + mi * 60 + sec - offset_s) * 1000 + ms)
}

/// `2026-12-24T21:04:57Z` (what the chat history `start_time` takes).
pub fn to_iso_string(millis: i64) -> String {
    let secs = millis.div_euclid(1000);
    let (days, tod) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", tod / 3600, (tod % 3600) / 60, tod % 60)
}

/// The creation time inside a UUIDv7 (the first 48 bits are Unix milliseconds); none for
/// other UUID versions. Kick's VOD ids are v7.
pub fn uuid_v7_timestamp_ms(uuid: &str) -> Option<i64> {
    let hex: String = uuid.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 || hex.as_bytes()[12] != b'7' {
        return None;
    }
    i64::from_str_radix(&hex[..12], 16).ok()
}

/// The URL to show from Kick's `src`/`srcset`: the last `srcset` entry, else `src`.
pub fn best_image_url(src: Option<&str>, srcset: Option<&str>) -> Option<String> {
    let src = src.filter(|s| !s.is_empty()).map(str::to_string);
    let Some(set) = srcset.filter(|s| !s.trim().is_empty()) else { return src };
    set.split(',').next_back().and_then(|last| last.split_whitespace().next()).map(str::to_string).or(src)
}

/// Java's `String.hashCode` (UTF-16 units, wrapping), so a name maps to the same default
/// avatar as on Android.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, u| h.wrapping_mul(31).wrapping_add(i32::from(u)))
}

/// Kick's default avatar (1 to 6), picked from the name the way the Android app does.
pub fn default_avatar_url(username: &str) -> String {
    let index = (i64::from(java_hash(username))).abs() % 6 + 1;
    format!("https://kick.com/img/default-profile-pictures/default-avatar-{index}.webp")
}

/// The CDN's inline resize parameters (`?width=..,format=webp,quality=..`); URLs that already
/// carry a query string are left alone.
pub fn cdn_sized(url: &str, width: u32, quality: u32) -> String {
    if url.is_empty() || url.contains('?') {
        url.to_string()
    } else {
        format!("{url}?width={width},format=webp,quality={quality}")
    }
}

/// Runs of `\r`/`\n` become one space (chat messages are shown on one line).
pub fn collapse_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_break = false;
    for ch in s.chars() {
        if ch == '\r' || ch == '\n' {
            if !in_break {
                out.push(' ');
                in_break = true;
            }
        } else {
            out.push(ch);
            in_break = false;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewer_counts() {
        assert_eq!(format_viewer_count(0), "0");
        assert_eq!(format_viewer_count(999), "999");
        assert_eq!(format_viewer_count(1000), "1K");
        assert_eq!(format_viewer_count(1234), "1.2K");
        assert_eq!(format_viewer_count(12_345), "12.3K");
        assert_eq!(format_viewer_count(999_999), "1000K");
        assert_eq!(format_viewer_count(1_000_000), "1M");
        assert_eq!(format_viewer_count(1_250_000), "1.3M");
        assert_eq!(format_number_grouped(2_074_395), "2,074,395");
        assert_eq!(format_number_grouped(-1000), "-1,000");
        assert_eq!(format_number_grouped(12), "12");
    }

    #[test]
    fn durations() {
        assert_eq!(format_stream_time(8130), "02:15:30");
        assert_eq!(format_duration_short(330), "05:30");
        assert_eq!(format_duration_ms(38_490_000), "10:41:30");
        assert_eq!(format_duration_ms(59_000), "00:59");
        assert_eq!(format_duration_minutes(0), "");
        assert_eq!(format_duration_minutes(10), "10m");
        assert_eq!(format_duration_minutes(1440 * 2 + 5 * 60 + 30), "2d 5h 30m");
        assert_eq!(format_slow_mode(90), "1m 30s");
        assert_eq!(format_slow_mode(30), "30s");
        assert_eq!(format_slow_mode(7200), "120m");
        assert_eq!(format_remaining(500), "0s");
        assert_eq!(format_remaining(((86_400 + 2 * 3600 + 30 * 60) + 15) * 1000), "1d 2h 30m 15s");
        assert_eq!(format_file_size(1536), "1.5 KB");
    }

    #[test]
    fn relative() {
        let now = 1_000_000_000_000;
        assert_eq!(relative_time(now, now - 30_000), RelativeTime::JustNow);
        assert_eq!(relative_time(now, now - 2 * 3_600_000).to_string(), "2 hours ago");
        assert_eq!(relative_time(now, now - 60_000).to_string(), "1 minute ago");
        assert_eq!(relative_time(now, now - 40 * 86_400_000), RelativeTime::Months(1));
        assert_eq!(relative_time(now, now - 400 * 86_400_000), RelativeTime::Years(1));
    }

    #[test]
    fn kick_dates() {
        let t = 1_798_146_297_000; // 2026-12-24T21:04:57Z
        assert_eq!(parse_iso_millis("2026-12-24T21:04:57Z"), Some(t));
        assert_eq!(parse_iso_millis("2026-12-24 21:04:57"), Some(t));
        assert_eq!(parse_iso_millis("2026-12-24T21:04:57"), Some(t));
        assert_eq!(parse_iso_millis("2026-12-24T21:04:57.490719Z"), Some(t + 490));
        assert_eq!(parse_iso_millis("2026-12-24T21:04:57.5Z"), Some(t + 500));
        assert_eq!(parse_iso_millis("2026-12-25T00:04:57+03:00"), Some(t));
        assert_eq!(parse_iso_millis("2026-12-24T20:04:57-0100"), Some(t));
        assert_eq!(parse_iso_millis("0001-01-01T00:00:00Z"), None);
        assert_eq!(parse_iso_millis("yesterday"), None);
        assert_eq!(parse_iso_millis("2026-13-24T21:04:57Z"), None);
        assert_eq!(to_iso_string(t), "2026-12-24T21:04:57Z");
        assert_eq!(to_iso_string(0), "1970-01-01T00:00:00Z");
        assert_eq!(parse_iso_millis("2000-02-29T12:00:00Z").map(to_iso_string).as_deref(), Some("2000-02-29T12:00:00Z"));
    }

    #[test]
    fn uuid_v7() {
        assert_eq!(uuid_v7_timestamp_ms("01a29f93-db48-7a41-8128-3baedfebf436"), Some(0x01a29f93db48));
        assert_eq!(uuid_v7_timestamp_ms("d2d50711-ebc4-43c3-93e2-05e3de7bdbed"), None);
        assert_eq!(uuid_v7_timestamp_ms("nope"), None);
    }

    #[test]
    fn images() {
        let set = "https://x/a.jpg?h=1080 1920w, https://x/a.jpg?h=160 284w";
        assert_eq!(best_image_url(Some("https://x/a.jpg"), Some(set)).as_deref(), Some("https://x/a.jpg?h=160"));
        assert_eq!(best_image_url(Some("https://x/a.jpg"), Some("")).as_deref(), Some("https://x/a.jpg"));
        assert_eq!(best_image_url(None, None), None);
        // Java: "eddie".hashCode() == 96354177, 96354177 % 6 + 1 == 4.
        assert_eq!(java_hash("eddie"), 96_354_177);
        assert_eq!(default_avatar_url("eddie"), "https://kick.com/img/default-profile-pictures/default-avatar-4.webp");
        assert_eq!(cdn_sized("https://c/x.png", 128, 75), "https://c/x.png?width=128,format=webp,quality=75");
        assert_eq!(cdn_sized("https://c/x.png?a=1", 128, 75), "https://c/x.png?a=1");
    }

    #[test]
    fn newlines() {
        assert_eq!(collapse_newlines("a\r\n\nb\nc"), "a b c");
    }
}

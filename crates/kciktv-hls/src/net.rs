//! Small helpers shared by the readers: transport failures, percent escapes and playlist dates.

use std::io;

use chrono::{DateTime, Local, NaiveDateTime, TimeZone, Utc};

use crate::error::HlsError;

/// A failure before an answer came.
pub(crate) fn transport_error(transport: ureq::Transport) -> HlsError {
    let described = describe_transport(&transport);
    if described.message.starts_with("The address could not be reached") {
        described.caused_by(transport)
    } else {
        described
    }
}

fn describe_transport(transport: &ureq::Transport) -> HlsError {
    use ureq::ErrorKind;
    if is_timeout(transport) {
        return HlsError::new("The server did not answer in time.");
    }
    match transport.kind() {
        ErrorKind::InvalidUrl | ErrorKind::UnknownScheme => HlsError::new("The address is not valid."),
        _ => HlsError::with_detail("The address could not be reached", transport.to_string()),
    }
}

fn is_timeout(error: &(dyn std::error::Error + 'static)) -> bool {
    let mut current = Some(error);
    while let Some(error) = current {
        if let Some(io) = error.downcast_ref::<io::Error>() {
            if matches!(io.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
                return true;
            }
        }
        current = error.source();
    }
    false
}

/// A failure while an answer's body was read.
pub(crate) fn io_error(error: io::Error) -> HlsError {
    if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
        return HlsError::new("The server did not answer in time.");
    }
    let message = error.to_string();
    HlsError::with_detail("The address could not be reached", message).caused_by(error)
}

/// Escapes everything but the unreserved characters, as a URI data string.
pub fn escape_data_string(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            escaped.push(byte as char);
        } else {
            escaped.push_str(&format!("%{byte:02X}"));
        }
    }
    escaped
}

/// Undoes percent escapes. A run of escapes that is not UTF-8 is left as it was written.
pub fn unescape_data_string(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'%' {
            let next = text[i..].find('%').map_or(bytes.len(), |at| i + at);
            out.push_str(&text[i..next]);
            i = next;
            continue;
        }
        // A run of escapes, decoded together so a character of several bytes comes back whole.
        let start = i;
        let mut run = Vec::new();
        while i + 2 < bytes.len() && bytes[i] == b'%' {
            let Some(value) = hex_pair(bytes[i + 1], bytes[i + 2]) else { break };
            run.push(value);
            i += 3;
        }
        if run.is_empty() {
            out.push('%');
            i += 1;
            continue;
        }
        match String::from_utf8(run) {
            Ok(decoded) => out.push_str(&decoded),
            Err(_) => out.push_str(&text[start..i]),
        }
    }
    out
}

fn hex_pair(high: u8, low: u8) -> Option<u8> {
    let digit = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    Some(digit(high)? * 16 + digit(low)?)
}

/// A date and time with its offset where it has one, else as UTC (`assume_utc`) or local time.
pub(crate) fn parse_date_time(text: &str, assume_utc: bool) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(parsed) = DateTime::parse_from_rfc3339(text) {
        return Some(parsed.with_timezone(&Utc));
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f%:z", "%Y-%m-%d %H:%M:%S%.f%:z", "%Y-%m-%d %H:%M:%S%.f%z"] {
        if let Ok(parsed) = DateTime::parse_from_str(text, format) {
            return Some(parsed.with_timezone(&Utc));
        }
    }
    let naive = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(text, format).ok())?;
    if assume_utc {
        Some(Utc.from_utc_datetime(&naive))
    } else {
        Local.from_local_datetime(&naive).earliest().map(|local| local.with_timezone(&Utc))
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(escape_data_string("a b/ç~"), "a%20b%2F%C3%A7~");
        assert_eq!(unescape_data_string("a%20b%2F%C3%A7~"), "a b/ç~");
        assert_eq!(unescape_data_string("100%"), "100%");
        assert_eq!(unescape_data_string("%zz%FF"), "%zz%FF");
    }

    #[test]
    fn dates() {
        let utc = parse_date_time("2026-09-16T12:00:00.500Z", true).unwrap();
        assert_eq!(utc.timestamp(), 1_789_560_000);
        assert_eq!(parse_date_time("2026-09-16 12:00:00", true), Some(utc - TimeDelta::milliseconds(500)));
        assert_eq!(parse_date_time("2026-09-16T15:00:00+03:00", false).map(|d| d.timestamp()), Some(1_789_560_000));
        assert_eq!(parse_date_time("", true), None);
    }
}

//! Local clock offset against the stream servers', so latency and rewind math survive a wrong local clock.
//! Each answer's `Date` header (whole seconds) bounds the offset; many answers narrow it to under a second.

use chrono::{DateTime, Utc};
use std::collections::VecDeque;
use std::sync::Mutex;

/// Answers kept (the newest); a clock that was set meanwhile ends the agreement with older ones.
const KEPT: usize = 120;

/// Each answer's bounds on (local − server), seconds.
static SAMPLES: Mutex<VecDeque<(f64, f64)>> = Mutex::new(VecDeque::new());
/// The current estimate (local − server), seconds.
static OFFSET: Mutex<f64> = Mutex::new(0.0);

/// An answer's `Date`, asked at `sent` and answered at `received` (local times).
pub(crate) fn note(date: Option<&str>, sent: DateTime<Utc>, received: DateTime<Utc>) {
    let Some(server) = date.and_then(|d| DateTime::parse_from_rfc2822(d.trim()).ok()) else {
        return;
    };
    let server = server.with_timezone(&Utc);
    let secs = |d: chrono::TimeDelta| d.num_microseconds().unwrap_or(0) as f64 / 1e6;
    // Stamped somewhere in [server, server + 1 s), while the local clock was within [sent, received].
    let lo = secs(sent - server) - 1.0;
    let hi = secs(received - server);
    if hi - lo > 5.0 {
        return; // too slow an answer to say anything
    }
    let mut samples = SAMPLES.lock().unwrap();
    samples.push_back((lo, hi));
    while samples.len() > KEPT {
        samples.pop_front();
    }
    // Narrowed from the newest back, as far as they agree.
    let (mut a, mut b) = (f64::MIN, f64::MAX);
    for &(l, h) in samples.iter().rev() {
        let (na, nb) = (a.max(l), b.min(h));
        if na > nb {
            break;
        }
        (a, b) = (na, nb);
    }
    *OFFSET.lock().unwrap() = (a + b) / 2.0;
}

/// How far the local clock is ahead of the servers', seconds (0 until an answer came).
pub fn offset_secs() -> f64 {
    *OFFSET.lock().unwrap()
}

/// The servers' "now".
pub fn now() -> DateTime<Utc> {
    Utc::now() - chrono::TimeDelta::microseconds((offset_secs() * 1e6) as i64)
}

/// The servers' "now", in Unix milliseconds.
pub fn now_ms() -> i64 {
    now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrows_to_the_offset() {
        // The local clock 3.4 s ahead; answers take 80 ms; the server stamps at various fractions.
        let base: DateTime<Utc> = "2026-12-29T03:13:00Z".parse().unwrap();
        for i in 0..40 {
            let true_server = base + chrono::TimeDelta::milliseconds(i * 437);
            let sent = true_server + chrono::TimeDelta::milliseconds(3400 - 40);
            let received = true_server + chrono::TimeDelta::milliseconds(3400 + 40);
            let stamped = DateTime::<Utc>::from_timestamp(true_server.timestamp(), 0).unwrap();
            note(Some(&stamped.to_rfc2822()), sent, received);
        }
        assert!((offset_secs() - 3.4).abs() < 0.15, "{}", offset_secs());
    }
}

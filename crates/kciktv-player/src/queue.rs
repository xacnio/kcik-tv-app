//! Packet queue between the demuxer and one decoder.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::packet::{seconds, Packet, NO_TIME};

pub enum Item {
    Packet(Packet),
    /// Resets the decoder; frames before `target` (seconds) are skipped.
    Flush { serial: u64, target: Option<f64> },
    Eof,
}

struct State {
    items: VecDeque<Item>,
    bytes: usize,
    durations: i64,
    last_push: Instant,
}

pub struct Queue {
    state: Mutex<State>,
    pushed: Condvar,
}

impl Default for Queue {
    fn default() -> Self {
        Self::new()
    }
}

impl Queue {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(State { items: VecDeque::new(), bytes: 0, durations: 0, last_push: Instant::now() }),
            pushed: Condvar::new(),
        }
    }

    pub fn push(&self, item: Item) {
        let mut state = self.state.lock().unwrap();
        if let Item::Packet(packet) = &item {
            state.bytes += packet.size();
            state.durations += packet.duration;
            state.last_push = Instant::now();
        }
        state.items.push_back(item);
        self.pushed.notify_one();
    }

    pub fn pop(&self, timeout: Duration) -> Option<Item> {
        let mut state = self.state.lock().unwrap();
        if state.items.is_empty() {
            state = self.pushed.wait_timeout(state, timeout).unwrap().0;
        }
        let item = state.items.pop_front()?;
        if let Item::Packet(packet) = &item {
            state.bytes -= packet.size();
            state.durations -= packet.duration;
        }
        Some(item)
    }

    /// Clears the queue, leaving only `item`.
    pub fn reset(&self, item: Item) {
        let mut state = self.state.lock().unwrap();
        state.items.clear();
        state.bytes = 0;
        state.durations = 0;
        state.last_push = Instant::now();
        state.items.push_back(item);
        self.pushed.notify_one();
    }

    pub fn is_empty(&self) -> bool {
        self.state.lock().unwrap().items.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.state.lock().unwrap().bytes
    }

    pub fn last_push(&self) -> Instant {
        self.state.lock().unwrap().last_push
    }

    /// Buffered media duration in seconds.
    pub fn span(&self) -> f64 {
        span(&self.state.lock().unwrap())
    }

    /// Without a decoder: drops the packets the clock (`now`, seconds) has passed, keeping from the newest key
    /// frame it reached so decoding can start there again; then hands over a flush or the end if one is next.
    pub fn skip_passed(&self, now: Option<f64>) -> Option<Item> {
        let mut state = self.state.lock().unwrap();
        if let Some(now) = now {
            let mut cut = 0;
            let mut key_seen = false;
            for (i, item) in state.items.iter().enumerate() {
                let Item::Packet(packet) = item else { break };
                let time = if packet.dts != NO_TIME { packet.dts } else { packet.pts };
                if seconds(time).is_none_or(|t| t > now) {
                    break;
                }
                if packet.key {
                    key_seen = true;
                    cut = i;
                } else if !key_seen {
                    // No key frame before it here: it can't be decoded.
                    cut = i + 1;
                }
            }
            for _ in 0..cut {
                if let Some(Item::Packet(packet)) = state.items.pop_front() {
                    state.bytes -= packet.size();
                    state.durations -= packet.duration;
                }
            }
        }
        match state.items.front() {
            Some(Item::Flush { .. } | Item::Eof) => state.items.pop_front(),
            _ => None,
        }
    }

    /// Drops packets from the front until at most `max` seconds are held.
    pub fn trim(&self, max: f64) {
        let mut state = self.state.lock().unwrap();
        while span(&state) > max {
            match state.items.pop_front() {
                Some(Item::Packet(packet)) => {
                    state.bytes -= packet.size();
                    state.durations -= packet.duration;
                }
                Some(_) => {}
                None => break,
            }
        }
    }
}

fn span(state: &State) -> f64 {
    let stamps = |packet: &Packet| (packet.dts != NO_TIME).then_some((packet.dts, packet.duration));
    let packets = || state.items.iter().filter_map(|item| if let Item::Packet(p) = item { Some(p) } else { None });
    let first = packets().find_map(stamps);
    let last = packets().rev().find_map(stamps);
    let summed = seconds(state.durations).unwrap_or(0.0);
    match (first, last) {
        (Some((first, _)), Some((last, duration))) => {
            let span = seconds(last + duration - first).unwrap_or(0.0);
            // Timestamp jump inside the queue: fall back to summed durations.
            if (0.0..3600.0).contains(&span) {
                span
            } else {
                summed
            }
        }
        _ => summed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A packet at `dts` ms lasting `duration` ms.
    fn packet(dts: i64, duration: i64, size: usize) -> Packet {
        let ms = 10_000;
        Packet { data: vec![0; size], pts: dts * ms, dts: dts * ms, duration: duration * ms, key: false, index: 0 }
    }

    #[test]
    fn span_bytes_and_trim() {
        let queue = Queue::new();
        for i in 0..50 {
            queue.push(Item::Packet(packet(i * 40, 40, 100)));
        }
        assert!((queue.span() - 2.0).abs() < 1e-9);
        assert_eq!(queue.bytes(), 5000);
        queue.trim(1.0);
        assert!(queue.span() <= 1.0);
        assert_eq!(queue.bytes(), 2500);
        assert!(matches!(queue.pop(Duration::ZERO), Some(Item::Packet(p)) if p.dts == 1000 * 10_000));
        queue.reset(Item::Eof);
        assert_eq!(queue.bytes(), 0);
        assert!(matches!(queue.pop(Duration::ZERO), Some(Item::Eof)));
        assert!(queue.pop(Duration::from_millis(1)).is_none());
    }

    #[test]
    fn passed_packets_go_from_the_newest_key_frame_reached() {
        let queue = Queue::new();
        // Key frames every second, 40 ms apart.
        for i in 0..100 {
            let mut p = packet(i * 40, 40, 10);
            p.key = i % 25 == 0;
            queue.push(Item::Packet(p));
        }
        assert!(queue.skip_passed(None).is_none());
        assert_eq!(queue.bytes(), 1000, "no clock, nothing goes");
        assert!(queue.skip_passed(Some(2.5)).is_none());
        // Kept from the key frame at 2 s.
        assert!(matches!(queue.pop(Duration::ZERO), Some(Item::Packet(p)) if p.key && p.dts == 2000 * 10_000));
        // Without a key frame in front, what the clock passed can't be decoded: it goes.
        assert!(queue.skip_passed(Some(2.9)).is_none());
        assert!(matches!(queue.pop(Duration::ZERO), Some(Item::Packet(p)) if p.dts == 2920 * 10_000));
        queue.reset(Item::Flush { serial: 2, target: None });
        assert!(matches!(queue.skip_passed(Some(9.0)), Some(Item::Flush { serial: 2, .. })));
    }

    #[test]
    fn span_survives_a_timestamp_jump() {
        let queue = Queue::new();
        queue.push(Item::Packet(packet(10_000_000, 40, 1)));
        queue.push(Item::Packet(packet(0, 40, 1)));
        assert!((queue.span() - 0.08).abs() < 1e-9);
    }
}

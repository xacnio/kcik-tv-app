//! Adaptive quality ("Auto") for a live stream, like Android's bandwidth meter with a maximum height.
//! Low-latency segments arrive at the encoder's pace, so time spent waiting on unmade bytes (`idle_secs`) or on
//! the player (`held_secs`) is left out: only the connection's share counts toward throughput and lateness.

use std::collections::VecDeque;

/// A rendition: its picture height and the bitrate the master playlist advertises (bits/s).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rung {
    pub height: i32,
    pub bandwidth: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SegmentSample {
    pub bytes: i64,
    /// From asking for it to its last byte.
    pub download_secs: f64,
    pub duration: f64,
    /// Listed while still being made (it streams at the encoder's pace).
    pub prefetch: bool,
    /// Its last byte against the end of its broadcast time, when the playlist dates it.
    pub late_secs: Option<f64>,
    /// Part of `download_secs` spent waiting on the (pulling) player, not the connection.
    pub held_secs: f64,
    /// Part of the rest spent waiting on bytes the encoder had not made yet.
    pub idle_secs: f64,
}

/// Idle share of a segment's length that marks the connection as keeping up with the encoder.
const KEEPING_UP: f64 = 0.2;

/// A segment taking this many times its length to arrive struggles.
const SLOW: f64 = 1.3;
/// ... and this many times, it is a stall of its own: down at once.
const VERY_SLOW: f64 = 2.0;
/// Falling this far further behind the broadcast than the best lately struggles.
const BEHIND: f64 = 2.5;
/// Easy: arriving in at most this many times its length, no further behind than this.
const EASY: f64 = 1.1;
const EASY_BEHIND: f64 = 1.0;
/// Easy segments in a row before going up.
const UP_AFTER: u32 = 8;
/// The first hold before going up, its longest, and how long a rung must last to count as kept.
const HOLD: f64 = 20.;
const HOLD_MAX: f64 = 160.;
const KEPT_AFTER: f64 = 60.;
/// The share of a measured throughput a rung may use.
const DOWN_MARGIN: f64 = 0.8;
const UP_MARGIN: f64 = 1.25;
/// Lateness samples kept for the baseline.
const LATE_WINDOW: usize = 30;

/// The controller (one per stream, kept across reconnections).
#[derive(Clone, Debug)]
pub struct Abr {
    /// The rungs at or below the maximum height, best first.
    ladder: Vec<Rung>,
    maximum_height: i32,
    /// Index into the ladder.
    current: usize,
    /// A throughput measured on finished segments (bits/s), smoothed.
    estimate: Option<f64>,
    easy_run: u32,
    struggling: u32,
    lateness: VecDeque<f64>,
    /// Player hold-up time since the lateness baseline began: lateness it adds is not the connection's.
    held: f64,
    /// Seconds (the caller's clock) of the last switch, and whether it went up.
    last_switch: f64,
    last_up: bool,
    hold: f64,
    /// The last segment showed the connection waiting on the encoder (a stall then is the broadcast's).
    keeping_up: bool,
    /// Every rung the master offers (for a new maximum).
    all: Vec<Rung>,
    /// A height the reader must move to at its next segment (a new maximum).
    forced: Option<i32>,
    /// Holds the best allowed rung instead of following the connection (only a new maximum moves it).
    fixed: bool,
}

impl Abr {
    /// `maximum_height` 0: no limit.
    pub fn new(maximum_height: i32) -> Self {
        Abr {
            ladder: Vec::new(),
            maximum_height: maximum_height.max(0),
            current: 0,
            estimate: None,
            easy_run: 0,
            struggling: 0,
            lateness: VecDeque::new(),
            held: 0.,
            last_switch: f64::NEG_INFINITY,
            last_up: false,
            hold: HOLD,
            keeping_up: false,
            all: Vec::new(),
            forced: None,
            fixed: false,
        }
    }

    /// A chosen height, held: the connection does not move it, [`Abr::set_maximum`] still does (from the next
    /// segment, without reconnecting).
    pub fn fixed(maximum_height: i32) -> Self {
        Abr { fixed: true, ..Abr::new(maximum_height) }
    }

    /// The rungs at or below the maximum height, best first (the smallest there is when none fits).
    fn allowed(&self, rungs: &[Rung]) -> Vec<Rung> {
        let mut ladder: Vec<Rung> = rungs
            .iter()
            .copied()
            .filter(|r| r.height > 0 && (self.maximum_height == 0 || r.height <= self.maximum_height))
            .collect();
        if ladder.is_empty() {
            ladder = rungs
                .iter()
                .copied()
                .filter(|r| r.height > 0)
                .min_by_key(|r| r.height)
                .into_iter()
                .collect();
        }
        ladder.sort_by(|a, b| b.height.cmp(&a.height).then(b.bandwidth.cmp(&a.bandwidth)));
        ladder.dedup_by_key(|r| r.height);
        ladder
    }

    /// A new maximum height (0: none) mid-stream: applies from the next segment, without reconnecting.
    pub fn set_maximum(&mut self, maximum_height: i32) {
        self.maximum_height = maximum_height.max(0);
        if self.all.is_empty() {
            return;
        }
        let before = self.height();
        self.ladder = self.allowed(&self.all.clone());
        self.current = 0;
        self.easy_run = 0;
        self.struggling = 0;
        self.last_up = false;
        self.hold = HOLD;
        let now = self.height();
        self.forced = (now != before).then_some(now);
    }

    /// The height a new maximum asks for, once.
    pub fn take_forced(&mut self) -> Option<i32> {
        self.forced.take()
    }

    /// The master's rungs (any order); a reconnection keeps the height chosen so far.
    pub fn set_ladder(&mut self, rungs: &[Rung]) {
        let wanted = self.ladder.get(self.current).map(|r| r.height);
        self.all = rungs.to_vec();
        let ladder = self.allowed(rungs);
        self.current = match wanted {
            Some(height) => ladder
                .iter()
                .position(|r| r.height <= height)
                .unwrap_or(ladder.len().saturating_sub(1)),
            None => 0,
        };
        self.ladder = ladder;
    }

    /// The height to read now (0 before the ladder is known: the best allowed).
    pub fn height(&self) -> i32 {
        self.ladder.get(self.current).map_or(self.maximum_height, |r| r.height)
    }

    /// The reader reconnected: one rung down, unless it was waiting on the encoder (the broadcast stalled).
    pub fn on_stall(&mut self, now: f64) -> Option<i32> {
        if self.fixed {
            return None;
        }
        self.easy_run = 0;
        self.struggling = 0;
        self.lateness.clear();
        self.held = 0.;
        if std::mem::take(&mut self.keeping_up) {
            return None;
        }
        let target = (self.current + 1).min(self.ladder.len().saturating_sub(1));
        self.switch_to(target, now)
    }

    /// A segment was read to its end at `now` (seconds on any steady clock); the new height when it changes.
    pub fn on_segment(&mut self, sample: SegmentSample, now: f64) -> Option<i32> {
        if self.fixed || self.ladder.len() < 2 || sample.duration <= 0. || sample.download_secs <= 0. {
            return None;
        }
        // Only the connection's share of the time: what the player held the reader up for is left out.
        let held = sample.held_secs.clamp(0., sample.download_secs);
        let network_secs = (sample.download_secs - held).max(0.001);
        self.held += held;
        // Of that, waiting on the encoder is not the connection's either.
        let idle = sample.idle_secs.clamp(0., network_secs);
        let busy_secs = (network_secs - idle).max(0.001);
        let keeping_up = idle >= KEEPING_UP * sample.duration;
        self.keeping_up = keeping_up;
        let ratio = busy_secs / sample.duration;
        if sample.bytes > 0 {
            // The bytes over the time they were coming: the connection's own speed.
            let throughput = sample.bytes as f64 * 8. / busy_secs;
            self.estimate = Some(match self.estimate {
                Some(e) => 0.7 * e + 0.3 * throughput,
                None => throughput,
            });
        }
        let behind = match sample.late_secs {
            Some(late) => {
                let late = late - self.held;
                self.lateness.push_back(late);
                while self.lateness.len() > LATE_WINDOW {
                    self.lateness.pop_front();
                }
                let best = self.lateness.iter().copied().fold(f64::INFINITY, f64::min);
                late - best
            }
            None => 0.,
        };
        // Behind the broadcast while waiting on its encoder: the broadcast is late, not the connection.
        let struggles = ratio > SLOW || (behind > BEHIND && !keeping_up);
        if struggles {
            self.easy_run = 0;
            self.struggling += 1;
            if ratio > VERY_SLOW || self.struggling >= 2 {
                // The best rung the measured speed carries, at least one down.
                let target = match self.estimate {
                    Some(estimate) => self.rung_for(estimate * DOWN_MARGIN),
                    None => self.current + 1,
                }
                .max(self.current + 1)
                .min(self.ladder.len() - 1);
                return self.switch_to(target, now);
            }
            return None;
        }
        self.struggling = 0;
        if ratio <= EASY && (behind <= EASY_BEHIND || keeping_up) {
            self.easy_run += 1;
        } else {
            self.easy_run = 0;
        }
        // A rung kept for a while: going up is trusted again.
        if self.last_up && now - self.last_switch >= KEPT_AFTER {
            self.last_up = false;
            self.hold = HOLD;
        }
        if self.current == 0 || self.easy_run < UP_AFTER || now - self.last_switch < self.hold {
            return None;
        }
        let next = self.ladder[self.current - 1];
        if self.estimate.is_some_and(|e| e < next.bandwidth as f64 * UP_MARGIN) {
            return None;
        }
        self.switch_to(self.current - 1, now)
    }

    /// The best rung whose bitrate fits in `bits_per_second` (the smallest when none does).
    fn rung_for(&self, bits_per_second: f64) -> usize {
        self.ladder
            .iter()
            .position(|r| r.bandwidth > 0 && (r.bandwidth as f64) <= bits_per_second)
            .unwrap_or(self.ladder.len().saturating_sub(1))
    }

    fn switch_to(&mut self, target: usize, now: f64) -> Option<i32> {
        if target == self.current || target >= self.ladder.len() {
            return None;
        }
        let up = target < self.current;
        if !up && self.last_up && now - self.last_switch < KEPT_AFTER {
            // Going up did not last: wait longer before trying again.
            self.hold = (self.hold * 2.).min(HOLD_MAX);
        }
        self.current = target;
        self.last_switch = now;
        self.last_up = up;
        self.easy_run = 0;
        self.struggling = 0;
        Some(self.ladder[target].height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ladder() -> Vec<Rung> {
        vec![
            Rung {
                height: 360,
                bandwidth: 900_000,
            },
            Rung {
                height: 1080,
                bandwidth: 8_000_000,
            },
            Rung {
                height: 720,
                bandwidth: 3_500_000,
            },
            Rung {
                height: 160,
                bandwidth: 230_000,
            },
            Rung {
                height: 480,
                bandwidth: 1_700_000,
            },
            // The 720p30 rung under the 720p60 one: one rung per height.
            Rung {
                height: 720,
                bandwidth: 2_000_000,
            },
        ]
    }

    /// A live segment of 2 s at `bitrate`, taking `ratio` times its length, `late` s behind.
    fn live(bitrate: f64, ratio: f64, late: f64) -> SegmentSample {
        SegmentSample {
            bytes: (bitrate * 2. / 8.) as i64,
            download_secs: 2. * ratio,
            duration: 2.,
            prefetch: true,
            late_secs: Some(late),
            held_secs: 0.,
            idle_secs: 0.,
        }
    }

    /// A 2 s live segment from a fast connection: `ratio` times its length, nearly all waiting on the encoder.
    fn waiting(bitrate: f64, ratio: f64, late: f64) -> SegmentSample {
        SegmentSample {
            idle_secs: 2. * ratio - 0.05,
            ..live(bitrate, ratio, late)
        }
    }

    fn abr(max: i32) -> Abr {
        let mut abr = Abr::new(max);
        abr.set_ladder(&ladder());
        abr
    }

    #[test]
    fn starts_on_the_best_allowed() {
        assert_eq!(abr(0).height(), 1080);
        assert_eq!(abr(720).height(), 720);
        assert_eq!(abr(600).height(), 480);
        assert_eq!(abr(100).height(), 160, "the smallest when nothing fits");
        assert_eq!(abr(0).ladder.len(), 5);
    }

    #[test]
    fn a_new_maximum_moves_at_once_and_stays_adaptive() {
        let mut a = abr(0);
        assert_eq!(a.height(), 1080);
        a.set_maximum(480);
        assert_eq!(a.take_forced(), Some(480));
        assert_eq!(a.take_forced(), None, "once");
        assert_eq!(a.height(), 480);
        // Still adaptive under it: a stall goes down.
        assert_eq!(a.on_stall(0.), Some(360));
        a.set_maximum(0);
        assert_eq!(a.take_forced(), Some(1080));
        a.set_maximum(0);
        assert_eq!(a.take_forced(), None, "no change, no move");
    }

    #[test]
    fn steady_segments_keep_the_rung() {
        let mut a = abr(0);
        for i in 0..50 {
            assert_eq!(a.on_segment(live(8e6, 0.95, 0.6), i as f64 * 2.), None);
        }
        assert_eq!(a.height(), 1080);
    }

    #[test]
    fn one_slow_segment_is_tolerated_two_step_down() {
        let mut a = abr(0);
        a.on_segment(live(8e6, 1.0, 0.5), 0.);
        assert_eq!(a.on_segment(live(8e6, 1.5, 1.0), 2.), None);
        assert_eq!(a.on_segment(live(8e6, 1.0, 0.6), 4.), None);
        assert_eq!(a.on_segment(live(8e6, 1.5, 1.0), 6.), None);
        // The connection carried 8 Mb/s over 1.5x the time: ~5.3 Mb/s, so 720p (3.5) with the margin.
        assert_eq!(a.on_segment(live(8e6, 1.5, 1.5), 8.), Some(720));
        assert_eq!(a.height(), 720);
    }

    #[test]
    fn a_player_holding_the_reader_is_not_a_slow_connection() {
        let mut a = abr(0);
        let mut t = 0.;
        let mut late = 0.5;
        for i in 0..40 {
            t += 2.;
            // Every few segments the player waits a second and a half: the segment takes that much longer
            // and the stream falls that much further behind the broadcast, for good.
            let held = if i % 3 == 0 { 1.5 } else { 0. };
            late += held;
            let mut s = live(8e6, 0.95 + held / 2., late);
            s.held_secs = held;
            assert_eq!(a.on_segment(s, t), None, "segment {i}");
        }
        assert_eq!(a.height(), 1080);
    }

    #[test]
    fn a_segment_coming_slowly_without_waiting_goes_to_what_the_connection_carries() {
        let mut a = abr(0);
        // 8 Mb/s in 4x the time, the reader never waiting: a 2 Mb/s connection, so 360p.
        assert_eq!(a.on_segment(live(8e6, 4.0, 3.0), 0.), Some(360));
    }

    #[test]
    fn an_encoder_running_late_is_not_a_slow_connection() {
        let mut a = abr(0);
        let mut late = 0.5;
        for i in 0..40 {
            // The streamer's upload hiccups: segments take up to twice their length and the broadcast falls
            // behind, while the reader waits on the encoder each time.
            let ratio = if i % 4 == 0 { 2.2 } else { 1.0 };
            late += ratio - 1.;
            assert_eq!(a.on_segment(waiting(8e6, ratio, late), i as f64 * 2.), None, "segment {i}");
        }
        assert_eq!(a.height(), 1080);
        // The broadcast stopping (the reader connects again) after keeping up: no step down either.
        assert_eq!(a.on_stall(90.), None);
        assert_eq!(a.height(), 1080);
    }

    #[test]
    fn a_fast_connection_climbs_back_after_a_drop() {
        let mut a = abr(0);
        a.on_stall(0.);
        a.on_stall(0.);
        a.on_stall(0.);
        assert_eq!(a.height(), 360);
        let mut t = 0.;
        while t < 200. && a.height() < 1080 {
            t += 2.;
            let bitrate = a.ladder[a.current].bandwidth as f64;
            a.on_segment(waiting(bitrate, 1.0, 0.5), t);
        }
        assert_eq!(a.height(), 1080, "back at the top after {t} s");
    }

    #[test]
    fn a_very_slow_segment_or_a_stall_steps_down_at_once() {
        let mut a = abr(0);
        // A finished segment read whole at 2 Mb/s: the connection's speed, so 360p (1.6 Mb/s with the margin).
        let whole = SegmentSample {
            bytes: 8_000_000 * 2 / 8,
            download_secs: 8.,
            duration: 2.,
            prefetch: false,
            late_secs: None,
            held_secs: 0.,
            idle_secs: 0.,
        };
        assert_eq!(a.on_segment(whole, 0.), Some(360));
        let mut b = abr(0);
        assert_eq!(b.on_stall(0.), Some(720));
        assert_eq!(b.on_stall(1.), Some(480));
        assert_eq!(b.on_stall(2.), Some(360));
        assert_eq!(b.on_stall(3.), Some(160));
        assert_eq!(b.on_stall(4.), None, "nothing lower");
    }

    #[test]
    fn falling_behind_the_broadcast_steps_down_whatever_the_clock() {
        let mut a = abr(0);
        // The local clock is 40 s off: only the growth counts.
        for i in 0..5 {
            assert_eq!(a.on_segment(live(8e6, 1.0, 40.3), i as f64 * 2.), None);
        }
        assert_eq!(a.on_segment(live(8e6, 1.0, 43.0), 10.), None);
        assert_eq!(a.on_segment(live(8e6, 1.0, 44.0), 12.), Some(720));
    }

    #[test]
    fn going_up_waits_and_is_one_rung_at_a_time() {
        let mut a = abr(0);
        a.on_stall(0.);
        a.on_stall(0.);
        assert_eq!(a.height(), 480);
        let mut t = 0.;
        let mut ups = Vec::new();
        while t < 120. {
            t += 2.;
            if let Some(h) = a.on_segment(waiting(1.7e6, 0.9, 0.5), t) {
                ups.push((h, t));
            }
        }
        // Not before the hold (20 s) and 8 easy segments; then one rung each time.
        assert_eq!(ups.first().map(|u| u.0), Some(720));
        assert!(ups[0].1 >= 20.);
        assert_eq!(ups.iter().map(|u| u.0).collect::<Vec<_>>(), vec![720, 1080]);
        assert!(ups[1].1 - ups[0].1 >= 16., "eight more easy segments between steps");
    }

    #[test]
    fn a_failed_upswitch_doubles_the_hold() {
        let mut a = abr(0);
        a.on_stall(0.);
        assert_eq!(a.height(), 720);
        let mut t = 0.;
        let up_at = loop {
            t += 2.;
            if a.on_segment(waiting(3.5e6, 0.9, 0.5), t) == Some(1080) {
                break t;
            }
        };
        // 1080p does not hold: down again soon after.
        t += 2.;
        a.on_segment(live(8e6, 1.6, 1.0), t);
        t += 2.;
        assert_eq!(a.on_segment(live(8e6, 1.6, 1.5), t), Some(720));
        assert_eq!(a.hold, 40.);
        let down_at = t;
        let next_up = loop {
            t += 2.;
            if a.on_segment(waiting(3.5e6, 0.9, 0.5), t).is_some() {
                break t;
            }
        };
        assert!(
            next_up - down_at >= 40.,
            "waited {} s after going down (up at {up_at})",
            next_up - down_at
        );
    }

    #[test]
    fn a_measured_throughput_caps_going_up() {
        let mut a = abr(0);
        a.on_stall(0.);
        assert_eq!(a.height(), 720);
        // A finished segment read whole at 6 Mb/s: 1080p (8 Mb/s) does not fit.
        let whole = SegmentSample {
            bytes: 3_500_000 * 2 / 8,
            download_secs: 2. * 3.5 / 6.,
            duration: 2.,
            prefetch: false,
            late_secs: None,
            held_secs: 0.,
            idle_secs: 0.,
        };
        let mut t = 0.;
        for _ in 0..100 {
            t += 2.;
            assert_eq!(a.on_segment(whole, t), None);
        }
        assert_eq!(a.height(), 720);
    }

    #[test]
    fn the_maximum_height_is_kept() {
        let mut a = abr(480);
        let mut t = 0.;
        for _ in 0..200 {
            t += 2.;
            assert_eq!(a.on_segment(live(1.7e6, 0.5, 0.2), t), None);
        }
        assert_eq!(a.height(), 480);
    }

    #[test]
    fn a_held_height_moves_only_for_a_new_maximum() {
        let mut a = Abr::fixed(720);
        a.set_ladder(&ladder());
        assert_eq!(a.height(), 720);
        assert_eq!(a.on_stall(0.), None);
        assert_eq!(a.on_segment(live(8e6, 2.5, 3.), 2.), None, "a slow connection does not move it");
        // Sound only: the smallest picture, then back.
        a.set_maximum(1);
        assert_eq!(a.take_forced(), Some(160));
        a.set_maximum(720);
        assert_eq!(a.take_forced(), Some(720));
        assert_eq!(a.on_stall(10.), None, "still held");
    }

    #[test]
    fn sound_only_stays_put_and_comes_back_to_the_best() {
        let mut a = abr(0);
        a.set_maximum(1);
        assert_eq!(a.take_forced(), Some(160));
        assert_eq!(a.on_stall(0.), None);
        assert_eq!(a.on_segment(live(8e6, 2.5, 3.), 2.), None);
        a.set_ladder(&ladder());
        assert_eq!(a.height(), 160, "a reconnection keeps it");
        a.set_maximum(0);
        assert_eq!(a.take_forced(), Some(1080));
    }

    #[test]
    fn a_new_ladder_keeps_the_chosen_height() {
        let mut a = abr(0);
        a.on_stall(0.);
        a.on_stall(0.);
        assert_eq!(a.height(), 480);
        a.set_ladder(&ladder());
        assert_eq!(a.height(), 480);
    }
}

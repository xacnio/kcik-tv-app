//! Presentation clock, driven by the audio output when present, otherwise by video.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Corrections below this are ignored to keep video pacing smooth.
const TOLERANCE: f64 = 0.015;

#[derive(Default)]
struct State {
    anchor: Option<(f64, Instant)>,
    running: bool,
    serial: u64,
    master_at: Option<Instant>,
    /// Stream seconds per second; 0 means 1.
    speed: f64,
}

#[derive(Default)]
pub struct Clock {
    state: Mutex<State>,
}

impl State {
    fn now(&self) -> Option<f64> {
        self.anchor.map(|(pts, at)| if self.running { pts + at.elapsed().as_secs_f64() * self.speed() } else { pts })
    }

    fn speed(&self) -> f64 {
        if self.speed > 0.0 { self.speed } else { 1.0 }
    }
}

impl Clock {
    /// Current stream time in seconds.
    pub fn get(&self) -> Option<f64> {
        self.state.lock().unwrap().now()
    }

    /// Sets the time; `master` marks an update from the audio output.
    pub fn set(&self, pts: f64, serial: u64, master: bool) {
        let mut state = self.state.lock().unwrap();
        if state.serial != serial {
            return;
        }
        if master {
            state.master_at = Some(Instant::now());
        }
        let off = state.now().is_none_or(|now| (now - pts).abs() > TOLERANCE);
        if off || !state.running {
            state.anchor = Some((pts, Instant::now()));
        }
    }

    /// Whether the audio output set the clock within `within`.
    pub fn mastered(&self, within: Duration) -> bool {
        self.state.lock().unwrap().master_at.is_some_and(|at| at.elapsed() < within)
    }

    pub fn running(&self) -> bool {
        self.state.lock().unwrap().running
    }

    pub fn set_running(&self, running: bool) {
        let mut state = self.state.lock().unwrap();
        if state.running == running {
            return;
        }
        if let Some(now) = state.now() {
            state.anchor = Some((now, Instant::now()));
        }
        state.running = running;
    }

    /// Playback speed; the time runs on from where it is.
    pub fn set_speed(&self, speed: f64) {
        let mut state = self.state.lock().unwrap();
        if let Some(now) = state.now() {
            state.anchor = Some((now, Instant::now()));
        }
        state.speed = speed;
    }

    /// Clears the time (e.g. after a seek).
    pub fn reset(&self, serial: u64) {
        let mut state = self.state.lock().unwrap();
        state.anchor = None;
        state.master_at = None;
        state.serial = serial;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_freezes_and_ignores_old_serials() {
        let clock = Clock::default();
        assert!(clock.get().is_none());
        clock.set(10.0, 0, true);
        assert_eq!(clock.get(), Some(10.0));
        clock.set_running(true);
        std::thread::sleep(Duration::from_millis(30));
        let now = clock.get().unwrap();
        assert!(now > 10.02 && now < 10.5, "{now}");
        clock.set_running(false);
        let frozen = clock.get().unwrap();
        std::thread::sleep(Duration::from_millis(10));
        assert_eq!(clock.get(), Some(frozen));
        clock.reset(1);
        clock.set(5.0, 0, true);
        assert!(clock.get().is_none());
        clock.set(5.0, 1, false);
        assert_eq!(clock.get(), Some(5.0));
        assert!(!clock.mastered(Duration::from_secs(1)));
    }

    #[test]
    fn small_corrections_are_ignored_while_running() {
        let clock = Clock::default();
        clock.set_running(true);
        clock.set(1.0, 0, true);
        let before = clock.get().unwrap();
        clock.set(before + 0.005, 0, true);
        assert!((clock.get().unwrap() - before).abs() < 0.004);
        clock.set(before + 0.5, 0, true);
        assert!(clock.get().unwrap() >= before + 0.5);
    }

    #[test]
    fn runs_at_the_set_speed() {
        let clock = Clock::default();
        clock.set(0.0, 0, false);
        clock.set_running(true);
        clock.set_speed(2.0);
        std::thread::sleep(Duration::from_millis(100));
        let now = clock.get().unwrap();
        assert!(now > 0.19 && now < 0.3, "{now}");
    }
}

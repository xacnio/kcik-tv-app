//! Ring buffer of the latest played samples (one channel) for spectrum display.
//! The audio thread only copies into the ring; readers do the analysis.

use std::sync::Mutex;
use std::time::Instant;

/// Ring size: one FFT window.
pub const TAP_SIZE: usize = 2048;

pub struct SampleTap {
    state: Mutex<State>,
}

struct State {
    ring: Vec<f32>,
    write: usize,
    count: usize,
    rate: u32,
    at: Option<Instant>,
    version: u64,
}

/// Result of `SampleTap::latest`.
pub struct Latest {
    /// Number of real samples at the end of `out`; the rest is leading silence.
    pub count: usize,
    pub rate: u32,
    /// When samples were last pushed.
    pub at: Option<Instant>,
    pub version: u64,
}

impl Default for SampleTap {
    fn default() -> Self {
        Self {
            state: Mutex::new(State { ring: vec![0.; TAP_SIZE], write: 0, count: 0, rate: 48_000, at: None, version: 0 }),
        }
    }
}

impl SampleTap {
    /// Pushes interleaved samples as sent to the device.
    pub(crate) fn push(&self, samples: &[f32], channels: usize, rate: u32) {
        let channels = channels.max(1);
        let frames = samples.len() / channels;
        if frames == 0 {
            return;
        }
        let first = frames.saturating_sub(TAP_SIZE);
        // Use the loudest channel instead of a downmix: some radio services are phase-inverted or one-sided,
        // which would cancel or halve when averaged.
        let mut chosen = 0;
        if channels > 1 {
            let mut energy = [0f64; 8];
            for frame in first..frames {
                for (channel, sum) in energy.iter_mut().enumerate().take(channels.min(8)) {
                    let sample = samples[frame * channels + channel];
                    if sample.is_finite() {
                        *sum += (sample * sample) as f64;
                    }
                }
            }
            for channel in 1..channels.min(8) {
                if energy[channel] > energy[chosen] {
                    chosen = channel;
                }
            }
        }
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for frame in first..frames {
            let sample = samples[frame * channels + chosen];
            let at = state.write;
            state.ring[at] = if sample.is_finite() { sample.clamp(-1., 1.) } else { 0. };
            state.write = (at + 1) % TAP_SIZE;
        }
        state.count = (state.count + frames - first).min(TAP_SIZE);
        state.rate = rate.max(1);
        state.at = Some(Instant::now());
        state.version += 1;
    }

    /// Copies the newest samples in order, left-padded with silence.
    pub fn latest(&self, out: &mut [f32; TAP_SIZE]) -> Latest {
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let silence = TAP_SIZE - state.count;
        out[..silence].fill(0.);
        let first = (state.write + TAP_SIZE - state.count) % TAP_SIZE;
        for i in 0..state.count {
            out[silence + i] = state.ring[(first + i) % TAP_SIZE];
        }
        Latest { count: state.count, rate: state.rate, at: state.at, version: state.version }
    }
}

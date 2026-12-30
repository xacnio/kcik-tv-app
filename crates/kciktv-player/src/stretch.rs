//! Time-stretch for playback speeds other than 1x: WSOLA (waveform-similarity overlap-add). Pitch is kept;
//! the output is consumed at the sink's rate, so `speed` stream seconds are heard per second.

/// Window length and search range, in seconds.
const WINDOW: f64 = 0.030;
const SEARCH: f64 = 0.008;

pub(crate) struct Stretch {
    pub channels: usize,
    pub rate: u32,
    /// Window length in frames (even); half of it is the output hop.
    size: usize,
    half: usize,
    search: usize,
    window: Vec<f32>,
    /// Interleaved input not yet passed.
    input: Vec<f32>,
    /// Stream time of `input`'s first frame.
    base: Option<f64>,
    /// Where the next window should start, in input frames.
    nominal: f64,
    /// Where the previous window's sound continues (its start plus half a window).
    natural: Option<usize>,
    /// Second half of the previous window, still to be overlapped.
    tail: Vec<f32>,
}

impl Stretch {
    pub fn new(channels: usize, rate: u32) -> Self {
        let size = ((rate as f64 * WINDOW) as usize / 2 * 2).max(64);
        let half = size / 2;
        // Periodic Hann: two windows half a window apart sum to exactly one.
        let window =
            (0..size).map(|i| (0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / size as f64).cos()) as f32).collect();
        Stretch {
            channels,
            rate,
            size,
            half,
            search: (rate as f64 * SEARCH) as usize,
            window,
            input: Vec::new(),
            base: None,
            nominal: 0.0,
            natural: None,
            tail: vec![0.0; half * channels],
        }
    }

    fn frames(&self) -> usize {
        self.input.len() / self.channels
    }

    /// Adds samples starting at stream time `start` and appends what can be made to `out`. Returns the stream
    /// time at the end of the output so far, if any was made.
    pub fn process(&mut self, samples: &[f32], start: f64, speed: f64, out: &mut Vec<f32>) -> Option<f64> {
        let channels = self.channels;
        let rate = self.rate as f64;
        match self.base {
            Some(base) if (base + self.frames() as f64 / rate - start).abs() < 0.1 => {}
            // A gap or the first samples: start over here.
            _ => {
                self.input.clear();
                self.tail.iter_mut().for_each(|s| *s = 0.0);
                self.base = Some(start);
                self.nominal = 0.0;
                self.natural = None;
            }
        }
        self.input.extend_from_slice(samples);
        let mut made = None;
        loop {
            let nominal = self.nominal.round() as usize;
            if nominal + self.search + self.size > self.frames() {
                break;
            }
            let chosen = match self.natural {
                Some(natural) => self.best(natural, nominal),
                None => nominal,
            };
            for i in 0..self.size {
                let weight = self.window[i];
                for c in 0..channels {
                    let value = self.input[(chosen + i) * channels + c] * weight;
                    if i < self.half {
                        out.push(self.tail[i * channels + c] + value);
                    } else {
                        self.tail[(i - self.half) * channels + c] = value;
                    }
                }
            }
            let natural = chosen + self.half;
            self.nominal += self.half as f64 * speed.clamp(0.25, 4.0);

            // Drop input no later window can reach.
            let keep = ((self.nominal as usize).saturating_sub(self.search)).min(natural);
            self.input.drain(..keep * channels);
            self.nominal -= keep as f64;
            self.natural = Some(natural - keep);
            self.base = self.base.map(|b| b + keep as f64 / rate);
            made = Some(self.base.unwrap_or(start) + (natural - keep) as f64 / rate);
        }
        made
    }

    /// The window start near `nominal` that best continues the input at `natural`.
    fn best(&self, natural: usize, nominal: usize) -> usize {
        let channels = self.channels;
        let length = self.half / 2;
        let low = nominal.saturating_sub(self.search);
        let high = nominal + self.search;
        let mono = |frame: usize| -> f32 { self.input[frame * channels..(frame + 1) * channels].iter().sum() };
        if natural + length > self.frames() {
            return nominal;
        }
        let target: Vec<f32> = (0..length).step_by(2).map(|i| mono(natural + i)).collect();
        let mut best = (f32::MIN, nominal);
        let mut candidate = low;
        while candidate <= high && candidate + length <= self.frames() {
            let mut dot = 0.0;
            let mut energy = 1e-9;
            for (k, t) in target.iter().enumerate() {
                let v = mono(candidate + k * 2);
                dot += t * v;
                energy += v * v;
            }
            let score = dot / energy.sqrt();
            if score > best.0 {
                best = (score, candidate);
            }
            candidate += 2;
        }
        best.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (2.0 * std::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin() * 0.5;
                [v, v]
            })
            .collect()
    }

    #[test]
    fn faster_playback_makes_proportionally_less_sound() {
        for speed in [1.5, 0.75, 2.0] {
            let mut stretch = Stretch::new(2, 48_000);
            let input = tone(48_000 * 4);
            let mut out = Vec::new();
            let mut end = None;
            for (n, chunk) in input.chunks(2_048).enumerate() {
                let start = n as f64 * 1_024.0 / 48_000.0;
                end = stretch.process(chunk, start, speed, &mut out).or(end);
            }
            let made = out.len() as f64 / 2.0 / 48_000.0;
            let expected = 4.0 / speed;
            assert!((made - expected).abs() < 0.1, "speed {speed}: {made} s, expected {expected}");
            let end = end.unwrap();
            assert!((end - 4.0).abs() < 0.1, "speed {speed}: ends at {end}");
            // A pure tone stays smooth: no sample jumps more than a 440 Hz sine can.
            let steepest = out.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
            assert!(steepest < 0.06, "speed {speed}: jump {steepest}");
        }
    }
}

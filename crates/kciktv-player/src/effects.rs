//! Effects on decoded audio before the volume: a 5-band equalizer with pre-amp, and DeepFilterNet3 noise
//! suppression (`deep-filter-rt`, CPU, ~2.5 % of a core per channel). Both keep the sample count; the
//! suppressor delays the sound by 40 ms (a 10 ms frame gathered, then the model's 30 ms).

use deep_filter_rt::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::Array2;
use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

/// Band centres (Hz): bass and treble are shelves, the three mids are peaks.
pub const EQ_BANDS: [f32; 5] = [60.0, 230.0, 910.0, 3_600.0, 14_000.0];
/// Gains are clamped to this many dB either way.
pub const EQ_LIMIT_DB: f32 = 30.0;

/// A pre-amp and one gain per [`EQ_BANDS`] entry, in dB.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Equalizer {
    pub preamp_db: f32,
    pub bands_db: [f32; 5],
}

impl Equalizer {
    pub fn is_flat(&self) -> bool {
        self.preamp_db.abs() < 0.05 && self.bands_db.iter().all(|g| g.abs() < 0.05)
    }
}

/// Noise suppression strength, as the Android app offers it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Denoise {
    #[default]
    Off,
    Low,
    Medium,
    High,
    /// Strong on noise, lighter while someone speaks (RNNoise's voice activity).
    VoiceFocus,
}

impl Denoise {
    pub const ALL: [Denoise; 5] = [
        Denoise::Off,
        Denoise::Low,
        Denoise::Medium,
        Denoise::High,
        Denoise::VoiceFocus,
    ];

    /// How far noise is taken down, in dB (100: as far as the model goes), and the post-filter's strength (it
    /// darkens what is left between words).
    fn strength(self) -> (f32, f32) {
        match self {
            Denoise::Off => (0.0, 0.0),
            Denoise::Low => (10.0, 0.0),
            Denoise::Medium => (18.0, 0.0),
            Denoise::High => (30.0, 0.0),
            Denoise::VoiceFocus => (100.0, 0.02),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Denoise::Off => "Off",
            Denoise::Low => "Low",
            Denoise::Medium => "Medium",
            Denoise::High => "High",
            Denoise::VoiceFocus => "Voice focus",
        }
    }
}

/// What the audio thread applies; changed from any thread through the player.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effects {
    pub equalizer: Option<Equalizer>,
    pub denoise: Denoise,
}

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

impl Biquad {
    /// RBJ cookbook coefficients.
    fn design(shape: Shape, frequency: f32, gain_db: f32, rate: f32) -> Self {
        let frequency = frequency.min(rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * frequency / rate;
        let (sin, cos) = w0.sin_cos();
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => {
                let alpha = sin / (2.0 * 1.0);
                (
                    1.0 + alpha * a,
                    -2.0 * cos,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cos,
                    1.0 - alpha / a,
                )
            }
            Shape::LowShelf | Shape::HighShelf => {
                // Shelf slope 1.
                let alpha = sin / 2.0 * std::f32::consts::SQRT_2;
                let root = 2.0 * a.sqrt() * alpha;
                if matches!(shape, Shape::LowShelf) {
                    (
                        a * ((a + 1.0) - (a - 1.0) * cos + root),
                        2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                        a * ((a + 1.0) - (a - 1.0) * cos - root),
                        (a + 1.0) + (a - 1.0) * cos + root,
                        -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                        (a + 1.0) + (a - 1.0) * cos - root,
                    )
                } else {
                    (
                        a * ((a + 1.0) + (a - 1.0) * cos + root),
                        -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                        a * ((a + 1.0) + (a - 1.0) * cos - root),
                        (a + 1.0) - (a - 1.0) * cos + root,
                        2.0 * ((a - 1.0) - (a + 1.0) * cos),
                        (a + 1.0) - (a - 1.0) * cos - root,
                    )
                }
            }
        };
        Biquad {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

struct EqChain {
    settings: Equalizer,
    rate: u32,
    channels: usize,
    preamp: f32,
    /// `[channel][band]`.
    filters: Vec<[Biquad; 5]>,
}

impl EqChain {
    fn new(settings: Equalizer, rate: u32, channels: usize) -> Self {
        let r = rate as f32;
        let band = |i: usize| {
            let gain = settings.bands_db[i].clamp(-EQ_LIMIT_DB, EQ_LIMIT_DB);
            let shape = match i {
                0 => Shape::LowShelf,
                4 => Shape::HighShelf,
                _ => Shape::Peak,
            };
            Biquad::design(shape, EQ_BANDS[i], gain, r)
        };
        let set = [band(0), band(1), band(2), band(3), band(4)];
        EqChain {
            settings,
            rate,
            channels,
            preamp: 10f32.powf(settings.preamp_db.clamp(-EQ_LIMIT_DB, EQ_LIMIT_DB) / 20.0),
            filters: vec![set; channels],
        }
    }

    fn process(&mut self, samples: &mut [f32]) {
        let channels = self.channels;
        for frame in samples.chunks_exact_mut(channels) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                let mut x = *sample * self.preamp;
                for filter in self.filters[channel].iter_mut() {
                    x = filter.run(x);
                }
                *sample = if x.is_finite() { x } else { 0.0 };
            }
        }
    }
}

/// DeepFilterNet3 works on 10 ms at 48 kHz.
const HOP: usize = 480;
/// Its delay, in samples: the STFT overlap and two frames of lookahead (`DfTract::delay`).
const MODEL_DELAY: usize = 1_440;

/// A ready model per channel count. A chain takes one for itself and the next is loaded behind it (on its own
/// thread, the sound going on untouched meanwhile): copies of one model can't run at once, as `DfTract`'s clone
/// shares its feature buffers.
#[derive(Default)]
struct Stock {
    ready: Option<DfTract>,
    loading: bool,
    failed: bool,
}

static MODELS: OnceLock<Mutex<HashMap<usize, Stock>>> = OnceLock::new();
/// The model's files, read once.
static PARAMS: OnceLock<DfParams> = OnceLock::new();

fn model(channels: usize) -> Option<DfTract> {
    let models = MODELS.get_or_init(Default::default);
    let mut models = models.try_lock().ok()?;
    let stock = models.entry(channels).or_default();
    let model = stock.ready.take();
    if !stock.loading && !stock.failed {
        stock.loading = std::thread::Builder::new()
            .name("denoise-load".into())
            .spawn(move || load(channels))
            .is_ok();
    }
    model
}

fn load(channels: usize) {
    let at = std::time::Instant::now();
    let params = PARAMS.get_or_init(DfParams::default).clone();
    let loaded = DfTract::new(params, &RuntimeParams::default_with_ch(channels));
    match &loaded {
        Ok(_) => log::info!("noise suppression model ready in {:.2}s", at.elapsed().as_secs_f64()),
        Err(e) => log::warn!("noise suppression model: {e:#}"),
    }
    if let Some(models) = MODELS.get() {
        let mut models = models.lock().unwrap_or_else(|e| e.into_inner());
        let stock = models.entry(channels).or_default();
        stock.loading = false;
        match loaded {
            Ok(model) => stock.ready = Some(model),
            Err(_) => stock.failed = true,
        }
    }
}

struct DenoiseChain {
    channels: usize,
    model: Option<DfTract>,
    /// The strength the model was last set to.
    level: Denoise,
    /// Interleaved input not yet a whole frame.
    input: Vec<f32>,
    /// Interleaved output: one frame of silence first, so every call returns as many samples as it got.
    output: VecDeque<f32>,
    /// While the model loads, the sound is held back as long as the model will hold it, so it doesn't jump.
    waiting: VecDeque<f32>,
    noisy: Array2<f32>,
    enhanced: Array2<f32>,
}

impl DenoiseChain {
    fn new(channels: usize) -> Self {
        DenoiseChain {
            channels,
            model: None,
            level: Denoise::Off,
            input: Vec::with_capacity(HOP * channels),
            output: std::iter::repeat_n(0.0, HOP * channels).collect(),
            waiting: std::iter::repeat_n(0.0, MODEL_DELAY * channels).collect(),
            noisy: Array2::zeros((channels, HOP)),
            enhanced: Array2::zeros((channels, HOP)),
        }
    }

    fn process(&mut self, level: Denoise, samples: &mut [f32]) {
        let channels = self.channels;
        if self.model.is_none() {
            self.model = model(channels);
        }
        if let Some(model) = &mut self.model {
            if self.level != level {
                let (limit, post) = level.strength();
                model.set_atten_lim(limit);
                model.set_pf_beta(post);
                self.level = level;
            }
        }
        for sample in samples.iter_mut() {
            self.input.push(*sample);
            if self.input.len() == HOP * channels {
                self.run_frame();
            }
            *sample = self.output.pop_front().unwrap_or(0.0);
        }
    }

    fn run_frame(&mut self) {
        let channels = self.channels;
        let ran = match &mut self.model {
            Some(model) => {
                for (i, x) in self.input.iter().enumerate() {
                    self.noisy[[i % channels, i / channels]] = *x;
                }
                match model.process(self.noisy.view(), self.enhanced.view_mut()) {
                    Ok(_) => {
                        for i in 0..HOP {
                            for c in 0..channels {
                                let y = self.enhanced[[c, i]];
                                self.output
                                    .push_back(if y.is_finite() { y.clamp(-1.0, 1.0) } else { 0.0 });
                            }
                        }
                        true
                    }
                    Err(e) => {
                        log::warn!("noise suppression: {e:#}");
                        self.model = None;
                        false
                    }
                }
            }
            None => false,
        };
        if ran {
            self.waiting.clear();
        } else {
            // Untouched, as late as the model's sound would be.
            self.waiting.extend(self.input.iter().copied());
            let take = self.input.len().min(self.waiting.len());
            self.output.extend(self.waiting.drain(..take));
        }
        self.input.clear();
    }
}

/// The audio thread's running effects, rebuilt when the settings, rate or channels change.
#[derive(Default)]
pub(crate) struct Chain {
    eq: Option<EqChain>,
    denoise: Option<DenoiseChain>,
}

impl Chain {
    pub fn process(&mut self, effects: &Effects, samples: &mut [f32], channels: usize, rate: u32) {
        if channels == 0 {
            return;
        }
        match effects.equalizer.filter(|e| !e.is_flat()) {
            Some(settings) => {
                let stale = self
                    .eq
                    .as_ref()
                    .is_none_or(|e| e.settings != settings || e.rate != rate || e.channels != channels);
                if stale {
                    self.eq = Some(EqChain::new(settings, rate, channels));
                }
                if let Some(eq) = &mut self.eq {
                    eq.process(samples);
                }
            }
            None => self.eq = None,
        }
        // The model is made for 48 kHz; 44.1 kHz is close enough.
        let usable = matches!(rate, 44_100 | 48_000) && channels <= 8;
        match effects.denoise {
            level if level != Denoise::Off && usable => {
                if self.denoise.as_ref().is_none_or(|d| d.channels != channels) {
                    self.denoise = Some(DenoiseChain::new(channels));
                }
                if let Some(denoise) = &mut self.denoise {
                    denoise.process(level, samples);
                }
            }
            _ => self.denoise = None,
        }
    }

    /// How long the chain holds the sound back, in seconds.
    pub fn latency(&self, rate: u32) -> f64 {
        if self.denoise.is_some() {
            (HOP + MODEL_DELAY) as f64 / rate.max(1) as f64
        } else {
            0.0
        }
    }

    /// After a seek or a new stream: no old sound comes out.
    pub fn reset(&mut self) {
        self.eq = None;
        self.denoise = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f32, rate: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (2.0 * std::f32::consts::PI * frequency * i as f32 / rate).sin() * 0.25;
                [v, v]
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn bass_boost_raises_a_low_tone_and_leaves_a_mid_one() {
        let effects = Effects {
            equalizer: Some(Equalizer {
                preamp_db: 0.0,
                bands_db: [12.0, 0.0, 0.0, 0.0, 0.0],
            }),
            denoise: Denoise::Off,
        };
        let mut chain = Chain::default();
        let mut low = tone(40.0, 48_000.0, 48_000);
        let before = rms(&low[48_000..]);
        chain.process(&effects, &mut low, 2, 48_000);
        assert!(rms(&low[48_000..]) > before * 2.5, "low tone boosted");
        let mut chain = Chain::default();
        let mut mid = tone(2_000.0, 48_000.0, 48_000);
        let before = rms(&mid[48_000..]);
        chain.process(&effects, &mut mid, 2, 48_000);
        let ratio = rms(&mid[48_000..]) / before;
        assert!((0.85..1.2).contains(&ratio), "mid tone kept: {ratio}");
    }

    /// Speech-like: a voiced buzz (150 Hz and its harmonics) switching on and off.
    fn voice(frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let t = i as f32 / 48_000.0;
                let on = (t * 2.0).fract() < 0.6;
                let v: f32 = if on {
                    (1..12)
                        .map(|h| (2.0 * std::f32::consts::PI * 150.0 * h as f32 * t).sin() / h as f32)
                        .sum::<f32>()
                        * 0.08
                } else {
                    0.0
                };
                [v, v]
            })
            .collect()
    }

    fn noise(frames: usize) -> Vec<f32> {
        let mut seed = 1u32;
        (0..frames * 2)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5) * 0.1
            })
            .collect()
    }

    fn denoised(level: Denoise, mut samples: Vec<f32>) -> Vec<f32> {
        let effects = Effects {
            equalizer: None,
            denoise: level,
        };
        // The model loads on its own thread: wait for it before the sound that counts.
        let at = std::time::Instant::now();
        let mut denoise = DenoiseChain::new(2);
        while denoise.model.is_none() {
            assert!(at.elapsed().as_secs() < 120, "model loads");
            denoise.model = model(2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let mut chain = Chain {
            eq: None,
            denoise: Some(denoise),
        };
        for chunk in samples.chunks_mut(1_000) {
            chain.process(&effects, chunk, 2, 48_000);
        }
        samples
    }

    #[test]
    fn denoise_keeps_the_sample_count_and_quietens_noise() {
        let noise = noise(48_000 * 4);
        let before = rms(&noise[192_000..]);
        let out = denoised(Denoise::High, noise.clone());
        assert_eq!(out.len(), noise.len());
        let after = rms(&out[192_000..]);
        // High stops at 30 dB down.
        assert!(
            after < before * 0.2 && after > 0.0,
            "noise reduced: {before} -> {after}"
        );
    }

    #[test]
    fn denoise_keeps_the_voice_over_noise() {
        let frames = 48_000 * 4;
        let clean = voice(frames);
        let noisy: Vec<f32> = clean.iter().zip(noise(frames)).map(|(v, n)| v + n * 0.5).collect();
        let out = denoised(Denoise::VoiceFocus, noisy.clone());
        // Aligned: the chain holds the sound back by a frame and the model's delay.
        let lag = (HOP + MODEL_DELAY) * 2;
        let start = 96_000;
        let error = |signal: &[f32], lag: usize| -> f32 {
            let diff: Vec<f32> = (start..clean.len() - lag).map(|i| signal[i + lag] - clean[i]).collect();
            rms(&diff)
        };
        let before = error(&noisy, 0);
        let after = error(&out, lag);
        assert!(after < before * 0.8, "closer to the voice: {before} -> {after}");
    }
}

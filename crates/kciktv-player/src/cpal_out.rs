//! Audio output through cpal: PulseAudio (PipeWire's pulse server too) or ALSA on Linux, CoreAudio on macOS.
//! The device's callback pulls from a ring the audio thread fills. The latest callback's timestamps say when the
//! first frame it took will be heard, so the frames still to be heard (the ring plus the device's own buffer)
//! feed the clock as WASAPI's padding does on Windows.

use std::collections::VecDeque;
use std::str::FromStr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::sink::{AudioSink, SinkFormat};

/// Poll interval for default device changes.
const FOLLOW_EVERY: Duration = Duration::from_secs(1);
/// The period asked of the device.
const PERIOD: Duration = Duration::from_millis(20);
/// The ring holds at least this much, and at least three of the device's periods.
const RING: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub default: bool,
}

/// The active output devices.
pub fn audio_devices() -> Result<Vec<AudioDevice>> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.id().ok());
    let mut devices = Vec::new();
    for device in host.output_devices().map_err(|e| anyhow!("output devices: {e}"))? {
        let Ok(id) = device.id() else { continue };
        devices.push(AudioDevice { default: default.as_ref() == Some(&id), id: id.to_string(), name: device.to_string() });
    }
    Ok(devices)
}

/// Opens an output and fills it with silence without starting it. Returns the format and device id.
pub fn check_output(device: Option<&str>) -> Result<(SinkFormat, String)> {
    let mut sink = CpalSink::open(device)?;
    let space = sink.space()?;
    sink.write(&vec![0.0; space * sink.format.channels as usize])?;
    let queued = sink.queued()?;
    anyhow::ensure!(queued == space, "{queued} frames queued of {space} written");
    sink.flush()?;
    Ok((sink.format, sink.device_id.clone()))
}

pub type DeviceSink = CpalSink;

/// One callback's take: when it ran, the frames taken before it, how many it took and how long until the first
/// of them plays.
#[derive(Clone, Copy)]
struct Pull {
    at: Instant,
    before: u64,
    count: u64,
    delay: f64,
}

struct Ring {
    samples: VecDeque<f32>,
    /// Frames written since the sink opened.
    written: u64,
    /// Frames the device has taken.
    taken: u64,
    last: Option<Pull>,
    /// Set while the stream is paused: the device holds what it took, so time stands still for it.
    paused: Option<Instant>,
    /// Frames reported heard, which never go back.
    heard: u64,
    /// The most frames one callback asked for.
    period: usize,
    /// The stream failed and must be made again.
    failed: bool,
}

struct State {
    ring: Mutex<Ring>,
    /// Signalled when the device takes frames.
    taken: Condvar,
}

impl State {
    fn ring(&self) -> MutexGuard<'_, Ring> {
        self.ring.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct CpalSink {
    host: cpal::Host,
    stream: cpal::Stream,
    state: Arc<State>,
    format: SinkFormat,
    started: bool,
    /// Follow the default device when none was requested.
    follow: bool,
    device_id: String,
    checked: Instant,
}

/// The WAVE channel mask for the usual layouts.
fn mask(channels: u32) -> u64 {
    match channels {
        1 => 0x4,
        2 => 0x3,
        6 => 0x60f,
        8 => 0x63f,
        _ => 0,
    }
}

impl CpalSink {
    /// Opens `device` (an id from [`audio_devices`]), or the default output.
    pub fn open(device: Option<&str>) -> Result<Self> {
        let host = cpal::default_host();
        let endpoint = match device {
            Some(id) => {
                let id = cpal::DeviceId::from_str(id).map_err(|e| anyhow!("audio device {id}: {e}"))?;
                host.device_by_id(&id).context("audio device")?
            }
            None => host.default_output_device().context("no default audio device")?,
        };
        let device_id = endpoint.id().map(|id| id.to_string()).unwrap_or_default();
        let config = endpoint.default_output_config().map_err(|e| anyhow!("output format: {e}"))?;
        let (channels, rate) = (config.channels() as u32, config.sample_rate());
        let state = Arc::new(State {
            ring: Mutex::new(Ring {
                samples: VecDeque::new(),
                written: 0,
                taken: 0,
                last: None,
                paused: Some(Instant::now()),
                heard: 0,
                period: 0,
                failed: false,
            }),
            taken: Condvar::new(),
        });
        let period = (rate as u64 * PERIOD.as_millis() as u64 / 1000) as u32;
        let fixed = cpal::StreamConfig { channels: channels as u16, sample_rate: rate, buffer_size: cpal::BufferSize::Fixed(period) };
        // A fixed period keeps the device's buffer short (PulseAudio's own default is seconds); not every device
        // takes one.
        let format = config.sample_format();
        let stream = build(&endpoint, fixed, format, &state)
            .or_else(|_| {
                let config = cpal::StreamConfig { buffer_size: cpal::BufferSize::Default, ..fixed };
                build(&endpoint, config, format, &state)
            })
            .context("audio stream")?;
        Ok(Self {
            host,
            stream,
            state,
            format: SinkFormat { rate, channels, mask: mask(channels) },
            started: false,
            follow: device.is_none(),
            device_id,
            checked: Instant::now(),
        })
    }

    /// Frames heard so far: the last callback's first frame plays `delay` after it ran, the rest follow at the
    /// rate; the device's buffer may hold several callbacks' worth, so earlier frames can still be waiting too.
    fn heard(&self, ring: &mut Ring) -> u64 {
        if let Some(pull) = ring.last {
            let now = ring.paused.unwrap_or_else(Instant::now);
            let into = now.saturating_duration_since(pull.at).as_secs_f64() - pull.delay;
            let at = pull.before as f64 + into * self.format.rate as f64;
            ring.heard = ring.heard.max(at.clamp(0.0, (pull.before + pull.count) as f64) as u64);
        }
        ring.heard
    }

    fn capacity(&self, ring: &Ring) -> usize {
        let least = (self.format.rate as u64 * RING.as_millis() as u64 / 1000) as usize;
        least.max(ring.period * 3)
    }
}

fn build(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    format: cpal::SampleFormat,
    state: &Arc<State>,
) -> Result<cpal::Stream> {
    use cpal::SampleFormat as F;
    match format {
        F::I16 => build_as::<i16>(device, config, state),
        F::I32 => build_as::<i32>(device, config, state),
        F::U16 => build_as::<u16>(device, config, state),
        F::F64 => build_as::<f64>(device, config, state),
        _ => build_as::<f32>(device, config, state),
    }
}

fn build_as<T>(device: &cpal::Device, config: cpal::StreamConfig, state: &Arc<State>) -> Result<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels.max(1) as usize;
    let pulled = state.clone();
    let failed = state.clone();
    let data = move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
        let stamp = info.timestamp();
        let delay = stamp.playback.duration_since(stamp.callback).as_secs_f64();
        let wanted = out.len() / channels;
        let mut ring = pulled.ring();
        ring.period = ring.period.max(wanted);
        let count = wanted.min(ring.samples.len() / channels);
        for (into, sample) in out.iter_mut().zip(ring.samples.drain(..count * channels)) {
            *into = T::from_sample(sample);
        }
        out[count * channels..].fill(T::EQUILIBRIUM);
        let before = ring.taken;
        ring.last = Some(Pull { at: Instant::now(), before, count: count as u64, delay });
        ring.taken += count as u64;
        drop(ring);
        pulled.taken.notify_all();
    };
    let error = move |e: cpal::Error| {
        use cpal::ErrorKind as K;
        if matches!(e.kind(), K::DeviceNotAvailable | K::HostUnavailable | K::StreamInvalidated) {
            failed.ring().failed = true;
            failed.taken.notify_all();
        }
        log::warn!("audio output: {e}");
    };
    device.build_output_stream::<T, _, _>(config, data, error, Some(Duration::from_secs(2))).map_err(|e| anyhow!("{e}"))
}

impl AudioSink for CpalSink {
    fn format(&self) -> SinkFormat {
        self.format
    }

    fn space(&mut self) -> Result<usize> {
        let ring = self.state.ring();
        anyhow::ensure!(!ring.failed, "the audio device went away");
        let held = ring.samples.len() / self.format.channels as usize;
        Ok(self.capacity(&ring).saturating_sub(held))
    }

    fn write(&mut self, samples: &[f32]) -> Result<()> {
        let frames = samples.len() / self.format.channels as usize;
        let mut ring = self.state.ring();
        ring.samples.extend(&samples[..frames * self.format.channels as usize]);
        ring.written += frames as u64;
        Ok(())
    }

    fn queued(&mut self) -> Result<usize> {
        let mut ring = self.state.ring();
        let heard = self.heard(&mut ring);
        Ok((ring.written - heard.min(ring.written)) as usize)
    }

    fn wait(&mut self, timeout: Duration) {
        let ring = self.state.ring();
        let _ = self.state.taken.wait_timeout(ring, timeout);
    }

    fn start(&mut self) -> Result<()> {
        if !self.started {
            // The last take plays on from where the pause left it.
            let mut ring = self.state.ring();
            if let Some(since) = ring.paused.take() {
                let paused = since.elapsed();
                if let Some(pull) = ring.last.as_mut() {
                    pull.at += paused;
                }
            }
            drop(ring);
            self.stream.play().map_err(|e| anyhow!("{e}"))?;
            self.started = true;
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        if self.started {
            self.stream.pause().map_err(|e| anyhow!("{e}"))?;
            self.started = false;
            let mut ring = self.state.ring();
            self.heard(&mut ring);
            ring.paused = Some(Instant::now());
        }
        Ok(())
    }

    /// Drops what the ring holds; what the device took already still plays.
    fn flush(&mut self) -> Result<()> {
        let mut ring = self.state.ring();
        let held = (ring.samples.len() / self.format.channels as usize) as u64;
        ring.samples.clear();
        ring.written -= held;
        Ok(())
    }

    fn played(&mut self) -> u64 {
        let mut ring = self.state.ring();
        self.heard(&mut ring)
    }

    fn stale(&mut self) -> bool {
        if self.state.ring().failed {
            return true;
        }
        if !self.follow || self.checked.elapsed() < FOLLOW_EVERY {
            return false;
        }
        self.checked = Instant::now();
        let current = self.host.default_output_device().and_then(|d| d.id().ok());
        current.is_some_and(|id| id.to_string() != self.device_id)
    }
}

impl Drop for CpalSink {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

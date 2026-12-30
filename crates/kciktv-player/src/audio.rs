//! Audio decode thread: decode (telecine; it resamples to the sink's rate), apply effects and volume, write to the
//! sink, and drive the clock from the sink's playback position.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use crate::packet::seconds;
use crate::player::{AudioOutput, Session, LEAD_LIMIT};
use crate::queue::Item;
use crate::sink::{AudioSink, NullSink, SinkFormat};
#[cfg(windows)]
use crate::device::ComScope;
use crate::device::DeviceSink;

/// Clock offsets below this are not corrected.
const SYNC_SLACK: f64 = 0.02;
/// Retry interval for a missing device.
const RETRY_EVERY: Duration = Duration::from_secs(3);

fn open_sink(output: &AudioOutput) -> Result<Box<dyn AudioSink>> {
    Ok(match output {
        AudioOutput::Default => Box::new(DeviceSink::open(None)?),
        AudioOutput::Device(id) => Box::new(DeviceSink::open(Some(id))?),
        _ => Box::new(NullSink::new(48_000, 2)),
    })
}

struct Track {
    index: i32,
    decoder: telecine::AudioDecoder,
    /// The stream ended: what is held is coming out.
    draining: bool,
}

/// Channels asked of telecine's decoder for a sink: it mixes down to stereo or mono; more go on as stereo.
fn tele_channels(format: SinkFormat) -> u16 {
    format.channels.clamp(1, 2) as u16
}

/// Spreads `from`-channel samples over a sink with more channels: the first ones carry them, the rest are silent.
fn widen(samples: Vec<f32>, from: usize, to: usize) -> Vec<f32> {
    if from >= to || from == 0 {
        return samples;
    }
    let mut out = vec![0.0; samples.len() / from * to];
    for (frame, wide) in samples.chunks_exact(from).zip(out.chunks_exact_mut(to)) {
        wide[..from].copy_from_slice(frame);
    }
    out
}

struct Audio<'a, 's> {
    session: &'s Session<'a>,
    output: AudioOutput,
    sink: Box<dyn AudioSink>,
    /// Frames played by previously dropped sinks.
    played_before: u64,
    /// Set while a null sink replaces a failed device.
    fallback: Option<Instant>,
    track: Option<Track>,
    /// Selected stream, even if its decoder failed.
    current: i32,
    serial: u64,
    target: Option<f64>,
    /// Align the next samples with the clock before writing.
    syncing: bool,
    /// Stream time at the end of written samples.
    end: Option<f64>,
    effects: crate::effects::Chain,
    stretch: Option<crate::stretch::Stretch>,
    stretched: Vec<f32>,
    /// Speed of the samples last written: stream seconds per played second.
    speed: f64,
}

pub(crate) fn run(session: &Session) -> Result<()> {
    let output = session.audio_out.clone().expect("audio output");
    #[cfg(windows)]
    let _com = matches!(output, AudioOutput::Default | AudioOutput::Device(_)).then(ComScope::new);
    let mut audio = Audio {
        session,
        sink: Box::new(NullSink::new(48_000, 2)),
        output,
        played_before: 0,
        fallback: None,
        track: None,
        current: -1,
        serial: session.inner.serial.load(Ordering::SeqCst),
        target: None,
        syncing: true,
        end: None,
        effects: Default::default(),
        stretch: None,
        stretched: Vec::new(),
        speed: 1.0,
    };
    audio.reopen();
    let mut ended = false;
    while !session.quit() {
        if let Err(e) = audio.step(&mut ended) {
            session.inner.report(format!("audio output: {e:#}"));
            audio.reopen();
        }
    }
    audio.played();
    Ok(())
}

impl Audio<'_, '_> {
    fn reopen(&mut self) {
        self.played_before += self.sink.played();
        self.sink = match open_sink(&self.output) {
            Ok(sink) => {
                self.fallback = None;
                sink
            }
            Err(e) => {
                self.session.inner.report(format!("audio output: {e:#}"));
                self.fallback = Some(Instant::now());
                Box::new(NullSink::new(48_000, 2))
            }
        };
        self.session.inner.shared.audio_rate.store(self.sink.format().rate, Ordering::Relaxed);
        self.end = None;
        self.syncing = true;
    }

    fn played(&mut self) {
        let played = self.played_before + self.sink.played();
        self.session.inner.shared.audio_frames.store(played, Ordering::Relaxed);
    }

    fn step(&mut self, ended: &mut bool) -> Result<()> {
        let session = self.session;
        let inner = session.inner;
        if self.sink.stale() || self.fallback.is_some_and(|at| at.elapsed() > RETRY_EVERY) {
            self.reopen();
        }
        self.follow_clock()?;

        // telecine's decoder resamples for the sink it was made for; another sink needs another decoder.
        if let Some(Track { decoder, .. }) = &self.track {
            let format = self.sink.format();
            if decoder.output_format() != (format.rate, tele_channels(format)) {
                self.current = -1;
            }
        }
        let wanted = inner.audio_wanted.load(Ordering::SeqCst);
        if self.current != wanted {
            self.switch(wanted)?;
            *ended = false;
        }
        let Some(track) = self.track.as_mut() else {
            // No decoder: discard packets so the demuxer is not blocked.
            match session.audio_source(wanted) {
                Some(source) => drop(source.queue.pop(Duration::from_millis(20))),
                None => std::thread::sleep(Duration::from_millis(20)),
            }
            return Ok(());
        };
        let source = session.audio_source(track.index).expect("audio source");

        if !*ended {
            match track.decoder.receive() {
                Some(decoded) => {
                    let format = self.sink.format();
                    let pts = seconds(decoded.time);
                    let channels = decoded.channels as usize;
                    let mut samples = widen(decoded.samples, channels, format.channels as usize);
                    return self.place(&mut samples, pts, format);
                }
                None if track.draining => *ended = true,
                None => {}
            }
        }
        if *ended && !session.audio_done.load(Ordering::SeqCst) {
            // Done once all written samples have played.
            if self.end.is_none() || self.sink.queued()? == 0 {
                session.audio_done.store(true, Ordering::SeqCst);
                session.evaluate();
            }
        }

        match source.queue.pop(Duration::from_millis(20)) {
            None => session.evaluate(),
            Some(Item::Packet(packet)) => {
                // After a switch, skip packets already behind the clock.
                let late = self.syncing
                    && match (seconds(packet.pts), inner.clock.get()) {
                        (Some(pts), Some(now)) => pts < now - inner.delay() - 0.5,
                        _ => false,
                    };
                if !late {
                    if let Err(e) = track.decoder.decode(&packet.data, packet.pts) {
                        log::debug!("audio decode: {e}");
                    }
                }
            }
            Some(Item::Flush { serial, target }) => {
                track.decoder.reset();
                track.draining = false;
                self.effects.reset();
                self.stretch = None;
                self.sink.flush()?;
                self.serial = serial;
                self.target = target;
                self.end = None;
                self.syncing = true;
                *ended = false;
                session.audio_done.store(false, Ordering::SeqCst);
                session.audio_primed.store(false, Ordering::SeqCst);
            }
            Some(Item::Eof) => {
                if let Err(e) = track.decoder.flush() {
                    log::debug!("audio flush: {e}");
                }
                track.draining = true;
            }
        }
        Ok(())
    }

    fn switch(&mut self, index: i32) -> Result<()> {
        self.current = index;
        self.track = None;
        self.session.audio_broken.store(false, Ordering::SeqCst);
        self.effects.reset();
        self.stretch = None;
        self.sink.flush()?;
        self.end = None;
        self.syncing = true;
        let Some(source) = self.session.audio_source(index) else {
            return Ok(());
        };
        let format = self.sink.format();
        match telecine::AudioDecoder::for_track(&source.track, Some((format.rate, tele_channels(format)))) {
            Ok(decoder) => self.track = Some(Track { index, decoder, draining: false }),
            Err(e) => {
                self.session.inner.report(format!("audio stream {index}: {e}"));
                // No audio will play; video drives the clock.
                self.session.audio_broken.store(true, Ordering::SeqCst);
            }
        }
        Ok(())
    }

    /// Aligns samples with the seek target and the clock, then writes them.
    fn place(&mut self, samples: &mut Vec<f32>, pts: Option<f64>, format: SinkFormat) -> Result<()> {
        let inner = self.session.inner;
        let channels = format.channels as usize;
        let rate = format.rate as f64;
        let Some(mut start) = pts.or(self.end) else {
            return Ok(());
        };
        let skip = |samples: &mut Vec<f32>, seconds: f64| {
            let frames = ((seconds * rate) as usize).min(samples.len() / channels);
            samples.drain(..frames * channels);
            frames as f64 / rate
        };
        if let Some(target) = self.target {
            if start < target {
                start += skip(samples, target - start);
                if samples.is_empty() {
                    return Ok(());
                }
            }
            self.target = None;
        }
        if self.syncing {
            // With no clock yet, audio starts it; a positive delay is padded with leading silence.
            let gap = inner.clock.get().map_or(inner.delay().max(0.0), |now| start - (now - inner.delay()));
            if gap < -SYNC_SLACK {
                start += skip(samples, -gap);
                if samples.is_empty() {
                    return Ok(());
                }
            } else if gap > SYNC_SLACK && gap < LEAD_LIMIT {
                let silence = (gap * rate) as usize * channels;
                samples.splice(0..0, std::iter::repeat_n(0.0, silence));
                start -= silence as f64 / channels as f64 / rate;
            }
            self.syncing = false;
        }
        let effects = *inner.effects.lock().unwrap_or_else(|e| e.into_inner());
        self.effects.process(&effects, samples, channels, format.rate);
        // The suppressor holds the sound back a little; it is heard that much later.
        start -= self.effects.latency(format.rate);
        let volume = inner.volume();
        if volume != 1.0 {
            for sample in samples.iter_mut() {
                *sample = (*sample * volume).clamp(-1.0, 1.0);
            }
        }
        let speed = inner.speed();
        if (speed - 1.0).abs() < 1e-3 {
            self.stretch = None;
            return self.write(samples, start, format, 1.0);
        }
        if self.stretch.as_ref().is_none_or(|s| s.channels != channels || s.rate != format.rate) {
            self.stretch = Some(crate::stretch::Stretch::new(channels, format.rate));
        }
        let mut out = std::mem::take(&mut self.stretched);
        out.clear();
        let made = self.stretch.as_mut().and_then(|s| s.process(samples, start, speed, &mut out));
        let result = match made {
            Some(end) if !out.is_empty() => {
                let begin = end - (out.len() / channels) as f64 * speed / rate;
                self.write(&out, begin, format, speed)
            }
            _ => Ok(()),
        };
        self.stretched = out;
        result
    }

    fn write(&mut self, samples: &[f32], start: f64, format: SinkFormat, speed: f64) -> Result<()> {
        let session = self.session;
        let inner = session.inner;
        let channels = format.channels as usize;
        let frames = samples.len() / channels;
        let mut done = 0;
        while done < frames {
            if session.quit()
                || inner.serial.load(Ordering::SeqCst) != self.serial
                || self.current != inner.audio_wanted.load(Ordering::SeqCst)
            {
                return Ok(());
            }
            if self.sink.stale() {
                bail!("the default device changed");
            }
            self.follow_clock()?;
            let space = self.sink.space()?;
            if space == 0 {
                self.sink.wait(Duration::from_millis(20));
                continue;
            }
            let count = space.min(frames - done);
            let chunk = &samples[done * channels..(done + count) * channels];
            self.sink.write(chunk)?;
            if let Some(tap) = inner.shared.tap.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                tap.push(chunk, channels, format.rate);
            }
            done += count;
            self.speed = speed;
            self.end = Some(start + done as f64 * speed / format.rate as f64);
            self.session.audio_primed.store(true, Ordering::SeqCst);
            self.set_clock()?;
        }
        Ok(())
    }

    /// Starts/stops the sink to match the clock and updates the clock from it.
    fn follow_clock(&mut self) -> Result<()> {
        if self.session.inner.clock.running() {
            self.sink.start()?;
        } else {
            self.sink.stop()?;
        }
        self.set_clock()?;
        self.played();
        Ok(())
    }

    fn set_clock(&mut self) -> Result<()> {
        let Some(end) = self.end else {
            return Ok(());
        };
        let inner = self.session.inner;
        let pending = self.sink.queued()? + self.sink.latency();
        let heard = end - pending as f64 * self.speed / self.sink.format().rate as f64;
        inner.clock.set(heard + inner.delay(), self.serial, true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::widen;

    #[test]
    fn stereo_spreads_over_more_channels() {
        assert_eq!(widen(vec![1.0, 2.0, 3.0, 4.0], 2, 4), vec![1.0, 2.0, 0.0, 0.0, 3.0, 4.0, 0.0, 0.0]);
        assert_eq!(widen(vec![1.0, 2.0], 2, 2), vec![1.0, 2.0]);
    }
}

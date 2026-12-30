//! Audio sinks: the output device, or a silent sink that consumes in real time.

use std::time::{Duration, Instant};

use anyhow::Result;

/// Interleaved f32 format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SinkFormat {
    pub rate: u32,
    pub channels: u32,
    /// WAVE channel mask (WAVEFORMATEXTENSIBLE's dwChannelMask); 0 when unknown.
    pub mask: u64,
}

pub trait AudioSink: Send {
    fn format(&self) -> SinkFormat;
    /// Frames that can be written now.
    fn space(&mut self) -> Result<usize>;
    /// Writes interleaved frames, at most `space()`.
    fn write(&mut self, samples: &[f32]) -> Result<()>;
    /// Frames written but not yet played.
    fn queued(&mut self) -> Result<usize>;
    /// Device latency in frames after the buffer.
    fn latency(&self) -> usize {
        0
    }
    /// Waits up to `timeout` for space.
    fn wait(&mut self, timeout: Duration);
    fn start(&mut self) -> Result<()>;
    fn stop(&mut self) -> Result<()>;
    /// Discards unplayed frames.
    fn flush(&mut self) -> Result<()>;
    /// Frames played since creation.
    fn played(&mut self) -> u64;
    /// Whether the sink must be recreated (e.g. the default device changed).
    fn stale(&mut self) -> bool {
        false
    }
}

/// Consumes samples in real time without output.
pub struct NullSink {
    format: SinkFormat,
    capacity: usize,
    written: u64,
    /// Frames consumed up to `since`.
    consumed: u64,
    since: Option<Instant>,
}

impl NullSink {
    pub fn new(rate: u32, channels: u32) -> Self {
        let mask = match channels {
            1 => 0x4,
            2 => 0x3,
            6 => 0x60f,
            8 => 0x63f,
            _ => 0,
        };
        Self {
            format: SinkFormat { rate, channels, mask },
            capacity: rate as usize / 10,
            written: 0,
            consumed: 0,
            since: None,
        }
    }

    /// Frames consumed so far; once drained, timing restarts from that moment.
    fn settle(&mut self) -> u64 {
        if let Some(since) = self.since {
            let now = self.consumed + (since.elapsed().as_secs_f64() * self.format.rate as f64) as u64;
            if now >= self.written {
                self.consumed = self.written;
                self.since = Some(Instant::now());
            }
            return now.min(self.written);
        }
        self.consumed
    }
}

impl AudioSink for NullSink {
    fn format(&self) -> SinkFormat {
        self.format
    }

    fn space(&mut self) -> Result<usize> {
        Ok(self.capacity - self.queued()?)
    }

    fn write(&mut self, samples: &[f32]) -> Result<()> {
        self.settle();
        self.written += (samples.len() / self.format.channels as usize) as u64;
        Ok(())
    }

    fn queued(&mut self) -> Result<usize> {
        Ok((self.written - self.settle()) as usize)
    }

    fn wait(&mut self, timeout: Duration) {
        std::thread::sleep(timeout.min(Duration::from_millis(5)));
    }

    fn start(&mut self) -> Result<()> {
        if self.since.is_none() {
            self.since = Some(Instant::now());
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<()> {
        self.consumed = self.settle();
        self.since = None;
        Ok(())
    }

    fn flush(&mut self) -> Result<()> {
        self.consumed = self.settle();
        self.written = self.consumed;
        if self.since.is_some() {
            self.since = Some(Instant::now());
        }
        Ok(())
    }

    fn played(&mut self) -> u64 {
        self.settle()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_sink_plays_in_real_time() {
        let mut sink = NullSink::new(48_000, 2);
        let block = vec![0f32; 4800 * 2];
        assert_eq!(sink.space().unwrap(), 4800);
        sink.write(&block).unwrap();
        assert_eq!(sink.space().unwrap(), 0);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(sink.played(), 0, "stopped sinks play nothing");
        sink.start().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let played = sink.played();
        assert!((2000..4800).contains(&played), "{played}");
        sink.stop().unwrap();
        let held = sink.queued().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(sink.queued().unwrap(), held);
        sink.flush().unwrap();
        assert_eq!(sink.queued().unwrap(), 0);
    }

    #[test]
    fn null_sink_restarts_after_running_dry() {
        let mut sink = NullSink::new(1000, 1);
        sink.start().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(sink.played(), 0);
        sink.write(&[0.0; 50]).unwrap();
        assert!(sink.queued().unwrap() > 40);
    }
}

//! Opens the input with telecine's demuxer and reads it into per-stream packet queues.

use std::io::Read;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Result};

use crate::demux_tele::{Next, TeleInput};
use crate::player::{Event, Inner, Options, Session, State};
use crate::queue::{Item, Queue};

/// Consecutive read errors before the input fails.
const MAX_ERRORS: u32 = 500;

/// An error and its causes, each said once. `{:#}` repeats a cause its wrapper already prints: telecine's
/// "I/O: Kick refused the stream playlist: HTTP 404" came out with the playlist error twice. A cause that only
/// labels the next one ("I/O: …") gives way to it.
pub(crate) fn spelled(e: &anyhow::Error) -> String {
    let mut out = String::new();
    // The part of `out` the previous cause wrote.
    let mut last = String::new();
    for cause in e.chain() {
        let text = cause.to_string();
        if text.is_empty() {
            continue;
        }
        if last.ends_with(&text) {
            out.truncate(out.len() - last.len());
        } else if !out.is_empty() {
            out.push_str(": ");
        }
        out.push_str(&text);
        last = text;
    }
    out
}

pub(crate) struct VideoSource {
    pub index: i32,
    pub queue: Queue,
    pub track: telecine::Track,
    pub frame_rate: Option<f64>,
}

pub(crate) struct AudioSource {
    pub index: i32,
    pub queue: Queue,
    pub track: telecine::Track,
    /// The input it comes from (there is one: 0).
    pub input: usize,
}

pub(crate) enum Source {
    /// A stream read once (a live MPEG-TS, a sound).
    Reader(Box<dyn Read + Send>),
    /// A recording opened at a time (see `Player::open_recorded`).
    Recorded(Seeker),
    /// A file read in place (see `Player::open_file`).
    File(crate::demux_tele::File),
}

/// Opens a recording at a time: its bytes from there, and its length.
pub(crate) type Seeker = std::sync::Arc<dyn Fn(f64) -> std::io::Result<(Reader, f64)> + Send + Sync>;

type Reader = Box<dyn Read + Send>;

pub(crate) fn run(inner: &Inner, source: Source, options: &Options) {
    inner.set_state(State::Opening);
    let opened = open(inner, source).and_then(|input| {
        let (info, video, audio) = input.streams(options.video)?;
        Ok((input, info, video, audio))
    });
    let (input, info, video, audio) = match opened {
        Ok(opened) => opened,
        Err(e) => {
            if !inner.stopping() {
                inner.fail(spelled(&e));
            }
            return;
        }
    };
    let wanted = options
        .audio_stream
        .filter(|i| audio.iter().any(|a| a.index == *i))
        .or_else(|| input.best_audio())
        .or(audio.first().map(|a| a.index));
    inner.audio_wanted.store(wanted.unwrap_or(-1), Ordering::SeqCst);
    *inner.shared.info.lock().unwrap() = Some(info.clone());
    inner.emit(Event::Opened(info.clone()));
    inner.emit(Event::AudioTrack(wanted));

    let input = Mutex::new(input);
    let session = Session::new(inner, info, video, audio, options, 1);
    inner.set_state(State::Buffering);
    std::thread::scope(|scope| {
        let session = &session;
        if let Some(video) = &session.video {
            let _ = std::thread::Builder::new().name("video decode".into()).spawn_scoped(scope, move || {
                if let Err(e) = crate::video::run(session, video) {
                    if !session.quit() {
                        session.inner.fail(format!("video: {}", spelled(&e)));
                    }
                }
                session.video_done.store(true, Ordering::SeqCst);
            });
        }
        let _ = std::thread::Builder::new().name("subtitles".into()).spawn_scoped(scope, move || crate::subtitle::run(session));
        let _ = std::thread::Builder::new().name("listen".into()).spawn_scoped(scope, move || crate::listen::run(session));
        if session.audio_out.is_some() {
            let _ = std::thread::Builder::new().name("audio decode".into()).spawn_scoped(scope, move || {
                if let Err(e) = crate::audio::run(session) {
                    session.inner.report(format!("audio: {e:#}"));
                }
                session.audio_done.store(true, Ordering::SeqCst);
            });
        }
        if let Err(e) = read(session, &input) {
            if !inner.stopping() {
                inner.fail(spelled(&e));
            }
        }
        session.closed.store(true, Ordering::SeqCst);
    });
    // The session is over: close any recording.
    if let Some(recording) = inner.record.lock().unwrap().take() {
        recording.stop();
    }
}

fn open(inner: &Inner, source: Source) -> Result<TeleInput> {
    match source {
        Source::File(file) => TeleInput::open_file(inner, file),
        Source::Recorded(open) => {
            let (reader, duration) = open(0.0)?;
            let mut input = TeleInput::open(inner, reader)?;
            input.seekable(open.clone(), duration);
            Ok(input)
        }
        Source::Reader(reader) => TeleInput::open(inner, reader),
    }
}

fn ended(session: &Session) {
    session.input_eof[0].store(true, Ordering::SeqCst);
    let queues = session.video.iter().map(|v| &v.queue).chain(session.audio.iter().map(|a| &a.queue));
    for queue in queues {
        queue.push(Item::Eof);
    }
    session.eof.store(true, Ordering::SeqCst);
    session.evaluate();
}

/// Reads the input into its queues, and performs seeks.
fn read(session: &Session, input: &Mutex<TeleInput>) -> Result<()> {
    let inner = session.inner;
    let mut errors = 0;
    while !session.quit() {
        let seek = inner.seek.lock().unwrap().take();
        if let Some(target) = seek {
            seek_to(session, input, target);
        }
        // Held from read to enqueue so no pre-seek packet lands after a seek.
        let mut held = input.lock().unwrap();
        if session.input_eof[0].load(Ordering::SeqCst) || session.full_of(0) {
            drop(held);
            session.evaluate();
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let recording = inner.record.lock().unwrap().clone();
        let (packet, index, at) = match held.next(recording.as_ref()) {
            Next::Packet { packet, index, at } => (packet, index, at),
            Next::Skip => continue,
            Next::Eof => {
                drop(held);
                ended(session);
                continue;
            }
            Next::Failed(e) => {
                errors += 1;
                if errors > MAX_ERRORS {
                    bail!("read: {e}");
                }
                continue;
            }
        };
        errors = 0;
        let bytes = packet.size() as u64;
        if let Some(video) = session.video.as_ref().filter(|v| v.index == index) {
            video.queue.push(Item::Packet(packet));
            if let Some(kbps) = measure(session, index, at, bytes) {
                inner.shared.video_kbps.store(kbps, Ordering::Relaxed);
            }
        } else if let Some(audio) = session.audio_source(index) {
            // The playing track heard again for captions, when someone listens.
            if inner.audio_wanted.load(Ordering::Relaxed) == audio.index
                && inner.shared.listener.lock().unwrap_or_else(|e| e.into_inner()).is_some()
            {
                session.listen_queue.push(Item::Packet(packet.clone()));
            }
            audio.queue.push(Item::Packet(packet));
            let kbps = measure(session, audio.index, at, bytes);
            if let Some(kbps) = kbps.filter(|_| inner.audio_wanted.load(Ordering::Relaxed) == audio.index) {
                inner.shared.audio_kbps.store(kbps, Ordering::Relaxed);
            }
            // Inactive audio streams keep only enough to switch to them.
            if session.active_audio().is_none_or(|a| a.index != audio.index) {
                audio.queue.trim(session.max_buffer + 2.0);
            }
        }
        drop(held);
        *session.last_read.lock().unwrap() = Instant::now();
        session.evaluate();
    }
    Ok(())
}

/// Counts a packet; returns the stream bitrate once at least one second is covered.
fn measure(session: &Session, index: i32, at: Option<f64>, bytes: u64) -> Option<u32> {
    let mut meters = session.meters.lock().unwrap();
    let meter = match meters.iter().position(|(i, _)| *i == index) {
        Some(at) => &mut meters[at].1,
        None => {
            meters.push((index, Meter::default()));
            &mut meters.last_mut().unwrap().1
        }
    };
    meter.add(at, bytes)
}

/// Bitrate over a window of stream time, so bursty read-ahead does not skew it.
#[derive(Default)]
pub(crate) struct Meter {
    total: u64,
    marks: std::collections::VecDeque<(f64, u64)>,
}

impl Meter {
    const SPAN: f64 = 4.0;

    /// Adds `bytes` at stream time `at`; returns kbit/s once at least one second is covered.
    pub fn add(&mut self, at: Option<f64>, bytes: u64) -> Option<u32> {
        self.total += bytes;
        let at = at?;
        // A seek or timestamp reset starts a new window.
        if self.marks.back().is_some_and(|&(last, _)| at < last - 1.0 || at > last + 10.0) {
            self.marks.clear();
        }
        self.marks.push_back((at, self.total));
        while self.marks.len() > 2 && at - self.marks[1].0 >= Self::SPAN {
            self.marks.pop_front();
        }
        let &(first, counted) = self.marks.front()?;
        let span = at - first;
        (span >= 1.0).then(|| ((self.total - counted) as f64 * 8.0 / span / 1000.0).round() as u32)
    }
}

fn seek_to(session: &Session, input: &Mutex<TeleInput>, seconds: f64) {
    let inner = session.inner;
    let target = session.info.start.unwrap_or(0.0) + seconds;
    // Held until the queues are flushed, so no pre-seek packet lands after the seek.
    let mut held = input.lock().unwrap();
    if let Err(e) = held.seek(seconds, target) {
        inner.report(format!("seek: {e:#}"));
        return;
    }
    let serial = inner.serial.fetch_add(1, Ordering::SeqCst) + 1;
    inner.clock.reset(serial);
    let queues = session.video.iter().map(|v| &v.queue).chain(session.audio.iter().map(|a| &a.queue));
    for queue in queues.chain([&session.listen_queue]) {
        queue.reset(Item::Flush { serial, target: Some(target) });
    }
    for eof in &session.input_eof {
        eof.store(false, Ordering::SeqCst);
    }
    session.eof.store(false, Ordering::SeqCst);
    session.video_done.store(false, Ordering::SeqCst);
    session.audio_done.store(false, Ordering::SeqCst);
    session.video_primed.store(false, Ordering::SeqCst);
    session.audio_primed.store(false, Ordering::SeqCst);
    inner.buffering.store(true, Ordering::SeqCst);
    if inner.state() == State::Ended {
        inner.set_state(State::Buffering);
    }
    inner.apply_running();
    drop(held);
}

#[cfg(test)]
mod meter_tests {
    use super::Meter;

    #[test]
    fn rate_follows_the_stream_time_and_starts_again_after_a_jump() {
        let mut meter = Meter::default();
        // 25 packets/s of 5000 bytes = 1000 kbit/s.
        let mut rate = None;
        for i in 0..100 {
            rate = meter.add(Some(i as f64 / 25.0), 5000);
        }
        assert_eq!(rate, Some(1000));
        assert_eq!(meter.add(Some(500.0), 5000), None);
    }
}

#[cfg(test)]
mod tests {
    use super::spelled;

    #[derive(Debug)]
    struct Labeled(std::io::Error);
    impl std::fmt::Display for Labeled {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "I/O: {}", self.0)
        }
    }
    impl std::error::Error for Labeled {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn says_each_cause_once() {
        let io = std::io::Error::other("Kick refused the stream playlist: HTTP 404");
        let e = anyhow::Error::new(Labeled(io)).context("opening the stream");
        assert_eq!(spelled(&e), "opening the stream: Kick refused the stream playlist: HTTP 404");
        let plain = anyhow::anyhow!("timed out").context("reading");
        assert_eq!(spelled(&plain), "reading: timed out");
    }
}

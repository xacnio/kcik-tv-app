//! A live stream that survives stalls and can be stopped at once.
//! The IVS reader blocks on HTTP up to 20 s, so it runs on a feeder thread behind a short queue: reads stop quickly,
//! and a stall reconnects from the live edge on a segment boundary, so the player sees one MPEG-TS stream.

use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::abr::Abr;
use crate::ivs_llhls::SegmentTiming;

/// Makes a fresh connection (called on the feeder thread, once per (re)connection).
pub type ConnectFn = Arc<dyn Fn() -> anyhow::Result<Box<dyn Read + Send>> + Send + Sync>;
/// Hears what the reader does (reconnections, stalls).
pub type NoteFn = Arc<dyn Fn(&str) + Send + Sync>;

const CHUNK: usize = 64 << 10;
/// Chunks the feeder may run ahead of the player (about a few seconds of video).
const QUEUE: usize = 48;
const STEP: Duration = Duration::from_millis(150);

#[derive(Clone)]
pub struct ReconnectOptions {
    /// No bytes for this long, once the stream has started: connect again.
    pub stall_timeout: Duration,
    /// How long the first bytes of a connection may take.
    pub connect_timeout: Duration,
    /// Failed connections in a row (no bytes in between) before reading fails.
    pub max_failures: u32,
    pub note: Option<NoteFn>,
    /// Hears a stall of a flowing stream (before connecting again).
    pub stalled: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl Default for ReconnectOptions {
    fn default() -> Self {
        Self {
            stall_timeout: Duration::from_secs(8),
            connect_timeout: Duration::from_secs(15),
            max_failures: 4,
            note: None,
            stalled: None,
        }
    }
}

/// Ends a [`ReconnectingReader`]'s reads from any thread: the next read returns end of stream.
#[derive(Clone, Default)]
pub struct StopHandle(Arc<AtomicBool>);

impl StopHandle {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

enum Chunk {
    Data(Vec<u8>),
    Failed(String),
}

pub struct ReconnectingReader {
    connect: ConnectFn,
    options: ReconnectOptions,
    stop: StopHandle,
    /// The current feeder's queue and the flag that retires it.
    queue: Receiver<Chunk>,
    retire: Arc<AtomicBool>,
    buffer: Vec<u8>,
    at: usize,
    last_data: Instant,
    /// Bytes came on the current connection.
    flowing: bool,
    failures: u32,
    reconnections: Arc<Mutex<u32>>,
    abr: Option<Arc<Mutex<Abr>>>,
}

impl ReconnectingReader {
    /// Starts connecting at once (on the feeder thread); reads wait for the first bytes.
    pub fn new(connect: ConnectFn, options: ReconnectOptions) -> Self {
        let retire = Arc::new(AtomicBool::new(false));
        let queue = spawn_feeder(connect.clone(), retire.clone());
        Self {
            connect,
            options,
            stop: StopHandle::default(),
            queue,
            retire,
            buffer: Vec::new(),
            at: 0,
            last_data: Instant::now(),
            flowing: false,
            failures: 0,
            reconnections: Arc::default(),
            abr: None,
        }
    }

    pub fn stop_handle(&self) -> StopHandle {
        self.stop.clone()
    }

    /// How many times it has connected again (shared, readable after the reader moved to the player).
    pub fn reconnections(&self) -> Arc<Mutex<u32>> {
        self.reconnections.clone()
    }

    /// The rendition's controller (Auto, else held at the chosen height): a new maximum height set on it applies
    /// from the next segment, without reconnecting.
    pub fn abr(&self) -> Option<Arc<Mutex<Abr>>> {
        self.abr.clone()
    }

    fn note(&self, text: &str) {
        if let Some(note) = &self.options.note {
            note(text);
        }
    }

    fn reconnect(&mut self, why: &str) -> io::Result<()> {
        self.failures += 1;
        if self.failures > self.options.max_failures {
            self.note(&format!(
                "live: giving up after {} failed connections ({why})",
                self.failures - 1
            ));
            return Err(io::Error::other(why.to_owned()));
        }
        self.note(&format!(
            "live: {why}; connecting again ({}/{})",
            self.failures, self.options.max_failures
        ));
        self.retire.store(true, Ordering::SeqCst);
        // A short pause grows with each failure in a row, in steps that notice a stop.
        let pause = Duration::from_millis(400 * u64::from(self.failures - 1).min(5));
        let until = Instant::now() + pause;
        while Instant::now() < until {
            if self.stop.is_stopped() {
                return Ok(());
            }
            std::thread::sleep(STEP.min(until.saturating_duration_since(Instant::now())));
        }
        self.retire = Arc::new(AtomicBool::new(false));
        self.queue = spawn_feeder(self.connect.clone(), self.retire.clone());
        self.last_data = Instant::now();
        self.flowing = false;
        *self.reconnections.lock().unwrap() += 1;
        Ok(())
    }
}

fn spawn_feeder(connect: ConnectFn, retire: Arc<AtomicBool>) -> Receiver<Chunk> {
    let (sender, receiver) = mpsc::sync_channel(QUEUE);
    let spawned = std::thread::Builder::new()
        .name("live-feed".into())
        .spawn(move || feed(connect, retire, sender));
    if let Err(error) = spawned {
        let (sender, receiver) = mpsc::sync_channel(1);
        let _ = sender.send(Chunk::Failed(format!("no feeder thread: {error}")));
        return receiver;
    }
    receiver
}

fn feed(connect: ConnectFn, retire: Arc<AtomicBool>, sender: SyncSender<Chunk>) {
    let mut stream = match connect() {
        Ok(stream) => stream,
        Err(error) => {
            let _ = sender.send(Chunk::Failed(format!("{error:#}")));
            return;
        }
    };
    loop {
        if retire.load(Ordering::SeqCst) {
            return;
        }
        let mut chunk = vec![0; CHUNK];
        match stream.read(&mut chunk) {
            Ok(0) => {
                let _ = sender.send(Chunk::Failed("the stream ended".into()));
                return;
            }
            Ok(read) => {
                chunk.truncate(read);
                if retire.load(Ordering::SeqCst) || sender.send(Chunk::Data(chunk)).is_err() {
                    return;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => {
                let _ = sender.send(Chunk::Failed(error.to_string()));
                return;
            }
        }
    }
}

impl Read for ReconnectingReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        loop {
            if self.stop.is_stopped() {
                return Ok(0);
            }
            if self.at < self.buffer.len() {
                let count = out.len().min(self.buffer.len() - self.at);
                out[..count].copy_from_slice(&self.buffer[self.at..self.at + count]);
                self.at += count;
                return Ok(count);
            }
            match self.queue.recv_timeout(STEP) {
                Ok(Chunk::Data(data)) => {
                    self.buffer = data;
                    self.at = 0;
                    self.last_data = Instant::now();
                    if !self.flowing {
                        self.flowing = true;
                        self.failures = 0;
                    }
                }
                Ok(Chunk::Failed(why)) => self.reconnect(&why)?,
                Err(RecvTimeoutError::Disconnected) => self.reconnect("the feeder stopped")?,
                Err(RecvTimeoutError::Timeout) => {
                    let limit = if self.flowing {
                        self.options.stall_timeout
                    } else {
                        self.options.connect_timeout
                    };
                    let waited = self.last_data.elapsed();
                    if waited >= limit {
                        if self.flowing {
                            if let Some(stalled) = &self.options.stalled {
                                stalled();
                            }
                        }
                        self.reconnect(&format!("no data for {:.1} s", waited.as_secs_f64()))?;
                    }
                }
            }
        }
    }
}

impl Drop for ReconnectingReader {
    fn drop(&mut self) {
        self.retire.store(true, Ordering::SeqCst);
    }
}

/// What [`open_live`] reports while it plays.
#[derive(Default, Clone)]
pub struct LiveCallbacks {
    pub log: Option<NoteFn>,
    /// The height being read now.
    pub quality_changed: Option<Arc<dyn Fn(i32) + Send + Sync>>,
    /// The heights the master playlist offers, best first.
    pub qualities_found: Option<Arc<dyn Fn(&[i32]) + Send + Sync>>,
    /// Each height the master offers with its frame rate (0 when unknown), best first.
    pub renditions_found: Option<Arc<dyn Fn(&[(i32, f32)]) + Send + Sync>>,
    /// Each segment's arrival against its broadcast time (the network part of the latency).
    pub segment_read: Option<Arc<dyn Fn(&SegmentTiming) + Send + Sync>>,
}

/// A Kick channel's LL-HLS as one MPEG-TS stream from the live edge, reconnecting on stalls; lazy until first read.
pub fn open_live(playback_url: &str, maximum_height: i32, callbacks: LiveCallbacks) -> ReconnectingReader {
    open_live_with(playback_url, maximum_height, false, callbacks)
}

/// [`open_live`] with `adaptive` (Auto): the rendition follows the connection ([`Abr`]) under `maximum_height`.
pub fn open_live_with(
    playback_url: &str,
    maximum_height: i32,
    adaptive: bool,
    callbacks: LiveCallbacks,
) -> ReconnectingReader {
    open_live_routed(playback_url, maximum_height, adaptive, false, callbacks)
}

/// [`open_live_with`], optionally through the proxy ([`crate::set_proxy`]) for a stream Kick geo-blocks.
pub fn open_live_routed(
    playback_url: &str,
    maximum_height: i32,
    adaptive: bool,
    via_proxy: bool,
    callbacks: LiveCallbacks,
) -> ReconnectingReader {
    let url = playback_url.to_owned();
    let log = callbacks.log.clone();
    let started = Instant::now();
    // Held when not adaptive, so a new maximum still moves it without reconnecting.
    let abr = Arc::new(Mutex::new(if adaptive {
        Abr::new(maximum_height)
    } else {
        Abr::fixed(maximum_height)
    }));
    let shared = Some(abr.clone());
    let abr_handle = Some(abr.clone());
    let stalled = adaptive.then_some(abr).map(|abr| {
        Arc::new(move || {
            abr.lock().unwrap().on_stall(started.elapsed().as_secs_f64());
        }) as Arc<dyn Fn() + Send + Sync>
    });
    let connect: ConnectFn = Arc::new(move || {
        let log_fn = callbacks
            .log
            .clone()
            .map(|log| Box::new(move |line: &str| log(line)) as crate::LogFn);
        let quality = callbacks
            .quality_changed
            .clone()
            .map(|f| Box::new(move |height: i32| f(height)) as crate::QualityFn);
        let found = callbacks
            .qualities_found
            .clone()
            .map(|f| Box::new(move |heights: &[i32]| f(heights)) as crate::QualitiesFn);
        let mut stream = crate::kick::open_live_stream_routed(
            &url,
            log_fn,
            maximum_height,
            quality,
            found,
            shared.clone(),
            via_proxy,
        )?;
        if let Some(segment_read) = callbacks.segment_read.clone() {
            stream.set_segment_read(Box::new(move |timing: &SegmentTiming| segment_read(timing)));
        }
        if let Some(found) = callbacks.renditions_found.clone() {
            stream.set_renditions_found(Box::new(move |rates: &[(i32, f32)]| found(rates)));
        }
        Ok(Box::new(stream) as Box<dyn Read + Send>)
    });
    let mut reader = ReconnectingReader::new(
        connect,
        ReconnectOptions {
            note: log,
            stalled,
            ..Default::default()
        },
    );
    reader.abr = abr_handle;
    reader
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    /// Gives `chunks` then blocks for `stall` (as a dead connection would) and fails.
    struct Fake {
        chunks: Vec<Vec<u8>>,
        stall: Duration,
    }

    impl Read for Fake {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.chunks.is_empty() {
                std::thread::sleep(self.stall);
                return Err(io::Error::other("timed out"));
            }
            let chunk = self.chunks.remove(0);
            out[..chunk.len()].copy_from_slice(&chunk);
            Ok(chunk.len())
        }
    }

    fn options(stall_ms: u64) -> ReconnectOptions {
        ReconnectOptions {
            stall_timeout: Duration::from_millis(stall_ms),
            connect_timeout: Duration::from_millis(stall_ms),
            max_failures: 3,
            note: None,
            stalled: None,
        }
    }

    #[test]
    fn a_stalled_connection_is_replaced() {
        let made = Arc::new(AtomicU32::new(0));
        let counter = made.clone();
        let connect: ConnectFn = Arc::new(move || {
            let n = counter.fetch_add(1, Ordering::SeqCst) as u8;
            Ok(Box::new(Fake {
                chunks: vec![vec![n; 4]],
                stall: Duration::from_secs(5),
            }) as Box<dyn Read + Send>)
        });
        let mut reader = ReconnectingReader::new(connect, options(300));
        let mut buffer = [0u8; 16];
        let started = Instant::now();
        assert_eq!(reader.read(&mut buffer).unwrap(), 4);
        assert_eq!(&buffer[..4], &[0; 4]);
        assert_eq!(reader.read(&mut buffer).unwrap(), 4);
        assert_eq!(&buffer[..4], &[1; 4]);
        assert!(started.elapsed() < Duration::from_secs(3), "the stall was waited out");
        assert_eq!(*reader.reconnections().lock().unwrap(), 1);
    }

    #[test]
    fn failing_connections_end_in_an_error() {
        let connect: ConnectFn = Arc::new(|| Err(anyhow::anyhow!("offline")));
        let mut reader = ReconnectingReader::new(connect, options(200));
        let mut buffer = [0u8; 16];
        assert!(reader.read(&mut buffer).is_err());
    }

    #[test]
    fn stopping_ends_a_waiting_read_quickly() {
        let connect: ConnectFn = Arc::new(|| {
            Ok(Box::new(Fake {
                chunks: vec![],
                stall: Duration::from_secs(30),
            }) as Box<dyn Read + Send>)
        });
        let mut reader = ReconnectingReader::new(
            connect,
            ReconnectOptions {
                stall_timeout: Duration::from_secs(60),
                connect_timeout: Duration::from_secs(60),
                ..options(0)
            },
        );
        let stop = reader.stop_handle();
        let started = Instant::now();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            stop.stop();
        });
        let mut buffer = [0u8; 16];
        assert_eq!(reader.read(&mut buffer).unwrap(), 0);
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}

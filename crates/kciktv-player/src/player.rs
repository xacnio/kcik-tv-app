//! Player: a demux thread feeding per-stream packet queues, plus video and audio decode threads.
//! Audio output drives the clock when present and video is shown or dropped against it.
//! Without audio, the first video frame anchors the clock and wall time advances it.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::clock::Clock;
use crate::demux::{self, AudioSource, VideoSource};
use crate::queue::Queue;
use crate::subtitle::{Cue, Subtitle};

/// Max video lead over audio before it is treated as a timestamp jump.
pub(crate) const LEAD_LIMIT: f64 = 10.0;
/// A queue with no packets for this long (while others get some) is not waited for.
const DEAD_AFTER: Duration = Duration::from_secs(3);
const VIDEO_BYTES: usize = 256 << 20;
const AUDIO_BYTES: usize = 16 << 20;

/// Surface the UI renders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurfaceInfo {
    /// The shared texture's NT handle on Windows; 0 elsewhere.
    pub handle: isize,
    /// Unique per surface; off Windows the id of the `kciktv_frames::Frame` holding the picture.
    pub id: u64,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Opening,
    /// Filling queues at start, after a seek, or after an underrun.
    Buffering,
    Playing,
    Paused,
    Ended,
    Error(String),
    Stopped,
}

#[derive(Clone, Debug)]
pub enum Event {
    State(State),
    Opened(MediaInfo),
    AudioTrack(Option<i32>),
    /// Subtitle due at the current clock; `None` clears it.
    Subtitle(Option<Arc<Subtitle>>),
    /// First frame after open or seek is on the surface (buffering may continue).
    FirstPicture,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AudioTrack {
    /// Stream index in the input; stable while the input is open.
    pub index: i32,
    pub language: Option<String>,
    pub title: Option<String>,
    pub codec: String,
    pub channels: u32,
    pub sample_rate: u32,
    pub default: bool,
    /// Seconds.
    pub start: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VideoTrack {
    pub index: i32,
    pub codec: String,
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<f64>,
    pub start: Option<f64>,
    /// Pixel aspect ratio (width / height); e.g. 720x576 at 64:45 is 16:9.
    pub pixel_aspect: Option<f64>,
}

impl VideoTrack {
    /// Display aspect ratio with the pixel aspect applied.
    pub fn display_aspect(&self) -> Option<f64> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        Some(self.width as f64 * self.pixel_aspect.unwrap_or(1.0) / self.height as f64)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaInfo {
    pub format: String,
    /// Seconds, if known.
    pub duration: Option<f64>,
    pub start: Option<f64>,
    pub seekable: bool,
    pub video: Option<VideoTrack>,
    pub audio: Vec<AudioTrack>,
}

impl MediaInfo {
    /// Seconds the first video timestamp is ahead of the audio's.
    pub fn sound_lead(&self, audio: Option<i32>) -> Option<f64> {
        let video = self.video.as_ref()?.start?;
        let track = self.audio.iter().find(|t| Some(t.index) == audio).or(self.audio.first())?;
        Some(video - track.start?)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioOutput {
    /// Default output device, followed when it changes.
    Default,
    /// Device by endpoint id (see [`crate::audio_devices`]).
    Device(String),
    /// Consumes audio in real time without output.
    Null,
    /// Audio is not decoded; video runs on the wall clock.
    Disabled,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub audio: AudioOutput,
    /// Initial audio stream; defaults to the input's best.
    pub audio_stream: Option<i32>,
    /// 0.0 ..= 1.5.
    pub volume: f32,
    pub muted: bool,
    /// Positive delays audio.
    pub audio_delay_ms: i64,
    /// Buffered before playing; must cover the video-ahead-of-audio lead of broadcasts.
    pub min_buffer: Duration,
    /// Max per-queue buffer; the demuxer waits while a queue is full.
    pub max_buffer: Duration,
    /// Decode video; off plays the sound only.
    pub video: bool,
    /// Playback speed, 0.5 ..= 2.0.
    pub speed: f64,
    pub effects: crate::effects::Effects,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            audio: AudioOutput::Default,
            audio_stream: None,
            volume: 1.0,
            muted: false,
            audio_delay_ms: 0,
            min_buffer: Duration::from_millis(3000),
            max_buffer: Duration::from_secs(20),
            video: true,
            speed: 1.0,
            effects: Default::default(),
        }
    }
}

/// State read by the UI.
#[derive(Default)]
pub struct Shared {
    pub surface: Mutex<Option<SurfaceInfo>>,
    /// Video frames shown.
    pub frames: AtomicU64,
    /// Video frames dropped as late.
    pub dropped: AtomicU64,
    /// Last error message.
    pub status: Mutex<String>,
    pub hardware: AtomicBool,
    pub state: Mutex<State>,
    pub info: Mutex<Option<MediaInfo>>,
    /// Sample frames played by the audio output.
    pub audio_frames: AtomicU64,
    pub audio_rate: AtomicU32,
    /// Last frame's offset to the clock in microseconds; positive is early.
    pub drift_us: AtomicI64,
    pub video_buffered_ms: AtomicU64,
    pub audio_buffered_ms: AtomicU64,
    /// Video and active audio bitrate in kbit/s; 0 until measured.
    pub video_kbps: AtomicU32,
    pub audio_kbps: AtomicU32,
    /// Optional tap receiving played audio for spectrum display.
    pub tap: Mutex<Option<Arc<crate::tap::SampleTap>>>,
    /// Hears the playing audio ahead of the speakers, for captions (listen.rs).
    pub listener: Mutex<Option<Arc<dyn crate::listen::Listener>>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    pub frames: u64,
    pub dropped: u64,
    pub audio_frames: u64,
    pub audio_rate: u32,
    pub drift_ms: f64,
    pub video_buffered: f64,
    pub audio_buffered: f64,
    pub position: Option<f64>,
    pub hardware: bool,
    pub video_kbps: u32,
    pub audio_kbps: u32,
}

pub(crate) struct Inner {
    pub shared: Arc<Shared>,
    pub stop: AtomicBool,
    pub clock: Clock,
    pub serial: AtomicU64,
    pub paused: AtomicBool,
    pub buffering: AtomicBool,
    volume: AtomicU32,
    pub muted: AtomicBool,
    pub delay_ms: AtomicI64,
    pub min_buffer_ms: AtomicU64,
    /// Audio stream to play; -1 for none.
    pub audio_wanted: AtomicI32,
    /// External subtitle cues.
    pub external: Mutex<Option<Arc<Vec<Cue>>>>,
    pub external_serial: AtomicU64,
    pub seek: Mutex<Option<f64>>,
    /// Last seek target; reported as the position until the clock is set again.
    pub seek_target: Mutex<Option<f64>>,
    pub record: Mutex<Option<crate::record::Recording>>,
    /// Playback speed as f64 bits.
    speed: AtomicU64,
    pub effects: Mutex<crate::effects::Effects>,
    /// The picture is wanted ([`Player::set_picture`]); off, the decoder is let go and video packets pass undecoded.
    pub picture: AtomicBool,
    /// The video queue counts toward buffering: off while the picture is off and until it shows again.
    pub picture_counts: AtomicBool,
    events: SyncSender<Event>,
}

impl Inner {
    pub fn volume(&self) -> f32 {
        if self.muted.load(Ordering::Relaxed) {
            0.0
        } else {
            f32::from_bits(self.volume.load(Ordering::Relaxed))
        }
    }

    pub fn speed(&self) -> f64 {
        f64::from_bits(self.speed.load(Ordering::Relaxed))
    }

    pub fn delay(&self) -> f64 {
        self.delay_ms.load(Ordering::Relaxed) as f64 / 1000.0
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn emit(&self, event: Event) {
        let _ = self.events.try_send(event);
    }

    pub fn set_state(&self, state: State) {
        let mut current = self.shared.state.lock().unwrap();
        if *current != state {
            *current = state.clone();
            drop(current);
            self.emit(Event::State(state));
        }
    }

    pub fn state(&self) -> State {
        self.shared.state.lock().unwrap().clone()
    }

    pub fn report(&self, text: String) {
        *self.shared.status.lock().unwrap() = text;
    }

    pub fn fail(&self, text: String) {
        self.report(text.clone());
        self.clock.set_running(false);
        self.set_state(State::Error(text));
    }

    /// Runs the clock unless paused or buffering, and updates the state.
    pub fn apply_running(&self) {
        if matches!(self.state(), State::Opening | State::Ended | State::Error(_) | State::Stopped) {
            return;
        }
        let paused = self.paused.load(Ordering::SeqCst);
        let buffering = self.buffering.load(Ordering::SeqCst);
        self.clock.set_running(!paused && !buffering);
        self.set_state(if paused {
            State::Paused
        } else if buffering {
            State::Buffering
        } else {
            State::Playing
        });
    }
}

/// One open input, shared by its playback threads.
pub(crate) struct Session<'a> {
    pub inner: &'a Inner,
    pub info: MediaInfo,
    pub video: Option<VideoSource>,
    pub audio: Vec<AudioSource>,
    /// The playing audio's packets again, for a listener (listen.rs).
    pub listen_queue: Queue,
    /// `None` when audio is not decoded.
    pub audio_out: Option<AudioOutput>,
    pub max_buffer: f64,
    /// All inputs reached EOF.
    pub eof: AtomicBool,
    /// Per-input EOF.
    pub input_eof: [AtomicBool; 2],
    pub inputs: usize,
    pub video_done: AtomicBool,
    pub audio_done: AtomicBool,
    /// Set once a frame is shown / audio is written after open or seek.
    pub video_primed: AtomicBool,
    pub audio_primed: AtomicBool,
    /// Set while the selected audio stream cannot be decoded.
    pub audio_broken: AtomicBool,
    /// Set when the demuxer exits; decode threads then exit too.
    pub closed: AtomicBool,
    pub last_read: Mutex<Instant>,
    /// Bitrate meters by stream index.
    pub meters: Mutex<Vec<(i32, demux::Meter)>>,
    evaluating: Mutex<()>,
}

impl<'a> Session<'a> {
    pub fn new(
        inner: &'a Inner,
        info: MediaInfo,
        video: Option<VideoSource>,
        audio: Vec<AudioSource>,
        options: &Options,
        inputs: usize,
    ) -> Self {
        let audio_out = (!audio.is_empty() && options.audio != AudioOutput::Disabled).then(|| options.audio.clone());
        inner.shared.video_kbps.store(0, Ordering::Relaxed);
        inner.shared.audio_kbps.store(0, Ordering::Relaxed);
        Self {
            inner,
            info,
            video,
            audio,
            listen_queue: Queue::new(),
            audio_out,
            max_buffer: options.max_buffer.as_secs_f64(),
            eof: AtomicBool::new(false),
            input_eof: [AtomicBool::new(false), AtomicBool::new(false)],
            inputs,
            video_done: AtomicBool::new(false),
            audio_done: AtomicBool::new(false),
            audio_broken: AtomicBool::new(false),
            video_primed: AtomicBool::new(false),
            audio_primed: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            last_read: Mutex::new(Instant::now()),
            meters: Mutex::new(Vec::new()),
            evaluating: Mutex::new(()),
        }
    }

    pub fn quit(&self) -> bool {
        self.inner.stopping() || self.closed.load(Ordering::Relaxed)
    }

    pub fn audio_source(&self, index: i32) -> Option<&AudioSource> {
        self.audio.iter().find(|a| a.index == index)
    }

    /// Active audio stream, if audio is decoded.
    pub fn active_audio(&self) -> Option<&AudioSource> {
        self.audio_out.as_ref()?;
        self.audio_source(self.inner.audio_wanted.load(Ordering::Relaxed))
    }

    /// Whether the audio output is expected to drive the clock.
    pub fn audio_drives(&self) -> bool {
        self.active_audio().is_some() && !self.audio_broken.load(Ordering::SeqCst)
    }

    /// Whether any active queue is full.
    pub fn full(&self) -> bool {
        (0..self.inputs).any(|input| self.full_of(input))
    }

    /// Whether an active queue fed by `input` is full.
    pub fn full_of(&self, input: usize) -> bool {
        let full = |queue: &crate::queue::Queue, bytes| queue.span() >= self.max_buffer || queue.bytes() >= bytes;
        (input == 0 && self.video.as_ref().is_some_and(|v| full(&v.queue, VIDEO_BYTES)))
            || self.active_audio().is_some_and(|a| a.input == input && full(&a.queue, AUDIO_BYTES))
    }

    /// Switches between buffering, playing and ended based on queue state.
    pub fn evaluate(&self) {
        let _guard = self.evaluating.lock().unwrap();
        let inner = self.inner;
        if matches!(inner.state(), State::Error(_) | State::Stopped) {
            return;
        }
        // Without a picture (and until it shows again) the sound alone plays on.
        let video = self.video.as_ref().filter(|_| inner.picture_counts.load(Ordering::SeqCst)).map(|v| &v.queue);
        let audio = self.active_audio().map(|a| &a.queue);
        let ms = |span: f64| (span * 1000.0) as u64;
        inner.shared.video_buffered_ms.store(video.map_or(0, |q| ms(q.span())), Ordering::Relaxed);
        inner.shared.audio_buffered_ms.store(audio.map_or(0, |q| ms(q.span())), Ordering::Relaxed);

        let eof = self.eof.load(Ordering::SeqCst);
        let video_done = video.is_none() || self.video_done.load(Ordering::SeqCst);
        let audio_done =
            audio.is_none() || self.audio_done.load(Ordering::SeqCst) || self.audio_broken.load(Ordering::SeqCst);
        if eof && video_done && audio_done {
            if inner.state() != State::Ended {
                inner.clock.set_running(false);
                inner.set_state(State::Ended);
            }
            return;
        }
        if inner.state() == State::Ended {
            return;
        }

        let last_read = *self.last_read.lock().unwrap();
        let alive = |q: &crate::queue::Queue| last_read.saturating_duration_since(q.last_push()) < DEAD_AFTER;
        let min = inner.min_buffer_ms.load(Ordering::Relaxed) as f64 / 1000.0;
        if inner.buffering.load(Ordering::SeqCst) {
            let audio = audio.filter(|q| alive(q) && self.audio_drives());
            let master = audio.or(video);
            // Wait for decoders to produce output so the clock does not run ahead of one still opening.
            let primed = (video_done || self.video_primed.load(Ordering::SeqCst))
                && (audio.is_none() || audio_done || self.audio_primed.load(Ordering::SeqCst));
            let ready = primed
                && (eof
                    || master.is_none_or(|q| q.span() >= min)
                    || video.is_some_and(|q| q.span() >= min + LEAD_LIMIT)
                    || self.full());
            if ready {
                inner.buffering.store(false, Ordering::SeqCst);
            }
        } else {
            // Queues of ended inputs may run dry.
            let reading = |input: usize| !self.input_eof[input].load(Ordering::SeqCst);
            let video = video.filter(|_| reading(0));
            let audio = self.active_audio().filter(|a| reading(a.input)).map(|a| &a.queue);
            let starving = !eof && [video, audio].into_iter().flatten().any(|q| alive(q) && q.is_empty());
            if starving {
                inner.buffering.store(true, Ordering::SeqCst);
            }
        }
        inner.apply_running();
    }
}

pub const MIN_SPEED: f64 = 0.5;
pub const MAX_SPEED: f64 = 2.0;

pub struct Player {
    pub shared: Arc<Shared>,
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
    events: Mutex<Option<Receiver<Event>>>,
}

impl Player {
    /// Plays a stream (e.g. live TS) from `reader`. Reads may block; the feeder must unblock them
    /// before the player is stopped.
    pub fn open_reader(reader: Box<dyn std::io::Read + Send>, options: Options) -> Self {
        Self::start(demux::Source::Reader(reader), options)
    }

    /// Plays a recording read from any point: `open(seconds)` gives its bytes (MPEG-TS or fragmented MP4) from
    /// there and its length in seconds. Seeking opens it again.
    pub fn open_recorded(
        open: impl Fn(f64) -> std::io::Result<(Box<dyn std::io::Read + Send>, f64)> + Send + Sync + 'static,
        options: Options,
    ) -> Self {
        Self::start(demux::Source::Recorded(std::sync::Arc::new(open)), options)
    }

    /// Plays a file read in place (MP4, MOV, MKV / WebM, MPEG-TS), seeking in it.
    pub fn open_file(file: impl std::io::Read + std::io::Seek + Send + 'static, options: Options) -> Self {
        Self::start(demux::Source::File(Box::new(file)), options)
    }

    fn start(source: demux::Source, options: Options) -> Self {
        let shared = Arc::new(Shared::default());
        let (sender, receiver) = std::sync::mpsc::sync_channel(256);
        let inner = Arc::new(Inner {
            shared: shared.clone(),
            stop: AtomicBool::new(false),
            clock: Clock::default(),
            serial: AtomicU64::new(0),
            paused: AtomicBool::new(false),
            buffering: AtomicBool::new(true),
            volume: AtomicU32::new(options.volume.clamp(0.0, 1.5).to_bits()),
            muted: AtomicBool::new(options.muted),
            delay_ms: AtomicI64::new(options.audio_delay_ms),
            min_buffer_ms: AtomicU64::new(options.min_buffer.as_millis() as u64),
            audio_wanted: AtomicI32::new(-1),
            external: Mutex::new(None),
            external_serial: AtomicU64::new(0),
            seek: Mutex::new(None),
            seek_target: Mutex::new(None),
            record: Mutex::new(None),
            speed: AtomicU64::new(1f64.to_bits()),
            effects: Mutex::new(options.effects),
            picture: AtomicBool::new(true),
            picture_counts: AtomicBool::new(true),
            events: sender,
        });
        let speed = options.speed.clamp(MIN_SPEED, MAX_SPEED);
        inner.speed.store(speed.to_bits(), Ordering::Relaxed);
        inner.clock.set_speed(speed);
        let thread = {
            let inner = inner.clone();
            std::thread::Builder::new().name("demux".into()).spawn(move || demux::run(&inner, source, &options)).ok()
        };
        Self { shared, inner, thread, events: Mutex::new(Some(receiver)) }
    }

    pub fn surface(&self) -> Option<SurfaceInfo> {
        *self.shared.surface.lock().unwrap()
    }

    pub fn state(&self) -> State {
        self.inner.state()
    }

    /// Event receiver; returned only once.
    pub fn events(&self) -> Option<Receiver<Event>> {
        self.events.lock().unwrap().take()
    }

    pub fn info(&self) -> Option<MediaInfo> {
        self.shared.info.lock().unwrap().clone()
    }

    pub fn audio_tracks(&self) -> Vec<AudioTrack> {
        self.info().map(|i| i.audio).unwrap_or_default()
    }

    pub fn audio_track(&self) -> Option<i32> {
        Some(self.inner.audio_wanted.load(Ordering::Relaxed)).filter(|i| *i >= 0)
    }

    pub fn set_audio_track(&self, index: i32) -> bool {
        if !self.audio_tracks().iter().any(|t| t.index == index) {
            return false;
        }
        if self.inner.audio_wanted.swap(index, Ordering::SeqCst) != index {
            self.inner.emit(Event::AudioTrack(Some(index)));
        }
        true
    }

    /// Hands the playing audio to `listener` (16 kHz mono, ahead of the speakers) for captions; `None` stops.
    /// Shows the picture or plays the sound only, without stopping: off lets the video decoder and its GPU
    /// surfaces go (the sound plays on); on brings the picture back from the next key frame
    /// ([`crate::Event::FirstPicture`] then). Only for a player opened with `Options::video`.
    pub fn set_picture(&self, on: bool) {
        if !on {
            self.inner.picture_counts.store(false, Ordering::SeqCst);
        }
        self.inner.picture.store(on, Ordering::SeqCst);
    }

    /// Whether the picture is wanted (see [`Player::set_picture`]).
    pub fn picture(&self) -> bool {
        self.inner.picture.load(Ordering::SeqCst)
    }

    pub fn set_listener(&self, listener: Option<Arc<dyn crate::listen::Listener>>) {
        *self.inner.shared.listener.lock().unwrap_or_else(|e| e.into_inner()) = listener;
    }

    /// External subtitles timed from the input start; `None` clears them.
    pub fn set_external_subtitles(&self, cues: Option<Vec<Cue>>) {
        *self.inner.external.lock().unwrap() = cues.map(Arc::new);
        self.inner.external_serial.fetch_add(1, Ordering::SeqCst);
    }

    pub fn pause(&self) {
        self.inner.paused.store(true, Ordering::SeqCst);
        self.inner.apply_running();
    }

    pub fn resume(&self) {
        self.inner.paused.store(false, Ordering::SeqCst);
        self.inner.apply_running();
    }

    pub fn is_paused(&self) -> bool {
        self.inner.paused.load(Ordering::SeqCst)
    }

    /// Seeks to `seconds` from the start; false if the input is not seekable.
    pub fn seek(&self, seconds: f64) -> bool {
        if !self.info().is_some_and(|i| i.seekable) {
            return false;
        }
        let seconds = seconds.max(0.0);
        *self.inner.seek.lock().unwrap() = Some(seconds);
        *self.inner.seek_target.lock().unwrap() = Some(seconds);
        true
    }

    /// Position in seconds from the input start.
    pub fn position(&self) -> Option<f64> {
        let start = self.info()?.start.unwrap_or(0.0);
        let target = *self.inner.seek_target.lock().unwrap();
        if self.inner.seek.lock().unwrap().is_some() {
            return target;
        }
        match self.inner.clock.get() {
            Some(now) => Some(now - self.inner.delay() - start),
            None => target,
        }
    }

    pub fn duration(&self) -> Option<f64> {
        self.info()?.duration
    }

    pub fn set_volume(&self, volume: f32) {
        self.inner.volume.store(volume.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    pub fn volume(&self) -> f32 {
        f32::from_bits(self.inner.volume.load(Ordering::Relaxed))
    }

    pub fn set_muted(&self, muted: bool) {
        self.inner.muted.store(muted, Ordering::Relaxed);
    }

    pub fn muted(&self) -> bool {
        self.inner.muted.load(Ordering::Relaxed)
    }

    /// Positive delays audio relative to video.
    pub fn set_audio_delay(&self, ms: i64) {
        self.inner.delay_ms.store(ms.clamp(-10_000, 10_000), Ordering::Relaxed);
    }

    pub fn audio_delay(&self) -> i64 {
        self.inner.delay_ms.load(Ordering::Relaxed)
    }

    /// Plays faster or slower (0.5 ..= 2.0) keeping the pitch.
    pub fn set_speed(&self, speed: f64) {
        let speed = speed.clamp(MIN_SPEED, MAX_SPEED);
        self.inner.speed.store(speed.to_bits(), Ordering::Relaxed);
        self.inner.clock.set_speed(speed);
    }

    pub fn speed(&self) -> f64 {
        self.inner.speed()
    }

    /// Equalizer and noise suppression on the sound, applied from the next decoded frame.
    pub fn set_effects(&self, effects: crate::effects::Effects) {
        *self.inner.effects.lock().unwrap_or_else(|e| e.into_inner()) = effects;
    }

    pub fn effects(&self) -> crate::effects::Effects {
        *self.inner.effects.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_min_buffer(&self, buffer: Duration) {
        self.inner.min_buffer_ms.store(buffer.as_millis() as u64, Ordering::Relaxed);
    }

    pub fn min_buffer(&self) -> Duration {
        Duration::from_millis(self.inner.min_buffer_ms.load(Ordering::Relaxed))
    }

    pub fn stats(&self) -> Stats {
        let shared = &self.shared;
        Stats {
            frames: shared.frames.load(Ordering::Relaxed),
            dropped: shared.dropped.load(Ordering::Relaxed),
            audio_frames: shared.audio_frames.load(Ordering::Relaxed),
            audio_rate: shared.audio_rate.load(Ordering::Relaxed),
            drift_ms: shared.drift_us.load(Ordering::Relaxed) as f64 / 1000.0,
            video_buffered: shared.video_buffered_ms.load(Ordering::Relaxed) as f64 / 1000.0,
            audio_buffered: shared.audio_buffered_ms.load(Ordering::Relaxed) as f64 / 1000.0,
            position: self.position(),
            hardware: shared.hardware.load(Ordering::Relaxed),
            video_kbps: shared.video_kbps.load(Ordering::Relaxed),
            audio_kbps: shared.audio_kbps.load(Ordering::Relaxed),
        }
    }

    /// Handle for starting recordings from another thread.
    pub fn recorder(&self) -> Recorder {
        Recorder(self.inner.clone())
    }

    /// Stops playback and waits for the threads.
    pub fn stop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
            self.inner.set_state(State::Stopped);
        }
    }
}

/// Thread-safe handle that starts recordings of the player's input.
#[derive(Clone)]
pub struct Recorder(Arc<Inner>);

impl Recorder {
    /// Records to `base` plus the container extension from the next key frame; stops any previous recording.
    pub fn start(&self, base: &std::path::Path) -> crate::record::Recording {
        let recording = crate::record::Recording::wanted(base);
        if let Some(old) = self.0.record.lock().unwrap().replace(recording.clone()) {
            old.stop();
        }
        recording
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

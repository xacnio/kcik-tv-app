//! Speech-recognition helper: mono 16 kHz audio in, timed caption words out (see the library docs).
//! Silero VAD keeps silence and music away from Whisper (where it hallucinates); unfinished speech is re-read
//! every few hundred ms. A streaming model (Turkish: seda) gives instant words that Whisper's readings replace.

use std::io::{self, BufWriter, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kciktv_captions::{Config, Instant as InstantModel, RATE, Reply, Word as Said, kind, parse_audio, read_frame};
use whisper_rs::{
    FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters, WhisperState, WhisperVadContext,
    WhisperVadContextParams, WhisperVadParams,
};

const SR: f64 = RATE as f64;
/// New audio between two looks for finished speech (on the GPU, then on the CPU).
const STEP_GPU: f64 = 0.25;
const STEP_CPU: f64 = 0.5;
/// Silence after speech that counts as the speaker pausing.
const PAUSE: f64 = 0.5;
/// New speech between two looks at a line still being spoken (GPU only: it reads one in ~0.1 s).
const PARTIAL_EVERY: f64 = 0.3;
/// The same while the streaming model writes the words as they are said (Whisper's look can wait more).
const PARTIAL_EVERY_INSTANT: f64 = 0.8;
/// A look at an unfinished line waits this many times the last one's duration, leaving the GPU mostly free.
const PARTIAL_REST: f64 = 1.5;
/// A word ending this close to the end of what was heard may be cut off: left for the next reading.
const CUT_OFF: f64 = 0.15;
/// The VAD splits longer speech, so a line never waits for more than this.
const MAX_SPEECH: f32 = 7.5;
/// Longest stretch of speech that waits for a pause.
const MAX_STRETCH: f64 = 8.0;
/// Longest stretch handed to Whisper at once (it reads 30 s windows).
const MAX_WINDOW: f64 = 28.0;
/// Speech-free audio kept around (the start of a word may sit right before the VAD's cut).
const KEEP_SILENCE: f64 = 0.5;
/// Falling this far behind drops audio down to [`CATCH_UP`] (a backlog is otherwise worked through at once).
const BEHIND: f64 = 90.0;
const CATCH_UP: f64 = 30.0;
/// Timestamp jumps up to this are filled with silence (lost packet, segment seam); larger or backward ones restart.
const GAP: f64 = 2.0;

enum Msg {
    Configure(Config),
    Audio(f64, Vec<f32>),
    Language(String),
    Hint(Option<String>),
    Reset,
}

/// Makes CUDA waits sleep instead of spinning a CPU core; must run before any CUDA context exists.
#[cfg(feature = "cuda")]
fn gpu_waits_sleep() {
    unsafe extern "C" {
        fn cudaSetDeviceFlags(flags: u32) -> i32;
    }
    const BLOCKING_SYNC: u32 = 0x04;
    // SAFETY: a plain runtime call with no pointers; before any context it only records the flag.
    unsafe {
        cudaSetDeviceFlags(BLOCKING_SYNC);
    }
}

#[cfg(not(feature = "cuda"))]
fn gpu_waits_sleep() {}

fn main() {
    gpu_waits_sleep();
    whisper_rs::install_logging_hooks();
    let (tx, rx) = mpsc::channel();
    // Bumped on every reset, so a transcription running when the user seeks is thrown away.
    let epoch = Arc::new(AtomicU64::new(0));
    let reader_epoch = epoch.clone();
    // The streaming model's ear: audio goes to it straight from here (Whisper's thread is often busy).
    let instant = Instant::default();
    let reader_instant = instant.clone();
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        while let Ok(Some((k, payload))) = read_frame(&mut input) {
            let msg = match k {
                kind::CONFIGURE => match serde_json::from_slice(&payload) {
                    Ok(cfg) => Msg::Configure(cfg),
                    Err(_) => continue,
                },
                kind::AUDIO => match parse_audio(&payload) {
                    Some((start, samples)) => {
                        reader_instant.hear(start, &samples);
                        Msg::Audio(start, samples)
                    }
                    None => continue,
                },
                kind::LANGUAGE => match serde_json::from_slice(&payload) {
                    Ok(code) => Msg::Language(code),
                    Err(_) => continue,
                },
                kind::HINT => match serde_json::from_slice(&payload) {
                    Ok(hint) => Msg::Hint(hint),
                    Err(_) => continue,
                },
                kind::RESET => {
                    reader_epoch.fetch_add(1, Ordering::SeqCst);
                    reader_instant.reset();
                    Msg::Reset
                }
                kind::QUIT => break,
                _ => continue,
            };
            if tx.send(msg).is_err() {
                break;
            }
        }
        // Dropping `tx` ends the worker.
    });
    let out = Out(Arc::new(Mutex::new(BufWriter::new(io::stdout()))));
    let cfg = loop {
        match rx.recv() {
            Ok(Msg::Configure(cfg)) => break cfg,
            Ok(_) => continue,
            Err(_) => return,
        }
    };
    if cfg.alone
        && let Some(model) = &cfg.instant
    {
        instant.start(model, out.clone(), true);
        instant.follow(&cfg.language);
        out.send(&Reply::Ready {
            gpu: false,
            system: "streaming model alone".into(),
        });
        // The reader feeds the model; this only follows the language until the app quits.
        while let Ok(msg) = rx.recv() {
            if let Msg::Language(code) = msg
                && code != "auto"
            {
                instant.follow(&code);
            }
        }
        return;
    }
    if let Some(model) = &cfg.instant {
        instant.start(model, out.clone(), false);
    }
    let mut engine = match Engine::load(&cfg, epoch, instant) {
        Ok(engine) => engine,
        Err(message) => {
            out.send(&Reply::Error { message });
            return;
        }
    };
    out.send(&Reply::Ready {
        gpu: engine.gpu,
        system: whisper_rs::print_system_info().trim().to_owned(),
    });
    engine.run(&rx, &out);
}

/// Replies on stdout, from Whisper's thread and the streaming model's.
#[derive(Clone)]
struct Out(Arc<Mutex<BufWriter<io::Stdout>>>);

impl Out {
    fn send(&self, reply: &Reply) {
        if let Ok(line) = serde_json::to_string(reply) {
            let mut out = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let _ = writeln!(out, "{line}");
            let _ = out.flush();
        }
    }
}

enum Heard {
    Audio(f64, Vec<f32>),
    /// The spoken language changed (a multilingual model is told).
    Language(String),
    Reset,
}

/// The streaming model falling this far behind skips ahead (a slow processor): late guesses are no use.
const INSTANT_BEHIND: f64 = 3.0;

/// The streaming model, when the configuration has one: it hears the audio while the spoken language is its own.
#[derive(Clone, Default)]
struct Instant {
    ear: Arc<Mutex<Option<mpsc::Sender<Heard>>>>,
    /// The spoken language is one of the model's (set by Whisper's thread, which detects it).
    on: Arc<AtomicBool>,
    languages: Arc<Mutex<Vec<String>>>,
    /// The language last told to the model.
    told: Arc<Mutex<String>>,
}

impl Instant {
    /// `finals`: the model alone, its pauses finish lines.
    fn start(&self, model: &InstantModel, out: Out, finals: bool) {
        let (tx, rx) = mpsc::channel();
        *self.languages.lock().unwrap_or_else(|e| e.into_inner()) = model.languages.clone();
        let model = model.clone();
        let started = std::thread::Builder::new()
            .name("instant".into())
            .spawn(move || listen_instant(&model, &rx, &out, finals));
        if started.is_ok() {
            *self.ear.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
        }
    }

    fn hear(&self, start: f64, samples: &[f32]) {
        if !self.on.load(Ordering::Relaxed) {
            return;
        }
        if let Some(ear) = self.ear.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ear.send(Heard::Audio(start, samples.to_vec()));
        }
    }

    fn reset(&self) {
        if let Some(ear) = self.ear.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = ear.send(Heard::Reset);
        }
    }

    /// Hears while `language` is one of the model's.
    fn follow(&self, language: &str) {
        let on = self
            .languages
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .any(|l| l == language);
        if self.on.swap(on, Ordering::SeqCst) && !on {
            self.reset();
        }
        let mut told = self.told.lock().unwrap_or_else(|e| e.into_inner());
        if on && *told != language {
            language.clone_into(&mut told);
            if let Some(ear) = self.ear.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                let _ = ear.send(Heard::Language(language.to_owned()));
            }
        }
    }
}

/// Runs the streaming model, sending the words since its last pause on each change (`finals`: pauses end lines).
fn listen_instant(model: &InstantModel, rx: &Receiver<Heard>, out: &Out, finals: bool) {
    use sherpa_onnx::{OnlineRecognizer, OnlineRecognizerConfig};
    let file = |name: &str| Some(model.dir.join(name).to_string_lossy().into_owned());
    let mut cfg = OnlineRecognizerConfig::default();
    cfg.model_config.transducer.encoder = file(&model.encoder);
    cfg.model_config.transducer.decoder = file(&model.decoder);
    cfg.model_config.transducer.joiner = file(&model.joiner);
    cfg.model_config.tokens = file(&model.tokens);
    cfg.model_config.num_threads = 1;
    cfg.decoding_method = Some("greedy_search".into());
    cfg.enable_endpoint = true;
    if finals {
        // Its pauses finish the lines (and translation waits for them): a short breath ends one, and a long run
        // of talk is cut rather than waited on.
        cfg.rule2_min_trailing_silence = 0.6;
        cfg.rule3_min_utterance_length = 10.0;
    }
    let Some(recognizer) = OnlineRecognizer::create(&cfg) else {
        debug(format_args!("instant model failed to load"));
        return;
    };
    let mut language = String::new();
    let open = |language: &str| {
        let stream = recognizer.create_stream();
        if model.multilingual && !language.is_empty() {
            stream.set_option("language", language);
        }
        stream
    };
    let mut stream = open(&language);
    // Media time of the stream's first sample, and samples heard since.
    let mut origin: Option<f64> = None;
    let mut fed = 0usize;
    let mut last = String::new();
    while let Ok(first) = rx.recv() {
        // Everything that queued up while the model ran, at once.
        let mut batch = vec![first];
        batch.extend(rx.try_iter());
        let queued: usize = batch
            .iter()
            .map(|h| match h {
                Heard::Audio(_, s) => s.len(),
                _ => 0,
            })
            .sum();
        let mut skip = (queued as f64 / SR > INSTANT_BEHIND).then(|| queued - SR as usize);
        for heard in batch {
            let (start, samples) = match heard {
                Heard::Reset => {
                    origin = None;
                    continue;
                }
                Heard::Language(code) => {
                    language = code;
                    origin = None;
                    continue;
                }
                Heard::Audio(start, samples) => (start, samples),
            };
            if let Some(left) = skip.as_mut() {
                // Behind: only the last second is heard, from a fresh start.
                if *left >= samples.len() {
                    *left -= samples.len();
                    continue;
                }
                skip = None;
                origin = None;
            }
            let end = origin.map(|o| o + fed as f64 / SR);
            match end {
                Some(end) if start - end > 0.02 && start - end <= GAP => {
                    let gap = vec![0.0; ((start - end) * SR) as usize];
                    stream.accept_waveform(RATE as i32, &gap);
                    fed += gap.len();
                }
                Some(end) if (start - end).abs() <= 0.02 => {}
                _ => {
                    stream = open(&language);
                    origin = Some(start);
                    fed = 0;
                    last.clear();
                }
            }
            stream.accept_waveform(RATE as i32, &samples);
            fed += samples.len();
        }
        let Some(origin) = origin else { continue };
        while recognizer.is_ready(&stream) {
            recognizer.decode(&stream);
        }
        let Some(result) = recognizer.get_result(&stream) else {
            continue;
        };
        let heard_to = origin + fed as f64 / SR;
        if result.text != last {
            last.clone_from(&result.text);
            let from = origin + f64::from(result.start_time.unwrap_or(0.0));
            let words = instant_words(
                &result.tokens,
                result.timestamps.as_deref().unwrap_or(&[]),
                from,
                heard_to,
            );
            out.send(&Reply::Words {
                from,
                to: heard_to,
                words,
                done: false,
                instant: true,
            });
        }
        if recognizer.is_endpoint(&stream) {
            if finals && !result.text.trim().is_empty() {
                let from = origin + f64::from(result.start_time.unwrap_or(0.0));
                let mut words = instant_words(
                    &result.tokens,
                    result.timestamps.as_deref().unwrap_or(&[]),
                    from,
                    heard_to,
                );
                if let Some(first) = words.first_mut() {
                    first.text = capitalized(&first.text);
                }
                out.send(&Reply::Words {
                    from,
                    to: heard_to,
                    words,
                    done: true,
                    instant: false,
                });
            }
            recognizer.reset(&stream);
            last.clear();
        }
    }
}

/// `word` with a capital first letter (a finished line starts like a sentence).
fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// Words from a streaming model's tokens (a token starting with a space starts a word), timed from `from`.
fn instant_words(tokens: &[String], times: &[f32], from: f64, to: f64) -> Vec<Said> {
    let mut words: Vec<Said> = Vec::new();
    let mut fresh = true;
    for (i, token) in tokens.iter().enumerate() {
        let at = from + f64::from(times.get(i).copied().unwrap_or(0.0));
        if token.starts_with(' ') {
            fresh = true;
        }
        let piece = token.trim();
        if piece.is_empty() {
            continue;
        }
        match words.last_mut() {
            Some(word) if !fresh => word.text.push_str(piece),
            _ => {
                if let Some(word) = words.last_mut() {
                    word.end = word.end.max(at.min(word.start + 1.0));
                }
                words.push(Said {
                    start: at.min(to),
                    end: at.min(to),
                    text: piece.to_owned(),
                });
            }
        }
        fresh = false;
    }
    if let Some(word) = words.last_mut() {
        word.end = to.min(word.start + 1.0).max(word.start);
    }
    words
}

struct Engine {
    ctx: WhisperContext,
    state: WhisperState,
    vad: Option<WhisperVadContext>,
    gpu: bool,
    threads: i32,
    epoch: Arc<AtomicU64>,
    /// Pending audio and the media time of its first sample.
    buf: Vec<f32>,
    buf_start: f64,
    fresh: usize,
    /// Chosen in settings ("auto" or a code).
    want_lang: String,
    /// The language Kick lists for the stream, if any: where detection starts from.
    hint: Option<String>,
    /// Detection evidence per Whisper language id, decaying: each finished line adds its probabilities.
    scores: Vec<f32>,
    /// The language the evidence points to (when detecting).
    heard: Option<String>,
    /// The language last told to the app.
    reported: Option<String>,
    last_text: String,
    last_end: f64,
    /// Pending audio (samples) when the line still being spoken was last read.
    partial_at: usize,
    /// How long the last look at a line still being spoken took.
    partial_cost: f64,
    instant: Instant,
}

impl Engine {
    fn load(cfg: &Config, epoch: Arc<AtomicU64>, instant: Instant) -> Result<Self, String> {
        let path = cfg.model.to_str().ok_or("model path is not UTF-8")?;
        let gpu = cfg.gpu && cfg!(any(feature = "cuda", feature = "vulkan"));
        let mut params = WhisperContextParameters::default();
        params.use_gpu(gpu);
        params.flash_attn(gpu);
        let ctx = WhisperContext::new_with_params(path, params).map_err(|e| format!("model: {e}"))?;
        let state = ctx.create_state().map_err(|e| format!("state: {e}"))?;
        let threads = cfg.threads.clamp(1, 16) as i32;
        let vad = match cfg.vad.as_ref().and_then(|p| p.to_str()) {
            Some(p) => {
                let mut vp = WhisperVadContextParams::new();
                vp.set_n_threads(threads.min(4));
                vp.set_use_gpu(false);
                WhisperVadContext::new(p, vp).ok()
            }
            None => None,
        };
        let engine = Self {
            ctx,
            state,
            vad,
            gpu,
            threads,
            epoch,
            buf: Vec::new(),
            buf_start: 0.0,
            fresh: 0,
            want_lang: cfg.language.clone(),
            hint: None,
            scores: Vec::new(),
            heard: None,
            reported: None,
            last_text: String::new(),
            last_end: f64::NEG_INFINITY,
            partial_at: 0,
            partial_cost: 0.0,
            instant,
        };
        engine.instant.follow(engine.language());
        Ok(engine)
    }

    fn run(&mut self, rx: &Receiver<Msg>, out: &Out) {
        loop {
            let msg = match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            if let Some(msg) = msg {
                self.take(msg);
                // Everything that queued up while Whisper ran.
                while let Ok(msg) = rx.try_recv() {
                    self.take(msg);
                }
            }
            let step = if self.gpu { STEP_GPU } else { STEP_CPU };
            if self.fresh as f64 >= step * SR {
                self.fresh = 0;
                // Every finished line in the buffer, not one per step: a backlog (a burst read ahead, or the
                // model's first load) is worked through at once.
                while self.step(out) {}
            }
        }
    }

    fn take(&mut self, msg: Msg) {
        match msg {
            Msg::Audio(start, samples) => {
                let end = self.buf_start + self.buf.len() as f64 / SR;
                let jump = start - end;
                if !self.buf.is_empty() && jump > 0.02 && jump <= GAP {
                    self.buf.resize(self.buf.len() + (jump * SR) as usize, 0.0);
                } else if self.buf.is_empty() || jump > GAP || jump < -0.25 {
                    self.buf.clear();
                    self.buf_start = start;
                    self.fresh = 0;
                }
                self.fresh += samples.len();
                self.buf.extend_from_slice(&samples);
            }
            Msg::Language(code) => {
                self.want_lang = code;
                self.restart_detection();
            }
            Msg::Hint(hint) => {
                self.hint = hint.filter(|h| whisper_rs::get_lang_id(h).is_some());
                self.restart_detection();
            }
            Msg::Reset => {
                self.buf.clear();
                self.fresh = 0;
                self.partial_at = 0;
                self.last_text.clear();
                self.last_end = f64::NEG_INFINITY;
            }
            Msg::Configure(_) => {}
        }
    }

    fn duration(&self) -> f64 {
        self.buf.len() as f64 / SR
    }

    /// Drops the first `secs` of pending audio.
    fn drop_front(&mut self, secs: f64) {
        let n = ((secs * SR) as usize).min(self.buf.len());
        self.buf.drain(..n);
        self.buf_start += n as f64 / SR;
        self.partial_at = self.partial_at.saturating_sub(n);
    }

    /// Reads the next finished line, or the one still being spoken; true when a finished one was read.
    fn step(&mut self, out: &Out) -> bool {
        let total = self.duration();
        if total > BEHIND {
            out.send(&Reply::Busy {
                behind: total - CATCH_UP,
            });
            self.drop_front(total - CATCH_UP);
        }
        let total = self.duration();
        if total < 1.0 {
            return false;
        }
        let (from, to, finished) = match self.next_window(total) {
            Window::Finished(from, to) => (from.max(0.0), to.min(total), true),
            Window::Speaking(from) => {
                let grown = (self.buf.len() - self.partial_at.min(self.buf.len())) as f64 / SR;
                let every = if self.instant.on.load(Ordering::SeqCst) {
                    PARTIAL_EVERY_INSTANT
                } else {
                    PARTIAL_EVERY
                };
                if !self.gpu || grown < every.max(self.partial_cost * PARTIAL_REST) || total - from < 1.0 {
                    return false;
                }
                (from.max(0.0), total, false)
            }
            Window::Silent => return false,
        };
        let a = (from * SR) as usize;
        let b = ((to * SR) as usize).min(self.buf.len());
        let mut window = self.buf[a..b].to_vec();
        // Whisper does poorly on very short input: pad it with silence to a second.
        if window.len() < RATE as usize {
            window.resize(RATE as usize, 0.0);
        }
        let offset = self.buf_start + from;
        let until = self.buf_start + to;
        let epoch = self.epoch.load(Ordering::SeqCst);
        let began = std::time::Instant::now();
        let heard = self.transcribe(&window, offset, epoch, !finished);
        if !finished {
            self.partial_cost = began.elapsed().as_secs_f64();
        }
        if self.epoch.load(Ordering::SeqCst) != epoch {
            // Seeked away while this ran; the queued reset clears the buffer.
            return false;
        }
        if !finished {
            self.partial_at = self.buf.len();
            if let Some((_, mut words)) = heard {
                // The last word may be cut off: the next reading has it whole (the streaming model's guess at it
                // stays until then).
                if words.last().is_some_and(|w| w.end > until - CUT_OFF) {
                    words.pop();
                }
                out.send(&Reply::Words {
                    from: offset,
                    to: words.last().map_or(offset, |w| w.end),
                    words,
                    done: false,
                    instant: false,
                });
            }
            return false;
        }
        if let Some((code, words)) = heard {
            if code.is_some() && code != self.reported {
                self.reported = code.clone();
                out.send(&Reply::Language {
                    code: code.unwrap_or_default(),
                });
            }
            out.send(&Reply::Words {
                from: offset,
                to: until,
                words,
                done: true,
                instant: false,
            });
        }
        self.drop_front(to);
        self.partial_at = 0;
        true
    }

    /// Where the next finished stretch of speech lies in the buffer, in seconds from its start.
    fn next_window(&mut self, total: f64) -> Window {
        let Some(vad) = self.vad.as_mut() else {
            // No VAD: fixed windows.
            return if total >= 8.0 {
                Window::Finished(0.0, total)
            } else {
                Window::Silent
            };
        };
        let mut params = WhisperVadParams::new();
        // Lower than Silero's default: streams talk over music and game sound.
        params.set_threshold(0.38);
        params.set_min_speech_duration(250);
        params.set_min_silence_duration(300);
        params.set_max_speech_duration(MAX_SPEECH);
        params.set_speech_pad(120);
        let segments = match vad.segments_from_samples(params, &self.buf) {
            Ok(s) => s,
            Err(e) => {
                debug(format_args!("vad failed: {e}"));
                return Window::Silent;
            }
        };
        let n = segments.num_segments();
        let spans: Vec<(f64, f64)> = (0..n)
            .filter_map(|i| segments.get_segment(i))
            .map(|s| (s.start as f64 / 100.0, s.end as f64 / 100.0))
            .collect();
        debug(format_args!("{total:.1}s pending, speech {spans:?}"));
        let Some(&(first, _)) = spans.first() else {
            if total > 3.0 {
                self.drop_front(total - KEEP_SILENCE);
            }
            return Window::Silent;
        };
        // Speech with shorter gaps than a pause is one stretch, at most MAX_STRETCH long so a line never waits
        // for a speaker who doesn't stop.
        let mut stretches: Vec<(f64, f64)> = Vec::new();
        for &(s, e) in &spans {
            match stretches.last_mut() {
                Some(last) if s - last.1 < PAUSE && e - last.0 <= MAX_STRETCH => last.1 = e,
                _ => stretches.push((s, e)),
            }
        }
        // The last stretch may still be going on.
        let last_end = stretches.last().map_or(0.0, |s| s.1);
        let finished = if total - last_end >= PAUSE {
            stretches.len()
        } else {
            stretches.len() - 1
        };
        if finished == 0 {
            if total - first > MAX_WINDOW {
                return Window::Finished(first - 0.1, total);
            }
            return Window::Speaking(first - 0.1);
        }
        // Every finished stretch that fits goes to Whisper at once.
        let mut end = stretches[0].1;
        for s in &stretches[1..finished] {
            if s.1 - first > MAX_WINDOW {
                break;
            }
            end = s.1;
        }
        Window::Finished(first - 0.1, end + 0.15)
    }

    fn language(&self) -> &str {
        if self.want_lang != "auto" {
            return &self.want_lang;
        }
        self.heard.as_deref().or(self.hint.as_deref()).unwrap_or("auto")
    }

    /// Detection starts over, from the stream's listed language when there is one.
    fn restart_detection(&mut self) {
        self.scores = vec![0.0; whisper_rs::get_lang_max_id() as usize + 1];
        self.heard = self.hint.clone();
        if let Some(id) = self.hint.as_deref().and_then(whisper_rs::get_lang_id) {
            // Worth about two clear lines: speech in another language still wins after a few.
            self.scores[id as usize] = 1.6;
        }
        self.instant.follow(self.language());
    }

    /// Adds the language probabilities of `samples` to the evidence; never settles, so a wrong first guess recovers.
    fn detect(&mut self, samples: &[f32]) {
        if samples.len() < (1.5 * SR) as usize {
            return;
        }
        let threads = self.threads as usize;
        if self.state.pcm_to_mel(samples, threads).is_err() {
            return;
        }
        let Ok((_, probs)) = self.state.lang_detect(0, threads) else {
            return;
        };
        if self.scores.len() != probs.len() {
            self.scores = vec![0.0; probs.len()];
        }
        for (score, p) in self.scores.iter_mut().zip(&probs) {
            *score = *score * 0.7 + p;
        }
        let Some((best, _)) = self.scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)) else {
            return;
        };
        let current = self
            .heard
            .as_deref()
            .and_then(whisper_rs::get_lang_id)
            .map(|id| id as usize);
        // Another language takes over only when clearly ahead.
        let switch = match current {
            Some(cur) => cur != best && self.scores[best] > self.scores[cur] * 1.25,
            None => true,
        };
        if switch {
            self.heard = whisper_rs::get_lang_str(best as i32).map(str::to_owned);
            self.instant.follow(self.language());
        }
        debug(format_args!(
            "language: {:?} (scores best {:.2})",
            self.heard, self.scores[best]
        ));
    }

    /// The words in `samples` with media times, and the language they are in.
    fn transcribe(
        &mut self,
        samples: &[f32],
        offset: f64,
        epoch: u64,
        partial: bool,
    ) -> Option<(Option<String>, Vec<Said>)> {
        // A line still being spoken is read again soon: the quick search does.
        let strategy = if self.gpu && !partial {
            SamplingStrategy::BeamSearch {
                beam_size: 5,
                patience: -1.0,
            }
        } else {
            SamplingStrategy::Greedy { best_of: 2 }
        };
        if self.want_lang == "auto" && !partial {
            self.detect(samples);
        }
        let lang = self.language().to_owned();
        // The prompt sets the style: the last line keeps the context, and a written sentence in the language
        // keeps punctuation and capitals (large-v3-turbo leaves both out without one).
        let prompt = match (seed(&lang), tail(&self.last_text, 120)) {
            (Some(seed), last) if last.is_empty() => seed.to_owned(),
            (Some(seed), last) => format!("{seed} {last}"),
            (None, last) => last,
        };
        let mut params = FullParams::new(strategy);
        params.set_n_threads(self.threads);
        params.set_language(Some(&lang));
        params.set_translate(false);
        params.set_no_context(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_token_timestamps(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_no_speech_thold(0.8);
        params.set_temperature(0.0);
        params.set_temperature_inc(0.2);
        if !prompt.is_empty() {
            params.set_initial_prompt(&prompt);
        }
        // whisper-rs's own `set_abort_callback_safe` hands whisper.cpp a pointer of the wrong type, so this
        // uses the raw callback with a watch that outlives `full`.
        let watch = Watch {
            epoch: self.epoch.clone(),
            at: epoch,
        };
        // SAFETY: `watch` lives on this stack frame until `full` returns, and `aborted` only reads it.
        unsafe {
            params.set_abort_callback(Some(aborted));
            params.set_abort_callback_user_data(&watch as *const Watch as *mut std::ffi::c_void);
        }
        let began = std::time::Instant::now();
        let result = self.state.full(params, samples);
        debug(format_args!(
            "whisper: {:.1}s of audio in {:.2}s",
            samples.len() as f64 / SR,
            began.elapsed().as_secs_f64()
        ));
        if let Err(e) = result {
            debug(format_args!("whisper failed: {e}"));
            return None;
        }

        let code = if lang == "auto" {
            whisper_rs::get_lang_str(self.state.full_lang_id_from_state()).map(str::to_owned)
        } else {
            Some(lang)
        };

        // Whisper's own segments split mid-sentence: lines (to judge as a whole) are built from its timed words.
        let eot = self.ctx.token_eot();
        let mut words: Vec<Word> = Vec::new();
        for seg in self.state.as_iter() {
            if seg.no_speech_probability() > 0.92 {
                continue;
            }
            let mut bytes: Vec<u8> = Vec::new();
            let (mut t0, mut t1) = (0, 0);
            let mut flush = |bytes: &mut Vec<u8>, t0: i64, t1: i64| {
                let text = String::from_utf8_lossy(bytes).trim().to_owned();
                if !text.is_empty() {
                    words.push(Word {
                        text,
                        start: offset + t0 as f64 / 100.0,
                        end: offset + t1 as f64 / 100.0,
                        last: false,
                    });
                }
                bytes.clear();
            };
            for i in 0..seg.n_tokens() {
                let Some(token) = seg.get_token(i) else { continue };
                let data = token.token_data();
                if data.id >= eot {
                    continue;
                }
                let Ok(piece) = token.to_bytes() else { continue };
                // A token starting with a space starts a word (pieces of one character can span tokens).
                if piece.first() == Some(&b' ') && !bytes.is_empty() {
                    flush(&mut bytes, t0, t1);
                }
                if bytes.is_empty() {
                    t0 = data.t0;
                }
                t1 = data.t1.max(t0);
                bytes.extend_from_slice(piece);
            }
            flush(&mut bytes, t0, t1);
            // Whisper ends a segment where a sentence ends, even when it leaves the full stop out.
            if let Some(word) = words.last_mut() {
                word.last = true;
            }
        }
        let window_end = offset + samples.len() as f64 / SR;
        let mut heard = Vec::new();
        for line in lines(&words) {
            let Some(line) = clean_words(line) else { continue };
            let text = line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let (start, end) = (line[0].start, line[line.len() - 1].end);
            if !partial {
                // Whisper sometimes reads the last line of the prompt again.
                if text == self.last_text && start - self.last_end < 4.0 {
                    continue;
                }
                self.last_text = text;
                self.last_end = end;
            }
            heard.extend(line.into_iter().map(|w| Said {
                start: w.start.clamp(offset, window_end),
                end: w.end.clamp(offset, window_end),
                text: w.text,
            }));
        }
        Some((code, heard))
    }
}

/// What the buffer holds next.
enum Window {
    /// A finished stretch of speech, from and to (seconds into the buffer).
    Finished(f64, f64),
    /// Speech that is still going on, from.
    Speaking(f64),
    Silent,
}

#[derive(Clone)]
struct Word {
    text: String,
    start: f64,
    end: f64,
    /// Ends one of Whisper's segments.
    last: bool,
}

/// Two rows of about 42 characters, the usual subtitle limit.
const LINE_MAX: usize = 84;

/// Groups words into caption lines: ends at a sentence, a comma once long, a speech break, or the length limit.
fn lines(words: &[Word]) -> Vec<Vec<Word>> {
    let mut out = Vec::new();
    let mut line: Vec<&Word> = Vec::new();
    let text = |line: &[&Word]| line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    let mut flush = |line: &mut Vec<&Word>| {
        if !line.is_empty() {
            out.push(line.drain(..).cloned().collect());
        }
    };
    for word in words {
        let len = text(&line).chars().count();
        let gap = line.last().is_some_and(|last| word.start - last.end > 1.0);
        if !line.is_empty() && (gap || len + 1 + word.text.chars().count() > LINE_MAX) {
            flush(&mut line);
        }
        line.push(word);
        let len = text(&line).chars().count();
        let end = word.text.trim_end_matches(['"', '\'', ')', '»', '”']);
        let sentence = end.ends_with(['.', '?', '!', '…', '。', '？', '！']);
        let clause = end.ends_with([',', ';', ':', '،', '、']);
        if ((sentence || word.last) && len >= 16) || (clause && len >= 48) {
            flush(&mut line);
        }
    }
    flush(&mut line);
    out
}

/// What the abort callback compares: the reset count when a transcription started.
struct Watch {
    epoch: Arc<AtomicU64>,
    at: u64,
}

unsafe extern "C" fn aborted(data: *mut std::ffi::c_void) -> bool {
    // SAFETY: `data` is the `Watch` set in `transcribe`, alive for the whole `full` call.
    let watch = unsafe { &*(data as *const Watch) };
    watch.epoch.load(Ordering::SeqCst) != watch.at
}

/// Diagnostics on stderr, when `KCIKTV_CAPTIONS_DEBUG` is set.
fn debug(args: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("KCIKTV_CAPTIONS_DEBUG").is_some()) {
        eprintln!("captions: {args}");
    }
}

/// A short, punctuated sentence in `lang`, to prompt the style of written captions with.
fn seed(lang: &str) -> Option<&'static str> {
    Some(match lang {
        "en" => "Hello, everyone. Welcome back to the stream!",
        "tr" => "Merhaba arkadaşlar, yayına hoş geldiniz. Bugün neler yapıyoruz?",
        "de" => "Hallo zusammen, willkommen zurück im Stream!",
        "es" => "Hola a todos, ¡bienvenidos de nuevo al directo!",
        "pt" => "Olá, pessoal! Bem-vindos de volta à live.",
        "fr" => "Salut tout le monde, bienvenue sur le live !",
        "it" => "Ciao a tutti, bentornati in diretta!",
        "ru" => "Всем привет, добро пожаловать на стрим!",
        "ar" => "مرحبًا بالجميع، أهلًا بكم في البث!",
        "pl" => "Cześć wszystkim, witajcie na streamie!",
        "nl" => "Hallo allemaal, welkom terug in de stream!",
        _ => return None,
    })
}

/// The end of `text`, at most `max` characters, starting on a word.
fn tail(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let cut: String = text.chars().skip(count - max).collect();
    match cut.split_once(' ') {
        Some((_, rest)) => rest.to_owned(),
        None => cut,
    }
}

/// Lines Whisper is known to invent over silence and music (it learned them from subtitle credits).
const INVENTED: &[&str] = &[
    "thanks for watching",
    "thank you for watching",
    "please subscribe",
    "subscribe to my channel",
    "like and subscribe",
    "see you in the next video",
    "subtitles by",
    "amara.org",
    "izlediğiniz için teşekkürler",
    "izlediğiniz için teşekkür ederim",
    "abone olmayı unutmayın",
    "altyazı m.k.",
    "altyazı:",
    "untertitel",
    "vielen dank fürs zuschauen",
    "sous-titres",
    "merci d'avoir regardé",
    "subtítulos",
    "gracias por ver",
    "продолжение следует",
    "субтитры",
    "ご視聴ありがとうございました",
];

/// The line as shown, or `None` when it is noise or a known invention.
fn clean(raw: &str) -> Option<String> {
    let mut text = raw.trim().to_owned();
    // Sound markers: [Music], (applause), *laughs*, ♪ …
    for (open, close) in [('[', ']'), ('(', ')'), ('*', '*')] {
        while let Some(a) = text.find(open) {
            let Some(len) = text[a + open.len_utf8()..].find(close) else {
                break;
            };
            text.replace_range(a..a + open.len_utf8() + len + close.len_utf8(), "");
        }
    }
    let text = text.replace(['♪', '♫', '♬'], "");
    let text = collapse_repeats(text.split_whitespace().collect::<Vec<_>>().join(" "));
    let text = text.trim_matches(|c: char| c == '-' || c.is_whitespace()).to_owned();
    if !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    // "İ" lowercases to "i" plus a combining dot.
    let lower = text.to_lowercase().replace('\u{307}', "");
    if INVENTED.iter().any(|bad| lower.contains(bad)) {
        return None;
    }
    Some(text)
}

/// A line's words as shown, or `None` for noise: drops sound markers, cuts one-word loops, joins stray punctuation.
fn clean_words(line: Vec<Word>) -> Option<Vec<Word>> {
    let raw = line.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
    clean(&raw)?;
    let mut out: Vec<Word> = Vec::with_capacity(line.len());
    let mut inside: Option<char> = None;
    let mut run = 0;
    for mut word in line {
        let mut text = String::with_capacity(word.text.len());
        for c in word.text.chars() {
            match (inside, c) {
                (Some(close), c) if c == close => inside = None,
                (Some(_), _) => {}
                (None, '[') => inside = Some(']'),
                (None, '(') => inside = Some(')'),
                (None, '*') => inside = Some('*'),
                (None, '♪' | '♫' | '♬') => {}
                (None, c) => text.push(c),
            }
        }
        let text = text.trim();
        let text = if out.is_empty() {
            text.trim_start_matches('-').trim_start()
        } else {
            text
        };
        if text.is_empty() {
            continue;
        }
        if !text.chars().any(char::is_alphanumeric) {
            if let Some(last) = out.last_mut() {
                last.text.push_str(text);
                last.end = last.end.max(word.end);
            }
            continue;
        }
        if out.last().is_some_and(|last| last.text.eq_ignore_ascii_case(text)) {
            run += 1;
            if run >= 3 {
                continue;
            }
        } else {
            run = 0;
        }
        word.text = text.to_owned();
        out.push(word);
    }
    (!out.is_empty()).then_some(out)
}

/// "go go go go go go" → "go go go": Whisper sometimes loops on one word.
fn collapse_repeats(text: String) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let mut out: Vec<&str> = Vec::with_capacity(words.len());
    let mut run = 0;
    for w in words {
        if out.last().is_some_and(|last| last.eq_ignore_ascii_case(w)) {
            run += 1;
            if run >= 3 {
                continue;
            }
        } else {
            run = 0;
        }
        out.push(w);
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_markers_and_inventions() {
        assert_eq!(clean(" [Music] Hello there (laughs) "), Some("Hello there".into()));
        assert_eq!(clean("♪ ♪"), None);
        assert_eq!(clean("Thanks for watching!"), None);
        assert_eq!(clean("İzlediğiniz için teşekkürler."), None);
        assert_eq!(clean("go go go go go go"), Some("go go go".into()));
        assert_eq!(clean("- Evet, tamam."), Some("Evet, tamam.".into()));
    }

    fn words(text: &str) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, w)| Word {
                text: w.into(),
                start: i as f64,
                end: i as f64 + 0.5,
                last: false,
            })
            .collect()
    }

    #[test]
    fn lines_end_at_sentences() {
        let text = |line: Vec<Word>| line.into_iter().map(|w| w.text).collect::<Vec<_>>().join(" ");
        let got: Vec<String> = lines(&words(
            "First, let me check the chat. Somebody asked about the settings, so I will show them in a minute. Okay.",
        ))
        .into_iter()
        .map(text)
        .collect();
        assert_eq!(
            got,
            [
                "First, let me check the chat.",
                "Somebody asked about the settings, so I will show them in a minute.",
                "Okay."
            ]
        );
        let long = "word ".repeat(40);
        assert!(
            lines(&words(long.trim()))
                .into_iter()
                .all(|l| text(l).len() <= LINE_MAX)
        );
    }

    #[test]
    fn words_lose_markers_and_loops() {
        let got =
            |text: &str| clean_words(words(text)).map(|w| w.into_iter().map(|w| w.text).collect::<Vec<_>>().join(" "));
        assert_eq!(
            got("[Music] Hello there (laughs loudly) okay"),
            Some("Hello there okay".into())
        );
        assert_eq!(got("- Ne diyorsun ?"), Some("Ne diyorsun?".into()));
        assert_eq!(got("go go go go go"), Some("go go go".into()));
        assert_eq!(got("Thanks for watching!"), None);
        assert_eq!(got("♪ ♪"), None);
    }

    #[test]
    fn tail_starts_on_a_word() {
        assert_eq!(tail("short", 10), "short");
        assert_eq!(tail("one two three four", 9), "four");
    }
}

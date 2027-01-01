//! Automatic captions: the playing audio goes to the `kciktv-captions` helper process (Whisper + Silero VAD; CUDA
//! build first, CPU fallback), so a crash or stuck GPU driver never takes the app down. Words come back timed and
//! show when the picture reaches them; one player is captioned at a time ([`follow`]).

use crate::system::i18n::t;
use crate::player::player_prefs::{self, TranslateEngine, TranslateShow};
use crate::player::translate;
use gpui::SharedString;
use kciktv_captions::{self as proto, Config, Reply};
use kciktv_player::{Cue, Listener, Player};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What the captions are doing, for the player and Settings.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Off,
    /// No speech model is downloaded (Settings › Captions downloads one).
    NoModel,
    /// A game runs and nothing light enough is downloaded: the language's streaming model, or a small Whisper.
    NoLightModel,
    /// The helper is loading the model.
    Starting,
    Ready {
        gpu: bool,
    },
    Failed(String),
}

/// Words kept for one player (about half an hour of talk; a seek back hears it again).
const MAX_WORDS: usize = 6000;
/// A player that stopped asking this long ago is gone, and the helper (its model in memory) goes too.
const IDLE: Duration = Duration::from_secs(45);
/// Another player waits this long before it takes the captions over.
const HANDOVER: Duration = Duration::from_secs(1);

struct State {
    status: Status,
    helper: Option<Helper>,
    /// The captioned player (its shared state's address) and when it last asked.
    attached: Option<(usize, Instant)>,
    /// Words on the player's timeline, by start.
    words: Vec<Heard>,
    /// Readings the helper sent since the last tick; placed on the timeline there, where the position is known.
    inbox: Vec<Reading>,
    /// How far ahead of the picture words arrive, for the log.
    lead: Lead,
    /// Where Whisper has read up to: the streaming model's words fill in only after it.
    frontier: f64,
    /// The streaming model's last reading: a word shows once two readings agree on it.
    heard_before: (Vec<proto::Word>, usize),
    /// Translated sentences (by their text) and where the player was when the translation arrived.
    arrived: HashMap<String, f64>,
    /// Translations by sentence start (ms): a reread sentence keeps its old one until the new one comes (no blink).
    kept: BTreeMap<i64, String>,
    kept_for: Option<String>,
    /// The translations' serial last seen.
    translated: u64,
    /// The words and translations the newest sentences were last sent for (the sending runs again on a change).
    asked_for: (u64, u64, Option<String>),
    /// The translation the cues were last made for (target, what shows).
    shown_for: (Option<String>, TranslateShow),
    /// The player's last position, and the language translated into (for the transcript).
    position: Option<f64>,
    translating_to: Option<String>,
    /// Bumped when `words` changes; the player gets cues made from them when it differs from `pushed`.
    serial: u64,
    pushed: u64,
    /// The language the helper hears (when set to detect it).
    heard_language: Option<String>,
    /// The helper that failed to start, not tried again until the settings change.
    failed: Option<Key>,
    /// The CUDA helper failed this run: the CPU one is used.
    no_gpu: bool,
    next_id: u64,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    Mutex::new(State {
        status: Status::Off,
        helper: None,
        attached: None,
        words: Vec::new(),
        inbox: Vec::new(),
        lead: Lead::default(),
        frontier: f64::NEG_INFINITY,
        heard_before: (Vec::new(), 0),
        arrived: HashMap::new(),
        kept: BTreeMap::new(),
        kept_for: None,
        translated: 0,
        asked_for: (0, 0, None),
        shown_for: (None, TranslateShow::Both),
        position: None,
        translating_to: None,
        serial: 0,
        pushed: u64::MAX,
        heard_language: None,
        failed: None,
        no_gpu: false,
        next_id: 0,
    })
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running helper.
struct Helper {
    id: u64,
    /// A change starts another helper.
    key: Key,
    frames: SyncSender<(u8, Vec<u8>)>,
    child: Arc<Mutex<Child>>,
    gpu: bool,
    ready: bool,
    /// The language last sent.
    language: String,
    /// The stream's listed language last sent (detection starts from it).
    hint: Option<String>,
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.frames.try_send((proto::kind::QUIT, Vec::new()));
        let child = self.child.clone();
        // Give it a moment to leave on its own (it frees the GPU cleanly), then end it.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
            if matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
            }
            let _ = child.wait();
        });
    }
}

/// Hands the player's audio to the helper; never blocks the player.
struct Ear {
    frames: SyncSender<(u8, Vec<u8>)>,
}

impl Listener for Ear {
    fn heard(&self, start: f64, samples: &[f32]) {
        let _ = self
            .frames
            .try_send((proto::kind::AUDIO, proto::audio_payload(start, samples)));
    }

    fn reset(&self) {
        let _ = self.frames.try_send((proto::kind::RESET, Vec::new()));
    }
}

/// The helper's speech model, GPU, streaming model, and the language the streaming model runs alone in.
type Key = (PathBuf, bool, Option<PathBuf>, Option<String>);

pub fn models_dir() -> Option<PathBuf> {
    // Made once (a download makes it again if it's gone): this runs on every captions tick.
    static DIR: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let dir = crate::system::secret::config_dir()?.join("models");
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    })
    .clone()
}

/// The chosen speech model; by default the best one with a GPU, else the balanced one.
pub fn chosen_model() -> &'static proto::Model {
    let prefs = player_prefs::get();
    if let Some(model) = proto::model(&prefs.caption_model) {
        return model;
    }
    let id = if prefs.caption_gpu && gpu_available() {
        "turbo"
    } else {
        "small"
    };
    proto::model(id).unwrap_or(&proto::MODELS[0])
}

/// The speech model for `language`: the one picked for it in Settings, else the default.
pub fn model_for(language: Option<&str>) -> &'static proto::Model {
    let prefs = player_prefs::get();
    language
        .and_then(|l| prefs.caption_models.get(l))
        .and_then(|id| proto::model(id))
        .unwrap_or_else(chosen_model)
}

/// The streaming model used for `language`, when it has one and it is wanted.
pub fn instant_for(language: Option<&str>) -> Option<&'static proto::Streaming> {
    player_prefs::get()
        .caption_instant
        .then(|| language.and_then(proto::streaming))
        .flatten()
}

/// The model captions run with for `language`: the wanted one if downloaded, else the chosen, else any (best first).
fn usable_model(language: Option<&str>) -> Option<&'static proto::Model> {
    let installed = |m: &&'static proto::Model| crate::player::models::Pack::Speech(m).installed();
    Some(model_for(language))
        .filter(installed)
        .or_else(|| Some(chosen_model()).filter(installed))
        .or_else(|| proto::MODELS.iter().rev().find(installed))
}

/// The speech model to read with on the processor while a game runs: a small one (the best downloaded).
fn light_model() -> Option<&'static proto::Model> {
    proto::MODELS
        .iter()
        .rev()
        .filter(|m| m.size_mb < 1000)
        .find(|m| crate::player::models::Pack::Speech(m).installed())
}

/// A helper program shipped with the app, by its name without `.exe`: next to the app (Windows, the macOS
/// bundle), or in `lib/kciktv` beside the app's `bin` (the Linux packages, with the libraries it loads).
pub(crate) fn helper_exe_named(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    [dir.join(&file), dir.join("../lib/kciktv").join(&file)]
        .into_iter()
        .find(|path| path.is_file())
}

fn helper_exe(gpu: bool) -> Option<PathBuf> {
    helper_exe_named(if gpu {
        "kciktv-captions-cuda"
    } else {
        "kciktv-captions"
    })
}

/// Whether a GPU build of the helper ships with the app (looked up once: it asks the disk).
pub fn gpu_available() -> bool {
    static THERE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *THERE.get_or_init(|| helper_exe(true).is_some())
}

pub fn status() -> Status {
    state().status.clone()
}

/// The language the helper hears, when it detects it.
pub fn heard_language() -> Option<String> {
    state().heard_language.clone()
}

/// Keeps `player` captioned while captions are on (each tick); true when the page's caption state changed.
pub fn follow(player: Option<&Player>, hint: Option<&str>) -> bool {
    let Some(player) = player else { return false };
    let prefs = player_prefs::get();
    let id = Arc::as_ptr(&player.shared) as usize;
    let mut st = state();
    let before = st.status.clone();
    if !prefs.captions {
        if st.attached.is_some_and(|(a, _)| a == id) {
            player.set_listener(None);
            player.set_external_subtitles(None);
            st.attached = None;
        }
        if st.attached.is_none() && (st.helper.is_some() || st.status != Status::Off) {
            stop(&mut st);
            st.status = Status::Off;
        }
        return st.status != before;
    }
    if let Some((other, seen)) = st.attached
        && other != id
        && seen.elapsed() < HANDOVER
    {
        return false;
    }
    // Models are being deleted: nothing opens them meanwhile.
    if crate::system::storage::busy() {
        return false;
    }

    // A new player: a new stream, maybe in another language.
    if st.attached.map(|(a, _)| a) != Some(id) {
        st.heard_language = None;
    }

    // The models, for the language spoken (as chosen, else as heard, else as the stream lists it).
    let language = (prefs.caption_language != "auto")
        .then(|| prefs.caption_language.clone())
        .or_else(|| st.heard_language.clone())
        .or_else(|| hint.map(str::to_owned));
    // Nothing downloads here: without a speech model captions wait (Settings › Captions has the downloads).
    let Some(dir) = models_dir() else {
        return false;
    };
    // While a game runs nothing goes on the GPU (its memory is the game's): the language's streaming model alone,
    // else a small Whisper on the processor (the big one takes half a minute a line there).
    let light = crate::system::gaming::light();
    let gpu = !light && prefs.caption_gpu && !st.no_gpu && gpu_available();
    let alone = light
        .then(|| language.as_deref().and_then(proto::streaming))
        .flatten()
        .filter(|m| crate::player::models::Pack::Instant(m).installed())
        .zip(language.clone());
    let (model_path, instant) = if let Some((m, _)) = alone {
        (PathBuf::new(), Some(m.instant(dir.join(m.dir))))
    } else {
        let model = if light {
            light_model()
        } else {
            usable_model(language.as_deref())
        };
        let Some(model) = model else {
            if st.helper.is_some() {
                stop(&mut st);
            }
            st.status = if light && usable_model(language.as_deref()).is_some() {
                Status::NoLightModel
            } else {
                Status::NoModel
            };
            return st.status != before;
        };
        // The streaming model only beside Whisper on the CPU: on the GPU Whisper is fast enough alone, and the
        // streaming model would cost ~135 MB for a second's head start.
        let instant = instant_for(language.as_deref())
            .filter(|_| !gpu)
            .filter(|m| crate::player::models::Pack::Instant(m).installed())
            .map(|m| m.instant(dir.join(m.dir)));
        (dir.join(model.file), instant)
    };
    let vad_path = dir.join(proto::VAD_MODEL.file);
    let alone = alone.map(|(_, code)| code);

    let key = (
        model_path.clone(),
        gpu,
        instant.as_ref().map(|i| i.dir.clone()),
        alone.clone(),
    );
    if st.helper.as_ref().map(|h| &h.key) != Some(&key) {
        if st.failed.as_ref() == Some(&key) {
            return st.status != before;
        }
        stop(&mut st);
        match spawn(
            &mut st,
            &model_path,
            &vad_path,
            gpu,
            &prefs.caption_language,
            instant,
            alone.as_deref(),
        ) {
            Ok(helper) => {
                st.helper = Some(helper);
                st.status = Status::Starting;
            }
            Err(e) => {
                log::warn!("captions: helper not started: {e:#}");
                st.failed = Some(key);
                st.status = Status::Failed(e.to_string());
                return st.status != before;
            }
        }
    }
    // Detection starts from the language heard before (a helper started for another language's model), else
    // from the stream's.
    let start_from = st
        .heard_language
        .clone()
        .or_else(|| hint.map(str::to_owned));
    let helper = st.helper.as_mut().expect("helper running");
    if helper.hint != start_from {
        helper.hint = start_from;
        let code = serde_json::to_vec(&helper.hint).unwrap_or_default();
        let _ = helper.frames.try_send((proto::kind::HINT, code));
    }
    if helper.language != prefs.caption_language {
        helper.language = prefs.caption_language.clone();
        let code = serde_json::to_vec(&helper.language).unwrap_or_default();
        let _ = helper.frames.try_send((proto::kind::LANGUAGE, code));
        st.heard_language = None;
    }

    if st.attached.map(|(a, _)| a) != Some(id) {
        let frames = st.helper.as_ref().expect("helper running").frames.clone();
        let _ = frames.try_send((proto::kind::RESET, Vec::new()));
        player.set_listener(Some(Arc::new(Ear { frames })));
        st.words.clear();
        st.kept.clear();
        st.inbox.clear();
        st.frontier = f64::NEG_INFINITY;
        st.heard_before = (Vec::new(), 0);
        st.serial += 1;
        st.pushed = u64::MAX;
    }
    st.attached = Some((id, Instant::now()));
    if !st.inbox.is_empty() {
        let inbox = std::mem::take(&mut st.inbox);
        let position = player.position();
        let State {
            words,
            frontier,
            lead,
            heard_before,
            ..
        } = &mut *st;
        for reading in inbox {
            if let (Some(now), Some(last)) = (position, reading.words.last()) {
                lead.add(last.start - now, reading.instant);
            }
            let reading = if reading.instant {
                steady(heard_before, reading)
            } else {
                reading
            };
            place(words, frontier, reading, position);
        }
        st.serial += 1;
    }
    // Translation: the newest finished sentences go to the engine; those translated show under the words.
    let translation = prefs
        .translate
        .then(translate::target)
        .filter(|to| language.as_deref() != Some(to.as_str()));
    let asked_for = (st.serial, translate::serial(), translation.clone());
    if let Some(to) = translation.as_ref().filter(|_| st.asked_for != asked_for) {
        st.asked_for = asked_for;
        let position = player.position();
        // Paid services get finished stretches only (a sentence still being read changes); local ones more.
        let local = match prefs.translate_engine {
            TranslateEngine::Local => true,
            TranslateEngine::Openai => is_local_url(&prefs.translate_api_url),
            TranslateEngine::Deepl | TranslateEngine::Google => false,
        };
        let State {
            words,
            arrived,
            kept,
            kept_for,
            ..
        } = &mut *st;
        if kept_for.as_ref() != Some(to) {
            kept.clear();
            *kept_for = Some(to.clone());
        }
        for s in sentences(words).iter().rev().take(4) {
            if !(s.done || (local && s.closed)) {
                continue;
            }
            if let Some(translation) = translate::get(&s.text, to) {
                arrived
                    .entry(s.text.clone())
                    .or_insert(position.unwrap_or(s.start));
                kept.insert(ms(s.start), translation);
            } else {
                translate::request(&s.text, language.as_deref(), to);
            }
        }
        if arrived.len() > 5000 {
            arrived.clear();
        }
        while kept.len() > 3000 {
            kept.pop_first();
        }
        let serial = translate::serial();
        if serial != st.translated {
            st.translated = serial;
            st.serial += 1;
        }
    }
    st.position = player.position();
    st.translating_to = translation.clone();
    let key = (translation.clone(), prefs.translate_show);
    if st.serial != st.pushed || st.shown_for != key {
        st.pushed = st.serial;
        st.shown_for = key;
        let cues = match &translation {
            None => shown(&st.words),
            Some(to) => {
                let lookup = |text: &str| translate::get(text, to);
                match prefs.translate_show {
                    TranslateShow::Both => merge(
                        &shown(&st.words),
                        &translated(&st.words, &lookup, &st.arrived, &st.kept, false),
                        true,
                    ),
                    TranslateShow::Translation => {
                        translated(&st.words, &lookup, &st.arrived, &st.kept, true)
                    }
                }
            }
        };
        player.set_external_subtitles(Some(cues));
    }
    st.status != before
}

/// A sentence of the transcript (chat's captions drawer): as said, and translated once it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub start: f64,
    pub text: String,
    pub translation: Option<String>,
    /// Whisper may still change it.
    pub settled: bool,
}

/// What was said up to where the player is, sentence by sentence (the newest `limit`), with translations.
pub fn transcript(limit: usize) -> Vec<Line> {
    let st = state();
    let said = match st.position {
        Some(position) => st.words.partition_point(|w| w.start <= position),
        None => 0,
    };
    let all = sentences(&st.words[..said]);
    let skip = all.len().saturating_sub(limit);
    all.into_iter()
        .skip(skip)
        .map(|s| Line {
            start: s.start,
            translation: st
                .translating_to
                .as_ref()
                .and_then(|to| translate::get(&s.text, to)),
            text: s.text,
            settled: s.done,
        })
        .collect()
}

/// Changes when the transcript does (new words, words reached, translations): the drawer redraws then.
pub fn transcript_mark() -> (u64, usize, u64) {
    let st = state();
    let said = st
        .position
        .map_or(0, |p| st.words.partition_point(|w| w.start <= p));
    (st.serial, said, translate::serial())
}

/// The language captions are translated into now (none: not translating).
pub fn translating_to() -> Option<String> {
    state().translating_to.clone()
}

/// A server on this computer or the local network (no cost per sentence).
fn is_local_url(url: &str) -> bool {
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(url)
        .split(['/', ':'])
        .next()
        .unwrap_or_default();
    host == "localhost"
        || host.starts_with("127.")
        || host.starts_with("192.168.")
        || host.starts_with("10.")
        || host.ends_with(".local")
}

/// Stops the helper (Settings › Storage deletes the files it holds open); whether one ran.
pub fn release() -> bool {
    let mut st = state();
    let running = st.helper.is_some();
    stop(&mut st);
    st.status = Status::Off;
    running
}

fn stop(st: &mut State) {
    st.helper = None;
    st.attached = None;
    st.words.clear();
    st.inbox.clear();
    st.heard_language = None;
}

/// A short line for the player while captions get ready (or failed); `None` once they run.
pub fn notice() -> Option<SharedString> {
    if !player_prefs::get().captions {
        return None;
    }
    match status() {
        Status::NoModel => Some(t("captions_no_model")),
        Status::NoLightModel => Some(t("captions_no_light_model")),
        Status::Starting => Some(t("captions_starting")),
        Status::Failed(_) => Some(t("captions_failed")),
        Status::Off | Status::Ready { .. } => None,
    }
}

fn spawn(
    st: &mut State,
    model: &Path,
    vad: &Path,
    gpu: bool,
    language: &str,
    instant: Option<proto::Instant>,
    alone: Option<&str>,
) -> anyhow::Result<Helper> {
    let exe = helper_exe(gpu).ok_or_else(|| anyhow::anyhow!("the captions helper (kciktv-captions) is missing"))?;
    let mut command = Command::new(&exe);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // Below the player, so the picture never waits on speech recognition.
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    let mut child = command.spawn()?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("no stdout"))?;
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get() as u32);
    let config = Config {
        model: model.to_path_buf(),
        vad: Some(vad.to_path_buf()),
        language: alone.unwrap_or(language).to_owned(),
        gpu,
        // Fewer while a game runs (it wants the processor too).
        threads: if gpu || crate::system::gaming::light() {
            4
        } else {
            (cores / 2).clamp(2, 8)
        },
        instant: instant.clone(),
        alone: alone.is_some(),
    };
    // About ten seconds of audio in flight; the helper reads as fast as it comes.
    let (frames, queue) = mpsc::sync_channel::<(u8, Vec<u8>)>(256);
    frames.try_send((proto::kind::CONFIGURE, serde_json::to_vec(&config)?))?;
    let _ = std::thread::Builder::new()
        .name("captions in".into())
        .spawn(move || {
            let mut out = BufWriter::new(stdin);
            for (kind, payload) in queue {
                if proto::write_frame(&mut out, kind, &payload)
                    .and_then(|_| out.flush())
                    .is_err()
                {
                    break;
                }
                if kind == proto::kind::QUIT {
                    break;
                }
            }
        });
    let id = st.next_id;
    st.next_id += 1;
    let _ = std::thread::Builder::new()
        .name("captions out".into())
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if let Ok(reply) = serde_json::from_str::<Reply>(&line) {
                    on_reply(id, reply);
                }
            }
            on_exit(id);
        });
    watch_idle();
    log::info!(
        "captions: helper started ({})",
        if gpu { "GPU" } else { "CPU" }
    );
    Ok(Helper {
        id,
        key: (
            model.to_path_buf(),
            gpu,
            instant.map(|i| i.dir),
            alone.map(str::to_owned),
        ),
        frames,
        child: Arc::new(Mutex::new(child)),
        gpu,
        ready: false,
        language: language.to_owned(),
        hint: None,
    })
}

fn on_reply(id: u64, reply: Reply) {
    let mut st = state();
    let Some(helper) = st.helper.as_mut().filter(|h| h.id == id) else {
        return;
    };
    match reply {
        Reply::Ready { gpu, .. } => {
            helper.ready = true;
            st.status = Status::Ready { gpu };
            log::info!("captions: ready ({})", if gpu { "GPU" } else { "CPU" });
        }
        Reply::Words {
            from,
            to,
            words,
            done,
            instant,
        } => {
            st.inbox.push(Reading {
                from,
                to,
                words,
                done,
                instant,
            });
            if st.inbox.len() > 200 {
                st.inbox.remove(0);
            }
        }
        Reply::Language { code } => st.heard_language = Some(code),
        Reply::Busy { behind } => log::info!("captions: {behind:.0}s behind, skipped ahead"),
        Reply::Error { message } => {
            log::warn!("captions: helper error: {message}");
            st.status = Status::Failed(message);
        }
    }
}

/// The helper ended: a GPU one that never got ready falls back to the CPU; otherwise not retried until settings change.
fn on_exit(id: u64) {
    let mut st = state();
    let Some(helper) = st.helper.as_ref().filter(|h| h.id == id) else {
        return;
    };
    let (gpu, ready, key) = (helper.gpu, helper.ready, helper.key.clone());
    stop(&mut st);
    if gpu && !ready {
        log::warn!("captions: the GPU helper did not start; using the CPU");
        st.no_gpu = true;
        st.status = Status::Starting;
    } else {
        log::warn!("captions: the helper stopped");
        st.failed = Some(key);
        if !matches!(st.status, Status::Failed(_)) {
            st.status = Status::Failed("stopped".into());
        }
    }
}

/// Ends the helper once no player has asked for a while (its model holds memory).
fn watch_idle() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("captions idle".into())
        .spawn(|| {
            loop {
                std::thread::sleep(Duration::from_secs(5));
                let mut st = state();
                if st.helper.is_some() && st.attached.is_none_or(|(_, seen)| seen.elapsed() > IDLE)
                {
                    log::info!("captions: idle, helper stopped");
                    stop(&mut st);
                    st.status = Status::Off;
                }
            }
        });
}

/// Settings changed in a way that deserves another try (model, GPU or captions turned on again).
pub fn retry() {
    let mut st = state();
    st.failed = None;
    if matches!(
        st.status,
        Status::Failed(_) | Status::NoModel | Status::NoLightModel
    ) {
        st.status = Status::Off;
    }
}

/// A heard word on the player's timeline.
#[derive(Clone, Debug)]
struct Heard {
    start: f64,
    end: f64,
    text: String,
    /// When it shows: when it was said, or when it arrived if that was later.
    show: f64,
    kind: Kind,
}

/// Who heard a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The streaming model: a first guess, until Whisper reads the stretch.
    Instant,
    /// Whisper, while the stretch is still being spoken (read again).
    Guess,
    /// Whisper, the finished stretch.
    Done,
}

/// One reading from the helper: the words heard between `from` and `to`.
struct Reading {
    from: f64,
    to: f64,
    words: Vec<proto::Word>,
    done: bool,
    instant: bool,
}

/// How early words arrive, logged now and then: how much the player's buffer leaves for speech recognition.
#[derive(Default)]
struct Lead {
    /// Whisper's readings and the streaming model's: lead sum, count, late count.
    whisper: (f64, u32, u32),
    instant: (f64, u32, u32),
    since: Option<Instant>,
}

impl Lead {
    fn add(&mut self, lead: f64, instant: bool) {
        let s = if instant {
            &mut self.instant
        } else {
            &mut self.whisper
        };
        s.0 += lead;
        s.1 += 1;
        s.2 += u32::from(lead < 0.0);
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() >= Duration::from_secs(30) {
            let line = |(sum, count, late): (f64, u32, u32)| {
                if count == 0 {
                    "-".to_owned()
                } else {
                    format!(
                        "{:.2}s ({}% late)",
                        sum / f64::from(count),
                        late * 100 / count
                    )
                }
            };
            log::info!(
                "captions: words arrive before they are said by: whisper {}, instant {}",
                line(self.whisper),
                line(self.instant)
            );
            *self = Lead::default();
        }
    }
}

/// Puts a reading on the timeline. Whisper's replaces the words where it read and its guesses after, moving
/// `frontier`; the streaming model's go only after the frontier. A word arriving after it was said shows now.
fn place(words: &mut Vec<Heard>, frontier: &mut f64, reading: Reading, now: Option<f64>) {
    let Reading {
        from,
        to,
        words: mut new,
        done,
        instant,
    } = reading;
    let kind = if instant {
        // Far behind Whisper: the player went back (a seek), and Whisper starts over too.
        if to < *frontier - 2.0 {
            *frontier = f64::NEG_INFINITY;
        }
        let from = from.max(*frontier);
        new.retain(|w| w.start >= from);
        words.retain(|w| w.kind != Kind::Instant || w.start < from);
        Kind::Instant
    } else {
        words.retain(|w| w.start < from || (w.start >= to && w.kind != Kind::Guess));
        *frontier = to;
        if done { Kind::Done } else { Kind::Guess }
    };
    let Some(first) = new.first() else { return };
    let now = now.unwrap_or(f64::NEG_INFINITY);
    let at = words.partition_point(|w| w.start < first.start);
    let new = new.into_iter().map(|w| Heard {
        show: w.start.max(now),
        start: w.start,
        end: w.end.max(w.start),
        text: w.text,
        kind,
    });
    words.splice(at..at, new);
    if words.len() > MAX_WORDS {
        let extra = words.len() - MAX_WORDS;
        words.drain(..extra);
    }
}

/// A streaming word older than this (speech heard after it) is taken even if the readings differed on it.
const SETTLED: f64 = 0.8;

/// The streaming model rereads its last words each chunk: a word is taken once two readings agree on it (or it
/// is well behind), and a shown word read differently changes in place. `before`: the last reading and words taken.
fn steady(before: &mut (Vec<proto::Word>, usize), mut reading: Reading) -> Reading {
    fn plain(text: &str) -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    }
    let agreed = reading
        .words
        .iter()
        .zip(before.0.iter())
        .take_while(|(a, b)| plain(&a.text) == plain(&b.text) && (a.start - b.start).abs() < 0.4)
        .count();
    let first = |words: &[proto::Word]| words.first().map_or(f64::NAN, |w| w.start);
    let shown = if (first(&reading.words) - first(&before.0)).abs() < 0.4 {
        before.1
    } else {
        // Another stretch (the model started over after a pause).
        0
    };
    before.0 = reading.words.clone();
    let settled = reading.to - SETTLED;
    let mut i = 0;
    reading.words.retain(|w| {
        i += 1;
        i <= agreed.max(shown) || w.end <= settled
    });
    before.1 = reading.words.len();
    reading
}

/// Characters in a row of captions.
const ROW: usize = 42;
/// The last words stay this long after they were said.
const HOLD: f64 = 2.5;
/// A pause this long clears the captions.
const BREAK: f64 = 2.0;

/// The words as shown: one more as each is said, in rows that roll up like live captions.
fn shown(words: &[Heard]) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::with_capacity(words.len());
    let mut above = String::new();
    let mut row = String::new();
    let mut at = f64::NEG_INFINITY;
    let mut said = f64::NEG_INFINITY;
    for w in words {
        let show = w.show.max(at);
        let len = row.chars().count();
        if w.start - said >= BREAK {
            above.clear();
            row.clear();
        } else if len > 0
            && (len + 1 + w.text.chars().count() > ROW
                || (len >= 20 && row.ends_with(['.', '?', '!', '…', '。', '？', '！'])))
        {
            above = std::mem::take(&mut row);
        }
        if !row.is_empty() {
            row.push(' ');
        }
        row.push_str(&w.text);
        if let Some(last) = out.last_mut() {
            last.end = last.end.min(show);
        }
        out.push(Cue {
            start: show,
            end: w.end.max(show) + HOLD,
            text: if above.is_empty() {
                row.clone()
            } else {
                format!("{above}\n{row}")
            },
        });
        at = show;
        said = said.max(w.end);
    }
    // Words shown at the same moment (they arrived late together): the last has them all.
    out.retain(|c| c.end > c.start);
    out
}

/// A row ends a sentence here.
fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '\'', ')', '»', '”'])
        .ends_with(['.', '?', '!', '…', '。', '？', '！'])
}

/// A sentence of Whisper's words (the streaming model's are only guesses), for translation.
struct Sentence {
    text: String,
    start: f64,
    end: f64,
    /// Every word is from a finished stretch.
    done: bool,
    /// It ends with a full stop (or got too long, or a pause followed).
    closed: bool,
}

/// Longest sentence sent for translation, in words.
const SENTENCE_WORDS: usize = 30;

fn sentences(words: &[Heard]) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    let mut open: Option<(Sentence, usize)> = None;
    for w in words.iter().filter(|w| w.kind != Kind::Instant) {
        if let Some((s, _)) = open.as_mut()
            && w.start - s.end >= BREAK
        {
            s.closed = true;
            out.extend(open.take().map(|o| o.0));
        }
        let (s, count) = open.get_or_insert_with(|| {
            (
                Sentence {
                    text: String::new(),
                    start: w.start,
                    end: w.end,
                    done: true,
                    closed: false,
                },
                0,
            )
        });
        if !s.text.is_empty() {
            s.text.push(' ');
        }
        s.text.push_str(&w.text);
        s.end = s.end.max(w.end);
        s.done &= w.kind == Kind::Done;
        *count += 1;
        if ends_sentence(&w.text) || *count >= SENTENCE_WORDS {
            s.closed = true;
            out.extend(open.take().map(|o| o.0));
        }
    }
    out.extend(open.map(|o| o.0));
    out
}

/// A translation stays this long after its sentence, unless the next comes first (no blink while it's translated).
const TRANSLATION_STAYS: f64 = 8.0;
/// Longest piece of a translation shown at once (about two rows); a longer one shows in turns.
const PIECE: usize = 80;

/// Milliseconds, as the translations kept by their sentence's start are keyed.
fn ms(seconds: f64) -> i64 {
    (seconds * 1000.0).round() as i64
}

/// The translation kept for a sentence starting near `start` (its text changed since: read again).
fn near(kept: &BTreeMap<i64, String>, start: f64) -> Option<String> {
    let at = ms(start);
    kept.range(at - 1000..=at + 1000)
        .min_by_key(|(k, _)| (*k - at).abs())
        .map(|(_, v)| v.clone())
}

/// `text` cut at spaces into pieces of at most about `max` characters, as even as they come.
fn pieces(text: &str, max: usize) -> Vec<String> {
    let len = text.chars().count();
    if len <= max {
        return vec![text.to_owned()];
    }
    let target = len.div_ceil(len.div_ceil(max));
    let mut out = Vec::new();
    let mut piece = String::new();
    for word in text.split_whitespace() {
        let grown = piece.chars().count() + 1 + word.chars().count();
        if !piece.is_empty() && grown > target && piece.chars().count() >= target / 2 {
            out.push(std::mem::take(&mut piece));
        }
        if !piece.is_empty() {
            piece.push(' ');
        }
        piece.push_str(word);
    }
    if !piece.is_empty() {
        out.push(piece);
    }
    out
}

/// The translations as cues, each from its sentence's start (or arrival, or once the previous was readable) until
/// the next, long ones in pieces. `rows`: the previous stays above; else one row marked `\u{2}` under the words.
fn translated(
    words: &[Heard],
    lookup: &dyn Fn(&str) -> Option<String>,
    arrived: &HashMap<String, f64>,
    kept: &BTreeMap<i64, String>,
    rows: bool,
) -> Vec<Cue> {
    let mut out: Vec<Cue> = Vec::new();
    // When the last piece has been on long enough to read.
    let mut free = f64::NEG_INFINITY;
    for s in sentences(words) {
        let Some(text) = lookup(&s.text).or_else(|| near(kept, s.start)) else {
            continue;
        };
        let mut start = s
            .start
            .max(arrived.get(&s.text).copied().unwrap_or(f64::NEG_INFINITY))
            .max(free);
        for piece in pieces(&text, PIECE) {
            let read = (piece.chars().count() as f64 / 17.0).max(1.2);
            if let Some(last) = out.last_mut() {
                last.end = last.end.min(start);
            }
            let above = out
                .last()
                .filter(|last| rows && start - last.end < 1.5)
                .map(|last| last.text.rsplit('\n').next().unwrap_or_default().to_owned());
            out.push(Cue {
                start,
                end: (s.end + TRANSLATION_STAYS).max(start + read),
                text: match (rows, above) {
                    (true, Some(above)) => format!("{above}\n{piece}"),
                    (true, None) => piece,
                    (false, _) => format!("\u{2}{piece}"),
                },
            });
            free = start + read;
            start = free;
        }
    }
    out.retain(|c| c.end > c.start);
    out
}

/// Two cue lists shown together (`a` above `b`); `reserve` keeps `b`'s row (an empty `\u{2}`) so words don't move.
fn merge(a: &[Cue], b: &[Cue], reserve: bool) -> Vec<Cue> {
    let mut times: Vec<f64> = a.iter().chain(b).flat_map(|c| [c.start, c.end]).collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    fn on(cues: &[Cue], t: f64) -> Option<&str> {
        kciktv_player::cue_at(cues, t).map(|i| cues[i].text.as_str())
    }
    let mut out: Vec<Cue> = Vec::new();
    for pair in times.windows(2) {
        let (t0, t1) = (pair[0], pair[1]);
        let mid = (t0 + t1) / 2.0;
        let text = match (on(a, mid), on(b, mid)) {
            (Some(x), Some(y)) => format!("{x}\n{y}"),
            (Some(x), None) if reserve => format!("{x}\n\u{2}"),
            (Some(x), None) | (None, Some(x)) => x.to_owned(),
            (None, None) => continue,
        };
        match out.last_mut() {
            Some(last) if last.end == t0 && last.text == text => last.end = t1,
            _ => out.push(Cue {
                start: t0,
                end: t1,
                text,
            }),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(from: f64, to: f64, words: &[(f64, &str)], done: bool) -> Reading {
        whose(from, to, words, done, false)
    }

    fn whose(from: f64, to: f64, words: &[(f64, &str)], done: bool, instant: bool) -> Reading {
        Reading {
            from,
            to,
            words: words
                .iter()
                .map(|&(start, text)| proto::Word {
                    start,
                    end: start + 0.3,
                    text: text.into(),
                })
                .collect(),
            done,
            instant,
        }
    }

    fn texts(words: &[Heard]) -> Vec<&str> {
        words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn words_show_when_said() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            reading(
                0.0,
                3.0,
                &[(1.0, "Merhaba"), (1.5, "nasılsın"), (2.0, "bugün?")],
                false,
            ),
            Some(0.5),
        );
        let cues = shown(&words);
        assert_eq!(cues.len(), 3);
        assert_eq!(
            (cues[0].start, cues[0].end, cues[0].text.as_str()),
            (1.0, 1.5, "Merhaba")
        );
        assert_eq!(cues[1].text, "Merhaba nasılsın");
        assert_eq!(cues[2].text, "Merhaba nasılsın bugün?");
        assert!((cues[2].end - (2.3 + HOLD)).abs() < 1e-9);
    }

    #[test]
    fn late_words_show_from_now() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            reading(9.0, 11.0, &[(10.0, "a"), (10.5, "b")], false),
            Some(12.0),
        );
        let cues = shown(&words);
        assert_eq!(cues.len(), 1);
        assert_eq!((cues[0].start, cues[0].text.as_str()), (12.0, "a b"));
    }

    #[test]
    fn readings_replace_what_they_cover() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            reading(0.0, 2.0, &[(0.5, "earlier")], true),
            None,
        );
        place(
            &mut words,
            &mut edge,
            reading(3.0, 5.0, &[(3.5, "merhava"), (4.5, "na")], false),
            None,
        );
        place(
            &mut words,
            &mut edge,
            reading(
                3.0,
                6.0,
                &[(3.5, "merhaba"), (4.5, "nasıl"), (5.5, "gidiyor")],
                false,
            ),
            None,
        );
        assert_eq!(texts(&words), ["earlier", "merhaba", "nasıl", "gidiyor"]);
        // The finished stretch ends earlier: the guesses after it go too (they are read again).
        place(
            &mut words,
            &mut edge,
            reading(3.0, 5.0, &[(3.5, "Merhaba,"), (4.5, "nasıl?")], true),
            None,
        );
        assert_eq!(texts(&words), ["earlier", "Merhaba,", "nasıl?"]);
    }

    #[test]
    fn rows_roll_up() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        let said: Vec<(f64, &str)> =
            "Bugün sizlerle birlikte yeni bir oyuna başlıyoruz ve çok heyecanlıyım"
                .split(' ')
                .enumerate()
                .map(|(i, w)| (i as f64 * 0.4, w))
                .collect();
        place(&mut words, &mut edge, reading(0.0, 5.0, &said, true), None);
        let last = shown(&words).pop().unwrap();
        let rows: Vec<&str> = last.text.split('\n').collect();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.chars().count() <= ROW));
        assert!(last.text.ends_with("heyecanlıyım"));
        // A long pause starts over.
        place(
            &mut words,
            &mut edge,
            reading(10.0, 12.0, &[(10.0, "Tamam.")], true),
            None,
        );
        assert_eq!(shown(&words).pop().unwrap().text, "Tamam.");
    }

    #[test]
    fn instant_words_wait_until_two_readings_agree() {
        let mut before = (Vec::new(), 0);
        let first = steady(
            &mut before,
            whose(1.0, 2.0, &[(1.0, "merhaba"), (1.5, "nas")], false, true),
        );
        assert!(first.words.is_empty());
        // The next reading agrees on the first word and changes the second: only the first shows.
        let second = steady(
            &mut before,
            whose(1.0, 2.3, &[(1.0, "Merhaba"), (1.5, "nasıl")], false, true),
        );
        assert_eq!(texts_of(&second), ["Merhaba"]);
        let third = steady(
            &mut before,
            whose(
                1.0,
                2.6,
                &[(1.0, "merhaba"), (1.5, "nasıl"), (2.2, "sın")],
                false,
                true,
            ),
        );
        assert_eq!(texts_of(&third), ["merhaba", "nasıl"]);
        // Long after a word was said it is taken even though the readings never agreed.
        let fourth = steady(
            &mut before,
            whose(
                1.0,
                4.0,
                &[(1.0, "merhaba"), (1.5, "nasıl"), (2.2, "sınız")],
                false,
                true,
            ),
        );
        assert_eq!(texts_of(&fourth), ["merhaba", "nasıl", "sınız"]);
        // A shown word read differently now changes in place instead of going away.
        let fifth = steady(
            &mut before,
            whose(
                1.0,
                4.2,
                &[(1.0, "merhaba"), (1.5, "nasılsınız"), (2.2, "bugün")],
                false,
                true,
            ),
        );
        assert_eq!(texts_of(&fifth), ["merhaba", "nasılsınız", "bugün"]);
    }

    fn texts_of(reading: &Reading) -> Vec<&str> {
        reading.words.iter().map(|w| w.text.as_str()).collect()
    }

    #[test]
    fn instant_words_fill_in_after_whisper() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            whose(1.0, 2.0, &[(1.0, "merhaba"), (1.6, "nasıl")], false, true),
            None,
        );
        assert_eq!(texts(&words), ["merhaba", "nasıl"]);
        // Whisper read up to 1.5: its word replaces the guess there, the guess after it stays.
        place(
            &mut words,
            &mut edge,
            reading(1.0, 1.5, &[(1.0, "Merhaba,")], false),
            None,
        );
        assert_eq!(texts(&words), ["Merhaba,", "nasıl"]);
        // The streaming model's next reading repeats the stretch: only what lies after Whisper is taken.
        place(
            &mut words,
            &mut edge,
            whose(
                1.0,
                2.6,
                &[(1.0, "merhaba"), (1.6, "nasılsın"), (2.2, "bugün")],
                false,
                true,
            ),
            None,
        );
        assert_eq!(texts(&words), ["Merhaba,", "nasılsın", "bugün"]);
        place(
            &mut words,
            &mut edge,
            reading(
                1.0,
                2.8,
                &[(1.0, "Merhaba,"), (1.6, "nasılsın"), (2.2, "bugün?")],
                true,
            ),
            None,
        );
        assert_eq!(texts(&words), ["Merhaba,", "nasılsın", "bugün?"]);
        assert!(words.iter().all(|w| w.kind == Kind::Done));
    }

    #[test]
    fn translations_show_under_the_words() {
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            reading(
                0.0,
                3.0,
                &[(0.5, "Merhaba"), (1.0, "arkadaşlar."), (2.0, "Nasılsınız?")],
                true,
            ),
            None,
        );
        let all = sentences(&words);
        assert_eq!(all.len(), 2);
        assert!(all.iter().all(|s| s.done && s.closed));
        let lookup = |text: &str| match text {
            "Merhaba arkadaşlar." => Some("Hello friends.".to_owned()),
            _ => None,
        };
        let mut arrived = HashMap::new();
        arrived.insert("Merhaba arkadaşlar.".to_owned(), 0.8);
        let tr = translated(&words, &lookup, &arrived, &BTreeMap::new(), false);
        assert_eq!(tr.len(), 1);
        assert_eq!(
            (tr[0].start, tr[0].text.as_str()),
            (0.8, "\u{2}Hello friends.")
        );
        let both = merge(&shown(&words), &tr, true);
        let at = |t: f64| kciktv_player::cue_at(&both, t).map(|i| both[i].text.clone());
        assert_eq!(at(0.6).as_deref(), Some("Merhaba\n\u{2}"));
        assert_eq!(
            at(1.2).as_deref(),
            Some("Merhaba arkadaşlar.\n\u{2}Hello friends.")
        );
    }

    #[test]
    fn long_translations_show_in_pieces_and_stay_through_a_reread() {
        let long = "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen \
                    sixteen seventeen eighteen nineteen twenty";
        let parts = pieces(long, 60);
        assert!(parts.len() >= 2);
        assert!(parts.iter().all(|p| p.chars().count() <= 70));
        assert_eq!(parts.join(" "), long);

        // Whisper read the sentence again with another word: until its own translation comes, the old one stays.
        let mut words = Vec::new();
        let mut edge = f64::NEG_INFINITY;
        place(
            &mut words,
            &mut edge,
            reading(0.0, 2.0, &[(0.5, "Merhaba"), (1.0, "arkadaşlar.")], true),
            None,
        );
        let mut kept = BTreeMap::new();
        kept.insert(ms(0.45), "Hello friends.".to_owned());
        let none = |_: &str| None;
        let tr = translated(&words, &none, &HashMap::new(), &kept, false);
        assert_eq!(tr.len(), 1);
        assert_eq!(tr[0].text, "\u{2}Hello friends.");
        assert!(tr[0].end >= 1.3 + TRANSLATION_STAYS - 0.01);
    }

    #[test]
    fn local_servers_are_known() {
        assert!(is_local_url("http://localhost:11434/v1"));
        assert!(is_local_url("http://192.168.1.5:1234/v1"));
        assert!(!is_local_url("https://api.openai.com/v1"));
    }
}

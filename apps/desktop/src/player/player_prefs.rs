//! Player settings kept beyond [`crate::pages::settings`] in `<config dir>/KCIKTV/player.json`, read once and
//! written on every change; players pick changes up on their next tick.

use kciktv_player::{Denoise, Effects, Equalizer};
use serde::{Deserialize, Serialize};
use std::sync::{LazyLock, RwLock};

/// How hard a live stream is pulled back toward the live edge when it falls behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CatchUp {
    Off,
    /// Speeds up once 1.5 s more than the buffer is held.
    #[default]
    Low,
    /// Speeds up once 0.6 s more is held.
    High,
}

impl CatchUp {
    pub const ALL: [CatchUp; 3] = [CatchUp::Off, CatchUp::Low, CatchUp::High];

    /// Extra buffered seconds (beyond the minimum) that start and stop the speed-up.
    pub fn thresholds(self) -> Option<(f64, f64)> {
        match self {
            CatchUp::Off => None,
            CatchUp::Low => Some((1.5, 0.4)),
            CatchUp::High => Some((0.6, 0.2)),
        }
    }
}

/// Equalizer presets: pre-amp, then bass, low-mid, mid, high-mid, treble, in dB (Android's values less 30).
pub const EQ_PRESETS: [(&str, [f32; 6]); 8] = [
    ("Flat", [0., 0., 0., 0., 0., 0.]),
    ("Bass boost", [0., 16., 6., 0., 0., 4.]),
    ("Vocal", [0., -6., 2., 10., 14., 6.]),
    ("Pop", [0., 8., 4., 0., 4., 8.]),
    ("Rock", [0., 10., 6., -2., 6., 10.]),
    ("Jazz", [0., 6., 4., -4., 4., 6.]),
    ("Classical", [0., 8., 6., 4., 6., 8.]),
    ("Metal", [0., 12., 0., -6., 0., 12.]),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerPrefs {
    pub catch_up: CatchUp,
    /// Live streams play the sound only (the smallest rendition, its picture not decoded).
    pub audio_only: bool,
    /// Speed of past broadcasts and clips.
    pub speed: f64,
    pub eq_on: bool,
    /// Pre-amp then the five bands, dB.
    pub eq: [f32; 6],
    /// The preset the values came from, if they were not changed since.
    pub eq_preset: Option<String>,
    pub denoise: DenoiseLevel,
    /// The picture fills the player (cropped to cover it) instead of fitting inside it (letterboxed).
    pub fill: bool,
    /// A live stream moves to the pop-out window when the main window is minimized.
    pub auto_pop_out: bool,
    /// A chosen quality caps Auto, switched while playing without the picture stopping.
    pub dynamic_quality: bool,
    /// Which decoder streams opened from now on use.
    pub video_decoder: VideoDecoder,
    /// Where the mini player was dragged to: its gaps to the page's right and bottom edges (px). None: the corner.
    pub mini_place: Option<(f32, f32)>,
    pub captions: bool,
    /// Speech model id (`kciktv_captions::MODELS`); empty picks one for the computer.
    pub caption_model: String,
    /// Another speech model for some spoken languages: language code to model id.
    pub caption_models: std::collections::BTreeMap<String, String>,
    /// A language's streaming model writes words as they are said (`kciktv_captions::STREAMING`).
    pub caption_instant: bool,
    /// Spoken language code, or "auto" to detect it.
    pub caption_language: String,
    /// Recognize on the GPU when the CUDA helper ships.
    pub caption_gpu: bool,
    /// Light captions while a game runs: nothing on the GPU, little on the CPU.
    pub caption_game_mode: GameMode,
    pub caption_size: CaptionSize,
    /// How captions look and where they sit.
    pub caption_style: CaptionStyle,
    pub translate: bool,
    /// Language code to translate into; empty: the app's language.
    pub translate_to: String,
    pub translate_show: TranslateShow,
    pub translate_engine: TranslateEngine,
    /// The built-in engine's model id (`translate::LOCAL_MODELS`); empty picks one for the computer.
    pub translate_model: String,
    /// An OpenAI-compatible server (Ollama, LM Studio, OpenAI, OpenRouter…): its base URL and model.
    pub translate_api_url: String,
    pub translate_api_model: String,
    /// API keys by engine, sealed by the vault.
    pub translate_keys: std::collections::BTreeMap<String, String>,
}

/// Who decodes the picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoDecoder {
    /// The graphics card, the processor for what it turns down.
    #[default]
    Auto,
    Hardware,
    Software,
}

impl VideoDecoder {
    pub const ALL: [VideoDecoder; 3] = [VideoDecoder::Auto, VideoDecoder::Hardware, VideoDecoder::Software];

    pub fn player(self) -> kciktv_player::VideoDecoding {
        match self {
            VideoDecoder::Auto => kciktv_player::VideoDecoding::Auto,
            VideoDecoder::Hardware => kciktv_player::VideoDecoding::Hardware,
            VideoDecoder::Software => kciktv_player::VideoDecoding::Software,
        }
    }
}

/// When captions and local translation go light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameMode {
    /// While another app fills a screen in front (a game).
    #[default]
    Auto,
    On,
    Off,
}

/// What a translated caption shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslateShow {
    /// The words as said, and the translation under them.
    #[default]
    Both,
    Translation,
}

/// Who translates captions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslateEngine {
    /// A model on this computer, run by the app (llama.cpp).
    #[default]
    Local,
    /// Any server speaking OpenAI's chat API: Ollama, LM Studio, OpenAI, OpenRouter, Groq…
    Openai,
    Deepl,
    Google,
}

impl TranslateEngine {
    pub const ALL: [TranslateEngine; 4] = [
        TranslateEngine::Local,
        TranslateEngine::Openai,
        TranslateEngine::Deepl,
        TranslateEngine::Google,
    ];

    pub fn id(self) -> &'static str {
        match self {
            TranslateEngine::Local => "local",
            TranslateEngine::Openai => "openai",
            TranslateEngine::Deepl => "deepl",
            TranslateEngine::Google => "google",
        }
    }
}

/// How large captions are drawn, relative to the player's height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CaptionSize {
    pub const ALL: [CaptionSize; 3] = [CaptionSize::Small, CaptionSize::Medium, CaptionSize::Large];

    /// Text height as a share of the player's height.
    pub fn share(self) -> f32 {
        match self {
            CaptionSize::Small => 0.036,
            CaptionSize::Medium => 0.045,
            CaptionSize::Large => 0.056,
        }
    }
}

/// How captions look and where they sit on the picture.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptionStyle {
    /// Text size, times the one [`CaptionSize`] gives (0.5–2.5).
    pub scale: f32,
    /// Colours, 0xRRGGBB.
    pub text: u32,
    pub translation: u32,
    pub background: u32,
    /// The background's opacity (0: none).
    pub opacity: f32,
    pub edge: CaptionEdge,
    pub bold: bool,
    /// Rows lined up on the left, the middle or the right.
    pub align: CaptionAlign,
    /// Centred captions sit in a fixed-width box filled from the left, so rows don't shift sideways with each word.
    pub steady: bool,
    /// Where the box sits in the room it has (0: left/top edge, 1: right/bottom edge).
    pub x: f32,
    pub y: f32,
}

impl Default for CaptionStyle {
    fn default() -> Self {
        CaptionStyle {
            scale: 1.0,
            text: 0xFFFFFF,
            translation: 0xFFD866,
            background: 0x000000,
            opacity: 0.74,
            edge: CaptionEdge::None,
            bold: false,
            align: CaptionAlign::Center,
            steady: true,
            x: 0.5,
            y: 1.0,
        }
    }
}

/// How caption rows line up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// A line around the letters, for captions without a background.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptionEdge {
    #[default]
    None,
    Shadow,
    Outline,
}

/// [`Denoise`] as saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DenoiseLevel {
    #[default]
    Off,
    Low,
    Medium,
    High,
    VoiceFocus,
}

impl DenoiseLevel {
    pub const ALL: [DenoiseLevel; 5] = [
        DenoiseLevel::Off,
        DenoiseLevel::Low,
        DenoiseLevel::Medium,
        DenoiseLevel::High,
        DenoiseLevel::VoiceFocus,
    ];

    pub fn player(self) -> Denoise {
        match self {
            DenoiseLevel::Off => Denoise::Off,
            DenoiseLevel::Low => Denoise::Low,
            DenoiseLevel::Medium => Denoise::Medium,
            DenoiseLevel::High => Denoise::High,
            DenoiseLevel::VoiceFocus => Denoise::VoiceFocus,
        }
    }

    pub fn label(self) -> &'static str {
        self.player().label()
    }
}

impl Default for PlayerPrefs {
    fn default() -> Self {
        PlayerPrefs {
            catch_up: CatchUp::Low,
            audio_only: false,
            speed: 1.0,
            eq_on: false,
            eq: [0.; 6],
            eq_preset: Some("Flat".into()),
            denoise: DenoiseLevel::Off,
            fill: false,
            auto_pop_out: false,
            dynamic_quality: true,
            video_decoder: VideoDecoder::Auto,
            mini_place: None,
            captions: false,
            caption_model: String::new(),
            caption_models: Default::default(),
            caption_instant: true,
            caption_language: "auto".into(),
            caption_gpu: true,
            caption_game_mode: GameMode::Auto,
            caption_size: CaptionSize::Medium,
            caption_style: CaptionStyle::default(),
            translate: false,
            translate_to: String::new(),
            translate_show: TranslateShow::Both,
            translate_engine: TranslateEngine::Local,
            translate_model: String::new(),
            translate_api_url: "http://localhost:11434/v1".into(),
            translate_api_model: String::new(),
            translate_keys: Default::default(),
        }
    }
}

impl PlayerPrefs {
    /// The sound effects these ask for.
    pub fn effects(&self) -> Effects {
        let equalizer = self.eq_on.then(|| Equalizer {
            preamp_db: self.eq[0],
            bands_db: [self.eq[1], self.eq[2], self.eq[3], self.eq[4], self.eq[5]],
        });
        Effects {
            equalizer,
            denoise: self.denoise.player(),
        }
    }
}

static PREFS: LazyLock<RwLock<PlayerPrefs>> = LazyLock::new(|| {
    let prefs = read().unwrap_or_default();
    kciktv_player::set_video_decoding(prefs.video_decoder.player());
    RwLock::new(prefs)
});

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("player.json"))
}

fn read() -> Option<PlayerPrefs> {
    let text = std::fs::read_to_string(path()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn get() -> PlayerPrefs {
    PREFS.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Changes the settings now and saves them a moment later, once (a slider dragged writes the file once).
pub fn update_soon(change: impl FnOnce(&mut PlayerPrefs)) {
    static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    change(&mut PREFS.write().unwrap_or_else(|e| e.into_inner()));
    if !PENDING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        let _ = std::thread::Builder::new()
            .name("player prefs".into())
            .spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(800));
                PENDING.store(false, std::sync::atomic::Ordering::SeqCst);
                save(&get());
            });
    }
}

pub fn update(change: impl FnOnce(&mut PlayerPrefs)) {
    let (before, saved) = {
        let mut prefs = PREFS.write().unwrap_or_else(|e| e.into_inner());
        let before = (prefs.speed, prefs.captions, prefs.translate);
        change(&mut prefs);
        (before, prefs.clone())
    };
    kciktv_player::set_video_decoding(saved.video_decoder.player());
    count_features(before, &saved);
    save(&saved);
}

/// Usage counts for player features turned on, named as on Android.
fn count_features((speed, captions, translate): (f64, bool, bool), now: &PlayerPrefs) {
    use crate::system::analytics::feature;
    if (now.speed - speed).abs() > 1e-3 {
        feature(format!("playback_speed_{}x", now.speed));
    }
    if now.captions && !captions {
        feature("captions_on");
    }
    if now.translate && !translate {
        feature("translate_on");
    }
}

fn save(saved: &PlayerPrefs) {
    if let (Some(path), Ok(text)) = (path(), serde_json::to_string_pretty(&saved)) {
        if let Err(e) = std::fs::write(&path, text) {
            log::warn!("player settings not saved: {e}");
        }
    }
}

pub fn effects() -> Effects {
    get().effects()
}

pub fn apply_preset(name: &str) {
    if let Some((_, values)) = EQ_PRESETS.iter().find(|(n, _)| *n == name) {
        update(|p| {
            p.eq = *values;
            p.eq_on = true;
            p.eq_preset = Some(name.to_string());
        });
    }
}

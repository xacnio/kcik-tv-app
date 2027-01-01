//! Settings, saved as JSON in `<config dir>/KCIKTV/settings.json` and read everywhere through [`get`],
//! plus the settings page.

mod appearance;
mod caption_look_ui;
mod captions_ui;
mod security;
mod storage_ui;

use crate::system::i18n::t;
use crate::player::player_prefs::{CatchUp, DenoiseLevel, VideoDecoder};
use crate::root::{Root, Route, go};
use crate::{system::rt, account::session, ui::theme, ui, ui::widgets};
use gpui::{
    AnimationExt, AnyElement, App, ClickEvent, Context, Entity, FontWeight, IntoElement,
    ParentElement, Render, ScrollHandle, SharedString, Styled, Subscription, WeakEntity, Window,
    div, prelude::*, px,
};
use gpui_component::IndexPath;
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::select::{Select, SelectEvent, SelectState};
use gpui_component::slider::{Slider, SliderEvent, SliderState};
use gpui_component::switch::Switch;
use kciktv_core::http::{ProxyKind, ProxyScope};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{LazyLock, RwLock};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Settings {
    /// The tallest rendition to play (0: no limit).
    pub max_height: i32,
    /// Live buffer before playback, in ms (lower: less latency, more stalls).
    pub live_buffer_ms: u64,
    pub volume: f32,
    pub muted: bool,
    pub chat_font_size: f32,
    pub chat_timestamps: bool,
    /// ISO 639-1 codes the directory is filtered to; empty: all.
    pub languages: Vec<String>,
    pub proxy: kciktv_core::ProxySettings,
    pub chat: ChatPrefs,
}

/// Chat options beyond text size and timestamps, saved as one object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatPrefs {
    pub timestamp_seconds: bool,
    /// Emote height as a multiple of the normal size.
    pub emote_scale: f32,
    /// Kept for older files; `animation` decides.
    pub fade_in: bool,
    pub animation: EntryAnimation,
    pub animated_emotes: bool,
    /// Animate subscriber badges that are GIFs.
    pub subscriber_badges_animated: bool,
    /// Chat emotes float up over the video.
    pub floating_emotes: bool,
    /// How often new lines are drawn, in ms.
    pub refresh_ms: u64,
    /// Repeats of the same emote collapse into one line with "x5".
    pub emote_combos: bool,
    /// A row of recently used emotes above the message box.
    pub quick_emotes: bool,
    pub highlight_own: bool,
    pub highlight_mentions: bool,
    pub highlight_mods: bool,
    pub highlight_vips: bool,
    pub highlight_ogs: bool,
    /// Highlights use the sender's name colour (else fixed colours per kind).
    pub highlight_name_color: bool,
    /// Highlighted lines get a tinted background, not only a stripe.
    pub highlight_fill: bool,
    /// A Windows notification when mentioned while the window is in the background.
    pub mention_toast: bool,
    pub mention_sound: bool,
    /// A new random name colour after each message sent.
    pub random_name_color: bool,
    /// Active chatters: grouped by `role`, `badge`, `alpha` or `none`; sorted by `messages`, `name`,
    /// `level` or `recent`.
    pub chatters_grouping: String,
    pub chatters_sort: String,
    pub chatters_sort_desc: bool,
    /// Links to these domains (and subdomains) open without asking.
    pub trusted_domains: Vec<String>,
    /// Animate the quick emote bar (else first frames).
    pub quick_emotes_animated: bool,
    /// Max frames per second for animated emotes (15, 30 or 60).
    pub emote_fps: u32,
    /// Your name without `@` in a message counts as a mention.
    pub nick_detection: bool,
    /// Kicks gifts pinned in a strip over the chat.
    pub show_pinned_gifts: bool,
    /// The top sub and KICKs gifters leaderboard over the chat.
    pub show_leaderboard: bool,
    /// The leaderboard is expanded (else one line).
    pub leaderboard_open: bool,
    /// Channel slugs whose subscriber emotes moderators get in the emote picker.
    pub mod_emote_channels: Vec<String>,
}

impl Default for ChatPrefs {
    fn default() -> Self {
        ChatPrefs {
            timestamp_seconds: false,
            emote_scale: 1.0,
            fade_in: true,
            animation: EntryAnimation::Fade,
            animated_emotes: true,
            subscriber_badges_animated: true,
            floating_emotes: false,
            refresh_ms: 120,
            emote_combos: true,
            quick_emotes: true,
            highlight_own: true,
            highlight_mentions: true,
            highlight_mods: false,
            highlight_vips: false,
            highlight_ogs: false,
            highlight_name_color: true,
            highlight_fill: true,
            mention_toast: true,
            mention_sound: false,
            random_name_color: false,
            chatters_grouping: "role".into(),
            chatters_sort: "messages".into(),
            chatters_sort_desc: true,
            trusted_domains: [
                "kick.com",
                "youtube.com",
                "youtu.be",
                "twitch.tv",
                "x.com",
                "twitter.com",
                "github.com",
            ]
            .iter()
            .map(|d| d.to_string())
            .collect(),
            quick_emotes_animated: true,
            emote_fps: 30,
            nick_detection: false,
            show_pinned_gifts: true,
            show_leaderboard: true,
            leaderboard_open: false,
            mod_emote_channels: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryAnimation {
    None,
    #[default]
    Fade,
    /// Older files say "slide".
    #[serde(alias = "slide")]
    SlideLeft,
    SlideRight,
    SlideBottom,
    SlideTop,
    Bounce,
    Typewriter,
    Curtain,
    Expand,
    Flash,
}

impl EntryAnimation {
    /// Every animation with its name, in picker order.
    pub fn options() -> Vec<(EntryAnimation, SharedString)> {
        vec![
            (EntryAnimation::None, crate::system::i18n::t("animation_none")),
            (EntryAnimation::Fade, crate::system::i18n::t("animation_fade_in")),
            (
                EntryAnimation::SlideLeft,
                crate::system::i18n::t("animation_slide_left"),
            ),
            (
                EntryAnimation::SlideRight,
                crate::system::i18n::t("animation_slide_right"),
            ),
            (
                EntryAnimation::SlideBottom,
                crate::system::i18n::t("animation_slide_bottom"),
            ),
            (
                EntryAnimation::SlideTop,
                crate::system::i18n::t("animation_slide_top"),
            ),
            (EntryAnimation::Bounce, crate::system::i18n::t("animation_bounce")),
            (
                EntryAnimation::Typewriter,
                crate::system::i18n::t("animation_typewriter"),
            ),
            (EntryAnimation::Curtain, crate::system::i18n::t("animation_curtain")),
            (EntryAnimation::Expand, crate::system::i18n::t("animation_expand")),
            (EntryAnimation::Flash, crate::system::i18n::t("animation_flash")),
        ]
    }
}

impl ChatPrefs {
    fn sanitized(mut self) -> Self {
        let d = ChatPrefs::default();
        // Older files only had the fade switch.
        if !self.fade_in && self.animation == EntryAnimation::Fade {
            self.animation = EntryAnimation::None;
        }
        if !self.emote_scale.is_finite() {
            self.emote_scale = d.emote_scale;
        }
        self.emote_scale = self.emote_scale.clamp(0.6, 3.0);
        self.refresh_ms = self.refresh_ms.clamp(16, 2_000);
        if ![15, 30, 60].contains(&self.emote_fps) {
            self.emote_fps = d.emote_fps;
        }
        self
    }

    /// Whether `host` (as [`links::host`](crate::chat::chat_view::links::host) gives it) is a trusted domain
    /// or under one.
    pub fn trusts(&self, host: &str) -> bool {
        let host = host.trim_start_matches("www.").to_lowercase();
        if host.is_empty() {
            return false;
        }
        self.trusted_domains.iter().any(|d| {
            // Typed in by hand: an IDN is compared as the punycode hosts are read as.
            let d = d.trim().trim_start_matches("www.").to_lowercase();
            let d = url::Url::parse(&format!("https://{d}/"))
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or(d);
            !d.is_empty() && (host == d || host.ends_with(&format!(".{d}")))
        })
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            max_height: 0,
            live_buffer_ms: 1_500,
            volume: 1.0,
            muted: false,
            chat_font_size: 14.,
            chat_timestamps: false,
            languages: Vec::new(),
            proxy: Default::default(),
            chat: ChatPrefs::default(),
        }
    }
}

static SETTINGS: LazyLock<RwLock<Settings>> = LazyLock::new(Default::default);
/// Bumped on every change, so views can cache what they read until it moves.
static GENERATION: AtomicU64 = AtomicU64::new(1);

pub fn get() -> Settings {
    SETTINGS.read().unwrap().clone()
}

/// Changes with every [`update`] and the load at start.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

/// Changes the settings and saves them shortly after, off the UI thread.
pub fn update(change: impl FnOnce(&mut Settings)) {
    change(&mut SETTINGS.write().unwrap());
    GENERATION.fetch_add(1, Ordering::Relaxed);
    schedule_save();
}

/// The JSON shape on disk; the proxy password is sealed by the vault like the sign-in token.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    max_height: i32,
    live_buffer_ms: u64,
    volume: f32,
    muted: bool,
    chat_font_size: f32,
    chat_timestamps: bool,
    languages: Vec<String>,
    proxy_enabled: bool,
    /// `http` or `socks5`.
    proxy_kind: String,
    /// `critical` or `all`.
    proxy_scope: String,
    proxy_host: String,
    proxy_port: u16,
    proxy_username: Option<String>,
    proxy_password_sealed: Option<String>,
    chat: ChatPrefs,
}

impl Default for Stored {
    fn default() -> Self {
        Stored::from(&Settings::default())
    }
}

impl From<&Settings> for Stored {
    fn from(s: &Settings) -> Self {
        Stored {
            max_height: s.max_height,
            live_buffer_ms: s.live_buffer_ms,
            volume: s.volume,
            muted: s.muted,
            chat_font_size: s.chat_font_size,
            chat_timestamps: s.chat_timestamps,
            languages: s.languages.clone(),
            proxy_enabled: s.proxy.enabled,
            proxy_kind: match s.proxy.kind {
                ProxyKind::Http => "http".into(),
                ProxyKind::Socks5 => "socks5".into(),
            },
            proxy_scope: match s.proxy.scope {
                ProxyScope::Critical => "critical".into(),
                ProxyScope::All => "all".into(),
            },
            proxy_host: s.proxy.host.clone(),
            proxy_port: s.proxy.port,
            proxy_username: s.proxy.username.clone().filter(|u| !u.is_empty()),
            proxy_password_sealed: match s.proxy.password.as_deref().filter(|p| !p.is_empty()) {
                Some(p) => crate::account::vault::seal_str(crate::account::vault::purpose::PROXY_PASSWORD, p),
                // Still sealed while the vault is locked: kept as it was.
                None => PENDING_PROXY_PASSWORD.read().unwrap().clone(),
            },
            chat: s.chat.clone(),
        }
    }
}

impl Stored {
    fn into_settings(self) -> Settings {
        let d = Settings::default();
        Settings {
            max_height: self.max_height.max(0),
            live_buffer_ms: self.live_buffer_ms.clamp(200, 30_000),
            volume: if self.volume.is_finite() {
                self.volume.clamp(0., 1.)
            } else {
                d.volume
            },
            muted: self.muted,
            chat_font_size: if self.chat_font_size.is_finite() {
                self.chat_font_size.clamp(10., 28.)
            } else {
                d.chat_font_size
            },
            chat_timestamps: self.chat_timestamps,
            languages: self.languages,
            proxy: kciktv_core::ProxySettings {
                enabled: self.proxy_enabled,
                kind: if self.proxy_kind.eq_ignore_ascii_case("http") {
                    ProxyKind::Http
                } else {
                    ProxyKind::Socks5
                },
                scope: if self.proxy_scope.eq_ignore_ascii_case("all") {
                    ProxyScope::All
                } else {
                    ProxyScope::Critical
                },
                host: self.proxy_host,
                port: self.proxy_port,
                username: self.proxy_username,
                password: self
                    .proxy_password_sealed
                    .as_deref()
                    .and_then(open_proxy_password),
            },
            chat: self.chat.sanitized(),
        }
    }
}

fn path() -> Option<std::path::PathBuf> {
    Some(crate::system::secret::config_dir()?.join("settings.json"))
}

/// The proxy password as read while the vault was locked; it opens on [`vault_opened`].
static PENDING_PROXY_PASSWORD: RwLock<Option<String>> = RwLock::new(None);
/// The password was in the pre-vault format: save it again, sealed.
static PROXY_PASSWORD_LEGACY: AtomicBool = AtomicBool::new(false);

fn open_proxy_password(sealed: &str) -> Option<String> {
    if !crate::account::vault::is_sealed(sealed) {
        PROXY_PASSWORD_LEGACY.store(true, Ordering::Relaxed);
        return crate::system::secret::legacy_open_string(sealed);
    }
    if !crate::account::vault::is_open() {
        *PENDING_PROXY_PASSWORD.write().unwrap() = Some(sealed.to_string());
        return None;
    }
    crate::account::vault::open_str(crate::account::vault::purpose::PROXY_PASSWORD, sealed)
}

/// The app lock was passed: the proxy gets its password and is applied.
pub fn vault_opened() {
    if crate::system::wireguard::locked() {
        crate::system::wireguard::vault_opened();
        apply_proxy();
    }
    let pending = PENDING_PROXY_PASSWORD.write().unwrap().take();
    if let Some(password) =
        pending.and_then(|p| crate::account::vault::open_str(crate::account::vault::purpose::PROXY_PASSWORD, &p))
    {
        SETTINGS.write().unwrap().proxy.password = Some(password);
        GENERATION.fetch_add(1, Ordering::Relaxed);
        apply_proxy();
    }
    if PROXY_PASSWORD_LEGACY.swap(false, Ordering::Relaxed) {
        log::info!("moving the proxy password into the vault");
        schedule_save();
    }
}

/// Forgets the proxy password after a vault reset (it can no longer be opened).
pub fn forget_proxy_password() {
    crate::system::wireguard::forget();
    *PENDING_PROXY_PASSWORD.write().unwrap() = None;
    update(|s| s.proxy.password = None);
    apply_proxy();
}

/// Reads the saved settings and applies the proxy, before any request. With the app lock on, the
/// proxy password waits for [`vault_opened`].
pub fn load() {
    if let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
        match serde_json::from_str::<Stored>(&text) {
            Ok(stored) => {
                *SETTINGS.write().unwrap() = stored.into_settings();
                GENERATION.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => log::warn!("settings.json unreadable, using defaults: {e}"),
        }
    }
    apply_proxy();
}

/// Hands the proxy to the shared HTTP client and to the live stream reader.
pub fn apply_proxy() -> Option<String> {
    let proxy = effective_proxy();
    let stream_proxy = proxy.is_configured().then(|| stream_proxy_url(&proxy));
    if let Err(e) = kciktv_hls::set_proxy(stream_proxy.as_deref()) {
        log::warn!("proxy not applied to streams: {e}");
    }
    match rt::http().set_proxy(proxy) {
        Ok(()) => None,
        Err(e) => {
            log::warn!("proxy not applied: {e}");
            Some(e.to_string())
        }
    }
}

/// The effective proxy: with WireGuard chosen, the tunnel's local SOCKS5 (started on demand).
fn effective_proxy() -> kciktv_core::ProxySettings {
    let proxy = get().proxy;
    if !(proxy.enabled && crate::system::wireguard::selected()) {
        crate::system::wireguard::stop();
        return proxy;
    }
    match crate::system::wireguard::port() {
        Some(port) => kciktv_core::ProxySettings {
            enabled: true,
            kind: ProxyKind::Socks5,
            scope: proxy.scope,
            host: "127.0.0.1".into(),
            port,
            username: None,
            password: None,
        },
        None => kciktv_core::ProxySettings {
            enabled: false,
            ..proxy
        },
    }
}

/// `socks5://[user:pass@]host:port` or `http://[user:pass@]host:port`, for the stream reader.
fn stream_proxy_url(p: &kciktv_core::ProxySettings) -> String {
    let scheme = if p.kind == ProxyKind::Http {
        "http"
    } else {
        "socks5"
    };
    let auth = match p.username.as_deref().filter(|u| !u.is_empty()) {
        Some(user) => format!(
            "{}:{}@",
            urlencoding::encode(user),
            urlencoding::encode(p.password.as_deref().unwrap_or(""))
        ),
        None => String::new(),
    };
    format!("{scheme}://{auth}{}:{}", p.host.trim(), p.port)
}

/// Whether a live stream goes through the proxy: all in `all` scope, else only region-blocked ones.
pub fn stream_via_proxy(restricted: bool) -> bool {
    let p = rt::http().proxy();
    p.is_configured() && (p.scope == ProxyScope::All || restricted)
}

/// The section the next settings page opens on.
static OPEN_SECTION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn open_on_about() {
    let at = SECTIONS
        .iter()
        .position(|s| *s == Section::About)
        .unwrap_or(0);
    OPEN_SECTION.store(at, Ordering::Relaxed);
}

/// Opens settings on Captions, where the models download.
pub fn open_captions(cx: &mut gpui::App) {
    let at = SECTIONS
        .iter()
        .position(|s| *s == Section::Captions)
        .unwrap_or(0);
    OPEN_SECTION.store(at, Ordering::Relaxed);
    crate::root::open_settings(cx);
}

static SAVE_PENDING: AtomicBool = AtomicBool::new(false);

/// Saves the latest settings a moment later, so a volume drag writes once.
fn schedule_save() {
    if SAVE_PENDING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(400));
        SAVE_PENDING.store(false, Ordering::Release);
        save_now();
    });
}

fn save_now() {
    let Some(path) = path() else { return };
    let stored = Stored::from(&get());
    match serde_json::to_vec_pretty(&stored) {
        Ok(bytes) => {
            if let Err(e) = crate::system::secret::write_private(&path, &bytes) {
                log::warn!("saving settings failed: {e}");
            }
        }
        Err(e) => log::warn!("settings not encodable: {e}"),
    }
}

/// `tx!("key", "English")`: the UI text for `key`; the English is its source in `i18n/desktop.*.json`.
macro_rules! tx {
    ($key:literal, $en:literal) => {
        crate::system::i18n::t($key)
    };
}

/// [`tx!`] with Android-style placeholders filled from the arguments.
macro_rules! txf {
    ($key:literal, $en:literal, $($arg:expr),+ $(,)?) => {
        crate::system::i18n::tf($key, &[$(&$arg as &dyn std::fmt::Display),+])
    };
}

// After the macros, which they use.
mod third_party;
mod wireguard_ui;

/// The proxy kind as settings show it: an address (SOCKS5 or HTTP), or the in-app WireGuard tunnel.
#[derive(Clone, Copy, PartialEq)]
enum ConnKind {
    Socks5,
    Http,
    WireGuard,
}

const QUALITIES: &[i32] = &[0, 1080, 720, 480, 360, 160];
/// Equalizer band range in dB, as in the player's sound panel.
const EQ_RANGE: f32 = 20.;
const EQ_BANDS: [&str; 6] = [
    "eq_pre_amp",
    "player_eq_bass",
    "player_eq_low_mid",
    "player_eq_mid",
    "player_eq_high_mid",
    "player_eq_treble",
];
const BUFFERS: &[u64] = &[500, 1_000, 1_500, 3_000, 6_000];
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("es", "Spanish"),
    ("pt", "Portuguese"),
    ("de", "German"),
    ("fr", "French"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("ru", "Russian"),
    ("it", "Italian"),
    ("pl", "Polish"),
    ("nl", "Dutch"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
];

/// The page's sections, in order.
#[derive(Clone, Copy, PartialEq)]
enum Section {
    Account,
    Security,
    App,
    Appearance,
    Playback,
    Sound,
    Captions,
    Storage,
    Chat,
    Highlights,
    Notifications,
    Links,
    Directory,
    Proxy,
    ThirdParty,
    Advanced,
    About,
}

const SECTIONS: [Section; 17] = [
    Section::Account,
    Section::Security,
    Section::App,
    Section::Appearance,
    Section::Playback,
    Section::Sound,
    Section::Captions,
    Section::Storage,
    Section::Chat,
    Section::Highlights,
    Section::Notifications,
    Section::Links,
    Section::Directory,
    Section::Proxy,
    Section::ThirdParty,
    Section::Advanced,
    Section::About,
];

impl Section {
    fn icon(self) -> &'static str {
        match self {
            Section::Account => "circle-user",
            Section::Security => "shield",
            Section::App => "monitor",
            Section::Appearance => "palette",
            Section::Playback => "circle-play",
            Section::Sound => "sliders-horizontal",
            Section::Captions => "captions",
            Section::Storage => "hard-drive",
            Section::Chat => "message-square",
            Section::Highlights => "sparkles",
            Section::Notifications => "bell",
            Section::Links => "link",
            Section::Directory => "compass",
            Section::Proxy => "globe",
            Section::ThirdParty => "puzzle",
            Section::Advanced => "settings-2",
            Section::About => "info",
        }
    }

    fn title(self) -> SharedString {
        match self {
            Section::Account => tx!("settings_account", "Account"),
            Section::Security => tx!("settings_security", "Security"),
            Section::App => tx!("settings_app", "App"),
            Section::Appearance => tx!("settings_appearance", "Appearance"),
            Section::Playback => tx!("settings_playback", "Playback"),
            Section::Sound => tx!("settings_sound", "Sound"),
            Section::Captions => t("captions_title"),
            Section::Storage => t("storage_title"),
            Section::Chat => tx!("settings_chat", "Chat"),
            Section::Highlights => tx!("settings_highlights", "Chat highlights"),
            Section::Notifications => tx!("settings_notifications", "Notifications"),
            Section::Links => tx!("settings_links", "Links"),
            Section::Directory => tx!("settings_directory", "Directory"),
            Section::Proxy => tx!("settings_proxy", "Proxy"),
            Section::ThirdParty => t("settings_extensions"),
            Section::Advanced => tx!("settings_advanced", "Advanced"),
            Section::About => tx!("settings_about", "About"),
        }
    }

    fn caption(self) -> SharedString {
        match self {
            Section::Account => tx!(
                "settings_account_caption",
                "Your Kick account on this computer."
            ),
            Section::Security => tx!(
                "settings_security_caption",
                "How your sign-ins are encrypted, and the app lock."
            ),
            Section::App => tx!("settings_app_caption", "Language, the tray and updates."),
            Section::Appearance => tx!(
                "settings_appearance_caption",
                "The accent colour and the background."
            ),
            Section::Playback => tx!(
                "settings_playback_caption",
                "Quality, latency and speed of streams and videos."
            ),
            Section::Sound => tx!(
                "settings_sound_caption",
                "Equalizer and noise reduction (also in the player's gear menu)."
            ),
            Section::Captions => t("captions_section_caption"),
            Section::Storage => t("storage_caption"),
            Section::Chat => tx!("settings_chat_caption", "How messages look and move."),
            Section::Highlights => tx!(
                "settings_highlights_caption",
                "Make some messages stand out."
            ),
            Section::Notifications => tx!(
                "settings_notifications_caption",
                "Channels going live, and mentions in chat."
            ),
            Section::Links => tx!(
                "settings_links_caption",
                "What happens when you click a link in chat."
            ),
            Section::Directory => tx!(
                "settings_directory_caption",
                "Which streams Home and Browse show."
            ),
            Section::Proxy => tx!(
                "settings_proxy_caption",
                "For regions where Kick is blocked."
            ),
            Section::ThirdParty => t("settings_extensions_desc"),
            Section::Advanced => tx!(
                "settings_advanced_caption",
                "The cache, trusted links and Kick's website."
            ),
            Section::About => tx!("settings_about_caption", "Version and credits."),
        }
    }
}

pub struct SettingsPage {
    root: WeakEntity<Root>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    proxy_note: Option<(SharedString, bool)>,
    testing: bool,
    wireguard_tick: bool,
    captions_tick: bool,
    /// "Delete all" in Storage was pressed once; the next press deletes.
    storage_confirm: bool,
    domain: Entity<InputState>,
    /// Input for adding a "mod emote channels" entry.
    mod_channel: Entity<InputState>,
    font: Entity<SliderState>,
    eq: Vec<Entity<SliderState>>,
    ui_language: Entity<SelectState<Vec<SharedString>>>,
    scroll: ScrollHandle,
    /// Only the section picked in the navigation is shown.
    section: usize,
    /// Windows refused the last kciktv:// link change.
    links_failed: bool,
    security: security::Security,
    appearance: appearance::AppearanceUi,
    translate: captions_ui::TranslateUi,
    caption_look: caption_look_ui::CaptionLookUi,
    /// Made when first shown.
    about: Option<Entity<crate::pages::about::AboutPage>>,
    lang_generation: u64,
    /// Approving a TV's sign-in.
    tv: Entity<crate::account::tv_approve::TvApprove>,
    advanced_note: Option<SharedString>,
    third_party_note: Option<SharedString>,
    _subs: Vec<Subscription>,
}

/// The next settings page opens on Account ([`open_account`]).
static SHOW_ACCOUNT: AtomicBool = AtomicBool::new(false);

/// Opens settings on Account, where a TV's sign-in is approved.
pub fn open_account(root: &WeakEntity<Root>, cx: &mut App) {
    SHOW_ACCOUNT.store(true, Ordering::Release);
    go(root, Route::Settings, cx);
    cx.refresh_windows();
}

/// Clears cached pictures (memory and disk) and seek previews; returns how many pictures went.
fn clear_cache(window: &mut Window, cx: &mut App) -> usize {
    let count = crate::ui::images::clear(window, cx);
    crate::player::seek_thumbs::clear(cx);
    crate::ui::backdrop::clear(cx);
    if let Some(dir) = dirs::cache_dir().map(|d| d.join(crate::system::secret::app_dir_name()).join("avatars")) {
        if dir.exists() {
            if let Err(e) = std::fs::remove_dir_all(&dir) {
                log::warn!("clearing the avatar cache failed: {e}");
            }
        }
    }
    count
}

/// The UI language choices: follow the system, then every language by its own name.
fn language_items() -> Vec<SharedString> {
    std::iter::once(tx!("settings_language_system", "System default"))
        .chain(
            crate::system::i18n::LANGUAGES
                .iter()
                .map(|(_, name)| SharedString::from(*name)),
        )
        .collect()
}

fn language_index() -> usize {
    crate::system::i18n::saved_choice()
        .and_then(|code| crate::system::i18n::LANGUAGES.iter().position(|(c, _)| *c == code))
        .map(|i| i + 1)
        .unwrap_or(0)
}

impl SettingsPage {
    /// Switches an open settings page to the section asked for with [`open_on_about`].
    pub fn take_open_section(&mut self, cx: &mut Context<Self>) {
        self.section = OPEN_SECTION.swap(0, Ordering::Relaxed);
        cx.notify();
    }

    pub fn new(root: WeakEntity<Root>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let p = get().proxy;
        let host = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("proxy.example.com")
                .default_value(p.host.clone())
        });
        let port = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1080")
                .default_value(if p.port == 0 {
                    String::new()
                } else {
                    p.port.to_string()
                })
        });
        let optional = tx!("settings_optional", "optional");
        let user = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(optional.clone())
                .default_value(p.username.clone().unwrap_or_default())
        });
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(optional.clone())
                .masked(true)
                .default_value(p.password.clone().unwrap_or_default())
        });
        let mut subs = Vec::new();
        for input in [&host, &port, &user, &password] {
            subs.push(cx.subscribe_in(
                input,
                window,
                |this, _, event: &InputEvent, _window, cx| {
                    if let InputEvent::PressEnter { .. } = event {
                        this.apply_proxy_fields(cx);
                    }
                },
            ));
        }
        let domain = cx.new(|cx| InputState::new(window, cx).placeholder("example.com"));
        subs.push(cx.subscribe_in(
            &domain,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_domain(window, cx);
                }
            },
        ));
        let mod_channel = cx.new(|cx| InputState::new(window, cx).placeholder("channel"));
        subs.push(cx.subscribe_in(
            &mod_channel,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    this.add_mod_channel(window, cx);
                }
            },
        ));
        let font = cx.new(|_| {
            SliderState::new()
                .min(10.)
                .max(24.)
                .step(1.)
                .default_value(get().chat_font_size)
        });
        subs.push(cx.subscribe(&font, |_, _, event: &SliderEvent, cx| {
            let SliderEvent::Change(value) = event;
            let size = value.start().round().clamp(10., 24.);
            if (get().chat_font_size - size).abs() > 0.1 {
                update(|s| s.chat_font_size = size);
                cx.notify();
            }
        }));
        let mut eq = Vec::new();
        for (index, value) in crate::player::player_prefs::get().eq.iter().enumerate() {
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(-EQ_RANGE)
                    .max(EQ_RANGE)
                    .step(1.)
                    .default_value(value.clamp(-EQ_RANGE, EQ_RANGE))
            });
            subs.push(cx.subscribe(&slider, move |_, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                let value = value.end();
                // Moved by hand, so it no longer follows a preset.
                if (crate::player::player_prefs::get().eq[index].clamp(-EQ_RANGE, EQ_RANGE) - value).abs()
                    >= 0.5
                {
                    crate::player::player_prefs::update(|p| {
                        p.eq[index] = value;
                        p.eq_on = true;
                        p.eq_preset = None;
                    });
                }
                cx.notify();
            }));
            eq.push(slider);
        }
        let (security, security_subs) = security::Security::new(window, cx);
        subs.extend(security_subs);
        let (appearance, appearance_subs) = appearance::AppearanceUi::new(window, cx);
        subs.extend(appearance_subs);
        let (translate, translate_subs) = captions_ui::TranslateUi::new(window, cx);
        subs.extend(translate_subs);
        let (caption_look, look_subs) = caption_look_ui::CaptionLookUi::new(cx);
        subs.extend(look_subs);
        let ui_language = cx.new(|cx| {
            SelectState::new(
                language_items(),
                Some(IndexPath::new(language_index())),
                window,
                cx,
            )
        });
        subs.push(cx.subscribe(
            &ui_language,
            |_, _, event: &SelectEvent<Vec<SharedString>>, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                let code = crate::system::i18n::LANGUAGES
                    .iter()
                    .find(|(_, n)| *n == name.as_ref())
                    .map(|(c, _)| *c)
                    .unwrap_or("system");
                crate::system::i18n::switch(code, cx);
            },
        ));
        SettingsPage {
            root,
            host,
            port,
            user,
            password,
            proxy_note: None,
            testing: false,
            wireguard_tick: false,
            captions_tick: false,
            storage_confirm: false,
            about: None,
            domain,
            mod_channel,
            font,
            eq,
            ui_language,
            scroll: ScrollHandle::new(),
            section: OPEN_SECTION.swap(0, Ordering::Relaxed),
            links_failed: false,
            security,
            appearance,
            translate,
            caption_look,
            lang_generation: crate::system::i18n::generation(),
            tv: cx.new(|cx| crate::account::tv_approve::TvApprove::new(window, cx)),
            advanced_note: None,
            third_party_note: None,
            _subs: subs,
        }
    }

    /// The app font: Geist or an installed system font, each chip drawn in its own font.
    fn font_block(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = crate::ui::font_pref::chosen();
        let mut chips: Vec<AnyElement> = vec![
            widgets::chip(
                "font-default",
                SharedString::from(format!("{} · Geist", t("font_default"))),
                chosen.is_none(),
            )
            .h(px(28.))
            .px(px(10.))
            .text_xs()
            .font_family(crate::ui::theme::FONT)
            .on_click(|_, _, cx| crate::ui::font_pref::set(None, cx))
            .into_any_element(),
        ];
        for (i, family) in crate::ui::font_pref::installed(cx).into_iter().enumerate() {
            let on = chosen.as_deref() == Some(family);
            chips.push(
                widgets::chip(("font-system", i), SharedString::from(family), on)
                    .h(px(28.))
                    .px(px(10.))
                    .text_xs()
                    .font_family(family)
                    .on_click(move |_, _, cx| crate::ui::font_pref::set(Some(family.to_string()), cx))
                    .into_any_element(),
            );
        }
        block(
            t("setting_app_font"),
            Some(tx!(
                "settings_app_font_hint",
                "Geist comes with the app; the others are installed on this computer."
            )),
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(chips),
        )
    }

    fn advanced_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![
            row(
                t("settings_clear_cache"),
                Some(tx!(
                    "settings_clear_cache_hint",
                    "Pictures kept in memory and on disk, and the seek previews; what is on screen loads again."
                )),
                widgets::button_icon(
                    "clear-cache",
                    Some("trash-2"),
                    tx!("settings_clear", "Clear"),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    clear_cache(window, cx);
                    this.advanced_note = Some(t("cache_cleared"));
                    cx.notify();
                })),
            ),
            row(
                tx!("settings_trusted_domains", "Trusted domains"),
                Some(tx!(
                    "settings_reset_domains_hint",
                    "Back to the domains the app starts with; the ones you added are removed."
                )),
                {
                    let me = cx.entity().downgrade();
                    crate::ui::kit::confirm(
                        "reset-domains-confirm",
                        widgets::button_icon(
                            "reset-domains",
                            Some("undo-2"),
                            t("trusted_domains_reset"),
                        ),
                        gpui::Corner::TopRight,
                        t("trusted_domains_reset_confirm"),
                        None,
                        t("trusted_domains_reset"),
                        move |window, cx| {
                            update(|s| {
                                s.chat.trusted_domains = ChatPrefs::default().trusted_domains
                            });
                            let _ = me.update(cx, |this, cx| {
                                this.advanced_note = Some(t("trusted_domains_reset_done"));
                                cx.notify();
                            });
                            window.refresh();
                        },
                    )
                },
            ),
        ];
        if crate::system::webview::can_open_site() {
            rows.push(row(
                tx!("settings_open_site", "Kick's website in the app"),
                Some(tx!(
                    "settings_open_site_hint",
                    "Opens kick.com in a window of the app, for what only the website offers. It plays no sound, and a sign-in made there is forgotten when it closes."
                )),
                widgets::button_icon("open-site", Some("globe"), t("open")).on_click(|_, window, _| {
                    #[cfg(windows)]
                    let near = crate::system::tray::hwnd(window).map(|h| h.0 as isize);
                    #[cfg(not(windows))]
                    let near = {
                        let _ = window;
                        None
                    };
                    if let Err(e) = crate::system::webview::open_site("kick.com · KCIKTV".into(), "https://kick.com/".into(), near) {
                        log::warn!("opening kick.com failed: {e}");
                    }
                }),
            ));
        }
        if let Some(note) = &self.advanced_note {
            rows.push(
                div()
                    .pb(px(theme::S3))
                    .child(widgets::notice(
                        "circle-check",
                        theme::accent(),
                        note.clone(),
                    ))
                    .into_any_element(),
            );
        }
        rows
    }

    /// The proxy as the fields describe it (switch and chips come from the saved settings).
    fn proxy_from_fields(
        &self,
        cx: &Context<Self>,
    ) -> Result<kciktv_core::ProxySettings, SharedString> {
        let mut p = get().proxy;
        p.host = self.host.read(cx).value().trim().to_string();
        let port = self.port.read(cx).value().trim().to_string();
        p.port = if port.is_empty() {
            0
        } else {
            port.parse::<u16>().map_err(|_| {
                txf!(
                    "settings_proxy_bad_port",
                    "\"%s\" is not a port number",
                    port
                )
            })?
        };
        let user = self.user.read(cx).value().trim().to_string();
        p.username = (!user.is_empty()).then_some(user);
        let pass = self.password.read(cx).value().to_string();
        p.password = (!pass.is_empty()).then_some(pass);
        Ok(p)
    }

    fn apply_proxy_fields(&mut self, cx: &mut Context<Self>) {
        match self.proxy_from_fields(cx) {
            Ok(p) => {
                update(|s| s.proxy = p);
                self.proxy_note = Some(match apply_proxy() {
                    None => (tx!("settings_saved", "Saved."), true),
                    Some(e) => (
                        txf!("settings_proxy_not_applied", "Not applied: %s", e),
                        false,
                    ),
                });
            }
            Err(e) => self.proxy_note = Some((e, false)),
        }
        cx.notify();
    }

    fn test_proxy(&mut self, cx: &mut Context<Self>) {
        let p = match self.proxy_from_fields(cx) {
            Ok(p) if !p.host.is_empty() && p.port != 0 => p,
            Ok(_) => {
                self.proxy_note = Some((
                    tx!("settings_proxy_need_host", "Enter a host and a port first."),
                    false,
                ));
                cx.notify();
                return;
            }
            Err(e) => {
                self.proxy_note = Some((e, false));
                cx.notify();
                return;
            }
        };
        self.testing = true;
        self.proxy_note = None;
        let fetch =
            rt::spawn(
                async move { kciktv_core::HttpClient::test_proxy(&p, "https://kick.com/").await },
            );
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |page, cx| {
                page.testing = false;
                page.proxy_note = Some(match result {
                    Some(Ok(ms)) => (
                        txf!(
                            "settings_proxy_works",
                            "The proxy works (%d ms to kick.com).",
                            ms
                        ),
                        true,
                    ),
                    Some(Err(e)) => (
                        txf!("settings_proxy_failed", "The proxy failed: %s", e),
                        false,
                    ),
                    None => (
                        tx!("settings_proxy_cancelled", "The test was cancelled."),
                        false,
                    ),
                });
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Adds the typed channel (a name or a kick.com link) to "mod emote channels".
    fn add_mod_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.mod_channel.read(cx).value().trim().to_lowercase();
        let slug = raw
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.");
        let slug = slug.trim_start_matches("kick.com/").trim_start_matches('@');
        let slug = slug.split(['/', '?', '#']).next().unwrap_or("").to_string();
        if !slug.is_empty() {
            update(|s| {
                if !s.chat.mod_emote_channels.contains(&slug) {
                    s.chat.mod_emote_channels.push(slug);
                }
            });
        }
        self.mod_channel
            .update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();
    }

    fn add_domain(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.domain.read(cx).value().trim().to_lowercase();
        let d = raw
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .trim_start_matches("www.");
        let d = d.split('/').next().unwrap_or("").to_string();
        if !d.is_empty() {
            update(|s| {
                if !s.chat.trusted_domains.contains(&d) {
                    s.chat.trusted_domains.push(d);
                }
            });
        }
        self.domain.update(cx, |i, cx| i.set_value("", window, cx));
        cx.notify();
    }

    fn set_proxy_flag(
        &mut self,
        change: impl FnOnce(&mut kciktv_core::ProxySettings),
        cx: &mut Context<Self>,
    ) {
        // Keep what the fields say, then flip the switch or chip.
        let mut p = self.proxy_from_fields(cx).unwrap_or_else(|_| get().proxy);
        change(&mut p);
        update(|s| s.proxy = p);
        self.proxy_note = apply_proxy().map(|e| {
            (
                txf!("settings_proxy_not_applied", "Not applied: %s", e),
                false,
            )
        });
        cx.notify();
    }

    /// The left navigation; a narrow window shows only icons, with names as tooltips.
    fn nav(&self, active: usize, compact: bool, cx: &mut Context<Self>) -> gpui::Div {
        // A gap so a hovered entry next to the chosen one stays two shapes, not one block.
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .p(px(theme::S2))
            .when(compact, |d| d.items_center());
        if !compact {
            list = list.child(
                div()
                    .px(px(11.))
                    .pt(px(theme::S2))
                    .pb(px(theme::S2))
                    .child(widgets::caps_label(tx!("settings_title", "Settings"))),
            );
        }
        for (i, section) in SECTIONS.iter().enumerate() {
            let on = i == active;
            let scroll = self.scroll.clone();
            let group = SharedString::from(format!("settings-nav-g{i}"));
            let title = section.title();
            let entry = div()
                .id(("settings-nav", i))
                .group(group.clone())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(11.))
                .h(px(38.))
                .rounded(px(12.))
                .border_1()
                .text_sm()
                .cursor_pointer()
                .map(|d| {
                    if compact {
                        d.w(px(42.)).justify_center()
                    } else {
                        d.px(px(11.))
                    }
                })
                .map(|d| {
                    if on {
                        d.bg(theme::selected_fill())
                            .border_color(theme::ink(0.06))
                            .text_color(theme::text())
                            .font_weight(FontWeight::SEMIBOLD)
                    } else {
                        d.border_color(gpui::transparent_black())
                            .text_color(theme::muted())
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                            .active(|s| s.bg(theme::pressed()))
                    }
                })
                .child(
                    ui::icon(section.icon(), 17.)
                        .text_color(if on { theme::accent() } else { theme::muted() })
                        .when(!on, |i| {
                            i.group_hover(group, |s| s.text_color(theme::text()))
                        }),
                )
                .when(!compact, |d| {
                    d.child(div().min_w_0().truncate().child(title.clone()))
                })
                .when(compact, |d| {
                    d.tooltip(move |window, cx| {
                        gpui_component::tooltip::Tooltip::new(title.clone()).build(window, cx)
                    })
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    scroll.set_offset(gpui::point(px(0.), px(0.)));
                    this.section = i;
                    cx.notify();
                }));
            list = list.child(entry);
        }
        // Floating in its slot like the sidebar's panel, with the same gaps.
        div()
            .flex()
            .flex_none()
            .w(px(if compact { 70. } else { 224. }))
            .h_full()
            .pl(px(theme::S4))
            .pt(px(theme::S4))
            .pb(px(theme::S4))
            .child(
                theme::glass_card_r(theme::R_PANEL)
                    .bg(theme::chrome_fill())
                    .size_full()
                    .child(
                        div()
                            .id("settings-nav-scroll")
                            .size_full()
                            .overflow_y_scroll()
                            .child(list),
                    ),
            )
    }
}

/// The section's title row: icon, title and caption.
fn section_head(section: Section) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S3))
        .px(px(theme::S1))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(section.title()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(section.caption()),
                ),
        )
}

/// A plain accent icon (no tile, despite the name).
pub(crate) fn glow_tile(icon: &str, size: f32) -> gpui::Div {
    widgets::icon_tile(icon, size, theme::accent())
}

/// A page title in glass: icon, title and caption (settings, drops, collectibles, about).
pub(crate) fn page_head(
    _icon: &str,
    title: SharedString,
    caption: Option<SharedString>,
) -> gpui::Div {
    div().flex().items_center().child(
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .min_w_0()
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .line_height(gpui::relative(1.15))
                    .child(title),
            )
            .when_some(caption, |d, c| {
                d.child(div().text_sm().text_color(theme::muted()).child(c))
            }),
    )
}

/// Rows grouped in a sunken glass well, split by hairlines.
pub(crate) fn group(rows: Vec<AnyElement>) -> gpui::Div {
    let mut body = div()
        .flex()
        .flex_col()
        .rounded(px(theme::R_CARD + 2.))
        .bg(theme::alpha(0x000000, 0.16))
        .border_1()
        .border_color(theme::edge());
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            body = body.child(div().mx(px(theme::S4)).h(px(1.)).bg(theme::ink(0.06)));
        }
        body = body.child(div().flex().flex_col().px(px(theme::S4)).child(r));
    }
    body
}

/// A section: a glass panel with its head, then its rows in a well.
fn section_card(section: Section, rows: Vec<AnyElement>) -> gpui::Div {
    theme::glass_card_r(theme::R_PANEL)
        .w_full()
        .max_w(px(800.))
        .flex()
        .flex_col()
        .gap(px(theme::S4))
        .p(px(theme::S4))
        .child(section_head(section))
        .child(group(rows))
}

/// Label (and hint) on the left, the control on the right.
fn row(label: SharedString, hint: Option<SharedString>, control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(theme::S4))
        .min_h(px(56.))
        .py(px(theme::S3))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                .when_some(hint, |d, h| {
                    d.child(
                        div()
                            .text_xs()
                            .line_height(px(16.))
                            .text_color(theme::muted())
                            .child(h),
                    )
                }),
        )
        .child(div().flex_none().child(control))
        .into_any_element()
}

/// A setting whose wide control sits below the label.
fn block(label: SharedString, hint: Option<SharedString>, control: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .py(px(theme::S3 + 2.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                .when_some(hint, |d, h| {
                    d.child(
                        div()
                            .text_xs()
                            .line_height(px(16.))
                            .text_color(theme::muted())
                            .child(h),
                    )
                }),
        )
        .child(div().flex().child(control))
        .into_any_element()
}

fn chat_toggle(
    id: &'static str,
    label: SharedString,
    hint: Option<SharedString>,
    on: bool,
    set: fn(&mut ChatPrefs, bool),
) -> AnyElement {
    row(
        label,
        hint,
        Switch::new(id).checked(on).on_click(move |on, window, _| {
            let on = *on;
            update(|s| set(&mut s.chat, on));
            window.refresh();
        }),
    )
}

/// A segmented control: one of `options`, the chosen one raised.
fn segmented<T: PartialEq + Copy + 'static>(
    id: &'static str,
    current: T,
    options: Vec<(T, SharedString)>,
    set: impl Fn(T, &mut Window, &mut gpui::App) + Clone + 'static,
) -> gpui::Div {
    let mut bar = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(17.))
        .bg(theme::field())
        .border_1()
        .border_color(theme::edge());
    for (i, (value, label)) in options.into_iter().enumerate() {
        let on = current == value;
        let set = set.clone();
        bar = bar.child(
            div()
                .id((id, i))
                .relative()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(28.))
                .px(px(12.))
                .rounded_full()
                .border_1()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .map(|d| {
                    if on {
                        d.bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(theme::sheen(0.17), 0.),
                            gpui::linear_color_stop(theme::sheen(0.08), 1.),
                        ))
                        .border_color(theme::ink(0.16))
                        .text_color(theme::text())
                        .child(theme::rim(14.))
                    } else {
                        d.border_color(gpui::transparent_black())
                            .text_color(theme::muted())
                            .hover(|s| s.bg(theme::hover()).text_color(theme::text()))
                            .active(|s| s.bg(theme::pressed()))
                    }
                })
                .child(label)
                .on_click(move |_, window, cx| {
                    set(value, window, cx);
                    window.refresh();
                }),
        );
    }
    bar
}

fn chat_choice<T: PartialEq + Copy + 'static>(
    id: &'static str,
    current: T,
    options: Vec<(T, SharedString)>,
    set: fn(&mut ChatPrefs, T),
) -> gpui::Div {
    segmented(id, current, options, move |value, _, _| {
        update(|s| set(&mut s.chat, value))
    })
}

/// `kciktv://` links: where they go now, and the button that changes it.
fn links_row(failed: bool, cx: &mut Context<SettingsPage>) -> AnyElement {
    use crate::system::protocol::{self, State};
    let state = protocol::state();
    let (status, color) = match state {
        State::On => (
            tx!("about_links_on", "kciktv:// links open this app"),
            theme::accent(),
        ),
        State::Elsewhere => (
            tx!(
                "about_links_other",
                "kciktv:// links open another copy of KCIKTV"
            ),
            theme::warning(),
        ),
        State::Off => (
            tx!("about_links_off", "kciktv:// links are not set up"),
            theme::muted(),
        ),
    };
    let register = state != State::On;
    let click = cx.listener(move |page: &mut SettingsPage, _: &ClickEvent, _, cx| {
        let ok = if register {
            protocol::register()
        } else {
            protocol::unregister()
        };
        page.links_failed = !ok;
        cx.notify();
    });
    let button = if register {
        widgets::primary_button(
            "links-register",
            tx!("about_links_register", "Open kciktv:// links here"),
        )
        .on_click(click)
    } else {
        widgets::button("links-unregister", tx!("about_links_unregister", "Remove")).on_click(click)
    };
    let mut hint = div().flex().flex_col().gap(px(2.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .text_color(color)
            .child(div().size(px(7.)).rounded_full().bg(color))
            .child(status),
    );
    if failed {
        hint = hint.child(div().text_color(theme::danger()).child(tx!(
            "about_links_failed",
            "Windows did not save the link setting."
        )));
    }
    let mut r = div()
        .flex()
        .items_center()
        .gap(px(theme::S4))
        .py(px(theme::S3))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(3.))
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(tx!("about_links_title", "kciktv:// links")))
                .child(div().text_xs().text_color(theme::muted()).child(tx!(
                    "about_links_desc",
                    "Lets links like kciktv://eddie, and clicks on go-live notifications, open this app even when it is closed. Saved for your Windows user only; no administrator rights needed."
                )))
                .child(div().text_xs().child(hint)),
        );
    if protocol::supported() {
        r = r.child(div().flex_none().child(button));
    }
    r.into_any_element()
}

const FADER_H: f32 = 132.;

/// The equalizer as a mixing desk: a 0 dB line and a vertical fader per band, value above, name below.
fn eq_mixer(sliders: &[Entity<SliderState>], on: bool, cx: &gpui::App) -> gpui::Div {
    let scale = |db: &str| {
        div()
            .h(px(14.))
            .text_size(px(10.))
            .font_family(theme::FONT_MONO)
            .text_color(theme::dim())
            .child(SharedString::from(db.to_string()))
    };
    // The dB scale on the left, lined up with the faders' travel.
    let ruler = div()
        .flex()
        .flex_col()
        .flex_none()
        .items_end()
        .w(px(30.))
        .pt(px(26.))
        .child(
            div()
                .h(px(FADER_H))
                .flex()
                .flex_col()
                .justify_between()
                .child(scale("+20"))
                .child(scale("0"))
                .child(scale("-20")),
        );
    let mut desk = div().relative().flex().flex_1().min_w_0().gap(px(2.));
    for (index, slider) in sliders.iter().enumerate() {
        let value = slider.read(cx).value().end();
        let moved = value.abs() >= 0.5;
        let pre_amp = index == 0;
        desk = desk.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(52.))
                .items_center()
                .gap(px(6.))
                .when(pre_amp, |d| {
                    d.mr(px(theme::S2))
                        .border_r_1()
                        .border_color(theme::ink(0.06))
                })
                .child(
                    div()
                        .h(px(20.))
                        .px(px(7.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .text_size(px(11.))
                        .font_family(theme::FONT_MONO)
                        .map(|d| {
                            if moved && on {
                                d.bg(theme::selected()).text_color(theme::accent())
                            } else {
                                d.text_color(theme::muted())
                            }
                        })
                        .child(SharedString::from(format!("{value:+.0}"))),
                )
                .child(
                    div()
                        .relative()
                        .h(px(FADER_H))
                        .w(px(28.))
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .absolute()
                                .left(px(4.))
                                .right(px(4.))
                                .top(px(FADER_H / 2. - 0.5))
                                .h(px(1.))
                                .bg(theme::ink(0.22)),
                        )
                        .child(Slider::new(slider).vertical().h(px(FADER_H))),
                )
                .child(
                    div()
                        .w_full()
                        .px(px(2.))
                        .text_center()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(14.))
                        .text_color(if pre_amp {
                            theme::text()
                        } else {
                            theme::muted()
                        })
                        .child(t(EQ_BANDS[index])),
                ),
        );
    }
    div()
        .w_full()
        .flex()
        .gap(px(theme::S2))
        .pt(px(theme::S3))
        .pb(px(theme::S3))
        .pr(px(theme::S3))
        .rounded(px(theme::R_CARD + 2.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(theme::alpha(0x000000, 0.28), 0.),
            gpui::linear_color_stop(theme::alpha(0x000000, 0.14), 1.),
        ))
        .border_1()
        .border_color(theme::edge())
        .when(!on, |d| d.opacity(0.5))
        .child(ruler)
        .child(desk)
}

fn field(label: SharedString, input: &Entity<InputState>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .flex_1()
        .min_w(px(120.))
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme::muted())
                .child(label),
        )
        .child(Input::new(input).h(px(34.)))
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.lang_generation != crate::system::i18n::generation() {
            // The "System default" entry and placeholders follow the language.
            self.lang_generation = crate::system::i18n::generation();
            let index = language_index();
            self.ui_language.update(cx, |state, cx| {
                state.set_items(language_items(), window, cx);
                state.set_selected_index(Some(IndexPath::new(index)), window, cx);
            });
            let optional = tx!("settings_optional", "optional");
            for input in [&self.user, &self.password] {
                input.update(cx, |i, cx| i.set_placeholder(optional.clone(), window, cx));
            }
        }
        if SHOW_ACCOUNT.swap(false, Ordering::AcqRel) {
            self.section = 0;
        }
        self.caption_look.sync(window, cx);
        let s = get();
        let c = &s.chat;
        let pp = crate::player::player_prefs::get();

        let root = self.root.clone();
        let account_row = match session::user().filter(|_| session::signed_in()) {
            Some(user) => div()
                .flex()
                .items_center()
                .gap(px(theme::S3))
                .py(px(theme::S3))
                .child(widgets::avatar_ring(&user.picture(), 44., true, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(user.username.clone()),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme::muted())
                                .child(format!("kick.com/{}", user.slug)),
                        ),
                )
                .child(
                    widgets::danger_button(
                        "sign-out",
                        Some("log-out"),
                        tx!("settings_sign_out", "Sign out"),
                    )
                    .on_click(move |_, _, cx| crate::pages::login::sign_out(cx)),
                )
                .into_any_element(),
            None if session::signed_in() => div()
                .flex()
                .items_center()
                .justify_between()
                .py(px(theme::S3))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(theme::S2))
                        .text_sm()
                        .text_color(theme::muted())
                        .child(ui::spinner("account-loading", 16.))
                        .child(tx!(
                            "settings_signed_in_loading",
                            "Signed in (loading your profile…)"
                        )),
                )
                .child(
                    widgets::danger_button(
                        "sign-out",
                        Some("log-out"),
                        tx!("settings_sign_out", "Sign out"),
                    )
                    .on_click(move |_, _, cx| crate::pages::login::sign_out(cx)),
                )
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .justify_between()
                .py(px(theme::S3))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::muted())
                        .child(tx!("settings_not_signed_in", "Not signed in.")),
                )
                .child(
                    widgets::primary_button_icon(
                        "sign-in",
                        Some("log-in"),
                        tx!("settings_sign_in", "Sign in"),
                    )
                    .on_click(move |_, _, cx| go(&root, Route::Login, cx)),
                )
                .into_any_element(),
        };
        let mut account_rows = vec![account_row];
        if session::signed_in() {
            account_rows.push(self.tv.clone().into_any_element());
        }
        let account = section_card(Section::Account, account_rows);
        let security = section_card(Section::Security, self.security_rows(cx));

        let mut langs: Vec<AnyElement> = vec![
            widgets::chip(
                "lang-all",
                tx!("settings_all", "All"),
                s.languages.is_empty(),
            )
            .h(px(28.))
            .px(px(10.))
            .text_xs()
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                update(|s| s.languages.clear());
                cx.notify();
            }))
            .into_any_element(),
        ];
        for &(code, _) in LANGUAGES {
            let on = s.languages.iter().any(|l| l == code);
            langs.push(
                widgets::chip(
                    SharedString::from(format!("lang-{code}")),
                    crate::ui::filter_bar::language_name(code),
                    on,
                )
                .h(px(28.))
                .px(px(10.))
                .text_xs()
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    update(|s| {
                        if let Some(i) = s.languages.iter().position(|l| l == code) {
                            s.languages.remove(i);
                        } else {
                            s.languages.push(code.to_string());
                        }
                    });
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        let app = section_card(
            Section::App,
            vec![
                row(
                    tx!("settings_ui_language", "App language"),
                    Some(tx!(
                        "settings_ui_language_hint",
                        "Menus, buttons and messages."
                    )),
                    div()
                        .w(px(200.))
                        .child(Select::new(&self.ui_language).menu_width(px(200.))),
                ),
                row(
                    tx!("settings_tray", "Keep running in the tray"),
                    Some(tx!(
                        "settings_tray_hint",
                        "Closing the window hides it next to the clock instead of quitting."
                    )),
                    Switch::new("close-to-tray")
                        .checked(crate::system::tray::close_to_tray())
                        .on_click(|on, window, _| {
                            crate::system::tray::set_close_to_tray(*on);
                            window.refresh();
                        }),
                ),
                row(
                    t("settings_playing_close"),
                    Some(t("settings_playing_close_hint")),
                    segmented(
                        "playing-close",
                        crate::system::tray::playing_close(),
                        vec![
                            (
                                crate::system::tray::PlayingClose::Ask,
                                t("settings_playing_close_ask"),
                            ),
                            (
                                crate::system::tray::PlayingClose::Keep,
                                t("settings_playing_close_keep"),
                            ),
                            (
                                crate::system::tray::PlayingClose::Pause,
                                t("settings_playing_close_pause"),
                            ),
                            (
                                crate::system::tray::PlayingClose::Quit,
                                t("settings_playing_close_quit"),
                            ),
                        ],
                        |choice, window, _| {
                            crate::system::tray::set_playing_close(choice);
                            window.refresh();
                        },
                    ),
                ),
                links_row(self.links_failed, cx),
                row(
                    t("setting_discord_presence"),
                    Some(t("setting_discord_presence_desc")),
                    Switch::new("discord-presence")
                        .checked(crate::system::discord::enabled())
                        .on_click(|on, window, _| {
                            crate::system::discord::set_enabled(*on);
                            window.refresh();
                        }),
                ),
                row(
                    t("setting_discord_app"),
                    Some(t("setting_discord_app_desc")),
                    segmented(
                        "discord-app",
                        crate::system::discord::as_kick(),
                        vec![(false, "KCIKTV".into()), (true, "Kick".into())],
                        |kick, window, _| {
                            crate::system::discord::set_as_kick(kick);
                            window.refresh();
                        },
                    ),
                ),
                row(
                    t("setting_analytics"),
                    Some(t("setting_analytics_desc")),
                    Switch::new("analytics")
                        .checked(crate::system::analytics::enabled())
                        .on_click(|on, window, _| {
                            crate::system::analytics::set_enabled(*on);
                            window.refresh();
                        }),
                ),
                row(
                    t("setting_auto_update"),
                    Some(t("setting_auto_update_desc")),
                    Switch::new("auto-update")
                        .checked(crate::system::updater::auto_check())
                        .on_click(|on, window, cx| {
                            crate::system::updater::set_auto_check(*on, cx);
                            window.refresh();
                        }),
                ),
                row(
                    tx!("settings_intro", "Welcome animation"),
                    Some(tx!(
                        "settings_intro_hint",
                        "Play the welcome that opens KCIKTV again."
                    )),
                    widgets::button_icon(
                        "intro-play",
                        Some("play"),
                        tx!("settings_intro_play", "Play"),
                    )
                    .on_click(|_, window, cx| {
                        if let Some(root) = crate::root::current() {
                            root.update(cx, |root, cx| root.play_intro(window, cx));
                        }
                    }),
                ),
                row(
                    tx!("settings_intro_every_start", "Play it on every start"),
                    Some(tx!(
                        "settings_intro_every_start_hint",
                        "Not only on the first start after installing."
                    )),
                    Switch::new("intro-every-start")
                        .checked(crate::system::prefs::intro_every_start())
                        .on_click(|on, window, _| {
                            crate::system::prefs::set_intro_every_start(*on);
                            window.refresh();
                        }),
                ),
                self.font_block(cx),
            ],
        );
        let mut directory_rows = vec![
            row(
                tx!("settings_live_previews", "Live previews"),
                Some(tx!(
                    "settings_live_previews_hint",
                    "Featured streams on Home play a muted, low-quality preview with their chat."
                )),
                Switch::new("live-previews")
                    .checked(crate::system::prefs::live_previews())
                    .on_click(|on, window, _| {
                        crate::system::prefs::set_live_previews(*on);
                        window.refresh();
                    }),
            ),
            block(
                tx!("settings_stream_languages", "Stream languages"),
                Some(tx!(
                    "settings_stream_languages_hint",
                    "Languages of the streams on Home and Browse (none chosen: all)."
                )),
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(langs),
            ),
        ];
        // With several, the first is primary: what takes a single language uses it.
        if s.languages.len() > 1 {
            let primary = s.languages[0].clone();
            let chips = s.languages.iter().map(|code| {
                let code = code.clone();
                widgets::chip_icon(
                    SharedString::from(format!("primary-lang-{code}")),
                    (code == primary).then_some("star"),
                    crate::ui::filter_bar::language_name(&code),
                    code == primary,
                )
                .h(px(28.))
                .px(px(10.))
                .text_xs()
                .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                    update(|s| {
                        s.languages =
                            crate::ui::filter_bar::with_primary(std::mem::take(&mut s.languages), &code)
                    });
                    cx.notify();
                }))
                .into_any_element()
            });
            directory_rows.push(block(
                tx!("settings_primary_language", "Primary content language"),
                Some(tx!(
                    "settings_primary_language_hint",
                    "Used where only one language fits, such as drop streams."
                )),
                div()
                    .w_full()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(chips),
            ));
        }
        let directory = section_card(Section::Directory, directory_rows);

        let quality = segmented(
            "quality",
            s.max_height,
            QUALITIES
                .iter()
                .map(|&h| {
                    (
                        h,
                        if h == 0 {
                            tx!("settings_auto", "Auto")
                        } else {
                            SharedString::from(format!("{h}p"))
                        },
                    )
                })
                .collect(),
            |h, _, _| update(|s| s.max_height = h),
        );
        let buffer = segmented(
            "buffer",
            s.live_buffer_ms,
            BUFFERS
                .iter()
                .map(|&ms| (ms, SharedString::from(format!("{} s", ms as f32 / 1000.))))
                .collect(),
            |ms, _, _| update(|s| s.live_buffer_ms = ms),
        );
        let playback = section_card(
            Section::Playback,
            vec![
                block(
                    tx!("settings_max_quality", "Maximum quality"),
                    Some(tx!(
                        "settings_max_quality_hint",
                        "The highest resolution a stream plays at."
                    )),
                    quality,
                ),
                block(
                    tx!("settings_live_buffer", "Live buffer"),
                    Some(tx!(
                        "settings_live_buffer_hint",
                        "Less buffer: lower latency, but more stalls on a weak connection."
                    )),
                    buffer,
                ),
                row(
                    t("setting_catch_up"),
                    Some(tx!(
                        "settings_catch_up_hint",
                        "Speeds a live stream up a little when it falls behind the live edge."
                    )),
                    segmented(
                        "catch-up",
                        pp.catch_up,
                        CatchUp::ALL
                            .iter()
                            .map(|&m| {
                                (
                                    m,
                                    match m {
                                        CatchUp::Off => t("catch_up_off"),
                                        CatchUp::Low => t("catch_up_low"),
                                        CatchUp::High => t("catch_up_high"),
                                    },
                                )
                            })
                            .collect(),
                        |m, _, _| crate::player::player_prefs::update(|p| p.catch_up = m),
                    ),
                ),
                row(
                    t("player_picture_size"),
                    Some(tx!(
                        "settings_picture_size_hint",
                        "Fill crops the picture to fill the player, with no black bars (Z in the player)."
                    )),
                    segmented(
                        "picture-size",
                        pp.fill,
                        vec![(false, t("player_fit")), (true, t("player_fill"))],
                        |fill, _, _| crate::player::player_prefs::update(|p| p.fill = fill),
                    ),
                ),
                row(
                    tx!("settings_video_decoder", "Video decoding"),
                    Some(tx!(
                        "settings_video_decoder_hint",
                        "Hardware decodes on the graphics card; Software on the processor, which can get around graphics driver problems but works it harder. Applies to the next stream."
                    )),
                    segmented(
                        "video-decoder",
                        pp.video_decoder,
                        VideoDecoder::ALL
                            .iter()
                            .map(|&d| {
                                (
                                    d,
                                    match d {
                                        VideoDecoder::Auto => tx!("settings_auto", "Auto"),
                                        VideoDecoder::Hardware => {
                                            tx!("settings_decoder_hardware", "Hardware")
                                        }
                                        VideoDecoder::Software => {
                                            tx!("settings_decoder_software", "Software")
                                        }
                                    },
                                )
                            })
                            .collect(),
                        |d, _, _| crate::player::player_prefs::update(|p| p.video_decoder = d),
                    ),
                ),
                row(
                    t("setting_dynamic_quality"),
                    Some(t("dynamic_quality_desc")),
                    Switch::new("dynamic-quality")
                        .checked(pp.dynamic_quality)
                        .on_click(|on, window, _| {
                            let on = *on;
                            crate::player::player_prefs::update(|p| p.dynamic_quality = on);
                            window.refresh();
                        }),
                ),
                row(
                    tx!("settings_auto_pop_out", "Pop out when minimized"),
                    Some(tx!(
                        "settings_auto_pop_out_hint",
                        "Minimizing the window keeps the playing stream or video in a small window on top."
                    )),
                    Switch::new("auto-pop-out")
                        .checked(pp.auto_pop_out)
                        .on_click(|on, window, _| {
                            let on = *on;
                            crate::player::player_prefs::update(|p| p.auto_pop_out = on);
                            window.refresh();
                        }),
                ),
                row(
                    t("quality_audio_only"),
                    Some(tx!(
                        "settings_audio_only_hint",
                        "Live streams play the sound only, using far less data."
                    )),
                    Switch::new("audio-only")
                        .checked(pp.audio_only)
                        .on_click(|on, window, _| {
                            let on = *on;
                            crate::player::player_prefs::update(|p| p.audio_only = on);
                            window.refresh();
                        }),
                ),
                block(
                    t("playback_speed_title"),
                    Some(tx!("settings_speed_hint", "For past broadcasts and clips.")),
                    segmented(
                        "speed",
                        (pp.speed * 100.).round() as i64,
                        crate::player::player_view::SPEEDS
                            .iter()
                            .map(|&v| {
                                (
                                    (v * 100.).round() as i64,
                                    crate::player::player_view::speed_label(v),
                                )
                            })
                            .collect(),
                        |v, _, _| crate::player::player_prefs::update(|p| p.speed = v as f64 / 100.),
                    ),
                ),
            ],
        );

        for (slider, value) in self.eq.iter().zip(pp.eq) {
            let value = value.clamp(-EQ_RANGE, EQ_RANGE);
            if (slider.read(cx).value().end() - value).abs() >= 0.5 {
                slider.update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
        let mut presets = div().w_full().flex().flex_wrap().gap(px(6.));
        for (name, _) in crate::player::player_prefs::EQ_PRESETS {
            let chosen = pp.eq_on && pp.eq_preset.as_deref() == Some(name);
            presets = presets.child(
                widgets::chip(
                    SharedString::from(format!("eq-{name}")),
                    crate::player::player_view::preset_label(name),
                    chosen,
                )
                .h(px(28.))
                .px(px(10.))
                .text_xs()
                .on_click(move |_, window, _| {
                    crate::player::player_prefs::apply_preset(name);
                    window.refresh();
                }),
            );
        }
        let bands = eq_mixer(&self.eq, pp.eq_on, cx);
        let denoise = segmented(
            "denoise",
            pp.denoise,
            DenoiseLevel::ALL
                .iter()
                .map(|&l| {
                    (
                        l,
                        t(match l {
                            DenoiseLevel::Off => "nr_off",
                            DenoiseLevel::Low => "nr_low",
                            DenoiseLevel::Medium => "nr_medium",
                            DenoiseLevel::High => "nr_high",
                            DenoiseLevel::VoiceFocus => "nr_voice",
                        }),
                    )
                })
                .collect(),
            |l, _, _| crate::player::player_prefs::update(|p| p.denoise = l),
        );
        let sound = section_card(
            Section::Sound,
            vec![
                row(
                    t("player_equalizer"),
                    None,
                    Switch::new("eq-on")
                        .checked(pp.eq_on)
                        .on_click(|on, window, _| {
                            let on = *on;
                            crate::player::player_prefs::update(|p| p.eq_on = on);
                            window.refresh();
                        }),
                ),
                block(tx!("settings_eq_presets", "Presets"), None, presets),
                block(tx!("settings_eq_bands", "Bands"), None, bands),
                block(t("nr_title"), Some(t("nr_desc")), denoise),
            ],
        );

        let font = div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .w(px(240.))
            .child(div().flex_1().child(Slider::new(&self.font)))
            .child(
                div()
                    .w(px(44.))
                    .text_right()
                    .text_sm()
                    .font_family(theme::FONT_MONO)
                    .text_color(theme::muted())
                    .child(SharedString::from(format!("{:.0} px", s.chat_font_size))),
            );
        let mut mod_channels: Vec<AnyElement> = Vec::new();
        for (i, slug) in c.mod_emote_channels.iter().enumerate() {
            let gone = slug.clone();
            mod_channels.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded_full()
                    .bg(theme::glass_fill())
                    .border_1()
                    .border_color(theme::edge_strong())
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(ui::icon("smile", 12.).text_color(theme::accent()))
                    .child(slug.clone())
                    .child(
                        div()
                            .id(("mod-channel-x", i))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::alpha(0xff5a5c, 0.18)))
                            .child(ui::icon("x", 12.).text_color(theme::muted()))
                            .on_click(move |_, window, _| {
                                update(|s| s.chat.mod_emote_channels.retain(|x| x != &gone));
                                window.refresh();
                            }),
                    )
                    .into_any_element(),
            );
        }
        let chat = section_card(
            Section::Chat,
            vec![
                row(tx!("settings_text_size", "Text size"), None, font),
                row(
                    tx!("settings_timestamps", "Timestamps"),
                    Some(tx!(
                        "settings_timestamps_hint",
                        "Show the time next to each message."
                    )),
                    Switch::new("chat-timestamps")
                        .checked(s.chat_timestamps)
                        .on_click(|on, window, _| {
                            let on = *on;
                            update(|s| s.chat_timestamps = on);
                            window.refresh();
                        }),
                ),
                chat_toggle(
                    "chat-seconds",
                    tx!("settings_seconds", "Seconds in timestamps"),
                    None,
                    c.timestamp_seconds,
                    |c, v| c.timestamp_seconds = v,
                ),
                row(
                    tx!("settings_emote_size", "Emote size"),
                    None,
                    chat_choice(
                        "emote-size",
                        c.emote_scale,
                        vec![
                            (0.75, tx!("settings_small", "Small")),
                            (1.0, tx!("settings_normal", "Normal")),
                            (1.4, tx!("settings_large", "Large")),
                            (2.0, tx!("settings_huge", "Huge")),
                        ],
                        |c, v| c.emote_scale = v,
                    ),
                ),
                chat_toggle(
                    "chat-animated",
                    tx!("settings_animated_emotes", "Animated emotes"),
                    None,
                    c.animated_emotes,
                    |c, v| c.animated_emotes = v,
                ),
                chat_toggle(
                    "chat-badges-animated",
                    tx!("battery_animated_badges", "Animated Subscriber Badges"),
                    None,
                    c.subscriber_badges_animated,
                    |c, v| c.subscriber_badges_animated = v,
                ),
                chat_toggle(
                    "chat-floating",
                    tx!("chat_settings_floating_emotes", "Floating Emotes"),
                    Some(tx!(
                        "chat_floating_emotes_subtitle",
                        "Animated emote bursts float across screen"
                    )),
                    c.floating_emotes,
                    |c, v| c.floating_emotes = v,
                ),
                row(
                    tx!("settings_entry_animation", "New message animation"),
                    Some(tx!(
                        "settings_entry_animation_hint",
                        "Skipped while the chat is very busy, to keep it smooth."
                    )),
                    crate::ui::filter_bar::choice_menu(
                        "chat-entry",
                        "sparkles",
                        c.animation,
                        EntryAnimation::options(),
                        |v, _, _| {
                            update(|s| {
                                s.chat.animation = v;
                                s.chat.fade_in = v != EntryAnimation::None;
                            })
                        },
                    ),
                ),
                row(
                    tx!("settings_refresh_rate", "Refresh rate"),
                    Some(tx!(
                        "settings_refresh_rate_hint",
                        "How often new messages are drawn (slower uses less CPU in busy chats)."
                    )),
                    chat_choice(
                        "chat-refresh",
                        c.refresh_ms,
                        vec![
                            (50, tx!("settings_instant", "Instant")),
                            (120, tx!("settings_fast", "Fast")),
                            (300, tx!("settings_normal", "Normal")),
                            (1000, tx!("settings_slow", "Slow")),
                        ],
                        |c, v| c.refresh_ms = v,
                    ),
                ),
                chat_toggle(
                    "chat-combos",
                    tx!("settings_emote_combos", "Emote combos"),
                    Some(tx!(
                        "settings_emote_combos_hint",
                        "The same emote sent again and again shows once with a count."
                    )),
                    c.emote_combos,
                    |c, v| c.emote_combos = v,
                ),
                chat_toggle(
                    "chat-quick",
                    tx!("settings_quick_emotes", "Quick emote bar"),
                    Some(tx!(
                        "settings_quick_emotes_hint",
                        "Recent emotes above the message box."
                    )),
                    c.quick_emotes,
                    |c, v| c.quick_emotes = v,
                ),
                chat_toggle(
                    "chat-quick-animated",
                    tx!(
                        "battery_animated_quick_panel",
                        "Animated Emotes (Quick Bar)"
                    ),
                    None,
                    c.quick_emotes_animated,
                    |c, v| c.quick_emotes_animated = v,
                ),
                row(
                    tx!("battery_chat_emote_fps", "Emote frame rate (FPS)"),
                    Some(tx!(
                        "settings_emote_fps_hint",
                        "How smoothly moving emotes play (lower uses less CPU)."
                    )),
                    chat_choice(
                        "chat-emote-fps",
                        c.emote_fps,
                        vec![(15, "15".into()), (30, "30".into()), (60, "60".into())],
                        |c, v| c.emote_fps = v,
                    ),
                ),
                chat_toggle(
                    "chat-pinned-gifts",
                    tx!("show_pinned_gifts", "Pinned Gifts"),
                    Some(tx!(
                        "chat_pinned_gifts_subtitle",
                        "Pin gift banners at top of chat"
                    )),
                    c.show_pinned_gifts,
                    |c, v| c.show_pinned_gifts = v,
                ),
                chat_toggle(
                    "chat-leaderboard",
                    tx!("chat_leaderboard", "Leaderboard"),
                    Some(tx!(
                        "chat_leaderboard_subtitle",
                        "Top gifters above the chat"
                    )),
                    c.show_leaderboard,
                    |c, v| c.show_leaderboard = v,
                ),
                block(
                    tx!("mod_emote_channels_title", "Mod Emote Channels"),
                    Some(tx!(
                        "settings_mod_emote_channels_hint",
                        "Where you moderate, these channels' subscriber emotes are in the emote picker too."
                    )),
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .children(mod_channels)
                        .when(c.mod_emote_channels.is_empty(), |d| {
                            d.child(div().text_xs().text_color(theme::dim()).child(tx!(
                                "settings_mod_emote_channels_empty",
                                "No channels yet."
                            )))
                        }),
                ),
                div()
                    .flex()
                    .items_end()
                    .gap(px(theme::S2))
                    .py(px(theme::S3))
                    .child(field(
                        tx!("settings_add_channel", "Add a channel"),
                        &self.mod_channel,
                    ))
                    .child(
                        widgets::button_icon(
                            "mod-channel-add",
                            Some("plus"),
                            tx!("settings_add", "Add"),
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.add_mod_channel(window, cx),
                        )),
                    )
                    .into_any_element(),
            ],
        );

        let swatch = |color: u32| div().size(px(10.)).rounded_full().bg(gpui::rgb(color));
        let hl = |id: &'static str,
                  color: u32,
                  label: SharedString,
                  on: bool,
                  set: fn(&mut ChatPrefs, bool)| {
            row(
                label,
                None,
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme::S3))
                    .child(swatch(color))
                    .child(Switch::new(id).checked(on).on_click(move |on, window, _| {
                        let on = *on;
                        update(|s| set(&mut s.chat, on));
                        window.refresh();
                    })),
            )
        };
        let highlights = section_card(
            Section::Highlights,
            vec![
                hl(
                    "hl-own",
                    theme::accent_hex(),
                    tx!("settings_hl_own", "My messages"),
                    c.highlight_own,
                    |c, v| c.highlight_own = v,
                ),
                hl(
                    "hl-mention",
                    0x00f2ff,
                    tx!("settings_hl_mentions", "Mentions of me"),
                    c.highlight_mentions,
                    |c, v| c.highlight_mentions = v,
                ),
                hl(
                    "hl-mods",
                    0xffd700,
                    tx!("settings_hl_mods", "Moderators"),
                    c.highlight_mods,
                    |c, v| c.highlight_mods = v,
                ),
                hl(
                    "hl-vips",
                    0xff00ff,
                    tx!("settings_hl_vips", "VIPs"),
                    c.highlight_vips,
                    |c, v| c.highlight_vips = v,
                ),
                hl(
                    "hl-ogs",
                    0xb388ff,
                    tx!("settings_hl_ogs", "OGs"),
                    c.highlight_ogs,
                    |c, v| c.highlight_ogs = v,
                ),
                chat_toggle(
                    "hl-color",
                    tx!("settings_hl_name_colour", "Use the name colour"),
                    Some(tx!(
                        "settings_hl_name_colour_hint",
                        "Highlights take the sender's name colour instead of the colours above."
                    )),
                    c.highlight_name_color,
                    |c, v| c.highlight_name_color = v,
                ),
                chat_toggle(
                    "hl-fill",
                    tx!("settings_hl_fill", "Filled background"),
                    Some(tx!(
                        "settings_hl_fill_hint",
                        "Tint the whole line, not only a stripe on the left."
                    )),
                    c.highlight_fill,
                    |c, v| c.highlight_fill = v,
                ),
            ],
        );

        let notifications = section_card(
            Section::Notifications,
            vec![
                row(
                    tx!("settings_go_live", "Go-live notifications"),
                    Some(tx!(
                        "settings_go_live_hint",
                        "A Windows notification when a channel you follow goes live (checked every 2 minutes while signed in). Clicking it opens the stream."
                    )),
                    Switch::new("go-live")
                        .checked(crate::system::golive::go_live_enabled())
                        .on_click(|on, window, _| {
                            crate::system::golive::set_go_live_enabled(*on);
                            window.refresh();
                        }),
                ),
                chat_toggle(
                    "mention-toast",
                    tx!("settings_mention_toast", "Notify me when mentioned"),
                    Some(tx!(
                        "settings_mention_toast_hint",
                        "A Windows notification while the window is in the background."
                    )),
                    c.mention_toast,
                    |c, v| c.mention_toast = v,
                ),
                chat_toggle(
                    "mention-sound",
                    tx!("settings_mention_sound", "Sound on mention"),
                    None,
                    c.mention_sound,
                    |c, v| c.mention_sound = v,
                ),
                chat_toggle(
                    "nick-detection",
                    tx!("chat_settings_nick_detection", "Nick Detection"),
                    Some(tx!(
                        "chat_settings_nick_detection_subtitle",
                        "Alert when your name appears without @"
                    )),
                    c.nick_detection,
                    |c, v| c.nick_detection = v,
                ),
                chat_toggle(
                    "random-color",
                    tx!(
                        "settings_random_colour",
                        "Random name colour after each message"
                    ),
                    None,
                    c.random_name_color,
                    |c, v| c.random_name_color = v,
                ),
            ],
        );

        let mut domains: Vec<AnyElement> = Vec::new();
        for (i, d) in c.trusted_domains.iter().enumerate() {
            let d2 = d.clone();
            domains.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(30.))
                    .pl(px(10.))
                    .pr(px(4.))
                    .rounded_full()
                    .bg(theme::glass_fill())
                    .border_1()
                    .border_color(theme::edge_strong())
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .child(ui::icon("shield-check", 12.).text_color(theme::accent()))
                    .child(d.clone())
                    .child(
                        div()
                            .id(("domain-x", i))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(20.))
                            .rounded_full()
                            .cursor_pointer()
                            .hover(|s| s.bg(gpui::rgba(0xff5a5c2e)))
                            .child(ui::icon("x", 12.).text_color(theme::muted()))
                            .on_click(move |_, window, _| {
                                update(|s| s.chat.trusted_domains.retain(|x| x != &d2));
                                window.refresh();
                            }),
                    )
                    .into_any_element(),
            );
        }
        let links = section_card(
            Section::Links,
            vec![
                block(
                    tx!("settings_trusted_domains", "Trusted domains"),
                    Some(tx!(
                        "settings_trusted_hint",
                        "Kick links open in the app. Other links ask first, unless their domain is trusted."
                    )),
                    div().flex().flex_wrap().gap(px(6.)).children(domains),
                ),
                div()
                    .flex()
                    .items_end()
                    .gap(px(theme::S2))
                    .py(px(theme::S3))
                    .child(field(
                        tx!("settings_add_domain", "Add a trusted domain"),
                        &self.domain,
                    ))
                    .child(
                        widgets::button_icon(
                            "domain-add",
                            Some("plus"),
                            tx!("settings_add", "Add"),
                        )
                        .on_click(cx.listener(
                            |this, _: &ClickEvent, window, cx| this.add_domain(window, cx),
                        )),
                    )
                    .into_any_element(),
            ],
        );

        let p = &s.proxy;
        let me = cx.entity().downgrade();
        let wireguard_on = crate::system::wireguard::selected();
        let current = match (wireguard_on, p.kind) {
            (true, _) => ConnKind::WireGuard,
            (false, ProxyKind::Socks5) => ConnKind::Socks5,
            (false, ProxyKind::Http) => ConnKind::Http,
        };
        let kind = segmented(
            "proxy-kind",
            current,
            vec![
                (ConnKind::Socks5, "SOCKS5".into()),
                (ConnKind::Http, "HTTP".into()),
                (ConnKind::WireGuard, "WireGuard".into()),
            ],
            {
                let me = me.clone();
                move |kind, _, cx| {
                    crate::system::wireguard::set_selected(kind == ConnKind::WireGuard);
                    let _ = me.update(cx, |this, cx| {
                        this.proxy_note = None;
                        this.set_proxy_flag(
                            |p| match kind {
                                ConnKind::Http => p.kind = ProxyKind::Http,
                                ConnKind::Socks5 => p.kind = ProxyKind::Socks5,
                                ConnKind::WireGuard => {}
                            },
                            cx,
                        )
                    });
                }
            },
        );
        let scope = segmented(
            "proxy-scope",
            p.scope,
            vec![
                (
                    ProxyScope::Critical,
                    tx!("settings_proxy_geo", "Geo-blocked only"),
                ),
                (
                    ProxyScope::All,
                    tx!("settings_proxy_all", "All Kick traffic"),
                ),
            ],
            {
                let me = me.clone();
                move |scope, _, cx| {
                    let _ = me.update(cx, |this, cx| this.set_proxy_flag(|p| p.scope = scope, cx));
                }
            },
        );
        let mut proxy_rows = vec![
            row(
                tx!("settings_use_proxy", "Use a proxy"),
                Some(tx!(
                    "settings_use_proxy_hint",
                    "Send Kick's requests through your own proxy."
                )),
                Switch::new("proxy-enabled").checked(p.enabled).on_click({
                    let me = me.clone();
                    move |on, _, cx| {
                        let on = *on;
                        let _ =
                            me.update(cx, |this, cx| this.set_proxy_flag(|p| p.enabled = on, cx));
                    }
                }),
            ),
            row(tx!("settings_proxy_type", "Type"), None, kind),
            row(tx!("settings_proxy_route", "Route through it"), None, scope),
        ];
        if wireguard_on {
            proxy_rows.extend(self.wireguard_rows(cx));
        } else {
            proxy_rows.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme::S3))
                    .py(px(theme::S3))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(theme::S3))
                            .child(field(tx!("settings_proxy_host", "Host"), &self.host))
                            .child(
                                div()
                                    .w(px(120.))
                                    .flex()
                                    .child(field(tx!("settings_proxy_port", "Port"), &self.port)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(theme::S3))
                            .child(field(tx!("settings_proxy_user", "Username"), &self.user))
                            .child(field(
                                tx!("settings_proxy_password", "Password"),
                                &self.password,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(theme::S2))
                            .child(
                                widgets::primary_button_icon(
                                    "proxy-save",
                                    Some("check"),
                                    tx!("settings_save", "Save"),
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| this.apply_proxy_fields(cx),
                                )),
                            )
                            .child(if self.testing {
                                widgets::busy_button(
                                    "proxy-testing",
                                    tx!("settings_testing", "Testing…"),
                                )
                            } else {
                                widgets::button_icon(
                                    "proxy-test",
                                    Some("activity"),
                                    tx!("settings_test", "Test"),
                                )
                                .on_click(
                                    cx.listener(|this, _: &ClickEvent, _, cx| this.test_proxy(cx)),
                                )
                            }),
                    )
                    .into_any_element(),
            );
        }
        if let Some((note, ok)) = &self.proxy_note {
            proxy_rows.push(
                div()
                    .pb(px(theme::S3))
                    .child(if *ok {
                        widgets::notice("circle-check", theme::accent(), note.clone())
                    } else {
                        widgets::error_note(note.clone())
                    })
                    .into_any_element(),
            );
        }
        let proxy = section_card(Section::Proxy, proxy_rows);

        let active = self.section.min(SECTIONS.len() - 1);
        let shown = match SECTIONS[active] {
            Section::Account => account,
            Section::Security => security,
            Section::App => app,
            Section::Appearance => section_card(Section::Appearance, self.appearance_rows(cx)),
            Section::Playback => playback,
            Section::Sound => sound,
            Section::Captions => section_card(Section::Captions, self.captions_rows(cx)),
            Section::Storage => section_card(Section::Storage, self.storage_rows(cx)),
            Section::Chat => chat,
            Section::Highlights => highlights,
            Section::Notifications => notifications,
            Section::Links => links,
            Section::Directory => directory,
            Section::Proxy => proxy,
            Section::ThirdParty => section_card(Section::ThirdParty, self.third_party_rows(cx)),
            Section::Advanced => section_card(Section::Advanced, self.advanced_rows(cx)),
            Section::About => {
                let root = self.root.clone();
                let view = self
                    .about
                    .get_or_insert_with(|| cx.new(|cx| crate::pages::about::AboutPage::embedded(root, cx)))
                    .clone();
                div().w_full().child(view)
            }
        };
        let compact = f32::from(window.viewport_size().width) < theme::RAIL_BELOW + 100.;
        div()
            .size_full()
            .flex()
            .relative()
            .child(self.nav(active, compact, cx))
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .h_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(px(theme::S4))
                    .pl(px(theme::S6))
                    .pr(px(theme::S8))
                    .pt(px(theme::S4))
                    .pb(px(theme::S8))
                    .child(
                        div()
                            .w_full()
                            .max_w(px(800.))
                            .px(px(theme::S1))
                            .pt(px(theme::S3))
                            .pb(px(theme::S2))
                            .child(page_head(
                                "settings",
                                tx!("settings_title", "Settings"),
                                Some(tx!(
                                    "settings_caption",
                                    "Saved on this computer as you change them."
                                )),
                            )),
                    )
                    // Only the picked section; it fades in when the choice changes.
                    .child(
                        div().w_full().child(shown).with_animation(
                            ("settings-section", active),
                            gpui::Animation::new(std::time::Duration::from_millis(180))
                                .with_easing(gpui::ease_out_quint()),
                            |d, t| d.opacity(0.25 + 0.75 * t),
                        ),
                    ),
            )
            // Along the right edge, which is the section column's.
            .child(crate::ui::kit::page_scrollbar(&self.scroll))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_round_trip() {
        crate::account::vault::open_for_tests();
        let mut s = Settings::default();
        s.max_height = 720;
        s.languages = vec!["tr".into()];
        s.proxy.kind = ProxyKind::Http;
        s.proxy.scope = ProxyScope::All;
        s.proxy.host = "h".into();
        s.proxy.port = 8080;
        s.proxy.password = Some("pw".into());
        let json = serde_json::to_string(&Stored::from(&s)).unwrap();
        assert!(!json.contains("\"pw\"") && json.contains("kv1:"));
        let back = serde_json::from_str::<Stored>(&json)
            .unwrap()
            .into_settings();
        assert_eq!(back.max_height, 720);
        assert_eq!(back.proxy, s.proxy);
        // Unknown and missing fields fall back to the defaults.
        let d = serde_json::from_str::<Stored>("{\"x\":1}")
            .unwrap()
            .into_settings();
        assert_eq!(d.live_buffer_ms, 1_500);
    }
}

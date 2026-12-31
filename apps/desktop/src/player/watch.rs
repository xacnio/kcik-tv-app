//! Watching one channel: the low-latency picture (IVS LL-HLS through telecine onto a shared D3D11 texture) with an
//! overlay of controls, beside its live chat. Also the mini player shown on other pages while it plays.

mod mod_view;
mod widget_window;

use crate::chat::chat_view::{ChatPanel, ChatTarget};
use crate::system::i18n::{t, tf};
use crate::player::player_prefs;
use crate::player::player_view::{self as pv, EqPanel, Overlay};
use crate::root::{Root, Route};
use crate::{ui::images, player::media_controls, player::popout, system::rt, pages::settings, ui::theme, ui, ui::widgets};
use gpui::{
    AnyElement, AnyWindowHandle, App, ClickEvent, Context, CursorStyle, Entity, FocusHandle,
    FontWeight, IntoElement, KeyDownEvent, MouseButton, ObjectFit, ParentElement, Render,
    ScrollHandle, SharedString, Styled, Subscription, WeakEntity, Window, div, img, prelude::*, px,
    relative,
};
use gpui_component::slider::{SliderEvent, SliderState};
use kciktv_hls::{DvrPlaylist, SegmentTiming, StopHandle};
use kciktv_player::{AudioOutput, Event, Options, Player, State};
use std::io::Read;
use std::rc::Rc;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A pause longer than this resumes at the live edge (the stream is opened again).
const RESUME_IN_PLACE: Duration = Duration::from_secs(4);
/// No new frame for this long while playing: the stream is opened again.
const FROZEN: Duration = Duration::from_secs(15);
/// No first picture after this long: the stream is opened again.
const NO_PICTURE: Duration = Duration::from_secs(40);
const LIVE_POLL: Duration = Duration::from_secs(60);
const OFFLINE_POLL: Duration = Duration::from_secs(30);
/// Automatic reconnections in a row before the error is shown with a Retry button.
const MAX_RECOVERIES: u32 = 3;
/// Rewind steps (arrow keys, buttons).
const SKIP: f64 = 10.0;
/// A rewind target closer than this to live plays live instead.
const NEAR_LIVE: f64 = 15.0;
/// Catch-up plays this much faster.
const CATCH_UP_SPEED: f64 = 1.1;
/// From this far behind (seconds, with catch-up on) the stream jumps to the live edge by itself.
const AUTO_JUMP_SECS: f64 = 12.;
/// Sound only: the smallest rendition is read, its picture not decoded, so the picture comes back without
/// reconnecting (a rewind reads the archive's sound alone).
const AUDIO_ONLY_HEIGHT: i32 = 1;
/// Minimized this long with nothing else showing the picture: it stops being decoded (a quick look back stays
/// instant). The sound plays on.
pub(crate) const PICTURE_AWAY_AFTER: Duration = Duration::from_secs(3);

thread_local! {
    /// The watch header's last drawn width (whether the goals fit beside the bar).
    static HEADER_W: std::cell::Cell<f32> = const { std::cell::Cell::new(0.) };
    /// The newest live page (the tray reaches the stream through it).
    static CURRENT: std::cell::RefCell<Option<WeakEntity<Watch>>> = const { std::cell::RefCell::new(None) };
}

/// The live stream playing, if any (full size or in the mini player).
pub fn current(cx: &App) -> Option<Entity<Watch>> {
    let _ = cx;
    CURRENT.with(|current| current.borrow().as_ref().and_then(|w| w.upgrade()))
}

/// What the channel endpoint says about the stream.
#[derive(Clone, Debug, Default)]
pub struct ChannelInfo {
    pub slug: String,
    pub name: String,
    pub avatar: String,
    pub title: String,
    pub category: String,
    pub viewers: i64,
    pub playback_url: Option<String>,
    pub chatroom_id: Option<i64>,
    pub channel_id: Option<i64>,
    pub offline_banner: String,
    /// When the broadcast started (ms since the epoch).
    pub started_at_ms: Option<i64>,
    /// The broadcast's id (its DVR archive is found by it).
    pub livestream_id: Option<i64>,
    /// Marked 18+.
    pub mature: bool,
    pub verified: bool,
    /// The channel takes subscriptions (the subscribe and gift buttons show).
    pub subscriptions: bool,
    /// The channel's banner (the backdrop while the stream opens).
    pub banner: String,
    /// Kick withholds the stream from this region (it plays through the proxy).
    pub restricted: bool,
    /// The language the streamer lists (ISO 639-1), where caption language detection starts.
    pub language: Option<String>,
}

/// Kick withholds the channel's stream from this region (kick.com's "Content unavailable in your region").
#[derive(Debug)]
pub struct RegionBlocked;

impl std::fmt::Display for RegionBlocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the stream is not available in this region")
    }
}

impl std::error::Error for RegionBlocked {}

/// Whether Kick withholds `slug`'s stream from this region; what the channel request's refusal means.
async fn region_blocked(slug: &str) -> bool {
    match rt::api().region_restricted(slug).await {
        Ok(blocked) => blocked,
        Err(e) => {
            log::debug!("region check for {slug} failed: {e}");
            false
        }
    }
}

fn parse_time(value: &str) -> Option<i64> {
    let mut text = value.trim().replace(' ', "T");
    if !text.ends_with('Z') && !text.contains('+') {
        text.push('Z');
    }
    kciktv_core::format::parse_iso_millis(&text).filter(|ms| *ms > 0)
}

async fn channel_info(slug: String) -> anyhow::Result<ChannelInfo> {
    // Through a proxy that takes only the geo-blocked paths, the channel answers through it; the video follows
    // it only for a stream Kick withholds here, which only a direct question tells.
    let proxy = rt::http().proxy();
    let probe = proxy.is_configured() && proxy.scope == kciktv_core::http::ProxyScope::Critical;
    let api = rt::api();
    let (channel, restricted) = tokio::join!(api.channel(&slug), async {
        probe && region_blocked(&slug).await
    });
    let channel = match channel {
        Ok(channel) => channel,
        Err(e) => {
            // Kick says so in the refusal; a bare 403/451 (another wording) is asked about directly.
            let refused = matches!(
                e,
                kciktv_core::Error::Status {
                    status: 403 | 451,
                    ..
                }
            );
            if restricted
                || e.is_region_blocked()
                || (refused && !probe && region_blocked(&slug).await)
            {
                return Err(RegionBlocked.into());
            }
            return Err(e.into());
        }
    };
    let live = channel.livestream.as_ref().filter(|_| channel.is_live());
    Ok(ChannelInfo {
        name: Some(channel.username())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| slug.clone()),
        avatar: channel.effective_profile_pic_url(),
        title: live
            .and_then(|l| l.session_title.clone())
            .unwrap_or_default(),
        category: live
            .and_then(|l| l.categories.first())
            .map(|c| c.name.clone())
            .unwrap_or_default(),
        viewers: live.and_then(|l| l.viewer_count).unwrap_or(0),
        playback_url: channel
            .playback_url
            .clone()
            .filter(|u| !u.is_empty() && channel.is_live()),
        chatroom_id: channel.chatroom_id(),
        channel_id: Some(channel.id),
        offline_banner: channel.effective_offline_banner_url(),
        started_at_ms: live
            .and_then(|l| l.start_time.as_deref().or(l.created_at.as_deref()))
            .and_then(parse_time),
        livestream_id: live.map(|l| l.id).filter(|id| *id > 0),
        mature: live.and_then(|l| l.is_mature).unwrap_or(false),
        verified: channel.verified.unwrap_or(false),
        subscriptions: channel.subscription_enabled.unwrap_or(false),
        banner: channel
            .banner_image
            .as_ref()
            .and_then(|b| b.url.clone().or(b.src.clone()))
            .unwrap_or_default(),
        restricted,
        language: live
            .and_then(|l| l.lang_iso.clone())
            .filter(|l| !l.is_empty())
            .map(|l| l.to_lowercase()),
        slug,
    })
}

/// Text from `url` through the core's client (Kick's playlists sit behind Cloudflare, which turns others away).
async fn get_text(url: String) -> anyhow::Result<String> {
    let reply = rt::http()
        .send(kciktv_core::http::Request::get(url).header("Accept", "*/*"))
        .await?;
    if !reply.is_success() {
        anyhow::bail!("HTTP {}", reply.status);
    }
    Ok(reply.body)
}

/// A closed snapshot of the DVR archive at `master_url`, in the rendition for `height`.
async fn fetch_dvr(master_url: String, height: i32) -> anyhow::Result<DvrPlaylist> {
    let master = get_text(master_url.clone()).await?;
    let variant = kciktv_hls::pick_vod_variant(&master_url, &master, height)?;
    let media = get_text(variant.media_url.clone()).await?;
    Ok(kciktv_hls::dvr_snapshot(&variant.media_url, &media)?)
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    /// Asking the channel, or connecting.
    Loading,
    Live,
    Offline,
    /// Marked 18+: asks first (the playback address waits here).
    Mature(String),
    /// Gave up; shown with a Retry button.
    Failed(String),
    /// Kick withholds the stream from this region.
    Restricted,
}

/// Whether the stream can be rewound: its DVR archive (multivariant playlist), looked up once per broadcast.
#[derive(Clone, Debug, PartialEq)]
enum DvrLookup {
    Unknown,
    Looking,
    Missing,
    Found(String),
}

/// Playing back from the DVR archive instead of live.
struct Rewind {
    playlist: DvrPlaylist,
}

/// Readings the live reader shares from its own thread.
#[derive(Default)]
struct Feed {
    /// The height being read now (it starts small, then moves up).
    height: AtomicI32,
    /// The ladder the master playlist offers, best first.
    heights: Mutex<Vec<i32>>,
    /// Each of those heights with its frame rate.
    rates: Mutex<Vec<(i32, f32)>>,
    /// The last segment's arrival against its broadcast time, and when it came.
    timing: Mutex<Option<(SegmentTiming, Instant)>>,
}

/// A chat sheet's column beside the chat: widest, narrowest, and the least the video keeps (else it opens below).
const SIDE_DOCK_MAX: f32 = 340.;
const SIDE_DOCK_MIN: f32 = 260.;
const SIDE_DOCK_MIN_VIDEO: f32 = 400.;
/// An extension's panel there (Blerp's soundboard, four tiles a row): its column's widths.
const EXT_DOCK_MAX: f32 = 476.;
const EXT_DOCK_MIN: f32 = 300.;

pub struct Watch {
    me: WeakEntity<Watch>,
    root: WeakEntity<Root>,
    info: ChannelInfo,
    phase: Phase,
    /// Shown over the picture (opening, buffering, reconnecting).
    status: Option<String>,
    player: Option<Player>,
    stop: Option<StopHandle>,
    /// The player the page was opened from, still playing until this page's own player has its first picture.
    bridge: Option<Bridge>,
    reconnections: Option<Arc<Mutex<u32>>>,
    /// The live stream's Auto controller (a new maximum quality goes to it without reopening).
    abr: Option<Arc<Mutex<kciktv_hls::Abr>>>,
    feed: Arc<Feed>,
    picture_ready: bool,
    buffering: bool,
    chat: Entity<ChatPanel>,
    /// Bell, follow, gift subs and subscribe beside the channel's name.
    channel_actions: Entity<crate::ui::channel_actions::ChannelActions>,
    /// The chat's sheets, drawn under the player in place of the channel's details (the chat stays whole).
    dock: Entity<crate::chat::chat_view::dock::SheetDock>,
    /// A chat sheet is open in the dock.
    dock_open: bool,
    /// What's open there is an extension's panel (Blerp's soundboard): a wider column.
    dock_wide: bool,
    /// The chat's left edge is being dragged (its width is saved when the drag ends).
    chat_resizing: bool,
    /// The sheet column's width beside the chat, easing as it opens and closes (0: none).
    side_tween: theme::Tween,
    /// Kick's mod view: widgets around the chat (moderators only).
    mod_view: Option<mod_view::ModView>,
    /// The channel whose remembered mod view was looked at (once the viewer is known to moderate it).
    mod_view_checked: Option<String>,
    /// When the page came back from the mod view: the chat and what's under the player come in from then.
    back_at: Option<std::time::Instant>,
    /// The channel's About under the player (bio, socials, panels).
    about: Entity<crate::player::watch_about::ChannelAbout>,
    /// The middle column's scroll (player, channel, About).
    column_scroll: ScrollHandle,
    chat_room: Option<i64>,
    /// Bumped on every reopen, so late results for an older stream are thrown away.
    generation: u64,
    opened_at: Instant,
    paused_at: Option<Instant>,
    /// The frame counter, and when it last moved.
    frames: (u64, Instant),
    playing_since: Option<Instant>,
    recoveries: u32,
    last_live_poll: Instant,
    last_offline_poll: Instant,
    fullscreen: bool,
    /// When full screen was last asked for (the window switches a moment later).
    fullscreen_since: Instant,
    theater: bool,
    show_stats: bool,
    /// The automatic caption on screen.
    caption: Option<SharedString>,
    fps: pv::FpsMeter,
    overlay: Overlay,
    bar_hovered: bool,
    muted: bool,
    volume: f32,
    volume_slider: Entity<SliderState>,
    focus: FocusHandle,
    /// This page's id (the media controls know their owner by it) and its window's handle.
    id: u64,
    hwnd: isize,
    /// Plays the sound only.
    audio_only: bool,
    /// Sound only while the window is in the tray, whatever the saved choice.
    background_audio: bool,
    /// The main window is minimized and nothing else shows the picture: it is not decoded, the sound plays on.
    out_of_sight: bool,
    /// Since when the window has been minimized with the picture nowhere else.
    minimized_since: Option<Instant>,
    /// The player's picture can be switched off and on while it plays (it was opened with one).
    switchable: bool,
    /// The live reader is held at its smallest picture for sound only.
    sound_rung: bool,
    catching_up: bool,
    /// When the stream last jumped to the live edge for being far behind (not again within a minute).
    last_live_jump: Option<Instant>,
    dvr: DvrLookup,
    rewind: Option<Rewind>,
    /// Where a rewind is being fetched to (wall-clock ms), shown meanwhile.
    rewinding_to: Option<i64>,
    seek_drag: Option<f32>,
    /// The picture is in the pop-out window.
    popped: Option<AnyWindowHandle>,
    /// The chat is in a window of its own (outside the mod view, which keeps its own windows).
    chat_window: Option<AnyWindowHandle>,
    eq_panel: Option<Entity<EqPanel>>,
    /// The captions panel (the CC button's right click, the settings menu's Captions).
    captions_panel: Option<Entity<crate::player::captions_panel::CaptionsPanel>>,
    /// A short message over the picture, until the instant.
    note: Option<(SharedString, Instant)>,
    /// The second the clocks (uptime, time behind live) were last drawn for.
    clock_second: u64,
    /// Seconds to seek to once the rewind input is open.
    pending_seek: Option<f64>,
    /// Where the picture was (wall-clock ms) when paused.
    paused_shown_ms: Option<i64>,
    /// The player was let go while paused out of sight; resuming opens it again.
    released: bool,
    /// The mouse is over the volume (its slider is open).
    volume_open: bool,
    /// Where the mouse is over the seek bar (0-1).
    seek_hover: Option<f32>,
    /// The "create a clip" dialog over the page, and the watch on its closing.
    clip_maker: Option<(Entity<crate::player::clip_maker::ClipMaker>, Subscription)>,
    /// Opens the pop-out when the main window is minimized (and closes it when it comes back).
    auto_pop: popout::AutoPop,
    /// The extensions on this channel (their chat header buttons and panels).
    ext: crate::system::ext::ChannelHost,
    _subscriptions: Vec<Subscription>,
}

/// A playing stream handed to the watch page it opens (see `Watch::bridge`).
pub struct Bridge {
    pub slug: String,
    pub player: Player,
    pub stop: Option<StopHandle>,
}

/// The stream handed over and not yet taken (the watch page for it is being made).
static BRIDGE: std::sync::Mutex<Option<Bridge>> = std::sync::Mutex::new(None);
/// How long a handed-over stream is kept at most, and stays under the page's own picture while that fades up.
const BRIDGE_MAX: Duration = Duration::from_secs(10);
const BRIDGE_OVERLAP: Duration = Duration::from_millis(800);

/// Hands a playing stream to the watch page about to open on it.
pub fn offer_bridge(bridge: Bridge) {
    let old = BRIDGE.lock().unwrap().replace(bridge);
    if let Some(old) = old {
        pv::stop_player(Some(old.player), old.stop);
    }
}

/// A stream handed over and not wanted stops.
pub fn discard_bridge() {
    if let Some(old) = BRIDGE.lock().unwrap().take() {
        pv::stop_player(Some(old.player), old.stop);
    }
}

/// The stream handed over for `slug` (another one is stopped).
fn take_bridge(slug: &str) -> Option<Bridge> {
    let bridge = BRIDGE.lock().unwrap().take()?;
    if bridge.slug == slug {
        Some(bridge)
    } else {
        pv::stop_player(Some(bridge.player), bridge.stop);
        None
    }
}

/// Back from the mod view: the chat, then what's under the player, come in (as the mod view's widgets).
const BACK_MS: f32 = 320.;
const BACK_STEP_MS: f32 = 70.;

impl Watch {
    /// The handed-over stream stops (this page's own picture is up, or isn't coming).
    fn drop_bridge(&mut self, cx: &mut Context<Self>) {
        if let Some(bridge) = self.bridge.take() {
            pv::stop_player(Some(bridge.player), bridge.stop);
            cx.notify();
        }
    }

    /// How far the `order`-th part of the page is in after leaving the mod view (1: in place); asks for frames until all are.
    fn back_shown(&mut self, order: usize, window: &mut Window) -> f32 {
        let Some(at) = self.back_at else { return 1. };
        let ms = at.elapsed().as_secs_f32() * 1000.;
        if ms >= BACK_MS + BACK_STEP_MS * 2. {
            self.back_at = None;
            return 1.;
        }
        window.request_animation_frame();
        let t = ((ms - order as f32 * BACK_STEP_MS) / BACK_MS).clamp(0., 1.);
        1. - (1. - t).powi(3)
    }

    /// A child view laid out by `style`: cached, except while the mod view's widgets animate (a cached view keeps its opacity).
    fn view_el(&self, view: gpui::AnyView, style: gpui::StyleRefinement) -> AnyElement {
        if self.mod_view.as_ref().is_some_and(|m| m.animating()) || self.back_at.is_some() {
            let mut d = div();
            *d.style() = style;
            d.child(view).into_any_element()
        } else {
            view.cached(style).into_any_element()
        }
    }
}

impl Watch {
    pub fn new(
        slug: String,
        root: WeakEntity<Root>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let bridge = take_bridge(&slug);
        if bridge.is_some() {
            // Not kept past this (the page's own player is up by then, or it isn't coming).
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(BRIDGE_MAX).await;
                let _ = this.update(cx, |w, cx| w.drop_bridge(cx));
            })
            .detach();
        }
        let chat = cx.new(|cx| ChatPanel::new(root.clone(), window, cx));
        chat.update(cx, |chat, cx| chat.set_docked(true, cx));
        let dock = cx.new(|cx| crate::chat::chat_view::dock::SheetDock::new(&chat, cx));
        // The column swaps the channel's details for the dock while a sheet is open.
        let dock_watch = cx.observe(&chat, |this: &mut Watch, chat, cx| {
            let open = chat.read(cx).docked_sheet_open();
            let wide = chat.read(cx).docked_ext_open();
            if wide != this.dock_wide {
                this.dock_wide = wide;
                cx.notify();
            }
            if open != this.dock_open {
                this.dock_open = open;
                this.column_scroll.set_offset(gpui::point(px(0.), px(0.)));
                cx.notify();
            }
        });
        // The chat's channel events: going live reloads the stream; a new title or category shows at once.
        let chat_events = cx.subscribe(
            &chat,
            |this: &mut Watch, _, event: &crate::chat::chat_view::ChatPanelEvent, cx| match event {
                crate::chat::chat_view::ChatPanelEvent::WentLive => {
                    if matches!(this.phase, Phase::Offline | Phase::Failed(_)) {
                        this.reload(cx);
                    }
                }
                crate::chat::chat_view::ChatPanelEvent::StreamUpdated { title, category } => {
                    if let Some(title) = title {
                        this.info.title = title.clone();
                    }
                    if let Some(category) = category {
                        this.info.category = category.clone();
                    }
                    cx.notify();
                }
                crate::chat::chat_view::ChatPanelEvent::ToggleModView => this.toggle_mod_view(cx),
                crate::chat::chat_view::ChatPanelEvent::PopOut => this.pop_out_chat(cx),
                crate::chat::chat_view::ChatPanelEvent::Extension {
                    id,
                    anchor,
                    near,
                    at,
                } => this.open_ext(id, *anchor, *near, *at, cx),
            },
        );
        let about = {
            let slug = slug.clone();
            cx.new(|cx| crate::player::watch_about::ChannelAbout::new(slug, cx))
        };
        let saved = settings::get();
        let volume_slider = pv::volume_state(cx);
        let subscription = cx.subscribe(
            &volume_slider,
            |this: &mut Watch, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event;
                this.apply_volume(value.end() / 100., cx);
            },
        );
        let focus = cx.focus_handle();
        window.focus(&focus);
        let now = Instant::now();
        let hwnd = media_controls::native_handle(window);
        CURRENT.with(|current| *current.borrow_mut() = Some(cx.entity().downgrade()));
        let channel_actions = {
            let root = root.clone();
            cx.new(|_| crate::ui::channel_actions::ChannelActions::new(root))
        };
        let mut this = Watch {
            channel_actions,
            me: cx.entity().downgrade(),
            root,
            info: ChannelInfo {
                slug: slug.clone(),
                name: slug.clone(),
                ..Default::default()
            },
            phase: Phase::Loading,
            status: Some(t("player_opening").to_string()),
            player: None,
            stop: None,
            reconnections: None,
            abr: None,
            feed: Arc::default(),
            picture_ready: false,
            buffering: false,
            chat,
            dock,
            dock_open: false,
            dock_wide: false,
            chat_resizing: false,
            side_tween: theme::Tween::at(0.),
            mod_view: None,
            mod_view_checked: None,
            back_at: None,
            bridge,
            about,
            column_scroll: ScrollHandle::new(),
            chat_room: None,
            generation: 0,
            opened_at: now,
            paused_at: None,
            frames: (0, now),
            playing_since: None,
            recoveries: 0,
            last_live_poll: now,
            last_offline_poll: now,
            fullscreen: false,
            fullscreen_since: now,
            theater: false,
            show_stats: false,
            caption: None,
            fps: Default::default(),
            overlay: Overlay::default(),
            bar_hovered: false,
            muted: saved.muted,
            volume: saved.volume,
            volume_slider,
            focus,
            id: cx.entity_id().as_u64(),
            hwnd,
            audio_only: player_prefs::get().audio_only,
            background_audio: false,
            out_of_sight: false,
            minimized_since: None,
            switchable: false,
            sound_rung: false,
            catching_up: false,
            last_live_jump: None,
            dvr: DvrLookup::Unknown,
            rewind: None,
            rewinding_to: None,
            seek_drag: None,
            popped: None,
            chat_window: None,
            eq_panel: None,
            captions_panel: None,
            note: None,
            clock_second: 0,
            pending_seek: None,
            paused_shown_ms: None,
            released: false,
            volume_open: false,
            seek_hover: None,
            clip_maker: None,
            auto_pop: popout::AutoPop::default(),
            ext: crate::system::ext::ChannelHost::new(&slug),
            _subscriptions: vec![subscription, dock_watch, chat_events],
        };
        this.open(cx);
        this.poll_info(cx);
        this.run_ext(cx);
        this.restore_mod_view(cx);
        this
    }

    /// Keeps the extensions' buttons current when changed from outside (a web panel's badge), and handles their link requests.
    fn run_ext(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut seen = crate::system::ext::view_generation();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(700))
                    .await;
                let now = crate::system::ext::view_generation();
                if now == seen {
                    continue;
                }
                seen = now;
                let alive = this.update(cx, |_, cx| {
                    for url in crate::system::ext::web::take_links() {
                        crate::ui::link_prompt::ask(&url, cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The extensions' part of a draw: what they see of the page, their buttons in the chat header.
    fn sync_ext(&mut self, cx: &mut Context<Self>) {
        let shared = self.ext.shared();
        shared
            .watching
            .set(self.phase == Phase::Live && self.paused_at.is_none());
        shared.channel_id.set(self.info.channel_id.unwrap_or(0));
        self.ext.sync(cx);
        let buttons = self.ext.buttons(cx);
        self.chat
            .update(cx, |chat, cx| chat.set_ext_buttons(buttons, cx));
    }

    /// An extension's button in the chat header was clicked.
    fn open_ext(
        &mut self,
        id: &str,
        anchor: Option<[i32; 4]>,
        near: Option<isize>,
        at: gpui::Bounds<gpui::Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = self.ext.open(id, anchor, near) {
            let id = gpui::SharedString::from(id.to_string());
            self.chat
                .update(cx, |chat, cx| chat.toggle_ext_panel(id, view, at, cx));
        }
    }

    pub fn slug(&self) -> &str {
        &self.info.slug
    }

    /// What Discord's Rich Presence shows for the stream.
    pub fn presence(&self) -> crate::system::discord::Live {
        crate::system::discord::Live {
            slug: self.info.slug.clone(),
            name: self.info.name.clone(),
            avatar: self.info.avatar.clone(),
            title: self.info.title.clone(),
            category: self.info.category.clone(),
            viewers: self.info.viewers,
            on_air: matches!(self.phase, Phase::Live),
            paused: self.paused_at.is_some(),
        }
    }

    /// The page fills the window (no sidebar or top bar).
    pub fn is_fullscreen(&self) -> bool {
        self.fullscreen
    }

    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// The window left this page while in full screen.
    pub fn leave_fullscreen(&mut self) {
        self.fullscreen = false;
    }

    /// The picture is in the pop-out window (the mini player then hides).
    pub fn is_popped(&self) -> bool {
        self.popped.is_some()
    }

    pub fn set_popped(&mut self, window: Option<AnyWindowHandle>, cx: &mut Context<Self>) {
        self.popped = window;
        cx.notify();
    }

    /// What the pop-out window draws.
    pub fn popout_view(&self) -> popout::View {
        let note = match &self.phase {
            Phase::Offline => Some(tf("player_offline_title", &[&self.info.name]).to_string()),
            Phase::Failed(m) => Some(m.clone()),
            Phase::Mature(_) => Some(t("mature_content_warning").to_string()),
            Phase::Restricted => Some(t("region_blocked_title").to_string()),
            _ if self.audio_only => Some(t("quality_audio_only").to_string()),
            _ => self.status.clone(),
        };
        let behind = self.phase == Phase::Live
            && (self.rewind.is_some() || self.rewinding_to.is_some() || self.paused_at.is_some());
        popout::View {
            texture: self.texture(),
            title: self.info.name.clone(),
            paused: self.is_paused(),
            note,
            muted: self.muted,
            audio_only: self.audio_only,
            behind_live: (self.phase == Phase::Live).then_some(behind),
            caption: self.caption.clone().filter(|_| self.phase == Phase::Live),
        }
    }

    /// Sound only on or off (the pop-out's button).
    pub fn toggle_audio_only(&mut self, cx: &mut Context<Self>) {
        let on = !self.audio_only;
        self.set_audio_only(on, cx);
    }

    /// Sound only while the window is in the tray (`on`); the saved choice is left alone.
    pub fn set_background_audio(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.background_audio == on {
            return;
        }
        self.background_audio = on;
        let wanted = player_prefs::get().audio_only || on;
        if wanted == self.audio_only || self.player.is_none() {
            return;
        }
        if self.switchable {
            self.audio_only = wanted;
            self.apply_picture(cx);
        } else if self.rewind.is_none() && self.paused_at.is_none() {
            self.go_live(cx);
        }
    }

    /// Whether the picture is off: sound only, or out of sight.
    fn picture_off(&self) -> bool {
        self.audio_only || self.out_of_sight
    }

    /// Applies sound only and being out of sight to the playing stream without stopping it: the picture's
    /// decoding stops or comes back (from the next key frame), and for sound only the live reader moves to its
    /// smallest picture from the next segment. False when it can't (a player opened without a picture).
    fn apply_picture(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(player) = &self.player else {
            return true;
        };
        let off = self.picture_off();
        if !self.switchable {
            return off;
        }
        if self.rewind.is_none() && self.sound_rung != self.audio_only {
            if let Some(abr) = &self.abr {
                let height = if self.audio_only {
                    AUDIO_ONLY_HEIGHT
                } else {
                    settings::get().max_height
                };
                abr.lock().unwrap().set_maximum(height);
            }
            self.sound_rung = self.audio_only;
        }
        if player.picture() == !off {
            return true;
        }
        player.set_picture(!off);
        if off {
            // The sound playing is the picture's stand-in (still opening, the first sound is).
            if player.state() == State::Playing {
                self.picture_ready = true;
                self.status = None;
            }
        } else {
            // Until the next key frame: the stream's thumbnail, as while opening.
            self.picture_ready = false;
            self.status = None;
            self.opened_at = Instant::now();
        }
        self.frames = (0, Instant::now());
        cx.notify();
        true
    }

    /// Minimized with the picture nowhere else (the pop-out), it stops being decoded after a moment; back in
    /// sight, it returns from the next key frame. The sound plays on throughout.
    fn follow_sight(&mut self, cx: &mut Context<Self>) {
        let minimized = popout::minimized(self.hwnd) && self.popped.is_none();
        if !minimized {
            self.minimized_since = None;
        } else if self.minimized_since.is_none() {
            self.minimized_since = Some(Instant::now());
        }
        let away = self
            .minimized_since
            .is_some_and(|at| at.elapsed() >= PICTURE_AWAY_AFTER);
        if away != self.out_of_sight {
            self.out_of_sight = away;
            log::debug!(
                "{}: picture {} (window {})",
                self.info.slug,
                if away { "off" } else { "on" },
                if away { "minimized" } else { "back" }
            );
            self.apply_picture(cx);
        }
    }

    /// Back to the live edge from a rewind or a pause (the LIVE pill, the pop-out's button).
    pub fn return_to_live(&mut self, cx: &mut Context<Self>) {
        if self.paused_at.is_some() && self.rewind.is_none() {
            self.paused_at = None;
            self.paused_shown_ms = None;
        }
        self.go_live(cx);
    }

    /// Paused while nobody looks: lets the player go (its decoder, GPU device and buffers).
    pub fn release_paused(&mut self, cx: &mut Context<Self>) -> bool {
        if self.paused_at.is_none() || self.player.is_none() || self.popped.is_some() {
            return false;
        }
        log::debug!("{}: paused out of sight, player let go", self.info.slug);
        self.stop_player();
        self.released = true;
        cx.notify();
        true
    }

    fn pop_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popped.is_some() {
            return;
        }
        self.set_fullscreen(false, window, cx);
        self.open_pop_out(cx);
    }

    fn open_pop_out(&mut self, cx: &mut Context<Self>) {
        if self.popped.is_some() {
            return;
        }
        // Opened after this update: the new window draws at once, reading this page.
        let (me, root) = (self.me.clone(), self.root.clone());
        cx.defer(move |cx| {
            let handle = popout::open(popout::Source::Live(me.clone()), root, cx);
            let _ = me.update(cx, |w, cx| {
                w.popped = handle;
                cx.notify();
            });
        });
    }

    fn show_note(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.note = Some((text.into(), Instant::now() + Duration::from_secs(3)));
        cx.notify();
    }

    /// Asks the channel again and plays it from the live edge (or shows it offline).
    fn open(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.stop_player();
        self.phase = Phase::Loading;
        self.status = Some(t("player_opening").to_string());
        let fetch = rt::spawn(channel_info(self.info.slug.clone()));
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |w, cx| {
                if w.generation != generation {
                    return;
                }
                match result {
                    Some(Ok(info)) => w.apply_info(info, cx),
                    Some(Err(e)) if e.is::<RegionBlocked>() => {
                        w.stop_player();
                        w.drop_bridge(cx);
                        w.phase = Phase::Restricted;
                        w.status = None;
                        cx.notify();
                    }
                    Some(Err(e)) => w.fail(tf("player_channel_failed", &[&e]).to_string(), cx),
                    None => w.fail(t("player_channel_failed_plain").to_string(), cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_info(&mut self, info: ChannelInfo, cx: &mut Context<Self>) {
        let playback = info.playback_url.clone();
        if info.livestream_id != self.info.livestream_id {
            self.dvr = DvrLookup::Unknown;
        }
        self.info = info;
        if self.info.channel_id.is_some() {
            let (slug, name, subscriptions) = (
                self.info.slug.clone(),
                self.info.name.clone(),
                self.info.subscriptions,
            );
            self.channel_actions.update(cx, |a, cx| {
                a.set_channel(&slug, &name, subscriptions, None, cx)
            });
        }
        if let Some(id) = self
            .info
            .chatroom_id
            .filter(|id| self.chat_room != Some(*id))
        {
            self.chat_room = Some(id);
            let target = ChatTarget {
                slug: self.info.slug.clone(),
                channel_id: self.info.channel_id,
                chatroom_id: id,
            };
            self.chat
                .update(cx, |chat, cx| chat.set_channel(target, cx));
        }
        match playback {
            Some(url) if self.info.mature && !pv::mature_allowed(&self.info.slug) => {
                self.stop_player();
                self.phase = Phase::Mature(url);
                self.drop_bridge(cx);
                self.status = None;
            }
            Some(url) => {
                self.start(&url, cx);
                self.look_up_dvr(cx);
            }
            None => {
                self.stop_player();
                self.drop_bridge(cx);
                self.phase = Phase::Offline;
                self.status = None;
                self.last_offline_poll = Instant::now();
            }
        }
        cx.notify();
    }

    /// Starts the player on `playback_url`'s live edge.
    fn start(&mut self, playback_url: &str, cx: &mut Context<Self>) {
        self.stop_player();
        let saved = settings::get();
        let feed = Arc::new(Feed::default());
        let callbacks = kciktv_hls::LiveCallbacks {
            log: Some(Arc::new(|line: &str| log::debug!("hls: {line}"))),
            quality_changed: Some({
                let feed = feed.clone();
                Arc::new(move |height| feed.height.store(height, Ordering::Relaxed))
            }),
            qualities_found: Some({
                let feed = feed.clone();
                Arc::new(move |heights: &[i32]| *feed.heights.lock().unwrap() = heights.to_vec())
            }),
            renditions_found: Some({
                let feed = feed.clone();
                Arc::new(move |rates: &[(i32, f32)]| *feed.rates.lock().unwrap() = rates.to_vec())
            }),
            segment_read: Some({
                let feed = feed.clone();
                Arc::new(move |timing: &SegmentTiming| {
                    *feed.timing.lock().unwrap() = Some((timing.clone(), Instant::now()))
                })
            }),
        };
        self.audio_only = player_prefs::get().audio_only || self.background_audio;
        // Auto follows the connection (down when it struggles, up again carefully); a chosen height is its ceiling
        // with dynamic quality, else kept.
        let adaptive = saved.max_height == 0 || player_prefs::get().dynamic_quality;
        let via_proxy = settings::stream_via_proxy(self.info.restricted);
        let reader = kciktv_hls::open_live_routed(
            playback_url,
            saved.max_height,
            adaptive,
            via_proxy,
            callbacks,
        );
        self.stop = Some(reader.stop_handle());
        self.reconnections = Some(reader.reconnections());
        self.abr = reader.abr();
        // Sound only reads the smallest picture (not decoded), so the picture can come back without reconnecting.
        if let Some(abr) = self.abr.as_ref().filter(|_| self.audio_only) {
            abr.lock().unwrap().set_maximum(AUDIO_ONLY_HEIGHT);
        }
        self.sound_rung = self.audio_only;
        let options = Options {
            audio: AudioOutput::Default,
            // Low latency: start as soon as this much is buffered, like the IVS player's low-latency mode.
            min_buffer: Duration::from_millis(saved.live_buffer_ms.clamp(300, 10_000)),
            // Live, read ahead at most this far (paused, it stops there): 20 s would hold ~20 MB of stream.
            max_buffer: Duration::from_millis(saved.live_buffer_ms.clamp(300, 10_000) + 6_000)
                .max(Duration::from_secs(8)),
            volume: self.volume,
            // Silent while the handed-over stream still plays (its sound goes on until this one's picture).
            muted: self.muted || self.bridge.is_some(),
            effects: player_prefs::effects(),
            ..Default::default()
        };
        let player = Player::open_reader(Box::new(reader) as Box<dyn Read + Send>, options);
        player.set_picture(!self.picture_off());
        self.player = Some(player);
        self.switchable = true;
        self.feed = feed;
        self.rewind = None;
        self.rewinding_to = None;
        self.catching_up = false;
        self.phase = Phase::Live;
        self.status = Some(t("player_connecting").to_string());
        self.picture_ready = false;
        self.buffering = false;
        self.paused_at = None;
        self.released = false;
        self.opened_at = Instant::now();
        self.frames = (0, Instant::now());
        self.playing_since = None;
        self.last_live_poll = Instant::now();
        self.watch_events(cx);
    }

    fn fail(&mut self, message: String, cx: &mut Context<Self>) {
        self.stop_player();
        self.drop_bridge(cx);
        self.phase = Phase::Failed(message);
        self.status = None;
        cx.notify();
    }

    /// The stream broke or froze: open it again a few times, then show the error.
    fn recover(&mut self, why: String, cx: &mut Context<Self>) {
        if self.recoveries >= MAX_RECOVERIES {
            self.fail(why, cx);
            return;
        }
        self.recoveries += 1;
        log::warn!(
            "{}: {why}; reconnecting ({}/{MAX_RECOVERIES})",
            self.info.slug,
            self.recoveries
        );
        self.open(cx);
        self.status = Some(t("player_reconnecting").to_string());
    }

    /// Follows the player's events (and watches for a frozen picture) until it is replaced.
    fn watch_events(&mut self, cx: &mut Context<Self>) {
        let Some(events) = self.player.as_ref().and_then(|p| p.events()) else {
            return;
        };
        let generation = self.generation;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let batch: Vec<Event> = events.try_iter().collect();
                let alive = this.update(cx, |w, cx| {
                    if w.generation != generation {
                        return false;
                    }
                    let changed = !batch.is_empty();
                    for event in batch {
                        if !w.on_event(event, cx) {
                            return false;
                        }
                    }
                    if !w.check_progress(cx) {
                        return false;
                    }
                    w.tick(cx);
                    if changed {
                        cx.notify();
                    }
                    true
                });
                if !matches!(alive, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// False once the player was replaced.
    fn on_event(&mut self, event: Event, cx: &mut Context<Self>) -> bool {
        match event {
            Event::Opened(_) => {
                if let (Some(at), Some(player)) = (self.pending_seek.take(), &self.player) {
                    player.seek(at);
                }
            }
            Event::State(State::Playing) if self.picture_off() && !self.picture_ready => {
                // No picture comes: the sound playing is the start.
                self.picture_ready = true;
                self.buffering = false;
                self.status = None;
                self.playing_since = Some(Instant::now());
                self.frames = (0, Instant::now());
            }
            Event::FirstPicture => {
                // The handed-over stream gives way: its sound now, its picture once this one has faded up.
                if let Some(bridge) = &self.bridge {
                    bridge.player.set_muted(true);
                    if let Some(player) = &self.player {
                        player.set_muted(self.muted);
                    }
                    let generation = self.generation;
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(BRIDGE_OVERLAP).await;
                        let _ = this.update(cx, |w, cx| {
                            if w.generation == generation {
                                w.drop_bridge(cx);
                            }
                        });
                    })
                    .detach();
                }
                self.picture_ready = true;
                self.status = None;
                self.playing_since = Some(Instant::now());
                self.frames = (0, Instant::now());
            }
            Event::State(State::Buffering) => {
                self.buffering = true;
                if !self.picture_ready {
                    self.status = Some(t("player_buffering").to_string());
                }
            }
            Event::State(State::Playing) => self.buffering = false,
            Event::State(State::Error(e)) if self.rewind.is_some() => {
                log::warn!("{}: rewind failed: {e}", self.info.slug);
                self.go_live(cx);
                self.show_note(t("player_rewind_failed_live"), cx);
                return false;
            }
            Event::State(State::Error(e)) => {
                self.recover(tf("player_playback_error", &[&e]).to_string(), cx);
                return false;
            }
            Event::State(State::Ended) if self.rewind.is_some() => {
                // Caught up with the end of the archive.
                self.go_live(cx);
                return false;
            }
            Event::State(State::Ended) => {
                self.recover(t("player_stream_ended").to_string(), cx);
                return false;
            }
            Event::Subtitle(line) => {
                self.caption = line.and_then(|s| match &*s {
                    kciktv_player::Subtitle::Text(text) => Some(SharedString::from(text.clone())),
                    _ => None,
                });
            }
            _ => {}
        }
        true
    }

    /// Opens the stream again when the picture froze or never came; false when it did.
    fn check_progress(&mut self, cx: &mut Context<Self>) -> bool {
        if self.phase != Phase::Live || self.paused_at.is_some() {
            return true;
        }
        let Some(player) = &self.player else {
            return true;
        };
        if !self.picture_ready {
            if self.opened_at.elapsed() > NO_PICTURE {
                self.recover(t("player_no_picture_came").to_string(), cx);
                return false;
            }
            return true;
        }
        let stats = player.stats();
        let frames = if self.picture_off() {
            stats.audio_frames
        } else {
            stats.frames
        };
        if frames != self.frames.0 {
            self.frames = (frames, Instant::now());
            if self
                .playing_since
                .is_some_and(|at| at.elapsed() > Duration::from_secs(30))
            {
                self.recoveries = 0;
            }
        } else if self.frames.1.elapsed() > FROZEN {
            self.recover(t("player_picture_stopped").to_string(), cx);
            return false;
        }
        true
    }

    /// Keeps the title and viewer count fresh while live, and looks for the stream to start while offline.
    fn poll_info(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let due = this.update(cx, |w, _| {
                    let slug = w.info.slug.clone();
                    match w.phase {
                        Phase::Live if w.last_live_poll.elapsed() >= LIVE_POLL => {
                            w.last_live_poll = Instant::now();
                            Some((true, slug, w.generation))
                        }
                        Phase::Offline if w.last_offline_poll.elapsed() >= OFFLINE_POLL => {
                            w.last_offline_poll = Instant::now();
                            Some((false, slug, w.generation))
                        }
                        _ => None,
                    }
                });
                let Ok(due) = due else { return };
                let Some((live, slug, generation)) = due else {
                    continue;
                };
                if live {
                    let fetched =
                        rt::spawn(async move { rt::api().channel_livestream(&slug).await }).await;
                    let Some(Ok(Some(stream))) = fetched else {
                        continue;
                    };
                    let alive = this.update(cx, |w, cx| {
                        if let Some(title) = stream.session_title.filter(|t| !t.is_empty()) {
                            w.info.title = title;
                        }
                        if let Some(viewers) = stream.viewers {
                            w.info.viewers = viewers;
                        }
                        if let Some(category) = stream
                            .category
                            .or_else(|| stream.categories.into_iter().next())
                        {
                            w.info.category = category.name;
                        }
                        if let Some(at) = stream.created_at.as_deref().and_then(parse_time) {
                            w.info.started_at_ms.get_or_insert(at);
                        }
                        cx.notify();
                    });
                    if alive.is_err() {
                        return;
                    }
                } else {
                    let fetched = rt::spawn(channel_info(slug)).await;
                    let Some(Ok(info)) = fetched else { continue };
                    let alive = this.update(cx, |w, cx| {
                        if w.generation == generation
                            && w.phase == Phase::Offline
                            && info.playback_url.is_some()
                        {
                            w.generation += 1;
                            w.recoveries = 0;
                            w.apply_info(info, cx);
                        }
                    });
                    if alive.is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
    }

    fn stop_player(&mut self) {
        pv::stop_player(self.player.take(), self.stop.take());
        self.reconnections = None;
        self.picture_ready = false;
        self.catching_up = false;
        self.switchable = false;
        media_controls::hide(self.id);
    }

    /// Every 100 ms while a player is on: sound effects, catch-up, media controls, the pop-out and the note's time.
    fn tick(&mut self, cx: &mut Context<Self>) {
        pv::follow_effects(self.player.as_ref());
        // Unseen (minimized, in the tray), captions stop asking: the speech model goes after its idle time.
        let seen = crate::system::background::visible() || self.popped.is_some();
        let captioned = self.player.as_ref().filter(|_| seen);
        if crate::player::captions::follow(captioned, self.info.language.as_deref()) {
            cx.notify();
        }
        if self.caption.is_some() && !player_prefs::get().captions {
            self.caption = None;
            cx.notify();
        }
        self.catch_up();
        self.jump_if_far_behind(cx);
        self.follow_media_controls(cx);
        if let Some(handle) = self.popped {
            if !popout::is_open(&handle, cx) {
                self.popped = None;
                cx.notify();
            }
        }
        // Automatic pop-out: the main window was minimized while the stream plays, or came back.
        let playing = self.phase == Phase::Live
            && self.picture_ready
            && self.paused_at.is_none()
            && self.clip_maker.is_none();
        let enabled = player_prefs::get().auto_pop_out && !self.fullscreen;
        match self.auto_pop.step(
            enabled,
            popout::minimized(self.hwnd),
            playing,
            self.popped.is_some(),
        ) {
            popout::AutoPopAction::Open => self.open_pop_out(cx),
            popout::AutoPopAction::Close => {
                if let Some(handle) = self.popped.take() {
                    popout::close(handle, cx);
                }
                cx.notify();
            }
            popout::AutoPopAction::None => {}
        }
        self.follow_sight(cx);
        if self
            .note
            .as_ref()
            .is_some_and(|(_, until)| Instant::now() > *until)
        {
            self.note = None;
            cx.notify();
        }
        // The page is redrawn with each new frame; without one (paused, sound only, popped out) the clocks
        // still move once a second.
        if self.info.started_at_ms.is_some() {
            let second = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            if second != self.clock_second {
                self.clock_second = second;
                cx.notify();
            }
        }
    }

    /// Plays a little faster while more than the buffer (plus a margin) is held.
    fn catch_up(&mut self) {
        let Some(player) = &self.player else { return };
        let active = self.rewind.is_none()
            && self.paused_at.is_none()
            && self.picture_ready
            && self.phase == Phase::Live;
        let thresholds = player_prefs::get().catch_up.thresholds().filter(|_| active);
        let stats = player.stats();
        let held = if self.picture_off() {
            stats.audio_buffered
        } else {
            stats.video_buffered
        };
        let floor = player.min_buffer().as_secs_f64();
        let wanted = match thresholds {
            None => false,
            Some((start, _)) if !self.catching_up => held > floor + start,
            Some((_, stop)) => held > floor + stop,
        };
        if wanted != self.catching_up {
            self.catching_up = wanted;
            player.set_speed(if wanted { CATCH_UP_SPEED } else { 1.0 });
            log::debug!(
                "{}: catch-up {} ({held:.2} s held)",
                self.info.slug,
                if wanted { "on" } else { "off" }
            );
        }
    }

    /// Far behind live 1.1x would take minutes: with catch-up on, reloads at the live edge (at most once a minute).
    fn jump_if_far_behind(&mut self, cx: &mut Context<Self>) {
        let active = self.rewind.is_none()
            && self.paused_at.is_none()
            && self.picture_ready
            && self.phase == Phase::Live
            && player_prefs::get().catch_up.thresholds().is_some();
        if !active || self.last_live_jump.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        if self.latency().is_some_and(|l| l >= AUTO_JUMP_SECS) {
            log::debug!("{}: far behind live, jumping to the edge", self.info.slug);
            self.jump_to_live(cx);
        }
    }

    /// Reloads at the live edge (the latency figure's click, and the far-behind jump).
    fn jump_to_live(&mut self, cx: &mut Context<Self>) {
        self.last_live_jump = Some(Instant::now());
        if self.catching_up {
            self.catching_up = false;
            if let Some(player) = &self.player {
                player.set_speed(1.0);
            }
        }
        self.go_live(cx);
    }

    fn follow_media_controls(&mut self, cx: &mut Context<Self>) {
        if self.player.is_none() {
            return;
        }
        let paused = self.paused_at.is_some();
        media_controls::show(
            self.id,
            self.hwnd,
            &self.info.name,
            &self.info.title,
            !paused,
        );
        for press in media_controls::presses(self.id) {
            match press {
                media_controls::Press::Play if paused => self.toggle_pause(cx),
                media_controls::Press::Pause if !paused => self.toggle_pause(cx),
                media_controls::Press::Stop => {
                    let root = self.root.clone();
                    cx.defer(move |cx| drop(root.update(cx, |root, cx| root.close_player(cx))));
                }
                _ => {}
            }
        }
    }

    // ---- rewind ----

    /// Finds the broadcast's DVR archive (once per broadcast).
    fn look_up_dvr(&mut self, cx: &mut Context<Self>) {
        if self.dvr != DvrLookup::Unknown {
            return;
        }
        let Some(id) = self.info.livestream_id else {
            self.dvr = DvrLookup::Missing;
            return;
        };
        self.dvr = DvrLookup::Looking;
        let slug = self.info.slug.clone();
        let fetch = rt::spawn(async move { rt::api().live_dvr_url(&slug, id).await });
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |w, cx| {
                if w.info.livestream_id != Some(id) {
                    return;
                }
                w.dvr = match result {
                    Some(Ok(Some(url))) => DvrLookup::Found(url),
                    Some(Err(e)) => {
                        log::warn!("{}: no rewind archive: {e}", w.info.slug);
                        DvrLookup::Missing
                    }
                    _ => DvrLookup::Missing,
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn can_rewind(&self) -> bool {
        matches!(self.dvr, DvrLookup::Found(_)) && self.phase == Phase::Live
    }

    /// Wall-clock time (ms) of the picture on screen.
    fn shown_ms(&self) -> i64 {
        let now = kciktv_hls::clock::now_ms();
        if let Some(at) = self.rewinding_to {
            return at;
        }
        if let Some(at) = self.paused_shown_ms.filter(|_| self.paused_at.is_some()) {
            return at;
        }
        if let Some(rewind) = &self.rewind {
            let position = self
                .player
                .as_ref()
                .and_then(|p| p.position())
                .or(self.pending_seek);
            if let Some(at) = position.and_then(|p| rewind.playlist.time_at(p)) {
                return at.min(now);
            }
        }
        now - (self.latency().unwrap_or(3.0) * 1000.) as i64
    }

    /// How far behind live the picture is, in seconds.
    fn behind_live(&self) -> f64 {
        ((kciktv_hls::clock::now_ms() - self.shown_ms()) as f64 / 1000.).max(0.)
    }

    /// Where the rewindable part starts (wall-clock ms).
    fn window_start_ms(&self) -> Option<i64> {
        self.rewind
            .as_ref()
            .and_then(|r| r.playlist.start_ms)
            .or(self.info.started_at_ms)
    }

    /// Plays from wall-clock time `target_ms` (from the archive), or live when that is close to live.
    fn rewind_to(&mut self, target_ms: i64, cx: &mut Context<Self>) {
        let now = kciktv_hls::clock::now_ms();
        if ((now - target_ms) as f64) < NEAR_LIVE * 1000. {
            if self.rewind.is_some() || self.rewinding_to.is_some() {
                self.go_live(cx);
            }
            return;
        }
        let DvrLookup::Found(url) = self.dvr.clone() else {
            self.show_note(t("player_no_rewind"), cx);
            return;
        };
        let target_ms = self
            .window_start_ms()
            .map_or(target_ms, |start| target_ms.max(start));
        // Inside the archive already open: a seek.
        if let (Some(rewind), Some(player)) = (&self.rewind, &self.player) {
            let playlist = &rewind.playlist;
            if let (Some(start), Some(position)) =
                (playlist.start_ms, playlist.position_of(target_ms))
            {
                if target_ms >= start && position < playlist.duration - 3. {
                    if player.seek(position) {
                        self.paused_at = None;
                        player.resume();
                    }
                    cx.notify();
                    return;
                }
            }
        }
        self.generation += 1;
        let generation = self.generation;
        self.rewinding_to = Some(target_ms);
        let height = if self.audio_only {
            AUDIO_ONLY_HEIGHT
        } else {
            settings::get().max_height
        };
        let fetch = rt::spawn(fetch_dvr(url, height));
        cx.spawn(async move |this, cx| {
            let result = fetch.await;
            let _ = this.update(cx, |w, cx| {
                if w.generation != generation {
                    return;
                }
                match result {
                    Some(Ok(playlist)) => w.play_rewind(playlist, target_ms, cx),
                    other => {
                        let why = match other {
                            Some(Err(e)) => format!("{e:#}"),
                            _ => "no reply".into(),
                        };
                        log::warn!("{}: rewind archive unavailable: {why}", w.info.slug);
                        w.rewinding_to = None;
                        // The address may have expired: look it up again next time.
                        w.dvr = DvrLookup::Unknown;
                        w.look_up_dvr(cx);
                        w.show_note(t("player_rewind_unreadable"), cx);
                        // The live player goes on; follow it again.
                        w.watch_events(cx);
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn play_rewind(&mut self, playlist: DvrPlaylist, target_ms: i64, cx: &mut Context<Self>) {
        let behind = (kciktv_hls::clock::now_ms() - target_ms) as f64 / 1000.;
        let position = playlist
            .position_of(target_ms)
            .unwrap_or(playlist.duration - behind)
            .clamp(0., playlist.duration);
        log::debug!(
            "{}: rewind {:.0} s behind live: {} segments, {:.0} s, from {:.1} s",
            self.info.slug,
            behind,
            playlist.segments,
            playlist.duration,
            position
        );
        self.stop_player();
        let options = Options {
            audio: AudioOutput::Default,
            volume: self.volume,
            muted: self.muted,
            min_buffer: Duration::from_millis(1_500),
            video: !self.audio_only,
            effects: player_prefs::effects(),
            ..Default::default()
        };
        // The snapshot's addresses are absolute: any base will do.
        let stream =
            kciktv_hls::RecordedStream::from_text("https://kick.com/", playlist.text.clone());
        let player = pv::open_playlist(stream, options);
        // Read with a picture (not sound only): minimized, it stops being decoded like the live one.
        self.switchable = !self.audio_only;
        if self.switchable {
            player.set_picture(!self.picture_off());
        }
        self.player = Some(player);
        self.pending_seek = Some(position);
        self.rewind = Some(Rewind { playlist });
        self.rewinding_to = None;
        self.phase = Phase::Live;
        self.status = Some(t("player_rewinding").to_string());
        self.picture_ready = false;
        self.buffering = false;
        self.paused_at = None;
        self.paused_shown_ms = None;
        self.opened_at = Instant::now();
        self.frames = (0, Instant::now());
        self.playing_since = None;
        self.watch_events(cx);
        cx.notify();
    }

    /// Back to the live edge.
    fn go_live(&mut self, cx: &mut Context<Self>) {
        self.rewind = None;
        self.rewinding_to = None;
        self.recoveries = 0;
        match self.info.playback_url.clone() {
            Some(url) => {
                self.generation += 1;
                self.start(&url, cx);
                cx.notify();
            }
            None => self.open(cx),
        }
    }

    fn skip(&mut self, by: f64, cx: &mut Context<Self>) {
        if !self.can_rewind() {
            return;
        }
        if by > 0. && self.rewind.is_none() && self.rewinding_to.is_none() {
            return;
        }
        let mut target = self.shown_ms() + (by * 1000.) as i64;
        if by < 0. && self.rewind.is_none() && self.rewinding_to.is_none() {
            // From live: anything closer than NEAR_LIVE counts as live (the archive ends about there), so a step
            // back starts that far behind and steps back from there.
            let now = kciktv_hls::clock::now_ms();
            target = target.min(now - ((NEAR_LIVE - by) * 1000.) as i64);
        }
        self.rewind_to(target, cx);
    }

    fn on_seek_bar(&mut self, fraction: f32, done: bool, cx: &mut Context<Self>) {
        // The drag already ended (a release and a move without the button can both end it).
        if done && self.seek_drag.is_none() {
            return;
        }
        if done {
            self.seek_drag = None;
            if let Some(start) = self.window_start_ms() {
                let now = kciktv_hls::clock::now_ms();
                let target = start + ((now - start) as f64 * fraction as f64) as i64;
                self.rewind_to(target, cx);
            }
        } else {
            self.seek_drag = Some(fraction);
        }
        self.overlay.poke();
        cx.notify();
    }

    // ---- tools ----

    /// Opens the clip dialog (signed in, while live; rewound, it's cut from the archive). The stream goes quiet meanwhile.
    fn open_clip_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clip_maker.is_some() {
            return;
        }
        if !crate::account::session::signed_in() {
            self.show_note(t("clip_login_required"), cx);
            return;
        }
        if self.phase != Phase::Live || self.info.playback_url.is_none() {
            self.show_note(t("clip_only_live"), cx);
            return;
        }
        if self.fullscreen {
            self.set_fullscreen(false, window, cx);
        }
        // Rewound: how far into the archive the picture is.
        let rewound = self
            .rewind
            .as_ref()
            .zip(self.info.livestream_id)
            .map(|(rewind, id)| {
                let at = self
                    .player
                    .as_ref()
                    .and_then(|p| p.position())
                    .or(self.pending_seek)
                    .or_else(|| rewind.playlist.position_of(self.shown_ms()))
                    .unwrap_or(0.);
                (id, at)
            });
        let target = crate::player::clip_maker::ClipTarget {
            channel_slug: self.info.slug.clone(),
            channel_name: self.info.name.clone(),
            title: self.info.title.clone(),
            rewound,
            video: None,
            volume: self.volume,
        };
        let root = self.root.clone();
        let maker = cx.new(|cx| crate::player::clip_maker::ClipMaker::new(target, root, window, cx));
        let closed = cx.subscribe_in(
            &maker,
            window,
            |w, _, _: &crate::player::clip_maker::ClipMakerEvent, window, cx| {
                w.close_clip_maker(window, cx)
            },
        );
        if let Some(p) = &self.player {
            p.set_muted(true);
        }
        self.clip_maker = Some((maker, closed));
        cx.notify();
    }

    fn close_clip_maker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clip_maker.take().is_some() {
            if let Some(p) = &self.player {
                p.set_muted(self.muted);
            }
            window.focus(&self.focus);
            cx.notify();
        }
    }

    fn screenshot(&mut self, cx: &mut Context<Self>) {
        let Some(surface) = self
            .player
            .as_ref()
            .and_then(|p| p.surface())
            .filter(|_| self.picture_ready)
        else {
            self.show_note(t("player_no_picture"), cx);
            return;
        };
        let name = self.info.slug.clone();
        let task = cx
            .background_executor()
            .spawn(async move { pv::save_screenshot(surface, &name) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |w, cx| match result {
                Ok((path, bytes)) => {
                    pv::copy_png(bytes, cx);
                    w.show_note(pv::screenshot_note(Ok(&path)), cx);
                }
                Err(e) => w.show_note(pv::screenshot_note(Err(&e)), cx),
            });
        })
        .detach();
    }

    /// Opens the captions panel, or closes it when open.
    pub fn toggle_captions_panel(&mut self, cx: &mut Context<Self>) {
        self.toggle_panel(false, cx);
    }

    /// Opens the settings panel (the gear's), or closes it when open.
    fn toggle_settings_panel(&mut self, cx: &mut Context<Self>) {
        self.toggle_panel(true, cx);
    }

    /// The quality badge: the settings panel on its quality page, or closed when that is showing.
    fn toggle_quality_panel(&mut self, cx: &mut Context<Self>) {
        let showing = self
            .captions_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).has_settings() && panel.read(cx).on_quality());
        if showing {
            self.captions_panel = None;
            cx.notify();
            return;
        }
        if !self
            .captions_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).has_settings())
        {
            self.toggle_panel(true, cx);
        }
        if let Some(panel) = &self.captions_panel {
            panel.update(cx, |panel, cx| panel.show_quality(cx));
        }
        cx.notify();
    }

    fn toggle_panel(&mut self, settings: bool, cx: &mut Context<Self>) {
        let open = self
            .captions_panel
            .take()
            .map(|panel| panel.read(cx).has_settings());
        if open != Some(settings) {
            self.eq_panel = None;
            let me = self.me.clone();
            let on_close: pv::MenuAction = Rc::new(move |_, cx| {
                let _ = me.update(cx, |w, cx| {
                    w.captions_panel = None;
                    cx.notify();
                });
            });
            let panel = if settings {
                let me = self.me.clone();
                let source: crate::player::captions_panel::SettingsSource = Rc::new(move |window, cx| {
                    me.upgrade().map(|w| w.read(cx).panel_settings(window))
                });
                crate::player::captions_panel::CaptionsPanel::with_settings(on_close, source)
            } else {
                crate::player::captions_panel::CaptionsPanel::new(on_close)
            };
            self.captions_panel = Some(cx.new(|_| panel));
        }
        cx.notify();
    }

    fn open_eq(&mut self, cx: &mut Context<Self>) {
        self.captions_panel = None;
        if self.eq_panel.is_none() {
            let me = self.me.clone();
            let on_close: pv::MenuAction = Rc::new(move |_, cx| {
                let _ = me.update(cx, |w, cx| {
                    w.eq_panel = None;
                    cx.notify();
                });
            });
            self.eq_panel = Some(cx.new(|cx| EqPanel::new(on_close, cx)));
        }
        cx.notify();
    }

    fn set_audio_only(&mut self, on: bool, cx: &mut Context<Self>) {
        if on {
            crate::system::analytics::feature("quality_audio_only");
        }
        player_prefs::update(|p| p.audio_only = on);
        self.audio_only = on || self.background_audio;
        // The playing stream follows without stopping; one opened without a picture opens again.
        if self.player.is_none() || !self.apply_picture(cx) {
            self.go_live(cx);
        }
    }

    fn accept_mature(&mut self, cx: &mut Context<Self>) {
        pv::allow_mature(&self.info.slug);
        if let Phase::Mature(url) = self.phase.clone() {
            self.start(&url, cx);
            self.look_up_dvr(cx);
        }
        cx.notify();
    }

    /// The picture, for the mini player and the pop-out window.
    fn texture(&self) -> Option<pv::Picture> {
        pv::texture(self.player.as_ref()).filter(|_| self.picture_ready && !self.picture_off())
    }

    pub fn toggle_pause(&mut self, cx: &mut Context<Self>) {
        let paused_shown = self.paused_shown_ms.take();
        match self.paused_at.take() {
            Some(at)
                if self.player.is_none()
                    || (self.rewind.is_none() && at.elapsed() > RESUME_IN_PLACE) =>
            {
                // The live reader moved on: carry on from the archive where it stopped, or go back to live.
                self.recoveries = 0;
                let rewindable = self.can_rewind() && (self.player.is_some() || self.released);
                match paused_shown.filter(|_| rewindable) {
                    Some(at) => self.rewind_to(at, cx),
                    None => self.open(cx),
                }
            }
            Some(_) => {
                if let Some(player) = &self.player {
                    player.resume();
                }
                self.frames.1 = Instant::now();
            }
            None => {
                let shown = self.shown_ms();
                if let Some(player) = &self.player {
                    player.pause();
                    self.paused_at = Some(Instant::now());
                    self.paused_shown_ms = Some(shown);
                }
            }
        }
        cx.notify();
    }

    fn apply_volume(&mut self, volume: f32, cx: &mut Context<Self>) {
        self.volume = volume.clamp(0., 1.);
        if self.volume > 0. && self.muted {
            self.muted = false;
            settings::update(|s| s.muted = false);
        }
        if let Some(player) = &self.player {
            player.set_volume(self.volume);
            player.set_muted(self.muted);
        }
        let volume = self.volume;
        settings::update(|s| s.volume = volume);
        cx.notify();
    }

    fn step_volume(&mut self, delta: f32, window: &mut Window, cx: &mut Context<Self>) {
        let volume = (self.volume + delta).clamp(0., 1.);
        self.volume_slider
            .update(cx, |s, cx| s.set_value((volume * 100.).round(), window, cx));
        self.apply_volume(volume, cx);
    }

    pub fn toggle_mute(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        if let Some(player) = &self.player {
            player.set_muted(self.muted);
        }
        let muted = self.muted;
        settings::update(|s| s.muted = muted);
        cx.notify();
    }

    fn set_quality(&mut self, height: i32, cx: &mut Context<Self>) {
        settings::update(|s| s.max_height = height);
        crate::system::analytics::feature(if height == 0 { "quality_auto".to_string() } else { format!("quality_{height}p") });
        // Dynamic quality: the playing stream moves to it from its next segment, the picture going on.
        let playing_live = self.phase == Phase::Live
            && self.player.is_some()
            && self.rewind.is_none()
            && self.rewinding_to.is_none();
        if playing_live && player_prefs::get().dynamic_quality {
            if self.audio_only && !self.background_audio && self.switchable {
                // Out of sound only: the picture comes back at the chosen height, the sound going on.
                player_prefs::update(|p| p.audio_only = false);
                self.audio_only = false;
                self.apply_picture(cx);
                return;
            }
            if let Some(abr) = self.abr.as_ref().filter(|_| !self.audio_only) {
                abr.lock().unwrap().set_maximum(height);
                cx.notify();
                return;
            }
        }
        if self.audio_only {
            player_prefs::update(|p| p.audio_only = false);
            self.audio_only = false;
        }
        self.recoveries = 0;
        self.open(cx);
    }

    fn set_fullscreen(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen == on {
            return;
        }
        self.fullscreen = on;
        self.fullscreen_since = Instant::now();
        if window.is_fullscreen() != on {
            window.toggle_fullscreen();
        }
        // The window's chrome is drawn by the root.
        let _ = self.root.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.recoveries = 0;
        self.open(cx);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        // Channel zapping: Ctrl+Up / Page Up the previous channel, Ctrl+Down / Page Down the next.
        let zap = match keystroke.key.as_str() {
            _ if modifiers.alt || modifiers.platform || modifiers.shift => None,
            "pageup" => Some(-1),
            "pagedown" => Some(1),
            "up" if modifiers.control => Some(-1),
            "down" if modifiers.control => Some(1),
            _ => None,
        };
        if let Some(steps) = zap {
            crate::player::zap::step(&self.root, &self.info.slug, steps, cx);
            cx.stop_propagation();
            return;
        }
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match keystroke.key.as_str() {
            "space" | "k" => self.toggle_pause(cx),
            "m" => self.toggle_mute(cx),
            "f" => self.set_fullscreen(!self.fullscreen, window, cx),
            "escape" if self.fullscreen => self.set_fullscreen(false, window, cx),
            // The mod view has no theater mode (its chat and widgets stay around the player).
            "t" if self.mod_view.is_none() => self.theater = !self.theater,
            "up" => self.step_volume(0.05, window, cx),
            "down" => self.step_volume(-0.05, window, cx),
            "left" | "j" => self.skip(-SKIP, cx),
            "right" | "l" => self.skip(SKIP, cx),
            "s" => self.screenshot(cx),
            "c" => self.open_clip_maker(window, cx),
            "z" => {
                let fill = pv::toggle_fill();
                self.show_note(pv::fit_label(fill), cx);
            }
            _ => return,
        }
        self.overlay.poke();
        cx.stop_propagation();
        cx.notify();
    }

    fn open_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set_fullscreen(false, window, cx);
        crate::root::go(
            &self.root,
            Route::Channel {
                slug: self.info.slug.clone(),
            },
            cx,
        );
    }

    fn uptime(&self) -> Option<String> {
        let started = self.info.started_at_ms?;
        let seconds = (kciktv_hls::clock::now_ms() - started) / 1000;
        (seconds >= 0).then(|| pv::clock(seconds as f64))
    }

    /// How far behind live the picture is: the last segment's lateness plus what the player holds. Once no segment
    /// has finished for longer than one lasts, the stream is stalled and each second past that adds to it.
    fn latency(&self) -> Option<f64> {
        let (late, stalled) = self
            .feed
            .timing
            .lock()
            .unwrap()
            .as_ref()
            .map(|(t, at)| {
                let stalled = (at.elapsed().as_secs_f64() - t.segment.duration).max(0.);
                (t.last_byte_late, stalled)
            })?;
        let stats = self.player.as_ref()?.stats();
        let buffered = if self.picture_off() {
            stats.audio_buffered
        } else {
            stats.video_buffered
        };
        Some(late.max(0.) + stalled + buffered)
    }

    // ---- drawing ----

    /// The stream's latest thumbnail while it's live, else the channel's banner (or its offline one).
    fn picture_url(&self) -> String {
        match (self.info.channel_id, self.info.playback_url.is_some()) {
            (Some(id), true) => {
                format!("https://web.kick.com/api/v1/channels/{id}/thumbnail.jpeg?height=480")
            }
            _ if !self.info.banner.is_empty() => self.info.banner.clone(),
            _ => self.info.offline_banner.clone(),
        }
    }

    /// The picture behind the opening spinner: the channel's banner, else its offline banner.
    fn backdrop(&self, cx: &mut App) -> Option<Arc<gpui::Image>> {
        images::get(&self.info.banner, cx).or_else(|| images::get(&self.info.offline_banner, cx))
    }

    /// With a sheet open, its column's width beside the chat (the video narrows); `None` if too small: it opens below.
    fn side_dock(&self, window: &Window) -> Option<f32> {
        if !self.dock_open || self.fullscreen || self.theater || self.chat_away() {
            return None;
        }
        // From the sidebar's settled width (it may be easing to its avatars for this very column).
        let free = f32::from(window.viewport_size().width)
            - theme::sidebar_target_w(window)
            - chat_width(window)
            - pv::PAGE_GAP * 4.
            - SIDE_DOCK_MIN_VIDEO;
        let (min, max) = if self.dock_wide {
            (EXT_DOCK_MIN, EXT_DOCK_MAX)
        } else {
            (SIDE_DOCK_MIN, SIDE_DOCK_MAX)
        };
        (free >= min).then(|| free.min(max))
    }

    /// What the chat side takes from the stage: the chat, and a sheet's column beside it.
    fn chat_room(&self, window: &Window) -> f32 {
        if let Some(mv) = self.mod_view.as_ref().filter(|_| !self.fullscreen) {
            // Without the middle column the page's gap for the chat isn't there either.
            let middle = if mv.has_middle() {
                chat_width_beside(window, mv.room_right())
            } else {
                -pv::PAGE_GAP
            };
            return middle + mv.room_right();
        }
        if self.theater || self.chat_away() {
            return 0.;
        }
        let (side, gap) = self.side_shown();
        chat_width(window) + side + gap
    }

    /// The sheet column beside the chat this frame (easing in or out) and the gap before it (eased with it).
    fn side_shown(&self) -> (f32, f32) {
        let side = self.side_tween.value().max(0.);
        if side < 0.5 {
            return (0., 0.);
        }
        let full = self.side_tween.target().max(SIDE_DOCK_MIN);
        (side, pv::PAGE_GAP * (side / full).min(1.))
    }

    /// The player's height on the page: 16:9 of the middle column, at most the room under the top bar.
    fn stage_height(&self, window: &Window) -> f32 {
        let chat = self.chat_room(window);
        let width = pv::stage_width(window, true, chat);
        let room =
            f32::from(window.viewport_size().height) - crate::ui::titlebar::HEIGHT - 2. * pv::PAGE_GAP;
        if let Some(mv) = self.mod_view.as_ref().filter(|_| !self.fullscreen) {
            // In its widget frame (a title bar, a small inset), with room kept for the widgets under it.
            let width = width - 12.;
            let room = room - mod_view::HEAD_H - 12.;
            let room = if mv.has_left() {
                room * mv.preview_frac()
            } else {
                room
            };
            return (width * 9. / 16.).min(room).max(160.);
        }
        (width * 9. / 16.).min(room).max(200.)
    }

    fn stage(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let paused = self.paused_at.is_some();
        let show_overlay = self.overlay.recent()
            || paused
            || self.bar_hovered
            || self.seek_drag.is_some()
            || !self.picture_ready;
        let radius = pv::stage_radius(self.fullscreen);
        let mut stage = if self.fullscreen {
            pv::stage_shell("stage", true)
        } else {
            pv::stage_bare("stage", self.stage_height(window))
        }
        .track_focus(&self.focus)
        .on_key_down(cx.listener(Self::on_key))
        .on_mouse_move(cx.listener(|w, _, _, cx| {
            if w.overlay.poke() {
                cx.notify();
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|w, _, window, _| window.focus(&w.focus)),
        )
        .on_click(cx.listener(|w, event: &ClickEvent, window, cx| {
            if event.click_count() == 2 && w.popped.is_none() {
                w.set_fullscreen(!w.fullscreen, window, cx);
            }
        }))
        .when(!show_overlay, |d| d.cursor(CursorStyle::None));

        if self.popped.is_some() {
            return stage
                .child(pv::popped_state(
                    "live-popout",
                    cx.listener(|w, _: &ClickEvent, _, cx| {
                        if let Some(handle) = w.popped.take() {
                            let _ = handle.update(cx, |_, window, _| window.remove_window());
                        }
                        cx.notify();
                    }),
                ))
                .into_any_element();
        }

        match self.phase.clone() {
            Phase::Offline => {
                // The channel's offline picture as it is (the way to the channel is beside the channel, under the
                // player); else its banner, dimmed.
                if let Some(banner) = images::get(&self.info.offline_banner, cx) {
                    stage = stage.child(
                        img(banner)
                            .absolute()
                            .inset_0()
                            .size_full()
                            .object_fit(ObjectFit::Cover)
                            .rounded(px(radius)),
                    );
                } else if let Some(banner) = images::get(&self.info.banner, cx) {
                    stage = stage.child(pv::backdrop(Some(banner), radius));
                }
                if self.fullscreen || self.theater {
                    // No channel row under the player here: a small note in the corner says it.
                    stage = stage.child(
                        div()
                            .absolute()
                            .left(px(theme::S4))
                            .bottom(px(theme::S4))
                            .child(widgets::soft_pill(Some("power"), t("offline"))),
                    );
                }
            }
            Phase::Mature(_) => {
                stage =
                    stage
                        .child(pv::backdrop(self.backdrop(cx), radius))
                        .child(pv::mature_gate(
                            &self.info.name,
                            cx.listener(|w, _: &ClickEvent, _, cx| w.accept_mature(cx)),
                            cx.listener(|w, _: &ClickEvent, _, cx| {
                                let root = w.root.clone();
                                cx.defer(move |cx| {
                                    drop(root.update(cx, |root, cx| root.close_player(cx)))
                                });
                            }),
                        ));
            }
            Phase::Restricted => {
                stage = stage
                    .child(pv::backdrop(self.backdrop(cx), radius))
                    .child(region_blocked_state(self.root.clone()));
            }
            Phase::Failed(message) => {
                stage = stage.child(pv::stage_state(
                    "triangle-alert",
                    theme::danger(),
                    t("player_error_title"),
                    Some(message.into()),
                    vec![
                        widgets::primary_button_icon("retry", Some("refresh-cw"), t("retry"))
                            .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.reload(cx)))
                            .into_any_element(),
                        widgets::button_icon(
                            "failed-channel",
                            Some("user"),
                            t("player_go_to_channel"),
                        )
                        .on_click(
                            cx.listener(|w, _: &ClickEvent, window, cx| w.open_channel(window, cx)),
                        )
                        .into_any_element(),
                    ],
                ));
            }
            Phase::Loading | Phase::Live => {
                // The handed-over stream under (until this page's own picture has faded up over it).
                if let Some(picture) = self
                    .bridge
                    .as_ref()
                    .and_then(|b| pv::texture(Some(&b.player)))
                {
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(radius))
                            .overflow_hidden()
                            .child(pv::picture(picture, window)),
                    );
                }
                if let Some(texture) = self.texture() {
                    stage = stage.child(pv::stage_picture(
                        texture,
                        window,
                        radius,
                        ("live-reveal", self.generation),
                    ));
                } else if self.audio_only && self.picture_ready {
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(theme::S3))
                            .child(crate::ui::picture_view::zoomable(
                                pv::avatar_glow(&self.info.avatar, 96., true, cx).id("offline-avatar"),
                                &self.info.avatar,
                            ))
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::BOLD)
                                    .child(self.info.name.clone()),
                            )
                            .child(widgets::soft_pill(Some("music-2"), t("quality_audio_only"))),
                    );
                }
                if let Some(at) = self.rewinding_to {
                    let behind = (kciktv_hls::clock::now_ms() - at) as f64 / 1000.;
                    let label = tf("player_rewinding_to", &[&pv::clock(behind)]);
                    stage = stage.child(pv::opening("live-rewinding", None, Some(label), radius));
                } else if paused && self.released {
                    if let Some(picture) = crate::ui::backdrop::stage_picture(&self.picture_url(), cx) {
                        stage = stage.child(
                            img(picture)
                                .absolute()
                                .inset_0()
                                .size_full()
                                .rounded(px(radius))
                                .object_fit(ObjectFit::Cover),
                        );
                    }
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                pv::center_play("live-center-play", false)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|w, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        w.toggle_pause(cx)
                                    })),
                            ),
                    );
                } else if !self.picture_ready && self.bridge.is_none() {
                    let label = self.status.clone().map(SharedString::from);
                    // The stream's last thumbnail, blurred, while it opens (else the banner, dimmed).
                    match crate::ui::backdrop::stage_picture(&self.picture_url(), cx) {
                        Some(picture) => {
                            stage = stage.child(pv::opening_over(
                                "live-opening",
                                picture,
                                label,
                                radius,
                            ));
                        }
                        None => {
                            let backdrop = if self.fullscreen {
                                self.backdrop(cx)
                            } else {
                                None
                            };
                            stage =
                                stage.child(pv::opening("live-opening", backdrop, label, radius));
                        }
                    }
                } else if self.buffering && !paused {
                    stage = stage.child(pv::spinner_over("live-buffering"));
                } else if paused && self.texture().is_some() {
                    stage = stage.child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                pv::center_play("live-center-play", false)
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_click(cx.listener(|w, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        w.toggle_pause(cx)
                                    })),
                            ),
                    );
                }
            }
        }

        if self.show_stats && self.phase == Phase::Live {
            let top = if self.fullscreen && show_overlay {
                78.
            } else {
                theme::S3
            };
            let lines = self.stats_lines();
            stage = stage.child(pv::stats_card(
                top,
                lines,
                cx.listener(|w, _: &ClickEvent, _, cx| {
                    w.show_stats = false;
                    cx.notify();
                }),
            ));
        }
        if self.phase == Phase::Live {
            let height = if self.fullscreen {
                f32::from(window.viewport_size().height)
            } else {
                self.stage_height(window)
            };
            let controls = show_overlay.then(|| self.can_rewind());
            stage = stage.children(pv::captions_overlay(
                self.caption.as_ref(),
                self.fullscreen,
                controls,
                height,
            ));
        }
        // The panels over the captions.
        if let Some(panel) = &self.eq_panel {
            let bottom = if show_overlay {
                pv::dock_top(self.fullscreen, self.can_rewind())
            } else {
                theme::S3
            };
            stage = stage.child(
                div()
                    .absolute()
                    .right(px(theme::S3))
                    .bottom(px(bottom))
                    .child(panel.clone()),
            );
        }
        if let Some(panel) = &self.captions_panel {
            let bottom = if show_overlay {
                pv::dock_top(self.fullscreen, self.can_rewind())
            } else {
                theme::S3
            };
            stage = stage.child(
                // Inside the player, from its top to above the controls: a long page scrolls.
                div()
                    .absolute()
                    .top(px(theme::S3))
                    .right(px(theme::S3))
                    .bottom(px(bottom))
                    .flex()
                    .flex_col()
                    .justify_end()
                    .child(panel.clone()),
            );
        }
        if let Some((note, _)) = &self.note {
            stage = stage.child(pv::flash(note.clone()));
        }
        if let Some(card) = crate::player::zap::overlay(cx) {
            stage = stage.child(card);
        }
        if show_overlay && matches!(self.phase, Phase::Live | Phase::Loading) {
            if self.fullscreen {
                stage = stage.child(
                    pv::top_scrim(false)
                        .child(pv::avatar_glow(&self.info.avatar, 34., true, cx))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::BOLD)
                                                .child(self.info.name.clone()),
                                        )
                                        .children(
                                            widgets::badge_verified(14., cx)
                                                .filter(|_| self.info.verified),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .truncate()
                                        .text_color(pv::white(0.75))
                                        .child(self.info.title.clone()),
                                ),
                        ),
                );
            }
            stage = stage.child(self.controls(window, cx));
        }
        stage.into_any_element()
    }

    /// What the settings panel shows and does, read each time it is drawn.
    fn panel_settings(&self, window: &Window) -> crate::player::captions_panel::PlayerSettings {
        let chat = if self.fullscreen {
            0.
        } else {
            self.chat_room(window)
        };
        let compact = pv::stage_width(window, !self.fullscreen, chat) < pv::COMPACT_BELOW;
        let height = self.feed.height.load(Ordering::Relaxed);
        let chosen = settings::get().max_height;
        let audio_only = self.audio_only;
        let mut heights = self.feed.heights.lock().unwrap().clone();
        heights.retain(|h| *h > 0);
        let rates = self.feed.rates.lock().unwrap().clone();
        let auto_label: SharedString = if height > 0 && chosen == 0 && !audio_only {
            format!(
                "{} ({})",
                t("quality_auto"),
                pv::quality_name(height, &rates).trim_end_matches("  HD")
            )
            .into()
        } else {
            t("quality_auto")
        };
        let me = self.me.clone();
        let pick: Rc<dyn Fn(i32, &mut App)> = Rc::new(move |h, cx| {
            let _ = me.update(cx, |w, cx| {
                if h < 0 {
                    w.set_audio_only(!w.audio_only, cx)
                } else {
                    w.set_quality(h, cx)
                }
            });
        });
        let me = self.me.clone();
        let open_sound: pv::MenuAction = Rc::new(move |_, cx| {
            let _ = me.update(cx, |w, cx| w.open_eq(cx));
        });
        let me = self.me.clone();
        let toggle_stats: pv::MenuAction = Rc::new(move |_, cx| {
            let _ = me.update(cx, |w, cx| {
                w.show_stats = !w.show_stats;
                cx.notify();
            });
        });
        let me = self.me.clone();
        let screenshot: Option<pv::MenuAction> = (compact && !audio_only).then(|| {
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |w, cx| w.screenshot(cx));
            }) as pv::MenuAction
        });
        let me = self.me.clone();
        let pop_out: Option<pv::MenuAction> = compact.then(|| {
            Rc::new(move |window: &mut Window, cx: &mut App| {
                let _ = me.update(cx, |w, cx| w.pop_out(window, cx));
            }) as pv::MenuAction
        });
        let me = self.me.clone();
        let reload: pv::MenuAction = Rc::new(move |_, cx| {
            let _ = me.update(cx, |w, cx| w.reload(cx));
        });
        crate::player::captions_panel::PlayerSettings {
            auto_label,
            heights,
            rates,
            chosen,
            audio_only,
            pick,
            recording: false,
            open_sound,
            stats: self.show_stats,
            toggle_stats,
            screenshot,
            pop_out,
            reload: Some(reload),
        }
    }

    fn controls(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let chat = if self.fullscreen {
            0.
        } else {
            self.chat_room(window)
        };
        let compact = pv::stage_width(window, !self.fullscreen, chat) < pv::COMPACT_BELOW;
        let paused = self.paused_at.is_some();
        let live = self.phase == Phase::Live;
        let rewound = self.rewind.is_some() || self.rewinding_to.is_some();
        let settings_open = self
            .captions_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).has_settings());

        // The rewind bar: from the broadcast's start to now.
        let seek = match (self.can_rewind(), self.window_start_ms()) {
            (true, Some(start)) => {
                let now = kciktv_hls::clock::now_ms();
                let span = (now - start).max(1) as f64;
                let fraction = ((self.shown_ms() - start) as f64 / span) as f32;
                let me = self.me.clone();
                let on_seek: pv::SeekFn = Rc::new(move |fraction, done, _, cx| {
                    let _ = me.update(cx, |w, cx| w.on_seek_bar(fraction, done, cx));
                });
                let me = self.me.clone();
                let on_hover: pv::HoverFn = Rc::new(move |at, _, cx| {
                    let _ = me.update(cx, |w, cx| {
                        if w.seek_hover != at {
                            w.seek_hover = at;
                            cx.notify();
                        }
                    });
                });
                let hover = self.seek_drag.or(self.seek_hover).map(|f| {
                    let behind = span * (1. - f as f64) / 1000.;
                    let label = if behind < NEAR_LIVE {
                        t("live_badge")
                    } else {
                        SharedString::from(format!("-{}", pv::clock(behind)))
                    };
                    (f, label)
                });
                Some(pv::seek_bar(pv::Seek {
                    fraction,
                    dragging: self.seek_drag,
                    buffered: None,
                    hover,
                    preview: None,
                    on_seek,
                    on_hover,
                }))
            }
            _ => None,
        };

        let latency = self
            .latency()
            .filter(|_| live && self.picture_ready && !paused && !rewound);
        let behind = (rewound || paused)
            .then(|| self.behind_live())
            .filter(|b| *b >= 1.);
        let at_edge = !rewound && !paused;
        let me = self.me.clone();
        let volume = pv::volume_control(
            "live-volume",
            self.muted,
            self.volume,
            &self.volume_slider,
            self.volume_open,
            cx.listener(|w, _: &ClickEvent, _, cx| w.toggle_mute(cx)),
            move |hovered, _, cx| {
                let _ = me.update(cx, |w, cx| {
                    if w.volume_open != *hovered {
                        w.volume_open = *hovered;
                        cx.notify();
                    }
                });
            },
        );

        let left = pv::ctrl_row()
            .child(
                pv::play_ctrl(
                    "play",
                    if paused { "play" } else { "pause" },
                    if paused {
                        t("player_play_tip")
                    } else {
                        t("player_pause_tip")
                    },
                )
                .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.toggle_pause(cx))),
            )
            .when(self.can_rewind() && !compact, |d| {
                d.child(
                    pv::ctrl("back10", "undo-2", t("player_back_10"))
                        .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.skip(-SKIP, cx))),
                )
                .when(rewound, |d| {
                    d.child(
                        pv::ctrl("forward10", "redo-2", t("player_forward_10"))
                            .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.skip(SKIP, cx))),
                    )
                })
            })
            .child(volume)
            .when(live, |d| {
                d.child(div().w(px(4.)))
                    .child(pv::live_pill("live-pill", at_edge).when(!at_edge, |p| {
                        p.on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.return_to_live(cx)))
                    }))
                    .when_some(latency.filter(|_| !compact), |d, l| {
                        d.child(
                            div()
                                .id("latency")
                                .flex_none()
                                .cursor_pointer()
                                .child(pv::time_text(format!("{l:.1}s")).text_color(pv::white(0.6)))
                                .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.jump_to_live(cx)))
                                .tooltip(|window, cx| {
                                    gpui_component::tooltip::Tooltip::new(t("player_latency_jump_tip"))
                                        .build(window, cx)
                                }),
                        )
                    })
                    .when_some(behind, |d, b| {
                        d.child(pv::time_text(format!("-{}", pv::clock(b))))
                    })
                    .when(self.catching_up, |d| {
                        d.child(
                            // Its own width, never squeezed (the pill's right edge would be cut off).
                            div()
                                .id("catching-up")
                                .flex()
                                .flex_none()
                                .ml(px(4.))
                                .child(pv::bar_pill(
                                    format!("{CATCH_UP_SPEED}x"),
                                    theme::accent().into(),
                                ))
                                .tooltip(|window, cx| {
                                    gpui_component::tooltip::Tooltip::new(t("player_catching_up"))
                                        .build(window, cx)
                                }),
                        )
                    })
            });

        let right = pv::ctrl_row()
            .children(
                self.player
                    .as_ref()
                    .and_then(|player| player.surface())
                    .filter(|surface| surface.height > 0 && !self.audio_only)
                    .map(|surface| {
                        let open = self
                            .captions_panel
                            .as_ref()
                            .is_some_and(|panel| panel.read(cx).on_quality());
                        pv::quality_badge(
                            "live-quality",
                            surface.height,
                            &self.feed.rates.lock().unwrap().clone(),
                            open,
                        )
                        .on_click(
                            cx.listener(|w, _: &ClickEvent, _, cx| w.toggle_quality_panel(cx)),
                        )
                    }),
            )
            .when(live && crate::account::session::signed_in(), |d| {
                d.child(
                    pv::ctrl("create-clip", "scissors", t("player_create_clip")).on_click(
                        cx.listener(|w, _: &ClickEvent, window, cx| w.open_clip_maker(window, cx)),
                    ),
                )
            })
            .when(!self.audio_only && !compact, |d| {
                d.child(
                    pv::ctrl("screenshot", "camera", t("player_screenshot"))
                        .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.screenshot(cx))),
                )
            })
            .when(!compact, |d| {
                d.child(
                    pv::ctrl("pop-out", "picture-in-picture-2", t("player_pop_out")).on_click(
                        cx.listener(|w, _: &ClickEvent, window, cx| w.pop_out(window, cx)),
                    ),
                )
            })
            .child(pv::captions_ctrl("live-captions", {
                let me = self.me.clone();
                Rc::new(move |_, cx| {
                    let _ = me.update(cx, |w, cx| w.toggle_captions_panel(cx));
                })
            }))
            .child(
                pv::ctrl_on("live-settings", "settings", t("settings"), settings_open)
                    .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.toggle_settings_panel(cx))),
            )
            .when(!self.fullscreen && self.mod_view.is_none(), |d| {
                d.child(
                    pv::ctrl_on(
                        "theater",
                        if self.theater {
                            "panel-right-open"
                        } else {
                            "panel-right-close"
                        },
                        t("player_theater"),
                        self.theater,
                    )
                    .on_click(cx.listener(|w, _: &ClickEvent, _, cx| {
                        w.theater = !w.theater;
                        cx.notify();
                    })),
                )
            })
            .child(
                pv::ctrl(
                    "fullscreen",
                    if self.fullscreen {
                        "minimize"
                    } else {
                        "maximize"
                    },
                    if self.fullscreen {
                        t("player_exit_fullscreen")
                    } else {
                        t("player_fullscreen")
                    },
                )
                .on_click(cx.listener(|w, _: &ClickEvent, window, cx| {
                    w.set_fullscreen(!w.fullscreen, window, cx)
                })),
            );

        pv::control_dock(self.fullscreen)
            .id("controls")
            .on_hover(cx.listener(|w, hovered: &bool, _, cx| {
                w.bar_hovered = *hovered;
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(seek)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(left.min_w_0().overflow_hidden())
                    .child(div().flex_1())
                    .child(right.flex_none()),
            )
            .into_any_element()
    }

    fn stats_lines(&self) -> Vec<(SharedString, String)> {
        let mut lines: Vec<(SharedString, String)> = Vec::new();
        let Some(player) = &self.player else {
            return lines;
        };
        let stats = player.stats();
        // The picture's own size (the stream info is from the quick-start rendition).
        let surface = player
            .surface()
            .map(|s| format!("{}x{}", s.width, s.height));
        if let Some(video) = player.info().and_then(|i| i.video) {
            let rate = self.fps.measure(stats.frames);
            let fps = if rate > 0.0 {
                format!(" @ {rate:.0} fps")
            } else {
                String::new()
            };
            let size = surface.unwrap_or_else(|| format!("{}x{}", video.width, video.height));
            lines.push((
                t("player_stat_video"),
                format!("{size}{fps} {}", video.codec),
            ));
        }
        let height = self.feed.height.load(Ordering::Relaxed);
        if height > 0 {
            lines.push((
                t("player_stat_rendition"),
                pv::quality_name(height, &self.feed.rates.lock().unwrap()),
            ));
        }
        if let Some(latency) = self.latency() {
            lines.push((t("stat_latency"), format!("{latency:.2} s")));
        }
        // This computer's clock against the stream's (the latency above is already corrected for it).
        let offset = kciktv_hls::clock::offset_secs();
        if offset.abs() >= 0.3 {
            lines.push((t("player_stat_clock"), format!("{offset:+.2} s")));
        }
        if let Some((timing, _)) = self.feed.timing.lock().unwrap().as_ref() {
            lines.push((
                t("player_stat_segment"),
                format!(
                    "#{} +{:.2} s",
                    timing.segment.sequence, timing.last_byte_late
                ),
            ));
        }
        lines.push((
            t("player_stat_buffer"),
            format!(
                "V {:.2} s · A {:.2} s",
                stats.video_buffered, stats.audio_buffered
            ),
        ));
        lines.push((
            t("player_stat_bitrate"),
            format!("V {} kb/s · A {} kb/s", stats.video_kbps, stats.audio_kbps),
        ));
        lines.push((
            t("player_stat_frames"),
            format!("{} / {} dropped", stats.frames, stats.dropped),
        ));
        lines.push((t("player_stat_drift"), format!("{:.1} ms", stats.drift_ms)));
        lines.push((
            t("player_stat_decoder"),
            if stats.hardware {
                "D3D11VA".into()
            } else {
                "CPU".into()
            },
        ));
        if let Some(count) = &self.reconnections {
            lines.push((
                t("player_stat_reconnects"),
                count.lock().unwrap().to_string(),
            ));
        }
        lines.push((t("stat_playback_rate"), format!("{:.2}x", player.speed())));
        if let Some(rewind) = &self.rewind {
            lines.push((
                t("player_stat_rewind"),
                format!(
                    "{} seg · {}",
                    rewind.playlist.segments,
                    pv::clock(rewind.playlist.duration)
                ),
            ));
        }
        lines
    }

    fn header(&self, cx: &mut Context<Self>) -> AnyElement {
        let bar = pv::page_panel()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S3))
            .px(px(theme::S4))
            .py(px(theme::S3));
        if self.info.channel_id.is_none() {
            return bar
                .child(ui::skeleton("watch-head-avatar", px(60.), px(60.), 30.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap(px(8.))
                        .child(ui::skeleton("watch-head-name", px(160.), px(16.), 4.))
                        .child(ui::skeleton(
                            "watch-head-title",
                            relative(0.45),
                            px(13.),
                            4.,
                        ))
                        .child(ui::skeleton("watch-head-meta", px(220.), px(20.), 10.)),
                )
                .into_any_element();
        }
        let live = matches!(self.phase, Phase::Live | Phase::Mature(_));
        let mut meta = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .pt(px(3.));
        if !self.info.category.is_empty() {
            meta = meta.child(pv::accent_chip("gamepad-2", self.info.category.clone()));
        }
        if live {
            meta = meta.child(pv::meta_chip(
                "users",
                theme::muted(),
                crate::format_count(self.info.viewers),
            ));
            if let Some(uptime) = self.uptime() {
                meta = meta.child(
                    pv::meta_chip("clock", theme::muted(), uptime).font_family(theme::FONT_MONO),
                );
            }
        } else if self.phase == Phase::Offline {
            meta = meta.child(pv::meta_chip(
                "power",
                theme::muted(),
                t("currently_offline"),
            ));
        }
        // At least room for the avatar and a name: narrower, the buttons go to a row of their own under it.
        let content = div()
            .flex()
            .items_center()
            .gap(px(theme::S3))
            .min_w(px(240.))
            .overflow_hidden()
            .flex_1()
            .child(
                div()
                    .id("watch-head-avatar")
                    .cursor_pointer()
                    .on_click(
                        cx.listener(|w, _: &ClickEvent, window, cx| w.open_channel(window, cx)),
                    )
                    .child(pv::avatar_glow(&self.info.avatar, 52., live, cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .gap(px(6.))
                            .child(
                                div()
                                    .id("channel-name")
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(18.))
                                    .font_weight(FontWeight::BOLD)
                                    .cursor_pointer()
                                    .hover(|s| s.text_color(theme::accent()))
                                    .on_click(cx.listener(|w, _: &ClickEvent, window, cx| {
                                        w.open_channel(window, cx)
                                    }))
                                    .child(self.info.name.clone()),
                            )
                            .children(
                                widgets::badge_verified(16., cx)
                                    .filter(|_| self.info.verified)
                                    .map(|b| div().flex_none().child(b)),
                            )
                            .when(live, |d| {
                                d.child(div().flex_none().ml(px(4.)).child(widgets::live_tag()))
                            }),
                    )
                    .when(!self.info.title.is_empty(), |d| {
                        d.child(
                            div()
                                .text_sm()
                                .text_color(theme::muted())
                                .font_weight(FontWeight::MEDIUM)
                                .truncate()
                                .child(self.info.title.clone()),
                        )
                    })
                    .child(meta),
            );
        // A narrow header: these two show their icons only (their names in the tooltip), so the buttons fit.
        let width = HEADER_W.with(|w| w.get());
        let narrow = width > 0. && width < 560.;
        // Offline: the way to the channel, at the end of the row.
        let waiting = (self.phase == Phase::Offline).then(|| {
            if narrow {
                crate::ui::kit::icon_button("offline-channel", "user", t("player_go_to_channel"))
            } else {
                widgets::button_icon("offline-channel", Some("user"), t("player_go_to_channel"))
                    .flex_none()
            }
            .on_click(cx.listener(|w, _: &ClickEvent, window, cx| w.open_channel(window, cx)))
        });
        // Kick's mod view, for the channel's moderators (the chat knows the viewer's standing).
        let mod_view = self.chat.read(cx).can_moderate().then(|| {
            let label = if self.mod_view.is_some() {
                t("mod_view_exit")
            } else {
                t("mod_view")
            };
            if narrow {
                crate::ui::kit::icon_button("watch-mod-view", "layout-dashboard", label)
            } else {
                widgets::button_icon("watch-mod-view", Some("layout-dashboard"), label)
            }
            .on_click(cx.listener(|w, _: &ClickEvent, _, cx| w.toggle_mod_view(cx)))
        });
        let actions = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(theme::S3))
            .ml_auto()
            .children(waiting)
            .children(mod_view)
            .child(self.channel_actions.clone());
        // As wide as the column (beside the goals: the rest of it), whatever its content.
        let bar = bar
            .flex_1()
            .min_w_0()
            .w_full()
            .flex_wrap()
            .child(pv::enter(
                SharedString::from(format!("watch-head-{}", self.info.slug)),
                content,
            ))
            .child(actions);
        // The channel's goals (subscribers, followers): cards of their own beside the bar, as tall as it.
        let goals = crate::chat::goals::visible(&self.info.slug, cx);
        // Beside the bar when it keeps room for its name, chips and button; under it otherwise. The header's width
        // is measured as it is drawn (a resize redraws with the new one).
        let need = if live { 880. } else { 780. };
        let beside = width == 0. || width >= need + crate::chat::goals::STACK_W + pv::PAGE_GAP;
        let probe = gpui::canvas(
            |bounds, window, _| {
                let w = f32::from(bounds.size.width);
                if HEADER_W.with(|c| c.replace(w)) != w {
                    window.on_next_frame(|window, _| window.refresh());
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let body = if goals.is_empty() {
            div().w_full().child(bar)
        } else if beside {
            div()
                .flex()
                .w_full()
                .gap(px(pv::PAGE_GAP))
                .child(bar)
                .child(crate::chat::goals::stack(&goals, cx))
        } else {
            div()
                .flex()
                .flex_col()
                .w_full()
                .gap(px(pv::PAGE_GAP))
                .child(bar.w_full())
                .child(crate::chat::goals::strip(&goals, cx))
        };
        div()
            .relative()
            .flex_none()
            .w_full()
            .child(probe)
            .child(body)
            .into_any_element()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop_player();
        if let Some(bridge) = self.bridge.take() {
            pv::stop_player(Some(bridge.player), bridge.stop);
        }
        self.rewind = None;
    }
}

impl Render for Watch {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let _p = crate::system::profile::span("watch");
        // The window left full screen some other way (the system): follow it.
        if self.fullscreen
            && !window.is_fullscreen()
            && self.fullscreen_since.elapsed() > Duration::from_secs(1)
        {
            self.fullscreen = false;
            let _ = self.root.update(cx, |_, cx| cx.notify());
        }
        self.reopen_mod_view(cx);
        // The window's ambient backdrop: the stream's thumbnail (else the banner), blurred.
        let ambient = self.picture_url();
        crate::ui::backdrop::set_image(Some(&ambient), cx);
        self.sync_ext(cx);
        if matches!(self.phase, Phase::Restricted) {
            // Nothing of the channel to show: the notice takes the whole page, as on kick.com.
            return div()
                .id("watch-region")
                .size_full()
                .overflow_y_scroll()
                .child(region_blocked_page(self.root.clone()));
        }
        // The chat's sheets open under the player; with the chat hidden (theater, full screen) or in its own window
        // they open in it. The mod view has no theater mode.
        let docked = !self.fullscreen
            && (!self.theater || self.mod_view.is_some())
            && !self.widget_popped(mod_view::Widget::Chat)
            && !self.chat_away();
        let can_pop_out = self.mod_view.is_none() && !self.chat_away();
        self.chat.update(cx, |chat, cx| {
            chat.set_docked(docked, cx);
            chat.set_can_pop_out(can_pop_out, cx);
        });
        // An open sheet: in its own column beside the chat when there's room (the sidebar folds to its
        // avatars for it), else under the player.
        let modv = self.mod_view.is_some() && !self.fullscreen;
        let folded = theme::sidebar_auto();
        // The mod view wants the room too.
        let fold = docked && (self.dock_open || modv);
        theme::set_sidebar_auto(fold);
        if !fold {
            theme::release_sidebar_auto();
        }
        let mut side = if docked && !modv {
            self.side_dock(window)
        } else {
            None
        };
        if side.is_none() && theme::sidebar_auto() && !modv {
            // No room even so: the sheet goes under the player and the sidebar stays as it was.
            theme::set_sidebar_auto(false);
            side = self.side_dock(window);
        }
        if theme::sidebar_auto() != folded {
            let root = self.root.clone();
            cx.defer(move |cx| {
                let _ = root.update(cx, |_, cx| cx.notify());
            });
        }
        // A drag of the chat's edge ended (wherever the mouse was let go): keep the width.
        if self.chat_resizing && !cx.has_active_drag() {
            self.chat_resizing = false;
            let width = theme::chat_w();
            crate::system::prefs::update(|p| p.chat_width = Some(width));
        }
        let chat_w = chat_width_beside(
            window,
            self.mod_view
                .as_ref()
                .filter(|_| modv)
                .map_or(0., |m| m.room_right()),
        );
        // The column eases open and shut; the video and the sidebar ease with it.
        if docked {
            self.side_tween.retarget(side.unwrap_or(0.));
        } else {
            self.side_tween.jump(0.);
        }
        if self.side_tween.moving() {
            window.request_animation_frame();
        }
        let (side_w, side_gap) = self.side_shown();
        let side_col = (docked && side_w > 0.).then_some((side_w, side_gap));
        let stage = self.stage(window, cx);
        if modv {
            let page = self.mod_view_page(stage, chat_w, window, cx);
            return page;
        }
        let under = docked && self.dock_open && side.is_none();
        // Kick's layout: the picture at the top with nothing around it, the channel right under it, then its
        // About; this middle column scrolls on its own while the sidebar and the chat stay put.
        let column = if self.fullscreen {
            div()
                .id("watch-column")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(stage)
        } else {
            div()
                .id("watch-column")
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .track_scroll(&self.column_scroll)
                .gap(px(pv::PAGE_GAP))
                .pb(px(if under { 0. } else { theme::S8 }))
                .child(stage)
                .map(|d| {
                    if under {
                        // A chat sheet fills the rest under the player. Cached (laid out from this style): the
                        // video's redraws reuse it as drawn.
                        d.child(
                            self.view_el(
                                gpui::AnyView::from(self.dock.clone()),
                                gpui::StyleRefinement::default()
                                    .flex_1()
                                    .min_h(px(340.))
                                    .w_full(),
                            ),
                        )
                    } else {
                        let p = self.back_shown(1, window);
                        let header =
                            mod_view::arrive(div().w_full().child(self.header(cx)), p, 0., 28.);
                        d.child(header).child(mod_view::arrive(
                            // Not shrunk to the column: it runs on below and the column scrolls. Not a cached view: one is laid out from
                            // its style alone, so an unknown height would take none.
                            div()
                                .flex_none()
                                .pt(px(theme::S2))
                                .child(self.about.clone()),
                            p,
                            0.,
                            28.,
                        ))
                    }
                })
        };
        let clip_maker = self.clip_maker.as_ref().map(|(maker, _)| maker.clone());
        div()
            .id("watch")
            .relative()
            .flex()
            .size_full()
            .when(!self.fullscreen, |d| {
                d.gap(px(pv::PAGE_GAP)).p(px(pv::PAGE_GAP))
            })
            // The clip dialog over the whole page.
            .when_some(clip_maker, |d, maker| {
                d.child(gpui::deferred(div().absolute().inset_0().child(maker)).with_priority(2))
            })
            .child(column)
            // Cached: the redraws for each video frame reuse the chat as it was drawn; it draws itself again
            // only when it changes.
            .when_some(side_col, |d, (w, gap)| {
                // The page's gap before it eases in with it (the row's gap is there from the first frame).
                d.child(
                    self.view_el(
                        gpui::AnyView::from(self.dock.clone()),
                        gpui::StyleRefinement::default()
                            .flex_none()
                            .w(px(w))
                            .h_full()
                            .overflow_hidden()
                            .ml(px(gap - pv::PAGE_GAP)),
                    ),
                )
            })
            .when(
                !self.fullscreen && !self.theater && !self.chat_away(),
                |d| {
                    // Back from the mod view it comes in from the right.
                    let p = self.back_shown(0, window);
                    let d = d.child(mod_view::arrive(
                        div().flex_none().w(px(chat_w)).h_full().child(self.view_el(
                            gpui::AnyView::from(self.chat.clone()),
                            gpui::StyleRefinement::default().size_full(),
                        )),
                        p,
                        36.,
                        0.,
                    ));
                    self.with_chat_resize(d, chat_w, 0., cx)
                },
            )
    }
}

impl Watch {
    /// The chat is in a window of its own (beside the stream it leaves its room to the picture).
    fn chat_away(&self) -> bool {
        self.mod_view.is_none() && self.chat_window.is_some()
    }

    /// The chat to a window of its own (or its window forward).
    fn pop_out_chat(&mut self, cx: &mut Context<Self>) {
        if self.mod_view.is_some() {
            self.pop_widget(mod_view::Widget::Chat, cx);
            return;
        }
        if let Some(handle) = self.chat_window {
            if handle
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
        }
        self.chat_window = widget_window::open(
            cx.weak_entity(),
            self.chat.clone(),
            mod_view::Widget::Chat,
            cx,
        );
        cx.notify();
    }

    /// The chat's left edge on `page`, dragged to resize; `right` is what the page has right of the chat (mod view columns).
    fn with_chat_resize(
        &self,
        page: gpui::Stateful<gpui::Div>,
        chat_w: f32,
        right: f32,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        page.child(
            div()
                .id("chat-resize")
                .absolute()
                .top(px(pv::PAGE_GAP))
                .bottom(px(pv::PAGE_GAP))
                .right(px(pv::PAGE_GAP + right + chat_w))
                .w(px(pv::PAGE_GAP))
                .flex()
                .justify_center()
                .cursor_col_resize()
                .group("chat-resize")
                .on_drag(ChatResize, |_, _, _, cx| cx.new(|_| ui::NoDragImage))
                .child(
                    div()
                        .w(px(2.))
                        .h_full()
                        .rounded(px(1.))
                        .when(self.chat_resizing, |d| d.bg(theme::ink(0.28)))
                        .group_hover("chat-resize", |s| s.bg(theme::ink(0.28))),
                ),
        )
        .on_drag_move::<ChatResize>(cx.listener(
            move |this, e: &gpui::DragMoveEvent<ChatResize>, window, cx| {
                // The mouse holds the gap's middle; the chat runs from there to what's right of it.
                let width =
                    f32::from(e.bounds.right() - e.event.position.x) - pv::PAGE_GAP * 1.5 - right;
                let width = width.clamp(theme::CHAT_MIN_W, max_chat_width(window, right));
                if (width - theme::chat_w()).abs() >= 1. || !this.chat_resizing {
                    theme::set_chat_w(width);
                    this.chat_resizing = true;
                    cx.notify();
                }
            },
        ))
        .when(self.chat_resizing, |d| d.cursor_col_resize())
    }
}

/// Dragging the chat's left edge on the watch page.
struct ChatResize;

/// The widest the chat gets with `right` taken right of it; the video keeps [`SIDE_DOCK_MIN_VIDEO`].
fn max_chat_width(window: &Window, right: f32) -> f32 {
    let room = f32::from(window.viewport_size().width)
        - theme::sidebar_target_w(window)
        - pv::PAGE_GAP * 3.
        - SIDE_DOCK_MIN_VIDEO
        - right;
    room.min(theme::CHAT_MAX_W).max(theme::CHAT_MIN_W)
}

/// The watch page's chat width: the one the user dragged, narrowed when the window can't spare it.
pub fn chat_width(window: &Window) -> f32 {
    chat_width_beside(window, 0.)
}

/// [`chat_width`] with `right` taken right of the chat (the mod view's columns).
fn chat_width_beside(window: &Window, right: f32) -> f32 {
    theme::chat_w().min(max_chat_width(window, right))
}

/// kick.com's notice for a stream withheld from this region, with home and the connection settings as ways out.
fn region_blocked_state(root: WeakEntity<Root>) -> gpui::Div {
    pv::stage_state(
        "lock",
        theme::warning(),
        t("region_blocked_title"),
        Some(region_blocked_message()),
        region_blocked_actions(root),
    )
}

/// Why a region-blocked stream doesn't play (no workaround suggested); notes a proxy or WireGuard on is refused too.
pub fn region_blocked_message() -> SharedString {
    match region_blocked_note() {
        Some(note) => SharedString::from(format!("{}\n{}", t("region_blocked_desc"), note)),
        None => t("region_blocked_desc"),
    }
}

/// With a proxy or WireGuard on: that this connection is refused too.
fn region_blocked_note() -> Option<SharedString> {
    rt::http()
        .proxy()
        .is_configured()
        .then(|| t("region_blocked_proxy_refused"))
}

/// The region notice as a page of its own: a large globe under a lock, the reason and the way out.
pub fn region_blocked_page(root: WeakEntity<Root>) -> gpui::Div {
    let tint = theme::warning();
    let alpha = |a: f32| gpui::Rgba { a, ..tint };
    let art = div()
        .relative()
        .size(px(176.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(0.07))
        .border_1()
        .border_color(alpha(0.22))
        .child(
            div()
                .absolute()
                .inset(px(18.))
                .rounded_full()
                .border_1()
                .border_color(alpha(0.12)),
        )
        .child(ui::icon("globe", 88.).text_color(alpha(0.9)))
        .child(
            div()
                .absolute()
                .right(px(4.))
                .bottom(px(8.))
                .size(px(56.))
                .rounded_full()
                .bg(tint)
                .border_4()
                .border_color(theme::bg())
                .flex()
                .items_center()
                .justify_center()
                .child(ui::icon("lock", 24.).text_color(gpui::black())),
        );
    let note = region_blocked_note().map(|note| {
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .max_w(px(560.))
            .w_full()
            .px(px(16.))
            .py(px(12.))
            .rounded(px(12.))
            .bg(theme::field())
            .border_1()
            .border_color(theme::edge())
            .child(ui::icon("info", 18.).mt(px(1.)).text_color(theme::muted()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(theme::muted())
                    .child(note),
            )
    });
    div()
        .size_full()
        .min_h(px(560.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(theme::S4))
        .px(px(theme::S8))
        .py(px(theme::S8))
        .child(art)
        .child(
            div()
                .pt(px(theme::S4))
                .text_size(px(32.))
                .font_weight(FontWeight::BOLD)
                .text_center()
                .child(t("region_blocked_title")),
        )
        .child(
            div()
                .max_w(px(600.))
                .text_size(px(17.))
                .text_center()
                .text_color(theme::muted())
                .child(t("region_blocked_desc")),
        )
        .children(note)
        .child(
            div()
                .pt(px(theme::S2))
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(px(theme::S3))
                .children(region_blocked_actions(root)),
        )
}

/// Back home.
pub fn region_blocked_actions(root: WeakEntity<Root>) -> Vec<AnyElement> {
    vec![
        widgets::primary_button_icon("region-home", Some("house"), t("region_blocked_home"))
            .on_click(move |_, _, cx| crate::root::go(&root, Route::Home, cx))
            .into_any_element(),
    ]
}

/// The stream in a corner while another page is open: the picture, hover buttons, and the channel under it.
pub fn mini_player(
    watch: Entity<Watch>,
    root: WeakEntity<Root>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if watch.read(cx).clip_maker.is_some() {
        // The page was left with the clip dialog open: it closes (the stream's sound comes back).
        let w = watch.clone();
        window.defer(cx, move |window, cx| {
            w.update(cx, |w, cx| w.close_clip_maker(window, cx))
        });
    }
    if watch.read(cx).is_popped() {
        return div().into_any_element();
    }
    let w = watch.read(cx);
    let note: Option<(&str, SharedString)> = match &w.phase {
        Phase::Offline => Some(("power", tf("player_offline_title", &[&w.info.name]))),
        Phase::Failed(m) => Some(("triangle-alert", SharedString::from(m.clone()))),
        Phase::Mature(_) => Some(("shield-alert", t("mature_content_warning"))),
        Phase::Restricted => Some(("lock", t("region_blocked_title"))),
        _ if w.audio_only && w.picture_ready => Some(("music-2", t("quality_audio_only"))),
        _ => None,
    };
    let waiting = note.is_none() && w.texture().is_none();
    let backdrop_url = if w.info.banner.is_empty() {
        w.info.offline_banner.clone()
    } else {
        w.info.banner.clone()
    };
    let slug = w.info.slug.clone();
    let mut mini = pv::MiniPlayer {
        texture: w.texture(),
        note: note.map(|(icon, text)| (icon.to_string(), text)),
        backdrop: None,
        waiting,
        paused: w.is_paused(),
        live: w.phase == Phase::Live,
        avatar: w.info.avatar.clone(),
        name: w.info.name.clone(),
        title: w.info.title.clone(),
        progress: None,
        caption: w.caption.clone().filter(|_| w.phase == Phase::Live),
        on_pause: {
            let watch = watch.clone();
            Rc::new(move |cx: &mut App| watch.update(cx, |w, cx| w.toggle_pause(cx)))
        },
        on_expand: {
            let root = root.clone();
            Rc::new(move |cx: &mut App| {
                crate::root::go(&root, Route::Watch { slug: slug.clone() }, cx)
            })
        },
        on_close: Rc::new(move |cx: &mut App| drop(root.update(cx, |r, cx| r.close_player(cx)))),
    };
    if waiting {
        mini.backdrop = images::get(&backdrop_url, cx);
    }
    pv::mini_player(mini, window, cx)
}
